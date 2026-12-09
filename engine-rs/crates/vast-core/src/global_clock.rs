//! Global 24-PPQN clock and sync transport matching Calvin `0x103A7A..0x103D00` (`GlobalClock.swift`).

#[derive(Debug, Clone)]
pub struct GlobalClock {
    pub bpm: f32,
    pub running: bool,
    sample_accumulator: f64,
    pulse_accumulator: f64,
    pulse_index: i32,
    two_beat_countdown: i32,
    external_clock_active: bool,
    ms_since_last_external_pulse: i32,
    external_phase_step_per_ms: Option<i16>,

    pub sync_state_word: i16,
    pub a_clock_word: i16,
    pub neg_a_clock_word: i16,
    pub b_clock_word: i16,
    pub neg_b_clock_word: i16,

    pub a_clk2_word: i16,
    pub neg_a_clk2_word: i16,
    pub b_clk2_word: i16,
    pub neg_b_clk2_word: i16,

    pub a_clk4_word: i16,
    pub neg_a_clk4_word: i16,
    pub b_clk4_word: i16,
    pub neg_b_clk4_word: i16,

    pub g_phase1_word: i16,
    pub g_phase2_word: i16,
}

impl GlobalClock {
    pub const SAMPLE_RATE: f64 = 44_100.0;
    pub const SAMPLES_PER_MS: f64 = Self::SAMPLE_RATE / 1_000.0;

    pub fn new() -> Self {
        Self {
            bpm: 120.0,
            running: false,
            sample_accumulator: 0.0,
            pulse_accumulator: 0.0,
            pulse_index: 0,
            two_beat_countdown: 2,
            external_clock_active: false,
            ms_since_last_external_pulse: 0,
            external_phase_step_per_ms: None,
            sync_state_word: 0,
            a_clock_word: 0,
            neg_a_clock_word: 0x7FFF,
            b_clock_word: i16::MIN,
            neg_b_clock_word: 0x7FFF,
            a_clk2_word: 0,
            neg_a_clk2_word: 0x7FFF,
            b_clk2_word: i16::MIN,
            neg_b_clk2_word: 0x7FFF,
            a_clk4_word: 0,
            neg_a_clk4_word: 0x7FFF,
            b_clk4_word: i16::MIN,
            neg_b_clk4_word: 0x7FFF,
            g_phase1_word: i16::MIN,
            g_phase2_word: 0,
        }
    }

    pub fn phase_step_per_ms(&self) -> i16 {
        let clamped = (self.bpm as f64).clamp(20.0, 300.0);
        let step = (32_768.0 * clamped / 60_000.0).floor() as i32;
        step.clamp(1, i16::MAX as i32) as i16
    }

    pub fn set_tempo(&mut self, new_bpm: f32) {
        if new_bpm.is_finite() {
            self.bpm = new_bpm.clamp(20.0, 300.0);
        }
    }

    pub fn start(&mut self) {
        self.running = true;
        self.sync_state_word = 0x7FFF;
        self.pulse_index = 0;
        self.pulse_accumulator = 0.0;
        self.two_beat_countdown = 2;
        self.a_clock_word = 0; self.neg_a_clock_word = 0x7FFF;
        self.b_clock_word = i16::MIN; self.neg_b_clock_word = 0x7FFF;
        self.a_clk2_word = 0; self.neg_a_clk2_word = 0x7FFF;
        self.b_clk2_word = i16::MIN; self.neg_b_clk2_word = 0x7FFF;
        self.a_clk4_word = 0; self.neg_a_clk4_word = 0x7FFF;
        self.b_clk4_word = i16::MIN; self.neg_b_clk4_word = 0x7FFF;
        self.g_phase1_word = i16::MIN;
        self.g_phase2_word = 0;
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.sync_state_word = 0;
    }

    pub fn continue_clock(&mut self) {
        self.running = true;
        self.sync_state_word = 0x7FFF;
    }

    pub fn external_clock_pulse(&mut self) {
        if self.external_clock_active && self.ms_since_last_external_pulse > 0 {
            let ms_per_beat = (self.ms_since_last_external_pulse as f64) * 24.0;
            let step = (32_768.0 / ms_per_beat.max(1.0)).floor() as i32;
            self.external_phase_step_per_ms = Some(step.clamp(1, i16::MAX as i32) as i16);
        }
        self.external_clock_active = true;
        self.ms_since_last_external_pulse = 0;
        self.apply_pulse();
    }

    pub fn use_internal_clock(&mut self) {
        self.external_clock_active = false;
        self.external_phase_step_per_ms = None;
        self.ms_since_last_external_pulse = 0;
    }

    pub fn advance_sample(&mut self) -> bool {
        self.sample_accumulator += 1.0;
        if self.sample_accumulator < Self::SAMPLES_PER_MS {
            return false;
        }
        self.sample_accumulator -= Self::SAMPLES_PER_MS;
        self.advance_millisecond();
        true
    }

    pub fn advance_millisecond(&mut self) {
        let step = if self.external_clock_active {
            self.external_phase_step_per_ms.unwrap_or_else(|| self.phase_step_per_ms())
        } else {
            self.phase_step_per_ms()
        };
        self.g_phase1_word = self.g_phase1_word.wrapping_add(step);
        self.g_phase2_word = self.g_phase2_word.wrapping_add(step);

        if self.external_clock_active {
            self.ms_since_last_external_pulse = (self.ms_since_last_external_pulse + 1).min(10_000);
            return;
        }
        self.pulse_accumulator += (self.bpm as f64) / 2_500.0;
        while self.pulse_accumulator >= 1.0 {
            self.pulse_accumulator -= 1.0;
            self.apply_pulse();
        }
    }

    fn apply_pulse(&mut self) {
        let cnt = self.pulse_index;
        if cnt % 3 == 0 {
            self.a_clk4_word ^= 0x7FFF;
            self.neg_a_clk4_word ^= 0x7FFF;
            self.b_clk4_word = !self.b_clk4_word;
            self.neg_b_clk4_word = !self.neg_b_clk4_word;
        }
        if cnt % 6 == 0 {
            self.a_clk2_word ^= 0x7FFF;
            self.neg_a_clk2_word ^= 0x7FFF;
            self.b_clk2_word = !self.b_clk2_word;
            self.neg_b_clk2_word = !self.neg_b_clk2_word;
        }
        if cnt % 12 == 0 {
            self.a_clock_word ^= 0x7FFF;
            self.neg_a_clock_word ^= 0x7FFF;
            self.b_clock_word = !self.b_clock_word;
            self.neg_b_clock_word = !self.neg_b_clock_word;
        }
        self.pulse_index += 1;
        if self.pulse_index >= 24 {
            self.pulse_index = 0;
            self.two_beat_countdown -= 1;
            if self.two_beat_countdown <= 0 {
                self.two_beat_countdown = 2;
                self.g_phase1_word = i16::MIN;
                self.g_phase2_word = 0;
            }
        }
    }

    #[inline(always)]
    pub fn float_value(word: i16) -> f32 {
        (word as f32) / 32_768.0
    }
}

impl Default for GlobalClock {
    fn default() -> Self {
        Self::new()
    }
}
