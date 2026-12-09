//! Wave 5: DigiTech DSP256 Global Effects Processor, Analog Coupling, Wet Gain
//! Smoothing, Modulation Receiver, and all 27 K2000/K2vx Effect Configurations.
//!
//! 1:1 port of Swift `GlobalEffect.swift`, `GlobalEffectDecoded.swift`,
//! `OriginalEffectAnalogFilter.swift`, `OriginalEffectModulation.swift`,
//! `OriginalWetGain.swift`, `OriginalWetGainSmoothing.swift`,
//! `OriginalMixerGainModel.swift`, `EffectRateFilter.swift`,
//! `ReverbDiffuser.swift`, `FractionalDelayRead.swift`, `FirmwareControl.swift`,
//! `ProgramEffectControl.swift`, and `BiquadSection` from `Filter.swift`.

use crate::control_sources::CtlSrc;
use crate::patch::ProgramEffectJson;
use crate::terminal_output::StereoFrame;

// MARK: - BiquadSection (RBJ Direct Form II Transposed, Float)

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BiquadSection {
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32, // negated
    pub a2: f32, // negated
    pub z1: f32,
    pub z2: f32,
}

impl BiquadSection {
    #[inline]
    pub fn process_f32(&mut self, x: f32) -> f32 {
        let output = x * self.b0 + self.z1;
        self.z1 = x * self.b1 + output * self.a1 + self.z2;
        self.z2 = x * self.b2 + output * self.a2;
        output
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    pub fn set_peaking_eq(&mut self, center_hz: f32, q: f32, gain_db: f32, sample_rate: f32) {
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * center_hz / sample_rate;
        let cosw0 = w0.cos();
        let sinw0 = w0.sin();
        let alpha = sinw0 / (2.0 * q);

        let b0f = 1.0 + alpha * a;
        let b1f = -2.0 * cosw0;
        let b2f = 1.0 - alpha * a;
        let a0f = 1.0 + alpha / a;
        let a1f = -2.0 * cosw0;
        let a2f = 1.0 - alpha / a;

        let inv_a0 = 1.0 / a0f;
        self.b0 = b0f * inv_a0;
        self.b1 = b1f * inv_a0;
        self.b2 = b2f * inv_a0;
        self.a1 = -a1f * inv_a0;
        self.a2 = -a2f * inv_a0;
    }
}

// MARK: - FirmwareControl (OS 3.54 host-to-serial effects/control arithmetic)

pub struct FirmwareControl;

impl FirmwareControl {
    pub const SHAPING: [u8; 101] = [
        127, 127, 127, 127, 127, 127, 127, 127, 127, 127,
        127, 127, 127, 127, 127, 127, 127, 127, 127, 127,
        127, 127, 127, 127, 127, 127, 127, 127, 127, 127,
        127, 127, 127, 127, 127, 127, 127, 127, 127, 127,
        127, 127, 127, 127, 127, 126, 125, 124, 123, 122,
        121, 120, 119, 118, 117, 116, 115, 113, 111, 109,
        107, 103, 99, 95, 91, 87, 83, 79, 75, 71,
        67, 63, 61, 59, 57, 55, 53, 51, 49, 47,
        45, 43, 41, 39, 37, 35, 33, 31, 29, 27,
        25, 23, 21, 19, 17, 15, 12, 9, 5, 1, 0,
    ];

    #[inline]
    pub fn modulation(source: i16, scale: i16) -> i16 {
        let doubled = ((source as i64) * (scale as i64) * 2) as i32;
        (doubled >> 16) as i16
    }

    #[inline]
    pub fn modulated(base: i16, source: i16, scale: i16) -> i16 {
        base.wrapping_add(Self::modulation(source, scale))
    }

    #[inline]
    pub fn parameter(base: i16, source: i16, scale: i16) -> u8 {
        (Self::modulated(base, source, scale) as i32).clamp(0, 127) as u8
    }

    #[inline]
    pub fn frequency(base: i16, source: i16, scale: i16) -> (i16, u8, u8) {
        let raw = Self::modulated(base, source, scale);
        let offset = (raw.wrapping_sub(50) as i32).clamp(-50, 50);
        (
            raw,
            Self::SHAPING[(50 + offset) as usize],
            Self::SHAPING[(50 - offset) as usize],
        )
    }
}

// MARK: - EffectWetCommandPair & OriginalWetGain & OriginalWetGainSmoothing

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectWetCommandPair {
    pub raw_modulated_word: i16,
    pub positive: u8,
    pub negative: u8,
}

impl EffectWetCommandPair {
    pub fn new(base_percent: i32, source_word: i16, depth_word: i16) -> Self {
        let (raw, pos, neg) = FirmwareControl::frequency(base_percent as i16, source_word, depth_word);
        Self {
            raw_modulated_word: raw,
            positive: pos,
            negative: neg,
        }
    }

    pub fn from_base(base_percent: i32) -> Self {
        Self::new(base_percent, 0, 0)
    }

    pub fn master91_percent(value: i32) -> i32 {
        value.clamp(0, 127) * 100 / 127
    }
}

pub struct OriginalWetGain;

impl OriginalWetGain {
    #[inline]
    pub fn dac_word(command: u8) -> u8 {
        let inverted = ((command & 127) ^ 127) as i32;
        if inverted < 64 {
            return inverted as u8;
        }
        let expanded = inverted * 2 - 64;
        if expanded >= 190 { 255 } else { expanded as u8 }
    }

    #[inline]
    pub fn gain(command: u8) -> f32 {
        10.0f32.powf(-(Self::dac_word(command) as f32) / 40.0)
    }

    #[inline]
    pub fn gains(pair: EffectWetCommandPair) -> (f32, f32) {
        (Self::gain(pair.positive), Self::gain(pair.negative))
    }
}

#[derive(Debug, Clone)]
pub struct OriginalWetGainSmoothing {
    step: f64,
    decay: f64,
    initialized: bool,
    dry_first: f64,
    wet_first: f64,
    pub dry_dac: f64,
    pub wet_dac: f64,
}

impl OriginalWetGainSmoothing {
    pub const TIME_CONSTANT: f64 = 0.022;

    pub fn new(sample_rate: f64) -> Self {
        let step = 1.0 / (sample_rate * Self::TIME_CONSTANT);
        let decay = (-step).exp();
        Self {
            step,
            decay,
            initialized: false,
            dry_first: 0.0,
            wet_first: 0.0,
            dry_dac: 0.0,
            wet_dac: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.initialized = false;
    }

    #[inline]
    pub fn next(&mut self, pair: EffectWetCommandPair) -> (f32, f32) {
        let dry_target = OriginalWetGain::dac_word(pair.positive) as f64;
        let wet_target = OriginalWetGain::dac_word(pair.negative) as f64;
        if !self.initialized {
            self.dry_first = dry_target;
            self.dry_dac = dry_target;
            self.wet_first = wet_target;
            self.wet_dac = wet_target;
            self.initialized = true;
        } else {
            self.dry_dac = dry_target
                + ((self.dry_dac - dry_target) + (self.dry_first - dry_target) * self.step)
                    * self.decay;
            self.wet_dac = wet_target
                + ((self.wet_dac - wet_target) + (self.wet_first - wet_target) * self.step)
                    * self.decay;
            self.dry_first = dry_target + (self.dry_first - dry_target) * self.decay;
            self.wet_first = wet_target + (self.wet_first - wet_target) * self.decay;
        }
        (
            10.0f64.powf(-self.dry_dac / 40.0) as f32,
            10.0f64.powf(-self.wet_dac / 40.0) as f32,
        )
    }
}

impl Default for OriginalWetGainSmoothing {
    fn default() -> Self {
        Self::new(44_100.0)
    }
}

// MARK: - EffectRateFilter (8th-order Butterworth codec anti-alias / reconstruction)

#[derive(Debug, Clone, Copy)]
struct RateSection {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl RateSection {
    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let output = self.b0 * input + self.z1;
        self.z1 = self.b1 * input - self.a1 * output + self.z2;
        self.z2 = self.b2 * input - self.a2 * output;
        output
    }
}

#[derive(Debug, Clone)]
pub struct EffectRateFilter {
    sections: [RateSection; 4],
}

impl EffectRateFilter {
    pub const CUTOFF_HZ: f64 = (1_000_000.0 / 30.0) * 0.4;

    pub fn new() -> Self {
        let mut sections = [RateSection {
            b0: 0.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }; 4];
        for (index, sec) in sections.iter_mut().enumerate() {
            let q = 1.0 / (2.0 * (((2 * index + 1) as f64) * std::f64::consts::PI / 16.0).cos());
            let k = (std::f64::consts::PI * Self::CUTOFF_HZ / 44_100.0).tan();
            let denom = 1.0 + k / q + k * k;
            let b = k * k / denom;
            *sec = RateSection {
                b0: b as f32,
                b1: (2.0 * b) as f32,
                b2: b as f32,
                a1: (2.0 * (k * k - 1.0) / denom) as f32,
                a2: ((1.0 - k / q + k * k) / denom) as f32,
                z1: 0.0,
                z2: 0.0,
            };
        }
        Self { sections }
    }

    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        let mut out = input;
        for s in &mut self.sections {
            out = s.process(out);
        }
        out
    }
}

impl Default for EffectRateFilter {
    fn default() -> Self {
        Self::new()
    }
}

// MARK: - OriginalEffectAnalogFilter (Sheet-4 U6 input / U4 wet-return shelves)

#[derive(Debug, Clone, Copy)]
struct AnalogLowpass {
    coefficient: f64,
    prev_in: f64,
    prev_out: f64,
}

impl AnalogLowpass {
    fn new(time_constant: f64) -> Self {
        Self {
            coefficient: 2.0 * 44_100.0 * time_constant,
            prev_in: 0.0,
            prev_out: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = (x + self.prev_in + (self.coefficient - 1.0) * self.prev_out)
            / (self.coefficient + 1.0);
        self.prev_in = x;
        self.prev_out = y;
        y
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OriginalEffectAnalogFilter {
    slow_input: AnalogLowpass,
    fast_input: AnalogLowpass,
    output: AnalogLowpass,
}

impl OriginalEffectAnalogFilter {
    pub fn new() -> Self {
        Self {
            slow_input: AnalogLowpass::new(11_300.0 * 0.0082e-6),
            fast_input: AnalogLowpass::new(11_300.0 * 0.0012e-6),
            output: AnalogLowpass::new(2.0 * 15_000.0 * 0.0056e-6),
        }
    }

    #[inline]
    pub fn process_input(&mut self, input: f32) -> f32 {
        let x = input as f64;
        (3.0 * x - self.slow_input.process(x) - self.fast_input.process(x)) as f32
    }

    #[inline]
    pub fn process_output(&mut self, input: f32) -> f32 {
        let x = input as f64;
        (0.5 * x + 0.5 * self.output.process(x)) as f32
    }
}

impl Default for OriginalEffectAnalogFilter {
    fn default() -> Self {
        Self::new()
    }
}

// MARK: - OriginalEffectModulation (HD6303 receiver triangle LFO)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginalEffectModulationParameters {
    pub speed_ordinal: i32,
    pub depth_ordinal: i32,
    pub baseline_delay_ordinal: Option<i32>,
    pub baseline_maximum_ordinal: i32,
}

impl OriginalEffectModulationParameters {
    pub fn baseline_ordinal(value: i32, maximum: i32) -> i32 {
        if (0..=maximum).contains(&value) { value } else { 0 }
    }

    pub fn baseline_delay_milliseconds(&self) -> Option<f32> {
        self.baseline_delay_ordinal.map(|v| {
            (Self::baseline_ordinal(v, self.baseline_maximum_ordinal) * 37) as f32 * 0.03
        })
    }

    #[inline]
    pub fn increment(&self) -> u16 {
        if self.speed_ordinal == 0 {
            0xff00
        } else {
            self.speed_ordinal.clamp(0, 65) as u16
        }
    }

    #[inline]
    pub fn extent(&self) -> u16 {
        ((self.depth_ordinal.clamp(0, 99) + 1) * 4) as u16
    }

    #[inline]
    pub fn controller_ordinal(value: i32, maximum: i32) -> i32 {
        value.clamp(0, 127) * (maximum + 1) / 128
    }
}

#[derive(Debug, Clone)]
pub struct OriginalEffectModulationState {
    pub accumulator: u16,
    pub displacement: u16,
    pub ascending: bool,
    pub left_displacement: u16,
    pub right_displacement: u16,
    next_slot_is_right: bool,
    clock_phase: f64,
}

impl Default for OriginalEffectModulationState {
    fn default() -> Self {
        Self {
            accumulator: 0,
            displacement: 0,
            ascending: false,
            left_displacement: 0,
            right_displacement: 0,
            next_slot_is_right: true,
            clock_phase: 1.0,
        }
    }
}

impl OriginalEffectModulationState {
    pub fn callback(&mut self, parameters: OriginalEffectModulationParameters) {
        if self.next_slot_is_right {
            self.right_displacement = self.displacement;
        } else {
            self.left_displacement = self.displacement;
        }
        self.next_slot_is_right = !self.next_slot_is_right;
        if self.ascending {
            self.accumulator = self.accumulator.wrapping_add(parameters.increment());
            self.displacement = self.accumulator >> 4;
            let ext = parameters.extent();
            if self.displacement > ext {
                self.ascending = false;
                self.accumulator = ext << 4;
                self.displacement = ext;
            }
        } else {
            self.accumulator = self.accumulator.wrapping_sub(parameters.increment());
            if (self.accumulator & 0x8000) != 0 {
                self.ascending = true;
                self.accumulator = 0;
            }
            self.displacement = self.accumulator >> 4;
        }
    }

    pub fn delay_milliseconds(
        &mut self,
        parameters: OriginalEffectModulationParameters,
        sample_rate: f32,
        callback_period_us: f64,
    ) -> (f32, f32) {
        let period = callback_period_us.max(1.0);
        while self.clock_phase >= 1.0 {
            if parameters.speed_ordinal != 0 {
                self.callback(parameters);
            }
            self.clock_phase -= 1.0;
        }
        self.clock_phase += 1_000_000.0 / ((sample_rate as f64) * period);
        (
            (self.left_displacement as f32) * 0.03,
            (self.right_displacement as f32) * 0.03,
        )
    }
}

// MARK: - OriginalMixerGainModel (EC64 ladder)

pub struct OriginalMixerGainModel;

impl OriginalMixerGainModel {
    #[inline]
    pub fn gain(ordinal: i32) -> f32 {
        const GAINS: [f32; 11] = [
            0.0,
            1.0 / 16.0,
            1.0 / 16.0,
            3.0 / 32.0,
            1.0 / 8.0,
            11.0 / 64.0,
            1.0 / 4.0,
            21.0 / 64.0,
            1.0 / 2.0,
            21.0 / 32.0,
            1.0,
        ];
        GAINS[ordinal.clamp(0, 10) as usize]
    }

    #[inline]
    pub fn controller_gain(value: i32) -> f32 {
        Self::gain(OriginalEffectModulationParameters::controller_ordinal(value, 10))
    }

    pub fn original_mixer_controller_word(config_id: i32, controller: i32) -> Option<usize> {
        let w: Option<usize> = match controller {
            18 => match config_id { 20 => Some(12), 22 | 24 => Some(4), 26 => Some(5), _ => None },
            19 => match config_id { 12 => Some(7), 22 | 24 => Some(3), 23 | 25 => Some(4), _ => None },
            20 => match config_id { 12 => Some(7), 20 => Some(11), 21 => Some(12), 26 => Some(4), 27 => Some(5), _ => None },
            21 => match config_id { 21 => Some(13), 23 | 25 => Some(5), 27 => Some(6), _ => None },
            52 | 53 => match config_id { 2 => Some(5), 13 => Some(13), 14 | 16 => Some(10), 20 => Some(20), 22 | 24 => Some(15), 26 => Some(13), _ => None },
            54 => match config_id { 2 => Some(4), 13 => Some(12), 14 | 16 => Some(9), 20 => Some(19), 22 | 24 => Some(14), 26 => Some(13), _ => None },
            55 => match config_id { 4 => Some(4), 12 => Some(13), 15 | 17 => Some(9), 20 | 21 => Some(18), 22 | 24 => Some(17), 23 | 25 => Some(18), _ => None },
            56 => match config_id { 4 => Some(3), 12 => Some(12), 15 | 17 => Some(8), 20 | 21 => Some(17), 22 | 24 => Some(16), 23 | 25 => Some(17), _ => None },
            57 => match config_id {
                2 => Some(3), 3 => Some(4), 4 => Some(2), 5 => Some(6), 8 => Some(5), 9 => Some(4),
                12 | 13 => Some(10), 14 | 16 => Some(8), 15 | 17 => Some(7), 20 => Some(15),
                22 | 24 => Some(13), 23 | 25 => Some(14), _ => None,
            },
            58 => match config_id { 10 => Some(6), 12 | 13 => Some(11), 20 | 21 => Some(16), 26 => Some(12), 27 => Some(13), _ => None },
            59 | 60 => match config_id { 3 => Some(6), 21 => Some(20), 23 | 25 => Some(16), 27 => Some(14), _ => None },
            61 => match config_id { 3 => Some(5), 21 => Some(19), 23 | 25 => Some(15), 27 => Some(14), _ => None },
            28 => match config_id { 6 => Some(8), 7 => Some(5), _ => None },
            31 => if config_id == 6 { Some(9) } else { None },
            92 => if config_id == 6 { Some(10) } else { None },
            88 => if config_id == 7 { Some(4) } else { None },
            63 => match config_id { 14 | 16 => Some(12), 15 | 17 => Some(11), 22 | 24 => Some(19), 23 | 25 => Some(20), _ => None },
            64 => match config_id { 14 | 16 => Some(11), 15 | 17 => Some(10), 22 | 24 => Some(18), 23 | 25 => Some(19), _ => None },
            84 => match config_id { 14 | 16 => Some(4), 22 | 24 => Some(8), _ => None },
            86 => match config_id { 14 | 16 => Some(3), 15 | 17 => Some(2), 22 | 24 => Some(7), 23 | 25 => Some(8), _ => None },
            85 => match config_id { 15 | 17 => Some(3), 22 | 24 => Some(9), 23 | 25 => Some(10), _ => None },
            87 => match config_id { 23 | 25 => Some(9), _ => None },
            2 => match config_id { 8 => Some(4), 9 => Some(3), 18 => Some(6), 19 => Some(5), _ => None },
            62 => match config_id { 8 => Some(6), 18 => Some(9), _ => None },
            94 => match config_id { 8 => Some(7), 18 => Some(10), _ => None },
            65 => match config_id { 9 => Some(6), 19 => Some(9), _ => None },
            66 => match config_id { 9 => Some(5), 19 => Some(8), _ => None },
            50 => match config_id { 18 => Some(7), 19 => Some(6), _ => None },
            51 => match config_id { 18 => Some(6), 19 => Some(5), _ => None },
            67 => match config_id { 5 => Some(8), 26 => Some(15), 27 => Some(16), _ => None },
            68 => match config_id { 5 => Some(7), 26 => Some(14), 27 => Some(15), _ => None },
            69 => match config_id { 5 => Some(10), 26 => Some(16), 27 => Some(17), _ => None },
            70 | 71 => match config_id { 5 => Some(9), 26 => Some(16), 27 => Some(17), _ => None },
            72 => match config_id { 5 => Some(12), 26 => Some(17), 27 => Some(18), _ => None },
            73 | 74 => match config_id { 5 => Some(11), 26 => Some(17), 27 => Some(18), _ => None },
            75 => match config_id { 5 => Some(14), 26 => Some(19), 27 => Some(20), _ => None },
            76 => match config_id { 5 => Some(13), 26 => Some(18), 27 => Some(19), _ => None },
            _ => None,
        };
        w
    }
}

// MARK: - ReverbDiffuser & Delay Helpers

#[derive(Debug, Clone)]
struct DiffuserStage {
    buffer: Vec<f32>,
    index: usize,
}

impl DiffuserStage {
    #[inline]
    fn process(&mut self, input: f32, coefficient: f32) -> f32 {
        let delayed = self.buffer[self.index];
        let output = delayed - coefficient * input;
        self.buffer[self.index] = input + coefficient * output;
        self.index += 1;
        if self.index == self.buffer.len() {
            self.index = 0;
        }
        output
    }
}

#[derive(Debug, Clone)]
pub struct ReverbDiffuser {
    stages: Vec<DiffuserStage>,
}

impl ReverbDiffuser {
    pub fn new(reference_delays: &[usize], sample_rate: f32) -> Self {
        let stages = reference_delays
            .iter()
            .map(|&d| {
                let len = (((d as f32) * sample_rate / 44_100.0) as usize).max(1);
                DiffuserStage {
                    buffer: vec![0.0; len],
                    index: 0,
                }
            })
            .collect();
        Self { stages }
    }

    #[inline]
    pub fn process(&mut self, input: f32, diffusion: f32) -> f32 {
        let amount = diffusion.clamp(0.0, 1.0);
        let coeff = amount * 0.7;
        let mut out = input;
        for s in &mut self.stages {
            out = s.process(out, coeff);
        }
        if amount == 0.0 { input } else { out }
    }
}

#[inline]
fn read_delay(buffer: &[f32], index: usize, delay: usize) -> f32 {
    let n = buffer.len();
    buffer[(index + n - (delay % n)) % n]
}

#[inline]
fn read_age_interpolated_delay(
    buffer: &[f32],
    index: usize,
    delay_samples: f32,
    minimum_delay_samples: f32,
) -> f32 {
    let n = buffer.len();
    let delay = delay_samples.clamp(minimum_delay_samples, (n - 2) as f32);
    let age = delay as usize;
    let frac = delay - (age as f32);
    let recent = if index >= age { index - age } else { index + n - age };
    let older = if recent == 0 { n - 1 } else { recent - 1 };
    buffer[recent] + (buffer[older] - buffer[recent]) * frac
}

#[inline]
fn read_fractional_delay(buffer: &[f32], index: usize, delay_samples: f32) -> f32 {
    read_age_interpolated_delay(buffer, index, delay_samples, 1.0)
}

#[inline]
fn process_comb(
    input: f32,
    buffer: &mut [f32],
    index: &mut usize,
    delay: usize,
    memory: &mut f32,
    feedback: f32,
    damping: f32,
) -> f32 {
    let delayed = read_delay(buffer, *index, delay);
    *memory = delayed * (1.0 - damping) + *memory * damping;
    buffer[*index] = input + *memory * feedback;
    *index += 1;
    if *index == buffer.len() {
        *index = 0;
    }
    delayed
}

#[inline]
fn process_allpass(input: f32, buffer: &mut [f32], index: &mut usize, feedback: f32) -> f32 {
    let delayed = buffer[*index];
    let output = delayed - feedback * input;
    buffer[*index] = input + feedback * output;
    *index += 1;
    if *index == buffer.len() {
        *index = 0;
    }
    output
}

// MARK: - ProgramEffectControls & EffectControlMode

// EffectControlMode imported from crate::plan

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramEffectSelectionBehavior {
    ReplaceAudioConfiguration,
    AccessorNullRetainAudio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramEffectRealtimeControl {
    pub adjust: i32,
    pub source: usize,
    pub depth: i32,
    pub parameter_raw: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProgramEffectControls {
    pub wet_source: usize,
    pub wet_depth: f32,
    pub wet_depth_raw: Option<i32>,
    pub realtime: Vec<ProgramEffectRealtimeControl>,
}

impl Default for ProgramEffectControls {
    fn default() -> Self {
        Self {
            wet_source: CtlSrc::OFF,
            wet_depth: 0.0,
            wet_depth_raw: None,
            realtime: Vec::new(),
        }
    }
}

impl ProgramEffectControls {
    pub fn from_program_header_raw(raw: &[i32]) -> Self {
        let mut c = Self::default();
        if raw.len() == 16 && raw[0] == 8 && raw.iter().all(|&b| (0..=255).contains(&b)) {
            c.wet_source = raw[6] as usize;
            let depth = (raw[7] as u8 as i8) as i32;
            c.wet_depth_raw = Some(depth);
            c.wet_depth = (depth as f32) / 100.0;
            for offset in [8usize, 12] {
                let adj = (raw[offset] as u8 as i8) as i32;
                let src = raw[offset + 1] as usize;
                let dep = (raw[offset + 2] as u8 as i8) as i32;
                let param = raw[offset + 3];
                c.realtime.push(ProgramEffectRealtimeControl {
                    adjust: adj,
                    source: src,
                    depth: dep,
                    parameter_raw: param,
                });
            }
        }
        c
    }

    pub fn wet_dry(&self, base: f32, source: f32) -> f32 {
        (base + source * self.wet_depth).clamp(0.0, 1.0)
    }

    pub fn wet_command_pair(&self, base_percent: Option<i32>, source_word: i16) -> Option<EffectWetCommandPair> {
        let base = base_percent?;
        let depth = self.wet_depth_raw?;
        Some(EffectWetCommandPair::new(base, source_word, depth as i16))
    }
}

// MARK: - GlobalEffectKind & GlobalEffectConfig

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalEffectKind {
    Disabled,
    ParametricEQ,
    GraphicEQ,
    ParametricEQDelayMixer,
    ParametricEQChorusMixer,
    EqGatedReverbMixer,
    EqReverseReverbMixer,
    UltimateReverb,
    RoomSimulator,
    ReverseReverb,
    GatedReverb,
    StereoChorus,
    ChorusRoomMixer,
    ChorusHallMixer,
    StereoFlange,
    StereoDelay,
    FourTapDelay,
    ParametricEQChorusDelayMixer,
    FlangeDelayHallMixer,
    FlangeDelayRoomMixer,
    DelayHallMixer,
    DelayRoomMixer,
    ParametricEQFlangeDelayMixer,
    ChorusDelayRoomMixer,
    EqChorusFourTapMixer,
    EqFlangeFourTapMixer,
    ChorusDelayHallMixer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectWetRateModel {
    Host44100Model,
    ServiceClockZeroOrderHoldModel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GlobalEffectConfig {
    pub kind: GlobalEffectKind,
    pub preset_id: i32,
    pub preset_name: String,
    pub wet_dry: f32,
    pub original_wet_dry_percent: Option<i32>,
    pub original_wet_gain_pair: Option<EffectWetCommandPair>,
    pub original_wet_gain_scalar: Option<f32>,
    pub original_preset_byte: Option<i32>,
    pub wet_rate_model: EffectWetRateModel,
    pub parameter_words: Vec<i32>,
    pub has_decoded_original_words: bool,
    pub configuration_id: i32,
    pub raw_editor_ordinals: Vec<i32>,
    pub bypassed: bool,
    pub graphic_eq_gains_db: [f32; 9],
    pub ultimate_early_delay_ms: f32,
    pub ultimate_later_delay_ms: f32,
    pub ultimate_early_diffusion: f32,
    pub ultimate_later_diffusion: f32,
    pub ultimate_room_volume: f32,
    pub ultimate_envelopment: f32,
    pub ultimate_early_level: f32,
    pub ultimate_later_level: f32,
    pub eq_level_left: f32,
    pub eq_level_right: f32,
    pub accent_level_left: f32,
    pub accent_level_right: f32,
    pub mixer_headroom: f32,

    pub decay_seconds: f32,
    pub damping: f32,
    pub diffusion: f32,
    pub pre_delay_ms: f32,
    pub room_size: f32,
    pub listening_position: f32,
    pub reverb_level: f32,
    pub reverse_time_ms: f32,
    pub accent_delay_ms: f32,
    pub accent_level: f32,
    pub reverse_level_left: f32,
    pub reverse_level_right: f32,
    pub gated_envelope_decaying: bool,
    pub gated_decay_ms: f32,
    pub gated_level_left: f32,
    pub gated_level_right: f32,
    pub chorus_delay_ms: f32,
    pub original_chorus_modulation: Option<OriginalEffectModulationParameters>,
    pub original_flange_modulation: Option<OriginalEffectModulationParameters>,
    pub original_modulation_callback_period_us: f64,
    pub chorus_rate_hz: f32,
    pub chorus_depth_ms: f32,
    pub reverb_input_dry: f32,
    pub reverb_input_chorus: f32,
    pub reverb_input_flange: f32,
    pub dry_level: f32,
    pub chorus_level_left: f32,
    pub chorus_level_right: f32,
    pub hall_level_left: f32,
    pub hall_level_right: f32,
    pub flange_delay_ms: f32,
    pub flange_rate_hz: f32,
    pub flange_depth_ms: f32,
    pub flange_feedback: f32,
    pub flange_level_left: f32,
    pub flange_level_right: f32,
    pub delay_time_ms: f32,
    pub delay_feedback: f32,
    pub reverb_input_delay: f32,
    pub delay_level_left: f32,
    pub delay_level_right: f32,
    pub delay_input_dry: f32,
    pub delay_input_chorus: f32,
    pub delay_input_flange: f32,
    pub room_level_left: f32,
    pub room_level_right: f32,
    pub effect_lowpass_cutoff_hz: f32,
    pub delay_input_eq: f32,
    pub tap_delay_ms: [f32; 4],
    pub feedback_delay_ms: f32,
    pub eq_level: f32,
    pub tap_level_left: [f32; 4],
    pub tap_level_right: [f32; 4],
    pub effect_eq_frequencies_hz: [f32; 3],
    pub effect_eq_gains_db: [f32; 3],
    pub chorus_uses_eq: bool,
    pub flange_uses_eq: bool,
    pub delay_uses_eq: bool,
}

impl Default for GlobalEffectConfig {
    fn default() -> Self {
        Self {
            kind: GlobalEffectKind::Disabled,
            preset_id: 0,
            preset_name: String::new(),
            wet_dry: 0.0,
            original_wet_dry_percent: None,
            original_wet_gain_pair: None,
            original_wet_gain_scalar: None,
            original_preset_byte: None,
            wet_rate_model: EffectWetRateModel::Host44100Model,
            parameter_words: Vec::new(),
            has_decoded_original_words: false,
            configuration_id: 0,
            raw_editor_ordinals: Vec::new(),
            bypassed: false,
            graphic_eq_gains_db: [0.0; 9],
            ultimate_early_delay_ms: 0.0,
            ultimate_later_delay_ms: 0.0,
            ultimate_early_diffusion: 0.0,
            ultimate_later_diffusion: 0.0,
            ultimate_room_volume: 0.0,
            ultimate_envelopment: 0.0,
            ultimate_early_level: 1.0,
            ultimate_later_level: 1.0,
            eq_level_left: 0.0,
            eq_level_right: 0.0,
            accent_level_left: 0.0,
            accent_level_right: 0.0,
            mixer_headroom: 1.0,
            decay_seconds: 2.5,
            damping: 0.45,
            diffusion: 0.62,
            pre_delay_ms: 20.0,
            room_size: 0.35,
            listening_position: 0.0,
            reverb_level: 0.6,
            reverse_time_ms: 550.0,
            accent_delay_ms: 0.0,
            accent_level: 0.0,
            reverse_level_left: 1.0,
            reverse_level_right: 1.0,
            gated_envelope_decaying: false,
            gated_decay_ms: 250.0,
            gated_level_left: 1.0,
            gated_level_right: 1.0,
            chorus_delay_ms: 13.0,
            original_chorus_modulation: None,
            original_flange_modulation: None,
            original_modulation_callback_period_us: 1000.0,
            chorus_rate_hz: 0.55,
            chorus_depth_ms: 5.0,
            reverb_input_dry: 0.6,
            reverb_input_chorus: 0.6,
            reverb_input_flange: 0.6,
            dry_level: 0.5,
            chorus_level_left: 1.0,
            chorus_level_right: 1.0,
            hall_level_left: 0.6,
            hall_level_right: 0.6,
            flange_delay_ms: 1.0,
            flange_rate_hz: 0.28,
            flange_depth_ms: 1.9,
            flange_feedback: 0.8,
            flange_level_left: 1.0,
            flange_level_right: 1.0,
            delay_time_ms: 102.0,
            delay_feedback: 0.04,
            reverb_input_delay: 0.6,
            delay_level_left: 0.7,
            delay_level_right: 0.8,
            delay_input_dry: 0.7,
            delay_input_chorus: 0.5,
            delay_input_flange: 0.5,
            room_level_left: 0.5,
            room_level_right: 0.5,
            effect_lowpass_cutoff_hz: 8_000.0,
            delay_input_eq: 0.8,
            tap_delay_ms: [0.0, 0.0, 7.0, 0.0],
            feedback_delay_ms: 0.0,
            eq_level: 0.5,
            tap_level_left: [0.5, 0.0, 0.5, 0.5],
            tap_level_right: [0.5, 0.5, 0.0, 0.5],
            effect_eq_frequencies_hz: [100.0, 10_000.0, 10_800.0],
            effect_eq_gains_db: [10.0, 10.0, 10.0],
            chorus_uses_eq: true,
            flange_uses_eq: true,
            delay_uses_eq: true,
        }
    }
}

impl GlobalEffectConfig {
    pub fn disabled() -> Self {
        Self::default()
    }

    pub const ORIGINAL_KINDS: [GlobalEffectKind; 27] = [
        GlobalEffectKind::Disabled,
        GlobalEffectKind::StereoChorus,
        GlobalEffectKind::StereoFlange,
        GlobalEffectKind::StereoDelay,
        GlobalEffectKind::FourTapDelay,
        GlobalEffectKind::UltimateReverb,
        GlobalEffectKind::RoomSimulator,
        GlobalEffectKind::GatedReverb,
        GlobalEffectKind::ReverseReverb,
        GlobalEffectKind::ParametricEQ,
        GlobalEffectKind::GraphicEQ,
        GlobalEffectKind::ParametricEQDelayMixer,
        GlobalEffectKind::ParametricEQChorusMixer,
        GlobalEffectKind::ChorusRoomMixer,
        GlobalEffectKind::DelayRoomMixer,
        GlobalEffectKind::ChorusHallMixer,
        GlobalEffectKind::DelayHallMixer,
        GlobalEffectKind::EqGatedReverbMixer,
        GlobalEffectKind::EqReverseReverbMixer,
        GlobalEffectKind::ParametricEQChorusDelayMixer,
        GlobalEffectKind::ParametricEQFlangeDelayMixer,
        GlobalEffectKind::ChorusDelayRoomMixer,
        GlobalEffectKind::FlangeDelayRoomMixer,
        GlobalEffectKind::ChorusDelayHallMixer,
        GlobalEffectKind::FlangeDelayHallMixer,
        GlobalEffectKind::EqChorusFourTapMixer,
        GlobalEffectKind::EqFlangeFourTapMixer,
    ];

    pub const DELAY_DISPLAY_MS: [i32; 223] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 45, 50, 55, 60, 65, 70, 75,
        80, 85, 90, 95, 100, 105, 110, 115, 120, 125, 130, 135, 140, 145, 150, 155, 160, 165, 170,
        175, 180, 185, 190, 195, 200, 205, 210, 215, 220, 225, 230, 235, 240, 245, 250, 255, 260,
        265, 270, 275, 280, 285, 290, 295, 300, 305, 310, 315, 320, 325, 330, 335, 340, 345, 350,
        355, 360, 365, 370, 375, 380, 385, 390, 395, 400, 410, 420, 430, 440, 450, 460, 470, 480,
        490, 500, 510, 520, 530, 540, 550, 560, 570, 580, 590, 600, 610, 620, 630, 640, 650, 660,
        670, 680, 690, 700, 710, 720, 730, 740, 750, 760, 770, 780, 790, 800, 810, 820, 830, 840,
        850, 860, 870, 880, 890, 900, 910, 920, 930, 940, 950, 960, 970, 980, 990, 1000, 1010,
        1020, 1030, 1040, 1050, 1060, 1070, 1080, 1090, 1100, 1110, 1120, 1130, 1140, 1150, 1160,
        1170, 1180, 1190, 1200, 1210, 1220, 1230, 1240, 1250, 1260, 1270, 1280, 1290, 1300, 1310,
        1320, 1330, 1340, 1350, 1360, 1370, 1380, 1390, 1400, 1410, 1420, 1430, 1440, 1450, 1460,
        1470, 1480, 1490, 1500,
    ];

    pub const EQ_BAND1_DISPLAY_TEN_HZ: [i32; 15] = [10, 14, 20, 28, 40, 56, 80, 113, 160, 226, 320, 453, 640, 905, 1260];
    pub const EQ_BAND23_DISPLAY_TEN_HZ: [i32; 22] = [10, 12, 16, 20, 25, 31, 40, 50, 63, 80, 100, 125, 160, 200, 250, 320, 400, 500, 640, 800, 1000, 1280];
    pub const EQ_BAND3_DISPLAY_TEN_HZ: [i32; 29] = [10, 12, 14, 17, 20, 24, 28, 34, 40, 48, 56, 67, 80, 95, 113, 135, 160, 190, 226, 269, 320, 380, 453, 540, 640, 760, 905, 1080, 1280];
    pub const LOWPASS_DISPLAY_TEN_HZ: [i32; 23] = [10, 48, 57, 67, 80, 95, 110, 130, 160, 190, 220, 260, 320, 380, 450, 530, 640, 760, 900, 1000, 1200, 1500, 1800];
    pub const COMBINED_HALL_DECAY_SECONDS: [f32; 22] = [1.0, 1.15, 1.33, 1.53, 1.77, 2.0, 2.35, 2.71, 3.13, 3.61, 4.16, 4.8, 5.54, 6.39, 7.37, 8.5, 9.8, 11.3, 13.0, 15.0, 17.3, 20.0];
    pub const ULTIMATE_DECAY_SECONDS: [f32; 31] = [1.0, 1.2, 1.4, 1.6, 1.9, 2.2, 2.5, 2.9, 3.4, 4.0, 4.6, 5.4, 6.3, 7.4, 8.6, 10.0, 12.0, 14.0, 16.0, 19.0, 22.0, 25.0, 29.0, 34.0, 40.0, 46.0, 54.0, 63.0, 74.0, 86.0, 99.0];
    pub const ROOM_DECAY_SECONDS: [[f32; 24]; 5] = [
        [0.2, 0.24, 0.28, 0.32, 0.4, 0.45, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.3, 1.5, 1.7, 2.0, 2.4, 2.8, 3.2, 3.8, 4.4, 5.0, 5.8, 6.8],
        [0.3, 0.35, 0.4, 0.5, 0.55, 0.65, 0.75, 0.85, 1.0, 1.2, 1.4, 1.6, 1.9, 2.2, 2.6, 3.0, 3.6, 4.2, 4.8, 5.7, 6.6, 7.5, 8.7, 10.2],
        [0.5, 0.6, 0.7, 0.8, 1.0, 1.1, 1.3, 1.5, 1.7, 2.0, 2.3, 2.7, 3.2, 3.7, 4.3, 5.0, 6.0, 7.0, 8.0, 9.5, 11.0, 12.5, 14.5, 17.0],
        [0.7, 0.8, 1.0, 1.1, 1.3, 1.5, 1.8, 2.0, 2.4, 2.8, 3.2, 3.8, 4.4, 5.2, 6.0, 7.0, 8.4, 9.8, 11.2, 13.3, 15.4, 17.5, 20.3, 23.8],
        [1.0, 1.2, 1.4, 1.6, 1.9, 2.2, 2.5, 2.9, 3.4, 4.0, 4.6, 5.4, 6.3, 7.4, 8.6, 10.0, 12.0, 14.0, 16.0, 19.0, 22.0, 25.0, 29.0, 34.0],
    ];

    pub const SERIALIZED_WORD_INDICES: [&'static [usize]; 27] = [
        &[],
        &[0, 1, 2, 3, 4, 5],
        &[0, 1, 2, 3, 4, 5, 6],
        &[0, 1, 2, 3, 4],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        &[3, 4, 5, 6, 7, 8, 9, 10, 0, 1, 2],
        &[0, 1, 2, 3, 4, 5],
        &[0, 1, 2, 3, 4, 5, 6, 7],
        &[0, 1, 2, 3, 4, 5, 6],
        &[0, 1, 2, 3, 4, 5, 6],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
    ];

    pub const ORIGINAL_FORMATTER_ROUTINES: [&'static [u32]; 27] = [
        &[],
        &[0x119222, 0x119250, 0x1192da, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118c58, 0x119250, 0x1192da, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x119308, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x119364, 0x119364, 0x119364, 0x119364, 0x119364, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x1191c6, 0x118bfc, 0x118bce, 0x118bce, 0x11927e, 0x118bce, 0x11927e, 0x118bce, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118b74, 0x118fee, 0x118b08, 0x118bce, 0x118c2a, 0x118c2a],
        &[0x1192ac, 0x118ae4, 0x118dc2, 0x118cfe, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x1192ac, 0x118dc2, 0x118cfe, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118e7e, 0x118e1e, 0x118f36, 0x118e1e, 0x11916a, 0x118e1e, 0x118c2a],
        &[0x118e1e, 0x118e1e, 0x118e1e, 0x118e1e, 0x118e1e, 0x118e1e, 0x118e1e, 0x118e1e, 0x118e1e],
        &[0x118e7e, 0x118e1e, 0x118f36, 0x118e1e, 0x11916a, 0x118e1e, 0x118a9c, 0x118c2a, 0x119364, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118e7e, 0x118e1e, 0x118f36, 0x118e1e, 0x11916a, 0x118e1e, 0x118a9c, 0x119222, 0x119250, 0x1192da, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x119222, 0x119250, 0x1192da, 0x118c2a, 0x118c2a, 0x119222, 0x118b3e, 0x118d62, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x119308, 0x118c86, 0x118c2a, 0x118c2a, 0x119222, 0x118b3e, 0x118d62, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x119222, 0x119250, 0x1192da, 0x118c2a, 0x118c2a, 0x119222, 0x118b3e, 0x118eda, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x119308, 0x118c86, 0x118c2a, 0x118c2a, 0x119222, 0x118b3e, 0x118eda, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118f92, 0x1192ac, 0x118ae4, 0x118dc2, 0x118cfe, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118f92, 0x1192ac, 0x118dc2, 0x118cfe, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118e7e, 0x118e1e, 0x118f36, 0x118e1e, 0x11916a, 0x118e1e, 0x118a9c, 0x119222, 0x119250, 0x1192da, 0x118a9c, 0x118c2a, 0x118c2a, 0x119364, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118e7e, 0x118e1e, 0x118f36, 0x118e1e, 0x11916a, 0x118e1e, 0x118a9c, 0x118c2a, 0x119250, 0x1192da, 0x118c86, 0x118a9c, 0x118c2a, 0x118c2a, 0x119364, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x119222, 0x119250, 0x1192da, 0x118c2a, 0x118c2a, 0x119308, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x119222, 0x118b3e, 0x118d62, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118c2a, 0x119250, 0x1192da, 0x118c86, 0x118c2a, 0x118c2a, 0x119308, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x119222, 0x118b3e, 0x118d62, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x119222, 0x119250, 0x1192da, 0x118c2a, 0x118c2a, 0x119308, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x119222, 0x118b3e, 0x118eda, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118c2a, 0x119250, 0x1192da, 0x118c86, 0x118c2a, 0x118c2a, 0x119308, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x119222, 0x118b3e, 0x118eda, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118f92, 0x119222, 0x119250, 0x1192da, 0x118c2a, 0x118c2a, 0x119364, 0x119364, 0x119364, 0x119364, 0x119364, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
        &[0x118f92, 0x118c2a, 0x119250, 0x1192da, 0x118c86, 0x118c2a, 0x118c2a, 0x119364, 0x119364, 0x119364, 0x119364, 0x119364, 0x118c86, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a, 0x118c2a],
    ];

    pub const EDITOR_LABELS: [&'static [&'static str]; 27] = [
        &[],
        &["Chr Delay", "LFO Speed", "LFO Depth", "Dry Level", "Right Lvl", "Left Lvl"],
        &["FlngDelay", "LFO Speed", "LFO Depth", "Feedback", "Dry Level", "Right Lvl", "Left Lvl"],
        &["DelayTime", "Feedback", "Dry Level", "Right Lvl", "Left Lvl"],
        &["Tap1Delay", "Tap2Delay", "Tap3Delay", "Tap4Delay", "FeedDelay", "FeedBack", "Dry Level", "Tap1Lvl R", "L", "Tap2Lvl R", "L", "Tap3Lvl R", "L", "Tap4Lvl R", "L"],
        &["DecayTime", "Room Vol", "HFDamping", "Envelpmnt", "LaterDly", "LaterDff", "EarlyDly", "EarlyDff", "DryLevel", "EarlyLvl", "LaterLvl"],
        &["GrossSize", "DecayTime", "ListenPos", "HFDamping", "Rev Level", "Dry Level"],
        &["Pre-Delay", "Envelope", "DecayTime", "AccentDly", "AccentLvl", "Dry Level", "Right Lvl", "Left Lvl"],
        &["Pre-Delay", "Rev Time", "AccentDly", "AccentLvl", "Dry Level", "Right Lvl", "Left Lvl"],
        &["Band1Frq", "Band1Lvl", "Band2Frq", "Band2Lvl", "Band3Frq", "Band3Lvl", "EQ Level"],
        &["63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"],
        &["Band1Frq", "Band1Lvl", "Band2Frq", "Band2Lvl", "Band3Frq", "Band3Lvl", "DelaySrc", "DlyInLvl", "DlyTime", "FeedBack", "Dry Lvl", "EQ Lvl", "DlyR Lvl", "DlyL Lvl"],
        &["Band1Frq", "Band1Lvl", "Band2Frq", "Band2Lvl", "Band3Frq", "Band3Lvl", "ChorSrc", "ChorDly", "LFOSpeed", "LFODepth", "Dry Lvl", "EQ Lvl", "ChrR Lvl", "ChrL Lvl"],
        &["ChorDly", "LFOSpeed", "LFODepth", "RevIn Dry", "RevIn Chr", "RevPreDly", "HiFrqDamp", "Rev Decay", "Dry Lvl", "ChrR Lvl", "ChrL Lvl", "RevR Lvl", "RevL Lvl"],
        &["DlyTime", "Feedback", "RevIn Dry", "RevIn Dly", "RevPreDly", "HiFrqDamp", "Rev Decay", "Dry Lvl", "DlyR Lvl", "DlyL Lvl", "RevR Lvl", "RevL Lvl"],
        &["ChorDly", "LFOSpeed", "LFODepth", "RevIn Dry", "RevIn Chr", "RevPreDly", "HiFrqDamp", "Rev Decay", "Dry Lvl", "ChrR Lvl", "ChrL Lvl", "RevR Lvl", "RevL Lvl"],
        &["DlyTime", "Feedback", "RevIn Dry", "RevIn Dly", "RevPreDly", "HiFrqDamp", "Rev Decay", "Dry Lvl", "DlyR Lvl", "DlyL Lvl", "RevR Lvl", "RevL Lvl"],
        &["LoPassFrq", "RevPreDly", "GateEnv", "Rev Decay", "AccentDly", "EQ R Lvl", "EQ L Lvl", "Acc R Lvl", "Acc L Lvl", "Rev R Lvl", "Rev L Lvl"],
        &["LoPassFrq", "RevPreDly", "Rev Time", "AccentDly", "EQ R Lvl", "EQ L Lvl", "Acc R Lvl", "Acc L Lvl", "Rev R Lvl", "Rev L Lvl"],
        &["Frq1", "Lvl1", "Frq2", "Lvl2", "Frq3", "Lvl3", "ChrSrc", "ChrDly", "LFOSpd", "LFODep", "DlyEQSrc", "DlyEQIn", "DlyChrIn", "DlyTime", "Feedback", "Dry", "EQ", "DlyR", "DlyL", "ChrR", "ChrL"],
        &["Frq1", "Lvl1", "Frq2", "Lvl2", "Frq3", "Lvl3", "FlaSrc", "FlaDly", "LFOSpd", "LFODep", "FeedBk", "DlyEQSrc", "DlyEQIn", "DlyFlaIn", "DlyTime", "Feedback", "EQ", "DlyR", "DlyL", "FlaR", "FlaL"],
        &["ChrDly", "LFOSpd", "LFODep", "DlyDryIn", "DlyChrIn", "DlyTime", "Feedback", "RevDryIn", "RevChrIn", "RevDlyIn", "RvPreDly", "HFrqDamp", "Rev Time", "DryLvl", "CR", "CL", "DR", "DL", "RR", "RL"],
        &["FlaDly", "LFOSpd", "LFODep", "FeedBk", "DlyDryIn", "DlyFlaIn", "DlyTime", "Feedback", "RevDryIn", "RevFlaIn", "RevDlyIn", "RvPreDly", "HFrqDamp", "Rev Time", "DryLvl", "FR", "FL", "DR", "DL", "RR", "RL"],
        &["ChrDly", "LFOSpd", "LFODep", "DlyDryIn", "DlyChrIn", "DlyTime", "Feedback", "RevDryIn", "RevChrIn", "RevDlyIn", "RvPreDly", "HFrqDamp", "Rev Time", "DryLvl", "CR", "CL", "DR", "DL", "RR", "RL"],
        &["FlaDly", "LFOSpd", "LFODep", "FeedBk", "DlyDryIn", "DlyFlaIn", "DlyTime", "Feedback", "RevDryIn", "RevFlaIn", "RevDlyIn", "RvPreDly", "HFrqDamp", "Rev Time", "DryLvl", "FR", "FL", "DR", "DL", "RR", "RL"],
        &["LoPass", "ChrDly", "LFOSpd", "LFODep", "DlyEQIn", "DlyChIn", "Tap1Dly", "Tap2Dly", "Tap3Dly", "Tap4Dly", "FdBkDly", "FeedBck", "EQLvl", "ChrLvl", "Tp1R", "Tp1L", "Tap2", "Tap3", "Tp4R", "Tp4L"],
        &["LoPass", "FlaDly", "LFOSpd", "LFODep", "FeedBk", "DlyEQIn", "DlyFlIn", "Tap1Dly", "Tap2Dly", "Tap3Dly", "Tap4Dly", "FdBkDly", "FeedBck", "EQLvl", "FlLvl", "Tp1R", "Tp1L", "Tap2", "Tap3", "Tp4R", "Tp4L"],
    ];

    pub fn feedback_percent(ordinal: i32) -> f32 {
        let v = ordinal.clamp(0, 10);
        if v == 10 { 99.0 } else { (v * 10) as f32 }
    }

    pub fn can_decode_original_words(config_id: i32, words: &[i32]) -> bool {
        (1..=27).contains(&config_id) && words.len() == 21
    }

    pub fn bound_original_wet_gain_pair(&self) -> Option<EffectWetCommandPair> {
        if self.original_wet_gain_scalar == Some(self.wet_dry) {
            self.original_wet_gain_pair
        } else {
            None
        }
    }

    pub fn bind_original_wet_gain(&mut self, pair: Option<EffectWetCommandPair>) {
        self.original_wet_gain_pair = pair;
        self.original_wet_gain_scalar = pair.map(|_| self.wet_dry);
    }

    pub fn wet_blend_gains(&self) -> (f32, f32) {
        if self.bypassed {
            return (1.0, 0.0);
        }
        if let Some(pair) = self.bound_original_wet_gain_pair() {
            return OriginalWetGain::gains(pair);
        }
        let wet = self.wet_dry.clamp(0.0, 1.0);
        (1.0 - wet, wet)
    }

    pub fn original_display_value(routine: u32, raw: i32, words: &[i32]) -> f32 {
        match routine {
            0x118e7e => (Self::EQ_BAND1_DISPLAY_TEN_HZ[raw.clamp(0, 14) as usize] * 10) as f32,
            0x118f36 => (Self::EQ_BAND23_DISPLAY_TEN_HZ[raw.clamp(0, 21) as usize] * 10) as f32,
            0x11916a => (Self::EQ_BAND3_DISPLAY_TEN_HZ[raw.clamp(0, 28) as usize] * 10) as f32,
            0x118f92 => (Self::LOWPASS_DISPLAY_TEN_HZ[raw.clamp(0, 22) as usize] * 10) as f32,
            0x119308 | 0x119364 => Self::DELAY_DISPLAY_MS[raw.clamp(0, 222) as usize] as f32,
            0x118e1e => ((raw - 6) * 2) as f32,
            0x118c86 => Self::feedback_percent(raw),
            0x118cfe => ((raw - 5) * 10) as f32,
            0x118d62 => ((raw + 1) as f32) / 10.0,
            0x118dc2 => ((raw + 1) * 50) as f32,
            0x118bfc => (raw as f32) / 10.0,
            0x1191c6 => Self::ULTIMATE_DECAY_SECONDS[raw.clamp(0, 30) as usize],
            0x118eda => Self::COMBINED_HALL_DECAY_SECONDS[raw.clamp(0, 21) as usize],
            0x118fee => {
                let g = words.first().copied().unwrap_or(0).clamp(0, 4) as usize;
                Self::ROOM_DECAY_SECONDS[g][raw.clamp(0, 23) as usize]
            }
            _ => raw as f32,
        }
    }

    pub fn decoded(config_id: i32, words: &[i32], preset_id: i32, preset_name: &str, wet_dry: f32) -> Self {
        let mut c = Self::default();
        c.kind = if config_id == 5 {
            GlobalEffectKind::FourTapDelay
        } else {
            GlobalEffectKind::ParametricEQChorusDelayMixer
        };
        c.preset_id = preset_id;
        c.preset_name = preset_name.to_string();
        c.parameter_words = words.to_vec();
        c.wet_dry = wet_dry;
        let raw = |i: usize| -> i32 { words.get(i).copied().unwrap_or(0) };
        let level = |i: usize| -> f32 { (raw(i).clamp(0, 10) as f32) / 10.0 };
        let delay = |i: usize| -> f32 { Self::DELAY_DISPLAY_MS[raw(i).clamp(0, 222) as usize] as f32 };
        if config_id == 5 {
            c.tap_delay_ms = [delay(0), delay(1), delay(2), delay(3)];
            c.feedback_delay_ms = delay(4);
            c.delay_feedback = Self::feedback_percent(raw(5)) / 100.0;
            c.dry_level = level(6);
            c.tap_level_right = [level(7), level(9), level(11), level(13)];
            c.tap_level_left = [level(8), level(10), level(12), level(14)];
        } else {
            c.effect_eq_frequencies_hz = [
                (Self::EQ_BAND1_DISPLAY_TEN_HZ[raw(0).clamp(0, 14) as usize] * 10) as f32,
                (Self::EQ_BAND23_DISPLAY_TEN_HZ[raw(2).clamp(0, 21) as usize] * 10) as f32,
                (Self::EQ_BAND3_DISPLAY_TEN_HZ[raw(4).clamp(0, 28) as usize] * 10) as f32,
            ];
            c.effect_eq_gains_db = [
                ((raw(1).clamp(0, 12) - 6) * 2) as f32,
                ((raw(3).clamp(0, 12) - 6) * 2) as f32,
                ((raw(5).clamp(0, 12) - 6) * 2) as f32,
            ];
            c.chorus_uses_eq = raw(6) == 0;
            c.chorus_delay_ms = raw(7).clamp(0, 60) as f32;
            c.chorus_rate_hz = 0.12 + (raw(8).clamp(0, 65) as f32) / 65.0 * 3.0;
            c.chorus_depth_ms = (raw(9).clamp(0, 99) as f32) / 99.0 * 6.0;
            c.delay_uses_eq = raw(10) == 0;
            c.delay_input_eq = level(11);
            c.delay_input_chorus = level(12);
            c.delay_time_ms = delay(13);
            c.delay_feedback = Self::feedback_percent(raw(14)) / 100.0;
            c.dry_level = level(15);
            c.eq_level = level(16);
            c.delay_level_right = level(17);
            c.delay_level_left = level(18);
            c.chorus_level_right = level(19);
            c.chorus_level_left = level(20);
        }
        c
    }

    pub fn applying_proven_words(&self, config_id: i32, words: &[i32]) -> Self {
        if words.len() != 21 {
            return self.clone();
        }
        let mut c = self.clone();
        let level = |i: usize| -> f32 { OriginalMixerGainModel::gain(words[i]) };
        let delay = |i: usize| -> f32 { Self::DELAY_DISPLAY_MS[words[i].clamp(0, 222) as usize] as f32 };
        if config_id == 3 {
            c.flange_delay_ms = words[0].clamp(0, 10) as f32;
            c.flange_rate_hz = 0.05 + (words[1].clamp(0, 65) as f32) / 65.0 * 4.95;
            c.flange_depth_ms = (words[2].clamp(0, 99) as f32) / 99.0 * 3.0;
            c.flange_feedback = Self::feedback_percent(words[3]) / 100.0;
            c.dry_level = level(4);
            c.flange_level_right = level(5);
            c.flange_level_left = level(6);
        } else if config_id == 4 {
            c.delay_time_ms = delay(0).min(750.0);
            c.delay_feedback = Self::feedback_percent(words[1]) / 100.0;
            c.dry_level = level(2);
            c.delay_level_right = level(3);
            c.delay_level_left = level(4);
        } else if config_id == 26 || config_id == 27 {
            c.effect_lowpass_cutoff_hz =
                (Self::LOWPASS_DISPLAY_TEN_HZ[words[0].clamp(0, 22) as usize] * 10) as f32;
            let shift = if config_id == 27 { 1 } else { 0 };
            if shift == 0 {
                c.chorus_delay_ms = words[1].clamp(0, 60) as f32;
                c.chorus_rate_hz = 0.12 + (words[2].clamp(0, 65) as f32) / 65.0 * 3.0;
                c.chorus_depth_ms = (words[3].clamp(0, 99) as f32) / 99.0 * 6.0;
                c.delay_input_chorus = level(5);
                c.chorus_level_left = level(13);
                c.chorus_level_right = level(13);
            } else {
                c.flange_delay_ms = words[1].clamp(0, 10) as f32;
                c.flange_rate_hz = 0.05 + (words[2].clamp(0, 65) as f32) / 65.0 * 4.95;
                c.flange_depth_ms = (words[3].clamp(0, 99) as f32) / 99.0 * 3.0;
                c.flange_feedback = Self::feedback_percent(words[4]) / 100.0;
                c.delay_input_flange = level(6);
                c.flange_level_left = level(14);
                c.flange_level_right = level(14);
            }
            c.delay_input_eq = level(4 + shift);
            c.tap_delay_ms = [
                delay(6 + shift),
                delay(7 + shift),
                delay(8 + shift),
                delay(9 + shift),
            ];
            c.feedback_delay_ms = delay(10 + shift);
            c.delay_feedback = Self::feedback_percent(words[11 + shift]) / 100.0;
            c.eq_level = level(12 + shift);
            c.tap_level_right = [
                level(14 + shift),
                level(16 + shift),
                level(17 + shift),
                level(18 + shift),
            ];
            c.tap_level_left = [
                level(15 + shift),
                level(16 + shift),
                level(17 + shift),
                level(19 + shift),
            ];
        }
        if c.original_chorus_modulation.is_some() || c.original_flange_modulation.is_some() {
            let dec = Self::decoded_original(config_id, words, c.preset_id, &c.preset_name, c.wet_dry);
            c.original_chorus_modulation = dec.original_chorus_modulation;
            c.original_flange_modulation = dec.original_flange_modulation;
        }
        c
    }

    pub fn decoded_original(
        id: i32,
        original_words: &[i32],
        preset_id: i32,
        preset_name: &str,
        wet_dry: f32,
    ) -> Self {
        let mut words = original_words.to_vec();
        if id == 6 && words.len() == 21 {
            for (editor, &serial) in Self::SERIALIZED_WORD_INDICES[5].iter().enumerate() {
                words[editor] = original_words[serial];
            }
        }
        let mut c = Self::default();
        if !(1..=27).contains(&id) {
            return c;
        }
        let row = (id - 1) as usize;
        c.kind = Self::ORIGINAL_KINDS[row];
        c.configuration_id = id;
        c.preset_id = preset_id;
        c.preset_name = preset_name.to_string();
        c.wet_dry = wet_dry;
        c.parameter_words = original_words.to_vec();
        if words.len() != 21 {
            return c;
        }
        c.has_decoded_original_words = true;
        c.dry_level = 0.0;
        c.eq_level = 0.0;
        c.effect_eq_gains_db = [0.0, 0.0, 0.0];

        let raw = |i: usize| -> i32 { (words[i] as u16 as i16) as i32 };
        let bounded = |i: usize, max: i32| -> f32 { raw(i).clamp(0, max) as f32 };
        let routines = Self::ORIGINAL_FORMATTER_ROUTINES[row];
        let level = |i: usize| -> f32 {
            let ordinal = bounded(i, 10) as i32;
            if i < routines.len() && routines[i] == 0x118c2a {
                OriginalMixerGainModel::gain(ordinal)
            } else {
                (ordinal as f32) / 10.0
            }
        };
        let delay = |i: usize| -> f32 { Self::DELAY_DISPLAY_MS[raw(i).clamp(0, 222) as usize] as f32 };
        let feedback = |i: usize| -> f32 { Self::feedback_percent(raw(i)) / 100.0 };

        let apply_eq = |c: &mut GlobalEffectConfig| {
            c.effect_eq_frequencies_hz = [
                (Self::EQ_BAND1_DISPLAY_TEN_HZ[raw(0).clamp(0, 14) as usize] * 10) as f32,
                (Self::EQ_BAND23_DISPLAY_TEN_HZ[raw(2).clamp(0, 21) as usize] * 10) as f32,
                (Self::EQ_BAND3_DISPLAY_TEN_HZ[raw(4).clamp(0, 28) as usize] * 10) as f32,
            ];
            c.effect_eq_gains_db = [
                (bounded(1, 12) - 6.0) * 2.0,
                (bounded(3, 12) - 6.0) * 2.0,
                (bounded(5, 12) - 6.0) * 2.0,
            ];
        };
        let apply_chorus = |c: &mut GlobalEffectConfig, start: usize| {
            c.chorus_delay_ms = bounded(start, 60);
            c.chorus_rate_hz = 0.12 + bounded(start + 1, 65) / 65.0 * 3.0;
            c.chorus_depth_ms = bounded(start + 2, 99) / 99.0 * 6.0;
        };
        let apply_flange = |c: &mut GlobalEffectConfig, start: usize, max_delay: i32| {
            c.flange_delay_ms = bounded(start, max_delay);
            c.flange_rate_hz = 0.05 + bounded(start + 1, 65) / 65.0 * 4.95;
            c.flange_depth_ms = bounded(start + 2, 99) / 99.0 * 3.0;
            c.flange_feedback = feedback(start + 3);
        };
        let apply_multi_reverb = |c: &mut GlobalEffectConfig, start: usize, hall: bool| {
            c.pre_delay_ms = bounded(start, 60);
            const DAMP: [f32; 3] = [0.55, 0.30, 0.08];
            c.damping = DAMP[raw(start + 1).clamp(0, 2) as usize];
            c.decay_seconds = if hall {
                Self::COMBINED_HALL_DECAY_SECONDS[raw(start + 2).clamp(0, 21) as usize]
            } else {
                (bounded(start + 2, 11) + 1.0) / 10.0
            };
        };

        match id {
            1 => {}
            2 => {
                apply_chorus(&mut c, 0);
                c.dry_level = level(3);
                c.chorus_level_right = level(4);
                c.chorus_level_left = level(5);
            }
            3 => {
                apply_flange(&mut c, 0, 10);
                c.dry_level = level(4);
                c.flange_level_right = level(5);
                c.flange_level_left = level(6);
            }
            4 => {
                c.delay_time_ms = delay(0).min(750.0);
                c.delay_feedback = feedback(1);
                c.dry_level = level(2);
                c.delay_level_right = level(3);
                c.delay_level_left = level(4);
            }
            5 | 20 => {
                c = Self::decoded(id, &words, preset_id, preset_name, wet_dry);
                c.configuration_id = id;
                c.has_decoded_original_words = true;
                if id == 5 {
                    c.dry_level = level(6);
                    c.tap_level_right = [level(7), level(9), level(11), level(13)];
                    c.tap_level_left = [level(8), level(10), level(12), level(14)];
                } else {
                    c.delay_input_eq = level(11);
                    c.delay_input_chorus = level(12);
                    c.dry_level = level(15);
                    c.eq_level = level(16);
                    c.delay_level_right = level(17);
                    c.delay_level_left = level(18);
                    c.chorus_level_right = level(19);
                    c.chorus_level_left = level(20);
                }
            }
            6 => {
                c.pre_delay_ms = 0.0;
                c.decay_seconds = Self::ULTIMATE_DECAY_SECONDS[raw(0).clamp(0, 30) as usize];
                c.ultimate_room_volume = bounded(1, 9) / 10.0;
                c.room_size = bounded(1, 9) / 9.0;
                c.damping = bounded(2, 9) / 9.0 * 0.72;
                c.ultimate_envelopment = bounded(3, 9) / 9.0;
                c.ultimate_later_delay_ms = bounded(4, 70);
                c.ultimate_later_diffusion = bounded(5, 9) / 9.0;
                c.diffusion = c.ultimate_later_diffusion * 0.9;
                c.ultimate_early_delay_ms = bounded(6, 70);
                c.ultimate_early_diffusion = bounded(7, 9) / 9.0;
                c.dry_level = level(8);
                c.ultimate_early_level = level(9);
                c.ultimate_later_level = level(10);
            }
            7 => {
                let gross = raw(0).clamp(0, 4);
                c.room_size = (gross as f32) / 4.0;
                c.decay_seconds = Self::ROOM_DECAY_SECONDS[gross as usize][raw(1).clamp(0, 23) as usize];
                c.listening_position = bounded(2, 2) / 2.0;
                c.damping = bounded(3, 9) / 9.0 * 0.72;
                c.reverb_level = level(4);
                c.dry_level = level(5);
            }
            8 | 9 => {
                c.pre_delay_ms = bounded(0, 80);
                if id == 8 {
                    c.gated_envelope_decaying = raw(1) != 0;
                    c.gated_decay_ms = (bounded(2, 11) + 1.0) * 50.0;
                    c.accent_delay_ms = (bounded(3, 10) - 5.0) * 10.0;
                    c.accent_level = level(4);
                    c.dry_level = level(5);
                    c.gated_level_right = level(6);
                    c.gated_level_left = level(7);
                } else {
                    c.reverse_time_ms = (bounded(1, 11) + 1.0) * 50.0;
                    c.accent_delay_ms = (bounded(2, 10) - 5.0) * 10.0;
                    c.accent_level = level(3);
                    c.dry_level = level(4);
                    c.reverse_level_right = level(5);
                    c.reverse_level_left = level(6);
                }
            }
            10 => {
                apply_eq(&mut c);
                c.eq_level = level(6);
            }
            11 => {
                for i in 0..9 {
                    c.graphic_eq_gains_db[i] = (bounded(i, 12) - 6.0) * 2.0;
                }
                c.eq_level = 1.0;
            }
            12 => {
                apply_eq(&mut c);
                c.delay_uses_eq = raw(6) == 0;
                c.delay_input_eq = level(7);
                c.delay_time_ms = delay(8);
                c.delay_feedback = feedback(9);
                c.dry_level = level(10);
                c.eq_level = level(11);
                c.delay_level_right = level(12);
                c.delay_level_left = level(13);
            }
            13 => {
                apply_eq(&mut c);
                c.chorus_uses_eq = raw(6) == 0;
                apply_chorus(&mut c, 7);
                c.dry_level = level(10);
                c.eq_level = level(11);
                c.chorus_level_right = level(12);
                c.chorus_level_left = level(13);
            }
            14 | 16 => {
                apply_chorus(&mut c, 0);
                c.reverb_input_dry = level(3);
                c.reverb_input_chorus = level(4);
                apply_multi_reverb(&mut c, 5, id == 16);
                c.dry_level = level(8);
                c.chorus_level_right = level(9);
                c.chorus_level_left = level(10);
                c.room_level_right = level(11);
                c.hall_level_right = level(11);
                c.room_level_left = level(12);
                c.hall_level_left = level(12);
            }
            15 | 17 => {
                c.delay_time_ms = delay(0);
                c.delay_feedback = feedback(1);
                c.reverb_input_dry = level(2);
                c.reverb_input_delay = level(3);
                apply_multi_reverb(&mut c, 4, id == 17);
                c.dry_level = level(7);
                c.delay_level_right = level(8);
                c.delay_level_left = level(9);
                c.room_level_right = level(10);
                c.hall_level_right = level(10);
                c.room_level_left = level(11);
                c.hall_level_left = level(11);
            }
            18 | 19 => {
                c.effect_lowpass_cutoff_hz =
                    (Self::LOWPASS_DISPLAY_TEN_HZ[raw(0).clamp(0, 22) as usize] * 10) as f32;
                c.pre_delay_ms = bounded(1, 80);
                let s = if id == 18 { 1 } else { 0 };
                c.gated_envelope_decaying = id == 18 && raw(2) != 0;
                c.gated_decay_ms = (bounded(2 + s, 11) + 1.0) * 50.0;
                c.reverse_time_ms = c.gated_decay_ms;
                c.accent_delay_ms = (bounded(3 + s, 10) - 5.0) * 10.0;
                c.eq_level_right = level(4 + s);
                c.eq_level_left = level(5 + s);
                c.accent_level_right = level(6 + s);
                c.accent_level_left = level(7 + s);
                c.gated_level_right = level(8 + s);
                c.reverse_level_right = level(8 + s);
                c.gated_level_left = level(9 + s);
                c.reverse_level_left = level(9 + s);
            }
            21 => {
                apply_eq(&mut c);
                c.flange_uses_eq = raw(6) == 0;
                apply_flange(&mut c, 7, 10);
                c.delay_uses_eq = raw(11) == 0;
                c.delay_input_eq = level(12);
                c.delay_input_flange = level(13);
                c.delay_time_ms = delay(14);
                c.delay_feedback = feedback(15);
                c.eq_level = level(16);
                c.delay_level_right = level(17);
                c.delay_level_left = level(18);
                c.flange_level_right = level(19);
                c.flange_level_left = level(20);
            }
            22..=25 => {
                let s = if id == 23 || id == 25 { 1 } else { 0 };
                let hall = id >= 24;
                if s == 0 {
                    apply_chorus(&mut c, 0);
                    c.delay_input_chorus = level(4);
                    c.reverb_input_chorus = level(8);
                } else {
                    apply_flange(&mut c, 0, 10);
                    c.delay_input_flange = level(5);
                    c.reverb_input_flange = level(9);
                }
                c.delay_input_dry = level(3 + s);
                c.delay_time_ms = delay(5 + s);
                c.delay_feedback = feedback(6 + s);
                c.reverb_input_dry = level(7 + s);
                c.reverb_input_delay = level(9 + s);
                apply_multi_reverb(&mut c, 10 + s, hall);
                c.dry_level = level(13 + s);
                c.chorus_level_right = level(14 + s);
                c.flange_level_right = level(14 + s);
                c.chorus_level_left = level(15 + s);
                c.flange_level_left = level(15 + s);
                c.delay_level_right = level(16 + s);
                c.delay_level_left = level(17 + s);
                c.room_level_right = level(18 + s);
                c.hall_level_right = level(18 + s);
                c.room_level_left = level(19 + s);
                c.hall_level_left = level(19 + s);
            }
            26 | 27 => {
                c = c.applying_proven_words(id, &words);
            }
            _ => {}
        }

        let mut speed_ordinal: Option<i32> = None;
        let mut depth_ordinal: Option<i32> = None;
        c.raw_editor_ordinals = original_words.to_vec();
        for (i, _) in Self::EDITOR_LABELS[row].iter().enumerate() {
            let serial = Self::SERIALIZED_WORD_INDICES[row][i];
            let rw = (original_words[serial] as u16 as i16) as i32;
            let routine = Self::ORIGINAL_FORMATTER_ROUTINES[row][i];
            if routine == 0x119250 {
                speed_ordinal = Some(rw.clamp(0, 65));
            }
            if routine == 0x1192da {
                depth_ordinal = Some(rw.clamp(0, 99));
            }
        }
        if let (Some(spd), Some(dep)) = (speed_ordinal, depth_ordinal) {
            let baseline_word: Option<usize> = match id {
                2 | 3 | 14 | 16 | 22 | 23 | 24 | 25 => Some(0),
                13 | 20 | 21 => Some(7),
                26 | 27 => Some(1),
                _ => None,
            };
            let maximum = if matches!(id, 3 | 21 | 23 | 25 | 27) { 10 } else { 60 };
            let params = OriginalEffectModulationParameters {
                speed_ordinal: spd,
                depth_ordinal: dep,
                baseline_delay_ordinal: baseline_word.map(|bw| {
                    OriginalEffectModulationParameters::baseline_ordinal(
                        (original_words[bw] as u16 as i16) as i32,
                        maximum,
                    )
                }),
                baseline_maximum_ordinal: maximum,
            };
            if matches!(id, 2 | 13 | 14 | 16 | 20 | 22 | 24 | 26) {
                c.original_chorus_modulation = Some(params);
            }
            if matches!(id, 3 | 21 | 23 | 25 | 27) {
                c.original_flange_modulation = Some(params);
            }
        }
        c
    }

    pub fn modeled_realtime_value(adjust: i32, source: f32, depth: i32) -> i32 {
        let finite = if source.is_finite() { source } else { 0.0 };
        let scaled = (finite.clamp(-1.0, 1.0) * 32_768.0).trunc();
        let q15 = (scaled as i32).clamp(-32_768, 32_767) as i16;
        FirmwareControl::parameter(
            adjust.clamp(-128, 127) as i16,
            q15,
            depth.clamp(-128, 127) as i16,
        ) as i32
    }

    pub fn applying_original_modulation_controller(&self, controller: i32, value: i32) -> Self {
        let mut c = self.clone();
        if let Some(mut p) = c.original_chorus_modulation {
            if controller == 10 {
                p.baseline_delay_ordinal = Some(OriginalEffectModulationParameters::controller_ordinal(
                    value,
                    p.baseline_maximum_ordinal,
                ));
            }
            if controller == 13 {
                p.speed_ordinal = OriginalEffectModulationParameters::controller_ordinal(value, 65);
            }
            if controller == 12 {
                p.depth_ordinal = OriginalEffectModulationParameters::controller_ordinal(value, 99);
            }
            c.original_chorus_modulation = Some(p);
        }
        if let Some(mut p) = c.original_flange_modulation {
            if controller == 33 {
                p.baseline_delay_ordinal = Some(OriginalEffectModulationParameters::controller_ordinal(
                    value,
                    p.baseline_maximum_ordinal,
                ));
            }
            if controller == 37 {
                p.speed_ordinal = OriginalEffectModulationParameters::controller_ordinal(value, 65);
            }
            if controller == 36 {
                p.depth_ordinal = OriginalEffectModulationParameters::controller_ordinal(value, 99);
            }
            c.original_flange_modulation = Some(p);
        }
        c
    }

    pub fn applying_realtime_controller(&self, controller: i32, value: i32) -> Self {
        let mut c = self.clone();
        let unit = (value.clamp(0, 127) as f32) / 127.0;
        let is_four_tap = matches!(
            c.kind,
            GlobalEffectKind::FourTapDelay
                | GlobalEffectKind::EqChorusFourTapMixer
                | GlobalEffectKind::EqFlangeFourTapMixer
        );
        let has_chorus = matches!(
            c.kind,
            GlobalEffectKind::ParametricEQChorusDelayMixer | GlobalEffectKind::EqChorusFourTapMixer
        );
        let has_flange = matches!(
            c.kind,
            GlobalEffectKind::StereoFlange
                | GlobalEffectKind::ParametricEQFlangeDelayMixer
                | GlobalEffectKind::EqFlangeFourTapMixer
        );
        let has_parametric = matches!(
            c.kind,
            GlobalEffectKind::ParametricEQChorusDelayMixer
                | GlobalEffectKind::ParametricEQFlangeDelayMixer
        );
        let has_delay = c.kind == GlobalEffectKind::StereoDelay || has_parametric;
        let supports_dry = matches!(
            c.kind,
            GlobalEffectKind::FourTapDelay
                | GlobalEffectKind::StereoDelay
                | GlobalEffectKind::StereoFlange
        ) || has_parametric;
        match controller {
            3..=8 if has_parametric && controller % 2 == 1 => {
                let band = ((controller - 3) / 2) as usize;
                c.effect_eq_frequencies_hz[band] = 100.0 + unit * if band == 0 { 12_500.0 } else { 12_700.0 };
            }
            3..=8 if has_parametric && controller % 2 == 0 => {
                let band = ((controller - 4) / 2) as usize;
                c.effect_eq_gains_db[band] = -12.0 + unit * 24.0;
            }
            10 if has_chorus => c.chorus_delay_ms = unit * 60.0,
            12 if has_chorus => c.chorus_depth_ms = unit * 6.0,
            13 if has_chorus => c.chorus_rate_hz = 0.12 + unit * 3.0,
            17 if has_delay || is_four_tap => c.delay_feedback = unit * 0.99,
            18 if has_chorus => c.delay_input_chorus = unit,
            20 if has_parametric
                || matches!(
                    c.kind,
                    GlobalEffectKind::EqChorusFourTapMixer | GlobalEffectKind::EqFlangeFourTapMixer
                ) =>
            {
                c.delay_input_eq = unit
            }
            21 if has_flange && c.kind != GlobalEffectKind::StereoFlange => c.delay_input_flange = unit,
            22 if has_delay => {
                c.delay_time_ms = unit * if c.kind == GlobalEffectKind::StereoDelay { 750.0 } else { 1500.0 }
            }
            23 if is_four_tap => c.feedback_delay_ms = unit * 1500.0,
            24..=27 if is_four_tap => c.tap_delay_ms[(controller - 24) as usize] = unit * 1500.0,
            33 if has_flange => c.flange_delay_ms = unit * 10.0,
            35 if has_flange => c.flange_feedback = unit * 0.99,
            36 if has_flange => c.flange_depth_ms = unit * 3.0,
            37 if has_flange => c.flange_rate_hz = 0.05 + unit * 4.95,
            49 if matches!(
                c.kind,
                GlobalEffectKind::EqChorusFourTapMixer | GlobalEffectKind::EqFlangeFourTapMixer
            ) =>
            {
                c.effect_lowpass_cutoff_hz = 100.0 + unit * 17_900.0
            }
            52 if has_chorus => c.chorus_level_left = unit,
            53 if has_chorus => {
                c.chorus_level_left = unit;
                c.chorus_level_right = unit;
            }
            54 if has_chorus => c.chorus_level_right = unit,
            55 if has_delay => c.delay_level_left = unit,
            56 if has_delay => c.delay_level_right = unit,
            57 if supports_dry => c.dry_level = unit,
            58 if has_parametric
                || matches!(
                    c.kind,
                    GlobalEffectKind::EqChorusFourTapMixer | GlobalEffectKind::EqFlangeFourTapMixer
                ) =>
            {
                c.eq_level = unit
            }
            59 if has_flange => c.flange_level_left = unit,
            60 if has_flange => {
                c.flange_level_left = unit;
                c.flange_level_right = unit;
            }
            61 if has_flange => c.flange_level_right = unit,
            67..=76 if is_four_tap => match controller {
                70 => {
                    c.tap_level_left[1] = unit;
                    c.tap_level_right[1] = unit;
                }
                73 => {
                    c.tap_level_left[2] = unit;
                    c.tap_level_right[2] = unit;
                }
                67 => c.tap_level_left[0] = unit,
                68 => c.tap_level_right[0] = unit,
                69 => c.tap_level_left[1] = unit,
                71 => c.tap_level_right[1] = unit,
                72 => c.tap_level_left[2] = unit,
                74 => c.tap_level_right[2] = unit,
                75 => c.tap_level_left[3] = unit,
                76 => c.tap_level_right[3] = unit,
                _ => {}
            },
            _ => {}
        }
        c.applying_original_modulation_controller(controller, value)
    }

    pub fn documented_controllers(id: i32) -> Vec<i32> {
        if !(1..=27).contains(&id) {
            return Vec::new();
        }
        let eq = [3, 4, 5, 6, 7, 8, 58];
        let chr = [10, 12, 13, 52, 53, 54];
        let flg = [33, 35, 36, 37, 59, 60, 61];
        let dly = [17, 19, 22, 55, 56];
        let rev = [63, 64, 80, 82, 83, 85, 86];
        let mut v: Vec<i32> = match id {
            1 => vec![],
            2 => { let mut x = chr.to_vec(); x.push(57); x }
            3 => { let mut x = flg.to_vec(); x.push(57); x }
            4 => vec![17, 22, 55, 56, 57],
            5 => { let mut x = vec![17, 23, 24, 25, 26, 27, 57]; x.extend(67..=76); x }
            6 => vec![14, 28, 29, 30, 31, 32, 77, 78, 92, 93],
            7 => vec![14, 15, 28, 79, 88, 90],
            8 => vec![1, 2, 38, 39, 57, 62, 80, 94],
            9 => vec![1, 2, 57, 65, 66, 80, 89],
            10 => eq.to_vec(),
            11 => (41..=48).collect(),
            12 => { let mut x = eq.to_vec(); x.extend(dly); x.extend([16, 20, 57]); x }
            13 => { let mut x = eq.to_vec(); x.extend(chr); x.push(57); x }
            14 | 16 => { let mut x = chr.to_vec(); x.extend(rev); x.extend([57, 84]); x }
            15 | 17 => { let mut x = dly.to_vec(); x.extend(rev); x.push(57); x }
            18 => vec![1, 2, 38, 39, 49, 50, 51, 62, 80, 94],
            19 => vec![1, 2, 49, 50, 51, 65, 66, 80, 89],
            20 => { let mut x = eq.to_vec(); x.extend(chr); x.extend(dly); x.extend([16, 18, 20, 57]); x }
            21 => { let mut x = eq.to_vec(); x.extend(flg); x.extend(dly); x.extend([16, 20, 21]); x }
            22 | 24 => { let mut x = chr.to_vec(); x.extend(dly); x.extend(rev); x.extend([18, 57, 84]); x }
            23 | 25 => { let mut x = flg.to_vec(); x.extend(dly); x.extend(rev); x.extend([21, 57, 87]); x }
            26 => { let mut x = chr.to_vec(); x.extend([17, 18, 20, 23, 24, 25, 26, 27, 49, 58]); x.extend(67..=76); x }
            27 => { let mut x = flg.to_vec(); x.extend([17, 20, 21, 23, 24, 25, 26, 27, 49, 58]); x.extend(67..=76); x }
            _ => vec![],
        };
        v.push(9);
        v.push(91);
        v.sort_unstable();
        v.dedup();
        v
    }

    pub fn applying_all_documented_realtime_controllers(&self, controller: i32, value: i32) -> Self {
        let id = self.configuration_id;
        if !Self::documented_controllers(id).contains(&controller) {
            return self.clone();
        }
        let mut c = self.applying_realtime_controller(controller, value);
        let u = (value.clamp(0, 127) as f32) / 127.0;
        let mixer_word = OriginalMixerGainModel::original_mixer_controller_word(id, controller);
        let original_mixer = self.raw_editor_ordinals.len() == 21
            && mixer_word
                .and_then(|w| Self::ORIGINAL_FORMATTER_ROUTINES[(id - 1) as usize].get(w).copied())
                == Some(0x118c2a);
        let mixer = if original_mixer {
            OriginalMixerGainModel::controller_gain(value)
        } else {
            u
        };
        let chorus = matches!(id, 2 | 13 | 14 | 16 | 20 | 22 | 24 | 26);
        let flange = matches!(id, 3 | 21 | 23 | 25 | 27);
        let delay = matches!(id, 4 | 12 | 15 | 17 | 20 | 21 | 22 | 23 | 24 | 25);
        let parametric = matches!(id, 10 | 12 | 13 | 20 | 21);
        let multi_reverb = matches!(id, 14 | 15 | 16 | 17 | 22 | 23 | 24 | 25);
        let gated = matches!(id, 8 | 18);
        let reverse = matches!(id, 9 | 19);
        match controller {
            9 => c.bypassed = value >= 64,
            91 => c.wet_dry = u,
            3..=8 if parametric && controller % 2 == 1 => {
                let band = ((controller - 3) / 2) as usize;
                c.effect_eq_frequencies_hz[band] = 100.0 + u * if band == 0 { 12_500.0 } else { 12_700.0 };
            }
            3..=8 if parametric && controller % 2 == 0 => {
                let band = ((controller - 4) / 2) as usize;
                c.effect_eq_gains_db[band] = -12.0 + u * 24.0;
            }
            10 if chorus => c.chorus_delay_ms = u * 60.0,
            12 if chorus => c.chorus_depth_ms = u * 6.0,
            13 if chorus => c.chorus_rate_hz = 0.12 + u * 3.0,
            33 if flange => c.flange_delay_ms = u * 10.0,
            35 if flange => c.flange_feedback = u * 0.99,
            36 if flange => c.flange_depth_ms = u * 3.0,
            37 if flange => c.flange_rate_hz = 0.05 + u * 4.95,
            16 if matches!(id, 12 | 20 | 21) => c.delay_uses_eq = value < 64,
            17 if delay => c.delay_feedback = u * 0.99,
            18 if (delay || id == 26) && chorus => c.delay_input_chorus = mixer,
            19 if delay => {
                if id == 12 { c.delay_input_eq = mixer; } else { c.delay_input_dry = mixer; }
            }
            20 if (delay && parametric) || matches!(id, 26 | 27) => c.delay_input_eq = mixer,
            21 if (delay || id == 27) && flange => c.delay_input_flange = mixer,
            22 if delay => c.delay_time_ms = u * if id == 4 { 750.0 } else { 1500.0 },
            49 if matches!(id, 18 | 19 | 26 | 27) => c.effect_lowpass_cutoff_hz = 100.0 + u * 17_900.0,
            52 if chorus => c.chorus_level_left = mixer,
            53 if chorus => { c.chorus_level_left = mixer; c.chorus_level_right = mixer; }
            54 if chorus => c.chorus_level_right = mixer,
            55 if delay => c.delay_level_left = mixer,
            56 if delay => c.delay_level_right = mixer,
            57 if !matches!(id, 1 | 6 | 7 | 10 | 11 | 18 | 19 | 21 | 26 | 27) => c.dry_level = mixer,
            58 if parametric || matches!(id, 26 | 27) => c.eq_level = mixer,
            59 if flange => c.flange_level_left = mixer,
            60 if flange => { c.flange_level_left = mixer; c.flange_level_right = mixer; }
            61 if flange => c.flange_level_right = mixer,
            77 if id == 6 => c.decay_seconds = 1.0 + u * 98.0,
            78 if id == 6 => { c.ultimate_room_volume = u * 0.9; c.room_size = u; }
            14 if matches!(id, 6 | 7) => c.damping = u * 0.72,
            32 if id == 6 => c.ultimate_envelopment = u,
            29 if id == 6 => c.ultimate_early_delay_ms = u * 70.0,
            30 if id == 6 => c.ultimate_early_diffusion = u,
            93 if id == 6 => { c.ultimate_later_diffusion = u; c.diffusion = u * 0.9; }
            28 if matches!(id, 6 | 7) => c.dry_level = mixer,
            31 if id == 6 => c.ultimate_early_level = mixer,
            92 if id == 6 => c.ultimate_later_level = mixer,
            90 if id == 7 => c.room_size = (((u * 5.0) as i32).min(4) as f32) / 4.0,
            15 if id == 7 => c.decay_seconds = 0.2 + u * 33.8,
            79 if id == 7 => c.listening_position = (((u * 3.0) as i32).min(2) as f32) / 2.0,
            88 if id == 7 => c.reverb_level = mixer,
            80 if multi_reverb || gated || reverse => c.pre_delay_ms = u * 80.0,
            83 if multi_reverb => {
                const DAMP: [f32; 3] = [0.55, 0.30, 0.08];
                c.damping = DAMP[((u * 3.0) as usize).min(2)];
            }
            82 if multi_reverb => c.decay_seconds = 0.1 + u * 19.9,
            63 if multi_reverb => { c.room_level_left = mixer; c.hall_level_left = mixer; }
            64 if multi_reverb => { c.room_level_right = mixer; c.hall_level_right = mixer; }
            84 if multi_reverb && chorus => c.reverb_input_chorus = mixer,
            86 if multi_reverb => c.reverb_input_dry = mixer,
            87 if multi_reverb && flange => c.reverb_input_flange = mixer,
            85 if multi_reverb && delay => c.reverb_input_delay = mixer,
            38 if gated => c.gated_decay_ms = 50.0 + u * 550.0,
            39 if gated => c.gated_envelope_decaying = value >= 64,
            89 if reverse => c.reverse_time_ms = 50.0 + u * 550.0,
            1 if gated || reverse => c.accent_delay_ms = -50.0 + u * 100.0,
            2 if gated || reverse => {
                if matches!(id, 18 | 19) {
                    c.accent_level_left = mixer;
                    c.accent_level_right = mixer;
                } else {
                    c.accent_level = mixer;
                }
            }
            62 if gated => c.gated_level_right = mixer,
            94 if gated => c.gated_level_left = mixer,
            65 if reverse => c.reverse_level_left = mixer,
            66 if reverse => c.reverse_level_right = mixer,
            50 if matches!(id, 18 | 19) => c.accent_level_left = mixer,
            51 if matches!(id, 18 | 19) => c.accent_level_right = mixer,
            41..=48 if id == 11 => {
                const BANDS: [i32; 8] = [41, 43, 45, 47, 42, 44, 46, 48];
                if let Some(pos) = BANDS.iter().position(|&b| b == controller) {
                    c.graphic_eq_gains_db[pos] = -12.0 + u * 24.0;
                }
            }
            _ => {}
        }
        if original_mixer && matches!(id, 5 | 26 | 27) && (67..=76).contains(&controller) {
            match controller {
                70 => { c.tap_level_left[1] = mixer; c.tap_level_right[1] = mixer; }
                73 => { c.tap_level_left[2] = mixer; c.tap_level_right[2] = mixer; }
                67 => c.tap_level_left[0] = mixer,
                68 => c.tap_level_right[0] = mixer,
                69 => c.tap_level_left[1] = mixer,
                71 => c.tap_level_right[1] = mixer,
                72 => c.tap_level_left[2] = mixer,
                74 => c.tap_level_right[2] = mixer,
                75 => c.tap_level_left[3] = mixer,
                76 => c.tap_level_right[3] = mixer,
                _ => {}
            }
        }
        c.applying_original_modulation_controller(controller, value)
    }
}

pub fn global_effect_config_from_json(json: Option<&ProgramEffectJson>) -> GlobalEffectConfig {
    let Some(j) = json else {
        return GlobalEffectConfig::disabled();
    };
    let wet_pct = j.wet_dry_percent;
    let wet_f = (wet_pct as f32 / 100.0).clamp(0.0, 1.0);
    if let (Some(id), Some(words)) = (j.configuration_id, j.parameter_words.as_deref()) {
        if GlobalEffectConfig::can_decode_original_words(id, words) {
            let mut decoded = GlobalEffectConfig::decoded_original(
                id,
                words,
                j.preset_id,
                j.preset_name.as_deref().unwrap_or(""),
                wet_f,
            );
            decoded.original_preset_byte = j.preset_byte.filter(|&b| (0..=255).contains(&b));
            decoded.original_wet_dry_percent = Some(wet_pct);
            if decoded.kind != GlobalEffectKind::Disabled {
                decoded.wet_rate_model = EffectWetRateModel::ServiceClockZeroOrderHoldModel;
            }
            decoded.bind_original_wet_gain(Some(EffectWetCommandPair::from_base(wet_pct)));
            return decoded;
        }
    }
    let mut c = GlobalEffectConfig::disabled();
    c.preset_id = j.preset_id;
    c.preset_name = j.preset_name.clone().unwrap_or_default();
    c.wet_dry = wet_f;
    c.original_preset_byte = j.preset_byte.filter(|&b| (0..=255).contains(&b));
    c.original_wet_dry_percent = Some(wet_pct);
    c.bind_original_wet_gain(Some(EffectWetCommandPair::from_base(wet_pct)));
    c
}

// MARK: - GlobalEffectProcessor (All 27 DigiTech Configurations)

#[derive(Debug, Clone)]
pub struct GlobalEffectProcessor {
    pub configuration: GlobalEffectConfig,
    pub processing_sample_rate: f32,
    wet_clock_phase: f64,
    wet_input_filter: EffectRateFilter,
    wet_input_analog: OriginalEffectAnalogFilter,
    wet_return_left_analog: OriginalEffectAnalogFilter,
    wet_return_right_analog: OriginalEffectAnalogFilter,
    wet_return_left_filter: EffectRateFilter,
    wet_return_right_filter: EffectRateFilter,
    held_model_wet_frame: StereoFrame,
    pub wet_gain_smoothing: OriginalWetGainSmoothing,

    graphic_left: [BiquadSection; 9],
    graphic_right: [BiquadSection; 9],
    ultimate_early_diffuser: ReverbDiffuser,
    ultimate_early_diffuser_r: ReverbDiffuser,
    hall_diffuser_l: ReverbDiffuser,
    hall_diffuser_r: ReverbDiffuser,
    ultimate_early_buffer: Vec<f32>,
    ultimate_later_buffer_l: Vec<f32>,
    ultimate_later_buffer_r: Vec<f32>,
    ultimate_buffer_index: usize,
    additional_accent_buffer: Vec<f32>,
    additional_accent_index: usize,
    pre_delay: Vec<f32>,
    pre_delay_index: usize,
    pre_delay_samples: usize,

    comb_l1: Vec<f32>,
    comb_l2: Vec<f32>,
    comb_l3: Vec<f32>,
    comb_l4: Vec<f32>,
    comb_r1: Vec<f32>,
    comb_r2: Vec<f32>,
    comb_r3: Vec<f32>,
    comb_r4: Vec<f32>,
    comb_read_delays: [usize; 8],
    comb_indices: [usize; 8],
    comb_memory: [f32; 8],
    comb_feedback: [f32; 8],
    hall_dc_prev_in_l: f32,
    hall_dc_prev_out_l: f32,
    hall_dc_prev_in_r: f32,
    hall_dc_prev_out_r: f32,
    room_dc_prev_in_l: f32,
    room_dc_prev_out_l: f32,
    room_dc_prev_in_r: f32,
    room_dc_prev_out_r: f32,

    allpass_l: Vec<f32>,
    allpass_r: Vec<f32>,
    allpass_l_index: usize,
    allpass_r_index: usize,

    room_early: Vec<f32>,
    room_early_index: usize,
    room_tap_l: [usize; 4],
    room_tap_r: [usize; 4],

    room_delay1: Vec<f32>,
    room_delay2: Vec<f32>,
    room_delay3: Vec<f32>,
    room_delay4: Vec<f32>,
    room_indices: [usize; 4],
    room_memory: [f32; 4],
    room_read_delays: [usize; 4],
    room_feedback: [f32; 4],

    chorus_delay_left: Vec<f32>,
    chorus_delay_right: Vec<f32>,
    chorus_delay_index: usize,
    original_chorus_motion: OriginalEffectModulationState,
    original_flange_motion: OriginalEffectModulationState,
    chorus_delay_smooth_l: f32,
    chorus_delay_smooth_r: f32,
    chorus_delay_smooth_primed: bool,
    chorus_phase: f64,

    flange_delay_left: Vec<f32>,
    flange_delay_right: Vec<f32>,
    flange_delay_index: usize,
    flange_delay_smooth_l: f32,
    flange_delay_smooth_r: f32,
    flange_delay_smooth_primed: bool,
    flange_phase: f64,

    mono_delay: Vec<f32>,
    mono_delay_index: usize,

    stereo_delay_left: Vec<f32>,
    stereo_delay_right: Vec<f32>,
    stereo_delay_index: usize,

    four_tap_delay: Vec<f32>,
    four_tap_delay_index: usize,
    effect_eq_state_left: f32,
    effect_eq_state_right: f32,
    effect_parametric_left: [BiquadSection; 3],
    effect_parametric_right: [BiquadSection; 3],

    reverse_schedule_left: Vec<f32>,
    reverse_schedule_right: Vec<f32>,
    reverse_schedule_index: usize,
    reverse_tap_offsets_left: [usize; 72],
    reverse_tap_offsets_right: [usize; 72],
    reverse_tap_gains_left: [f32; 72],
    reverse_tap_gains_right: [f32; 72],
    reverse_accent_offset: usize,
}

impl Default for GlobalEffectProcessor {
    fn default() -> Self {
        Self::new(GlobalEffectConfig::disabled())
    }
}

impl GlobalEffectProcessor {
    pub const EFFECTS_RAIL_LIMIT: f32 = 4.0 / 3.0;
    const COMB_BASE_DELAYS: [usize; 8] = [1_499, 1_733, 1_997, 2_239, 1_557, 1_787, 2_053, 2_293];
    const ROOM_BASE_DELAYS: [usize; 4] = [1_277, 1_423, 1_613, 1_789];
    const GRAPHIC_FREQUENCIES: [f32; 9] = [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

    #[inline]
    pub fn clamp_effects_rail(value: f32) -> f32 {
        if value > Self::EFFECTS_RAIL_LIMIT {
            Self::EFFECTS_RAIL_LIMIT
        } else if value < -Self::EFFECTS_RAIL_LIMIT {
            -Self::EFFECTS_RAIL_LIMIT
        } else {
            value
        }
    }

    #[inline]
    fn bound_feedback(value: f32) -> f32 {
        if !value.is_finite() {
            return 0.0;
        }
        value.clamp(-8.0, 8.0)
    }

    pub fn new(configuration: GlobalEffectConfig) -> Self {
        let processing_sample_rate: f32 =
            if configuration.wet_rate_model == EffectWetRateModel::ServiceClockZeroOrderHoldModel {
                1_000_000.0 / 30.0
            } else {
                44_100.0
            };
        let clock_scale = processing_sample_rate / 44_100.0;
        let comb_storage = (2_293.0 * 1.30 * (clock_scale as f64)).ceil() as usize + 2;
        let allpass_l_len = if clock_scale != 1.0 { (347.0 * clock_scale) as usize } else { 347 };
        let allpass_r_len = if clock_scale != 1.0 { (421.0 * clock_scale) as usize } else { 421 };
        let room_storage = (2600.0 * processing_sample_rate / 44_100.0) as usize + 2;

        let mut p = Self {
            configuration,
            processing_sample_rate,
            wet_clock_phase: 1.0,
            wet_input_filter: EffectRateFilter::new(),
            wet_input_analog: OriginalEffectAnalogFilter::new(),
            wet_return_left_analog: OriginalEffectAnalogFilter::new(),
            wet_return_right_analog: OriginalEffectAnalogFilter::new(),
            wet_return_left_filter: EffectRateFilter::new(),
            wet_return_right_filter: EffectRateFilter::new(),
            held_model_wet_frame: StereoFrame::ZERO,
            wet_gain_smoothing: OriginalWetGainSmoothing::new(44_100.0),

            graphic_left: [BiquadSection::default(); 9],
            graphic_right: [BiquadSection::default(); 9],
            ultimate_early_diffuser: ReverbDiffuser::new(&[97, 43, 19], processing_sample_rate),
            ultimate_early_diffuser_r: ReverbDiffuser::new(&[101, 47, 23], processing_sample_rate),
            hall_diffuser_l: ReverbDiffuser::new(&[113, 37], processing_sample_rate),
            hall_diffuser_r: ReverbDiffuser::new(&[127, 41], processing_sample_rate),
            ultimate_early_buffer: vec![0.0; 3089],
            ultimate_later_buffer_l: vec![0.0; 3089],
            ultimate_later_buffer_r: vec![0.0; 3089],
            ultimate_buffer_index: 0,
            additional_accent_buffer: vec![0.0; 32_768],
            additional_accent_index: 0,
            pre_delay: vec![0.0; 3_088],
            pre_delay_index: 0,
            pre_delay_samples: 882,

            comb_l1: vec![0.0; comb_storage],
            comb_l2: vec![0.0; comb_storage],
            comb_l3: vec![0.0; comb_storage],
            comb_l4: vec![0.0; comb_storage],
            comb_r1: vec![0.0; comb_storage],
            comb_r2: vec![0.0; comb_storage],
            comb_r3: vec![0.0; comb_storage],
            comb_r4: vec![0.0; comb_storage],
            comb_read_delays: Self::COMB_BASE_DELAYS,
            comb_indices: [0; 8],
            comb_memory: [0.0; 8],
            comb_feedback: [0.0; 8],
            hall_dc_prev_in_l: 0.0,
            hall_dc_prev_out_l: 0.0,
            hall_dc_prev_in_r: 0.0,
            hall_dc_prev_out_r: 0.0,
            room_dc_prev_in_l: 0.0,
            room_dc_prev_out_l: 0.0,
            room_dc_prev_in_r: 0.0,
            room_dc_prev_out_r: 0.0,

            allpass_l: vec![0.0; allpass_l_len],
            allpass_r: vec![0.0; allpass_r_len],
            allpass_l_index: 0,
            allpass_r_index: 0,

            room_early: vec![0.0; 5_292],
            room_early_index: 0,
            room_tap_l: [313, 604, 1292, 1901],
            room_tap_r: [410, 789, 1107, 2104],

            room_delay1: vec![0.0; room_storage],
            room_delay2: vec![0.0; room_storage],
            room_delay3: vec![0.0; room_storage],
            room_delay4: vec![0.0; room_storage],
            room_indices: [0; 4],
            room_memory: [0.0; 4],
            room_read_delays: Self::ROOM_BASE_DELAYS,
            room_feedback: [0.0; 4],

            chorus_delay_left: vec![0.0; 4_096],
            chorus_delay_right: vec![0.0; 4_096],
            chorus_delay_index: 0,
            original_chorus_motion: OriginalEffectModulationState::default(),
            original_flange_motion: OriginalEffectModulationState::default(),
            chorus_delay_smooth_l: 0.0,
            chorus_delay_smooth_r: 0.0,
            chorus_delay_smooth_primed: false,
            chorus_phase: 0.0,

            flange_delay_left: vec![0.0; 4_096],
            flange_delay_right: vec![0.0; 4_096],
            flange_delay_index: 0,
            flange_delay_smooth_l: 0.0,
            flange_delay_smooth_r: 0.0,
            flange_delay_smooth_primed: false,
            flange_phase: 0.0,

            mono_delay: vec![0.0; 66_152],
            mono_delay_index: 0,

            stereo_delay_left: vec![0.0; 33_077],
            stereo_delay_right: vec![0.0; 33_077],
            stereo_delay_index: 0,

            four_tap_delay: vec![0.0; 66_152],
            four_tap_delay_index: 0,
            effect_eq_state_left: 0.0,
            effect_eq_state_right: 0.0,
            effect_parametric_left: [BiquadSection::default(); 3],
            effect_parametric_right: [BiquadSection::default(); 3],

            reverse_schedule_left: vec![0.0; 32_768],
            reverse_schedule_right: vec![0.0; 32_768],
            reverse_schedule_index: 0,
            reverse_tap_offsets_left: [0; 72],
            reverse_tap_offsets_right: [0; 72],
            reverse_tap_gains_left: [0.0; 72],
            reverse_tap_gains_right: [0.0; 72],
            reverse_accent_offset: 1,
        };
        p.update_derived_parameters();
        p
    }

    fn update_derived_parameters(&mut self) {
        let sr = self.processing_sample_rate;
        let pre_len = self.pre_delay.len();
        self.pre_delay_samples =
            ((self.configuration.pre_delay_ms * (sr / 1000.0)) as i32).clamp(0, (pre_len - 1) as i32)
                as usize;

        let decay = self.configuration.decay_seconds.max(0.1);
        let clock_scale = sr / 44_100.0;
        let comb_room_scale = if self.configuration.kind == GlobalEffectKind::UltimateReverb
            && self.configuration.has_decoded_original_words
        {
            (0.72 + self.configuration.room_size.clamp(0.0, 1.0) * 0.56) * clock_scale
        } else {
            clock_scale
        };
        let comb_max = self.comb_l1.len() - 1;
        for i in 0..8 {
            self.comb_read_delays[i] =
                (((Self::COMB_BASE_DELAYS[i] as f32) * comb_room_scale) as usize).clamp(1, comb_max);
            let delay_s = (self.comb_read_delays[i] as f32) / sr;
            self.comb_feedback[i] = 10.0f32.powf(-3.0 * delay_s / decay);
        }

        let size = self.configuration.room_size.clamp(0.0, 1.0);
        let delay_scale = (0.65 + size * 0.8) * (sr / 44_100.0);
        for i in 0..4 {
            self.room_read_delays[i] = ((Self::ROOM_BASE_DELAYS[i] as f32) * delay_scale) as usize;
            let delay_s = (self.room_read_delays[i] as f32) / sr;
            self.room_feedback[i] = 10.0f32.powf(-3.0 * delay_s / decay);
        }

        for i in 0..3 {
            let freq = self.configuration.effect_eq_frequencies_hz[i];
            let gain = self.configuration.effect_eq_gains_db[i];
            let max_f = if i == 0 { 12_600.0 } else { 12_800.0 };
            self.effect_parametric_left[i].set_peaking_eq(freq.clamp(100.0, max_f), 1.0, gain.clamp(-12.0, 12.0), sr);
            self.effect_parametric_right[i].set_peaking_eq(freq.clamp(100.0, max_f), 1.0, gain.clamp(-12.0, 12.0), sr);
        }

        for i in 0..9 {
            let hz = Self::GRAPHIC_FREQUENCIES[i];
            let gain = self.configuration.graphic_eq_gains_db[i];
            self.graphic_left[i].set_peaking_eq(hz, 1.4, gain, sr);
            self.graphic_right[i].set_peaking_eq(hz, 1.4, gain, sr);
        }

        let reflection_scale = 0.75 + size * 0.9;
        let position = self.configuration.listening_position.clamp(0.0, 1.0);
        let position_shift = (position - 0.5) * 4.0;
        let re_max = (self.room_early.len() - 1) as i32;
        let tap_samples = |ms: f32| -> usize {
            (((ms * reflection_scale + position_shift) * (sr / 1000.0)) as i32).clamp(1, re_max) as usize
        };
        self.room_tap_l = [tap_samples(7.1), tap_samples(13.7), tap_samples(29.3), tap_samples(43.1)];
        self.room_tap_r = [tap_samples(9.3), tap_samples(17.9), tap_samples(25.1), tap_samples(47.7)];

        let is_gated = matches!(
            self.configuration.kind,
            GlobalEffectKind::GatedReverb | GlobalEffectKind::EqGatedReverbMixer
        );
        let finite_ms = if is_gated {
            self.configuration.gated_decay_ms
        } else {
            self.configuration.reverse_time_ms
        }
        .clamp(50.0, 600.0);
        let pre_ms = self.configuration.pre_delay_ms.clamp(0.0, 80.0);
        let finite_samples = ((finite_ms as f64) * (sr as f64) / 1000.0) as i32;
        let rev_pre_samples = ((pre_ms as f64) * (sr as f64) / 1000.0) as i32;
        let tap_count = 72usize;
        for tap in 0..tap_count {
            let pos = ((tap + 1) as f32) / (tap_count as f32);
            let base = rev_pre_samples + (pos * (finite_samples as f32)) as i32;
            let jl = ((tap as i32) * 37) % 31 - 15;
            let jr = ((tap as i32) * 53) % 37 - 18;
            let lo = (rev_pre_samples + 1).max(1);
            let hi = rev_pre_samples + finite_samples;
            self.reverse_tap_offsets_left[tap] = (base + jl).max(lo).min(hi) as usize;
            self.reverse_tap_offsets_right[tap] = (base + jr).max(lo).min(hi) as usize;
            let gain = if is_gated {
                if self.configuration.gated_envelope_decaying {
                    0.018 + 0.092 * (1.0 - pos) * (1.0 - pos)
                } else {
                    0.068
                }
            } else {
                0.018 + 0.092 * pos * pos
            };
            let sl: f32 = if tap % 2 == 0 { 1.0 } else { -1.0 };
            let sr_sign: f32 = if (tap / 2) % 2 == 0 { 1.0 } else { -1.0 };
            self.reverse_tap_gains_left[tap] = gain * sl;
            self.reverse_tap_gains_right[tap] = gain * 0.94 * sr_sign;
        }
        let accent_ms = pre_ms + finite_ms + self.configuration.accent_delay_ms.clamp(-50.0, 50.0);
        self.reverse_accent_offset = (((accent_ms as f64) * (sr as f64) / 1000.0) as i32)
            .clamp(1, (self.reverse_schedule_left.len() - 1) as i32)
            as usize;
    }

    pub fn exchange_graph_if_needed(&mut self, replacement: &mut Self) {
        if self.configuration.kind == replacement.configuration.kind
            && self.configuration.wet_rate_model == replacement.configuration.wet_rate_model
        {
            return;
        }
        replacement.wet_gain_smoothing = self.wet_gain_smoothing.clone();
        if self.configuration.wet_rate_model == replacement.configuration.wet_rate_model {
            replacement.wet_input_analog = self.wet_input_analog;
            replacement.wet_return_left_analog = self.wet_return_left_analog;
            replacement.wet_return_right_analog = self.wet_return_right_analog;
        }
        core::mem::swap(self, replacement);
    }

    pub fn configure(&mut self, new_config: GlobalEffectConfig) {
        if new_config == self.configuration {
            return;
        }
        if new_config.bound_original_wet_gain_pair().is_none() {
            self.wet_gain_smoothing.reset();
        }
        if new_config.kind != self.configuration.kind
            || new_config.wet_rate_model != self.configuration.wet_rate_model
        {
            let mut replacement = Self::new(new_config);
            self.exchange_graph_if_needed(&mut replacement);
            return;
        }
        let mut comparable = new_config.clone();
        comparable.wet_dry = self.configuration.wet_dry;
        comparable.original_wet_gain_pair = self.configuration.original_wet_gain_pair;
        comparable.original_wet_gain_scalar = self.configuration.original_wet_gain_scalar;
        let params_changed = comparable != self.configuration;
        self.configuration = new_config;
        if params_changed {
            self.update_derived_parameters();
        }
    }

    /// Zero-allocation swap-out for passing `&mut self.global_effect` alongside `&mut VoicePool`.
    pub fn take_for_frame(&mut self) -> Self {
        let dummy = Self {
            configuration: GlobalEffectConfig::disabled(),
            processing_sample_rate: 44_100.0,
            wet_clock_phase: 1.0,
            wet_input_filter: EffectRateFilter::new(),
            wet_input_analog: OriginalEffectAnalogFilter::new(),
            wet_return_left_analog: OriginalEffectAnalogFilter::new(),
            wet_return_right_analog: OriginalEffectAnalogFilter::new(),
            wet_return_left_filter: EffectRateFilter::new(),
            wet_return_right_filter: EffectRateFilter::new(),
            held_model_wet_frame: StereoFrame::ZERO,
            wet_gain_smoothing: OriginalWetGainSmoothing::new(44_100.0),
            graphic_left: [BiquadSection::default(); 9],
            graphic_right: [BiquadSection::default(); 9],
            ultimate_early_diffuser: ReverbDiffuser { stages: Vec::new() },
            ultimate_early_diffuser_r: ReverbDiffuser { stages: Vec::new() },
            hall_diffuser_l: ReverbDiffuser { stages: Vec::new() },
            hall_diffuser_r: ReverbDiffuser { stages: Vec::new() },
            ultimate_early_buffer: Vec::new(),
            ultimate_later_buffer_l: Vec::new(),
            ultimate_later_buffer_r: Vec::new(),
            ultimate_buffer_index: 0,
            additional_accent_buffer: Vec::new(),
            additional_accent_index: 0,
            pre_delay: Vec::new(),
            pre_delay_index: 0,
            pre_delay_samples: 0,
            comb_l1: Vec::new(),
            comb_l2: Vec::new(),
            comb_l3: Vec::new(),
            comb_l4: Vec::new(),
            comb_r1: Vec::new(),
            comb_r2: Vec::new(),
            comb_r3: Vec::new(),
            comb_r4: Vec::new(),
            comb_read_delays: [0; 8],
            comb_indices: [0; 8],
            comb_memory: [0.0; 8],
            comb_feedback: [0.0; 8],
            hall_dc_prev_in_l: 0.0,
            hall_dc_prev_out_l: 0.0,
            hall_dc_prev_in_r: 0.0,
            hall_dc_prev_out_r: 0.0,
            room_dc_prev_in_l: 0.0,
            room_dc_prev_out_l: 0.0,
            room_dc_prev_in_r: 0.0,
            room_dc_prev_out_r: 0.0,
            allpass_l: Vec::new(),
            allpass_r: Vec::new(),
            allpass_l_index: 0,
            allpass_r_index: 0,
            room_early: Vec::new(),
            room_early_index: 0,
            room_tap_l: [0; 4],
            room_tap_r: [0; 4],
            room_delay1: Vec::new(),
            room_delay2: Vec::new(),
            room_delay3: Vec::new(),
            room_delay4: Vec::new(),
            room_indices: [0; 4],
            room_memory: [0.0; 4],
            room_read_delays: [0; 4],
            room_feedback: [0.0; 4],
            chorus_delay_left: Vec::new(),
            chorus_delay_right: Vec::new(),
            chorus_delay_index: 0,
            original_chorus_motion: OriginalEffectModulationState::default(),
            original_flange_motion: OriginalEffectModulationState::default(),
            chorus_delay_smooth_l: 0.0,
            chorus_delay_smooth_r: 0.0,
            chorus_delay_smooth_primed: false,
            chorus_phase: 0.0,
            flange_delay_left: Vec::new(),
            flange_delay_right: Vec::new(),
            flange_delay_index: 0,
            flange_delay_smooth_l: 0.0,
            flange_delay_smooth_r: 0.0,
            flange_delay_smooth_primed: false,
            flange_phase: 0.0,
            mono_delay: Vec::new(),
            mono_delay_index: 0,
            stereo_delay_left: Vec::new(),
            stereo_delay_right: Vec::new(),
            stereo_delay_index: 0,
            four_tap_delay: Vec::new(),
            four_tap_delay_index: 0,
            effect_eq_state_left: 0.0,
            effect_eq_state_right: 0.0,
            effect_parametric_left: [BiquadSection::default(); 3],
            effect_parametric_right: [BiquadSection::default(); 3],
            reverse_schedule_left: Vec::new(),
            reverse_schedule_right: Vec::new(),
            reverse_schedule_index: 0,
            reverse_tap_offsets_left: [0; 72],
            reverse_tap_offsets_right: [0; 72],
            reverse_tap_gains_left: [0.0; 72],
            reverse_tap_gains_right: [0.0; 72],
            reverse_accent_offset: 1,
        };
        core::mem::replace(self, dummy)
    }

    pub fn clear_memories(&mut self) {
        let saved = self.configuration.clone();
        *self = Self::new(saved);
    }

    pub fn process(&mut self, left: f32, right: f32) -> StereoFrame {
        let blend = if let Some(pair) = self.configuration.bound_original_wet_gain_pair() {
            let moving = self.wet_gain_smoothing.next(pair);
            if self.configuration.bypassed { (1.0, 0.0) } else { moving }
        } else {
            self.wet_gain_smoothing.reset();
            self.configuration.wet_blend_gains()
        };
        if self.configuration.kind == GlobalEffectKind::Disabled {
            return StereoFrame { left, right };
        }
        let mono = left + right;
        let saved_wet = self.configuration.wet_dry;
        self.configuration.wet_dry = 1.0;
        let effect = if self.configuration.wet_rate_model == EffectWetRateModel::Host44100Model {
            self.process_graph(mono, mono)
        } else {
            let filtered_mono = Self::clamp_effects_rail(
                self.wet_input_filter
                    .process(self.wet_input_analog.process_input(mono)),
            );
            if self.wet_clock_phase >= 1.0 {
                self.wet_clock_phase -= 1.0;
                let raw_wet = self.process_graph(filtered_mono, filtered_mono);
                self.held_model_wet_frame = StereoFrame {
                    left: Self::clamp_effects_rail(raw_wet.left),
                    right: Self::clamp_effects_rail(raw_wet.right),
                };
            }
            self.wet_clock_phase += (self.processing_sample_rate as f64) / 44_100.0;
            StereoFrame {
                left: self
                    .wet_return_left_analog
                    .process_output(self.wet_return_left_filter.process(self.held_model_wet_frame.left)),
                right: self
                    .wet_return_right_analog
                    .process_output(self.wet_return_right_filter.process(self.held_model_wet_frame.right)),
            }
        };
        self.configuration.wet_dry = saved_wet;
        StereoFrame {
            left: left * blend.0 + effect.left * blend.1,
            right: right * blend.0 + effect.right * blend.1,
        }
    }

    pub fn process_graph(&mut self, left: f32, right: f32) -> StereoFrame {
        match self.configuration.kind {
            GlobalEffectKind::Disabled => StereoFrame { left, right },
            GlobalEffectKind::ParametricEQ
            | GlobalEffectKind::GraphicEQ
            | GlobalEffectKind::ParametricEQDelayMixer
            | GlobalEffectKind::ParametricEQChorusMixer
            | GlobalEffectKind::EqGatedReverbMixer
            | GlobalEffectKind::EqReverseReverbMixer => self.process_additional_graph(left, right),
            GlobalEffectKind::UltimateReverb => self.process_ultimate_reverb(left, right),
            GlobalEffectKind::RoomSimulator => self.process_room_simulator(left, right),
            GlobalEffectKind::ReverseReverb => self.process_reverse_reverb(left, right),
            GlobalEffectKind::GatedReverb => self.process_gated_reverb(left, right),
            GlobalEffectKind::StereoChorus => self.process_stereo_chorus(left, right),
            GlobalEffectKind::ChorusRoomMixer => self.process_chorus_room_mixer(left, right),
            GlobalEffectKind::ChorusHallMixer => self.process_chorus_hall_mixer(left, right),
            GlobalEffectKind::StereoFlange => self.process_stereo_flange(left, right),
            GlobalEffectKind::FourTapDelay => self.process_standalone_four_tap(left, right),
            GlobalEffectKind::ParametricEQChorusDelayMixer => {
                self.process_parametric_eq_chorus_delay_mixer(left, right)
            }
            GlobalEffectKind::StereoDelay => self.process_stereo_delay(left, right),
            GlobalEffectKind::FlangeDelayHallMixer => self.process_flange_delay_hall_mixer(left, right),
            GlobalEffectKind::FlangeDelayRoomMixer => self.process_flange_delay_room_mixer(left, right),
            GlobalEffectKind::DelayHallMixer => self.process_delay_hall_mixer(left, right),
            GlobalEffectKind::DelayRoomMixer => self.process_delay_room_mixer(left, right),
            GlobalEffectKind::ParametricEQFlangeDelayMixer => {
                self.process_parametric_eq_flange_delay_mixer(left, right)
            }
            GlobalEffectKind::ChorusDelayRoomMixer => self.process_chorus_delay_room_mixer(left, right),
            GlobalEffectKind::EqChorusFourTapMixer => self.process_eq_chorus_four_tap_mixer(left, right),
            GlobalEffectKind::EqFlangeFourTapMixer => self.process_eq_flange_four_tap_mixer(left, right),
            GlobalEffectKind::ChorusDelayHallMixer => self.process_chorus_delay_hall_mixer(left, right),
        }
    }

    #[inline]
    fn mix_configured(&self, left: f32, right: f32, conf_l: f32, conf_r: f32) -> StereoFrame {
        let wet = self.configuration.wet_dry.clamp(0.0, 1.0);
        let dry = 1.0 - wet;
        StereoFrame {
            left: left * dry + conf_l * wet,
            right: right * dry + conf_r * wet,
        }
    }

    #[inline]
    fn block_reverb_dc(input: f32, prev_in: &mut f32, prev_out: &mut f32) -> f32 {
        let out = input - *prev_in + 0.996 * *prev_out;
        *prev_in = input;
        *prev_out = out;
        out
    }

    fn process_configured_pre_delay(&mut self, input: f32) -> f32 {
        let n = self.pre_delay.len();
        let read_idx = (self.pre_delay_index + n - self.pre_delay_samples) % n;
        let delayed = if self.pre_delay_samples > 0 {
            self.pre_delay[read_idx]
        } else {
            input
        };
        self.pre_delay[self.pre_delay_index] = input;
        self.pre_delay_index += 1;
        if self.pre_delay_index == n {
            self.pre_delay_index = 0;
        }
        delayed
    }

    fn process_hall_wet(&mut self, left: f32, right: f32, include_direct_pre_delay_tap: bool) -> StereoFrame {
        let mono = (left + right) * 0.5;
        let predelayed = self.process_configured_pre_delay(mono);
        let damping = self.configuration.damping.clamp(0.0, 0.98);
        let diffusion = self.configuration.diffusion.clamp(0.0, 0.9);
        let allpass_fb = (diffusion * 0.72).min(0.65);
        let exc = predelayed * 0.22;

        let l1 = process_comb(exc, &mut self.comb_l1, &mut self.comb_indices[0], self.comb_read_delays[0], &mut self.comb_memory[0], self.comb_feedback[0], damping);
        let l2 = process_comb(exc, &mut self.comb_l2, &mut self.comb_indices[1], self.comb_read_delays[1], &mut self.comb_memory[1], self.comb_feedback[1], damping);
        let l3 = process_comb(exc, &mut self.comb_l3, &mut self.comb_indices[2], self.comb_read_delays[2], &mut self.comb_memory[2], self.comb_feedback[2], damping);
        let l4 = process_comb(exc, &mut self.comb_l4, &mut self.comb_indices[3], self.comb_read_delays[3], &mut self.comb_memory[3], self.comb_feedback[3], damping);
        let r1 = process_comb(exc, &mut self.comb_r1, &mut self.comb_indices[4], self.comb_read_delays[4], &mut self.comb_memory[4], self.comb_feedback[4], damping);
        let r2 = process_comb(exc, &mut self.comb_r2, &mut self.comb_indices[5], self.comb_read_delays[5], &mut self.comb_memory[5], self.comb_feedback[5], damping);
        let r3 = process_comb(exc, &mut self.comb_r3, &mut self.comb_indices[6], self.comb_read_delays[6], &mut self.comb_memory[6], self.comb_feedback[6], damping);
        let r4 = process_comb(exc, &mut self.comb_r4, &mut self.comb_indices[7], self.comb_read_delays[7], &mut self.comb_memory[7], self.comb_feedback[7], damping);

        let sparse_l = process_allpass((l1 + l2 + l3 + l4) * 0.25, &mut self.allpass_l, &mut self.allpass_l_index, allpass_fb);
        let sparse_r = process_allpass((r1 + r2 + r3 + r4) * 0.25, &mut self.allpass_r, &mut self.allpass_r_index, allpass_fb);
        let dl = self.hall_diffuser_l.process(sparse_l, diffusion / 0.9);
        let dr = self.hall_diffuser_r.process(sparse_r, diffusion / 0.9);
        let late_l = Self::block_reverb_dc(dl, &mut self.hall_dc_prev_in_l, &mut self.hall_dc_prev_out_l);
        let late_r = Self::block_reverb_dc(dr, &mut self.hall_dc_prev_in_r, &mut self.hall_dc_prev_out_r);
        let wet_l = (if include_direct_pre_delay_tap { predelayed * 0.20 } else { 0.0 }) + late_l;
        let wet_r = (if include_direct_pre_delay_tap { predelayed * 0.16 } else { 0.0 }) + late_r;
        StereoFrame { left: wet_l, right: wet_r }
    }

    fn process_ultimate_reverb(&mut self, left: f32, right: f32) -> StereoFrame {
        if self.configuration.has_decoded_original_words {
            let mono = (left + right) * 0.5;
            self.ultimate_early_buffer[self.ultimate_buffer_index] = mono;
            let early_samples =
                (self.configuration.ultimate_early_delay_ms * (self.processing_sample_rate / 1000.0)) as usize;
            let early_in = read_delay(&self.ultimate_early_buffer, self.ultimate_buffer_index, early_samples);
            let early_l = self.ultimate_early_diffuser.process(early_in, self.configuration.ultimate_early_diffusion);
            let early_r = self.ultimate_early_diffuser_r.process(early_in, self.configuration.ultimate_early_diffusion);
            let field = self.process_hall_wet(mono, mono, false);
            self.ultimate_later_buffer_l[self.ultimate_buffer_index] = field.left;
            self.ultimate_later_buffer_r[self.ultimate_buffer_index] = field.right;
            let late_samples =
                (self.configuration.ultimate_later_delay_ms * (self.processing_sample_rate / 1000.0)) as usize;
            let late_l = read_delay(&self.ultimate_later_buffer_l, self.ultimate_buffer_index, late_samples);
            let late_r = read_delay(&self.ultimate_later_buffer_r, self.ultimate_buffer_index, late_samples);
            self.ultimate_buffer_index = (self.ultimate_buffer_index + 1) % self.ultimate_early_buffer.len();
            let late_scale = 0.7 + 0.3 * self.configuration.ultimate_envelopment.clamp(0.0, 1.0);
            return StereoFrame {
                left: left * self.configuration.dry_level
                    + early_l * self.configuration.ultimate_early_level
                    + late_l * self.configuration.ultimate_later_level * late_scale,
                right: right * self.configuration.dry_level
                    + early_r * self.configuration.ultimate_early_level
                    + late_r * self.configuration.ultimate_later_level * late_scale,
            };
        }
        let field = self.process_hall_wet(left, right, true);
        self.mix_configured(left, right, field.left, field.right)
    }

    fn process_room_wet(&mut self, left: f32, right: f32) -> StereoFrame {
        let mono = (left + right) * 0.5;
        self.room_early[self.room_early_index] = mono;
        let early_l = read_delay(&self.room_early, self.room_early_index, self.room_tap_l[0]) * 0.48
            + read_delay(&self.room_early, self.room_early_index, self.room_tap_l[1]) * 0.31
            - read_delay(&self.room_early, self.room_early_index, self.room_tap_l[2]) * 0.20
            + read_delay(&self.room_early, self.room_early_index, self.room_tap_l[3]) * 0.13;
        let early_r = read_delay(&self.room_early, self.room_early_index, self.room_tap_r[0]) * 0.45
            - read_delay(&self.room_early, self.room_early_index, self.room_tap_r[1]) * 0.28
            + read_delay(&self.room_early, self.room_early_index, self.room_tap_r[2]) * 0.22
            + read_delay(&self.room_early, self.room_early_index, self.room_tap_r[3]) * 0.14;
        self.room_early_index += 1;
        if self.room_early_index == self.room_early.len() {
            self.room_early_index = 0;
        }

        let d1 = read_delay(&self.room_delay1, self.room_indices[0], self.room_read_delays[0]);
        let d2 = read_delay(&self.room_delay2, self.room_indices[1], self.room_read_delays[1]);
        let d3 = read_delay(&self.room_delay3, self.room_indices[2], self.room_read_delays[2]);
        let d4 = read_delay(&self.room_delay4, self.room_indices[3], self.room_read_delays[3]);
        let damping = self.configuration.damping.clamp(0.0, 0.98);
        self.room_memory[0] = d1 * (1.0 - damping) + self.room_memory[0] * damping;
        self.room_memory[1] = d2 * (1.0 - damping) + self.room_memory[1] * damping;
        self.room_memory[2] = d3 * (1.0 - damping) + self.room_memory[2] * damping;
        self.room_memory[3] = d4 * (1.0 - damping) + self.room_memory[3] * damping;

        let h1 = (self.room_memory[0] + self.room_memory[1] + self.room_memory[2] + self.room_memory[3]) * 0.5;
        let h2 = (self.room_memory[0] - self.room_memory[1] + self.room_memory[2] - self.room_memory[3]) * 0.5;
        let h3 = (self.room_memory[0] + self.room_memory[1] - self.room_memory[2] - self.room_memory[3]) * 0.5;
        let h4 = (self.room_memory[0] - self.room_memory[1] - self.room_memory[2] + self.room_memory[3]) * 0.5;
        let exc = mono * 0.11 + (early_l + early_r) * 0.055;
        self.room_delay1[self.room_indices[0]] = exc + h1 * self.room_feedback[0];
        self.room_delay2[self.room_indices[1]] = exc + h2 * self.room_feedback[1];
        self.room_delay3[self.room_indices[2]] = exc + h3 * self.room_feedback[2];
        self.room_delay4[self.room_indices[3]] = exc + h4 * self.room_feedback[3];
        self.room_indices[0] = (self.room_indices[0] + 1) % self.room_delay1.len();
        self.room_indices[1] = (self.room_indices[1] + 1) % self.room_delay2.len();
        self.room_indices[2] = (self.room_indices[2] + 1) % self.room_delay3.len();
        self.room_indices[3] = (self.room_indices[3] + 1) % self.room_delay4.len();

        let late_l = Self::block_reverb_dc((d1 + d2 - d3 - d4) * 0.36, &mut self.room_dc_prev_in_l, &mut self.room_dc_prev_out_l);
        let late_r = Self::block_reverb_dc((d1 - d2 + d3 - d4) * 0.36, &mut self.room_dc_prev_in_r, &mut self.room_dc_prev_out_r);
        let pos = self.configuration.listening_position.clamp(0.0, 1.0);
        let early_w = 0.56 - pos * 0.20;
        let late_w = 0.42 + pos * 0.30;
        let level = self.configuration.reverb_level.clamp(0.0, 1.0);
        StereoFrame {
            left: (early_l * early_w + late_l * late_w) * level,
            right: (early_r * early_w + late_r * late_w) * level,
        }
    }

    fn process_room_simulator(&mut self, left: f32, right: f32) -> StereoFrame {
        let field = self.process_room_wet(left, right);
        let authored_dry = if self.configuration.has_decoded_original_words {
            self.configuration.dry_level
        } else {
            0.0
        };
        self.mix_configured(
            left,
            right,
            field.left + left * authored_dry,
            field.right + right * authored_dry,
        )
    }

    fn process_finite_envelope_wet(&mut self, left: f32, right: f32) -> StereoFrame {
        let idx = self.reverse_schedule_index;
        let sched_l = self.reverse_schedule_left[idx];
        let sched_r = self.reverse_schedule_right[idx];
        self.reverse_schedule_left[idx] = 0.0;
        self.reverse_schedule_right[idx] = 0.0;

        let source = (left + right) * 0.5;
        let mask = self.reverse_schedule_left.len() - 1;
        for tap in 0..72 {
            let li = (idx + self.reverse_tap_offsets_left[tap]) & mask;
            let ri = (idx + self.reverse_tap_offsets_right[tap]) & mask;
            self.reverse_schedule_left[li] += source * self.reverse_tap_gains_left[tap];
            self.reverse_schedule_right[ri] += source * self.reverse_tap_gains_right[tap];
        }
        let accent = self.configuration.accent_level.clamp(0.0, 1.0);
        if accent > 0.0 {
            let ai = (idx + self.reverse_accent_offset) & mask;
            self.reverse_schedule_left[ai] += source * accent;
            self.reverse_schedule_right[ai] -= source * accent * 0.94;
        }
        self.reverse_schedule_index = (idx + 1) & mask;
        StereoFrame { left: sched_l, right: sched_r }
    }

    fn process_reverse_reverb(&mut self, left: f32, right: f32) -> StereoFrame {
        let field = self.process_finite_envelope_wet(left, right);
        let cl = left * self.configuration.dry_level.clamp(0.0, 1.0)
            + field.left * self.configuration.reverse_level_left.clamp(0.0, 1.0);
        let cr = right * self.configuration.dry_level.clamp(0.0, 1.0)
            + field.right * self.configuration.reverse_level_right.clamp(0.0, 1.0);
        self.mix_configured(left, right, cl, cr)
    }

    fn process_gated_reverb(&mut self, left: f32, right: f32) -> StereoFrame {
        let field = self.process_finite_envelope_wet(left, right);
        let cl = left * self.configuration.dry_level.clamp(0.0, 1.0)
            + field.left * self.configuration.gated_level_left.clamp(0.0, 1.0);
        let cr = right * self.configuration.dry_level.clamp(0.0, 1.0)
            + field.right * self.configuration.gated_level_right.clamp(0.0, 1.0);
        self.mix_configured(left, right, cl, cr)
    }

    fn process_stereo_chorus_wet(&mut self, left: f32, right: f32) -> StereoFrame {
        let sr = self.processing_sample_rate;
        self.chorus_delay_left[self.chorus_delay_index] = left;
        self.chorus_delay_right[self.chorus_delay_index] = right;
        let base_delay = self
            .configuration
            .original_chorus_modulation
            .and_then(|m| m.baseline_delay_milliseconds())
            .unwrap_or(self.configuration.chorus_delay_ms)
            .max(0.0)
            * (sr / 1000.0);
        let depth = self.configuration.chorus_depth_ms.max(0.0) * (sr / 1000.0);
        let modulation = (self.chorus_phase.sin() as f32) * depth;
        let (dl, dr) = if let Some(params) = self.configuration.original_chorus_modulation {
            let raw = self.original_chorus_motion.delay_milliseconds(
                params,
                sr,
                self.configuration.original_modulation_callback_period_us,
            );
            let max_exc_ms = (params.extent() as f32) * 0.03;
            let target_l = base_delay + raw.0 * sr / 1000.0;
            let target_r = base_delay + (max_exc_ms - raw.1).max(0.0) * sr / 1000.0;
            if !self.chorus_delay_smooth_primed {
                self.chorus_delay_smooth_l = target_l;
                self.chorus_delay_smooth_r = target_r;
                self.chorus_delay_smooth_primed = true;
            } else {
                let alpha = 1.0 - (-1.0 / (0.002 * sr)).exp();
                self.chorus_delay_smooth_l += alpha * (target_l - self.chorus_delay_smooth_l);
                self.chorus_delay_smooth_r += alpha * (target_r - self.chorus_delay_smooth_r);
            }
            (self.chorus_delay_smooth_l, self.chorus_delay_smooth_r)
        } else {
            (base_delay + depth + modulation, base_delay + depth - modulation)
        };
        let cl = read_age_interpolated_delay(&self.chorus_delay_left, self.chorus_delay_index, dl, 0.0);
        let cr = read_age_interpolated_delay(&self.chorus_delay_right, self.chorus_delay_index, dr, 0.0);
        self.chorus_delay_index += 1;
        if self.chorus_delay_index == self.chorus_delay_left.len() {
            self.chorus_delay_index = 0;
        }
        self.chorus_phase +=
            2.0 * std::f64::consts::PI * (self.configuration.chorus_rate_hz.max(0.0) as f64) / (sr as f64);
        if self.chorus_phase >= 2.0 * std::f64::consts::PI {
            self.chorus_phase -= 2.0 * std::f64::consts::PI;
        }
        StereoFrame { left: cl, right: cr }
    }

    fn process_stereo_chorus(&mut self, left: f32, right: f32) -> StereoFrame {
        let ch = self.process_stereo_chorus_wet(left, right);
        let cl = left * self.configuration.dry_level.clamp(0.0, 1.0)
            + ch.left * self.configuration.chorus_level_left.clamp(0.0, 1.0);
        let cr = right * self.configuration.dry_level.clamp(0.0, 1.0)
            + ch.right * self.configuration.chorus_level_right.clamp(0.0, 1.0);
        self.mix_configured(left, right, cl, cr)
    }

    fn process_chorus_room_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let ch = self.process_stereo_chorus_wet(left, right);
        let ril = left * self.configuration.reverb_input_dry + ch.left * self.configuration.reverb_input_chorus;
        let rir = right * self.configuration.reverb_input_dry + ch.right * self.configuration.reverb_input_chorus;
        let pre = self.process_configured_pre_delay((ril + rir) * 0.5);
        let room = self.process_room_wet(pre, pre);
        let cl = (left * self.configuration.dry_level
            + ch.left * self.configuration.chorus_level_left
            + room.left * self.configuration.room_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + ch.right * self.configuration.chorus_level_right
            + room.right * self.configuration.room_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_chorus_hall_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let ch = self.process_stereo_chorus_wet(left, right);
        let hil = left * self.configuration.reverb_input_dry + ch.left * self.configuration.reverb_input_chorus;
        let hir = right * self.configuration.reverb_input_dry + ch.right * self.configuration.reverb_input_chorus;
        let hall = self.process_hall_wet(hil, hir, true);
        let cl = (left * self.configuration.dry_level
            + ch.left * self.configuration.chorus_level_left
            + hall.left * self.configuration.hall_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + ch.right * self.configuration.chorus_level_right
            + hall.right * self.configuration.hall_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_stereo_flange_wet(&mut self, left: f32, right: f32) -> StereoFrame {
        let sr = self.processing_sample_rate;
        let base_delay = self
            .configuration
            .original_flange_modulation
            .and_then(|m| m.baseline_delay_milliseconds())
            .unwrap_or(self.configuration.flange_delay_ms)
            .max(0.0)
            * (sr / 1000.0);
        let depth = self.configuration.flange_depth_ms.max(0.0) * (sr / 1000.0);
        let modulation = (self.flange_phase.sin() as f32) * depth;
        let (dl, dr) = if let Some(params) = self.configuration.original_flange_modulation {
            let raw = self.original_flange_motion.delay_milliseconds(
                params,
                sr,
                self.configuration.original_modulation_callback_period_us,
            );
            let exc_scale = 0.25f32;
            let max_exc_ms = (params.extent() as f32) * 0.03 * exc_scale;
            let target_l = base_delay + raw.0 * exc_scale * sr / 1000.0;
            let target_r = base_delay + (max_exc_ms - raw.1 * exc_scale).max(0.0) * sr / 1000.0;
            if !self.flange_delay_smooth_primed {
                self.flange_delay_smooth_l = target_l;
                self.flange_delay_smooth_r = target_r;
                self.flange_delay_smooth_primed = true;
            } else {
                let alpha = 1.0 - (-1.0 / (0.002 * sr)).exp();
                self.flange_delay_smooth_l += alpha * (target_l - self.flange_delay_smooth_l);
                self.flange_delay_smooth_r += alpha * (target_r - self.flange_delay_smooth_r);
            }
            (self.flange_delay_smooth_l, self.flange_delay_smooth_r)
        } else {
            (base_delay + depth + modulation, base_delay + depth - modulation)
        };
        let fl = read_fractional_delay(&self.flange_delay_left, self.flange_delay_index, dl);
        let fr = read_fractional_delay(&self.flange_delay_right, self.flange_delay_index, dr);
        let fb = self.configuration.flange_feedback.clamp(0.0, 0.99);
        self.flange_delay_left[self.flange_delay_index] = Self::bound_feedback(left + fl * fb);
        self.flange_delay_right[self.flange_delay_index] = Self::bound_feedback(right + fr * fb);
        self.flange_delay_index += 1;
        if self.flange_delay_index == self.flange_delay_left.len() {
            self.flange_delay_index = 0;
        }
        self.flange_phase +=
            2.0 * std::f64::consts::PI * (self.configuration.flange_rate_hz.max(0.0) as f64) / (sr as f64);
        if self.flange_phase >= 2.0 * std::f64::consts::PI {
            self.flange_phase -= 2.0 * std::f64::consts::PI;
        }
        StereoFrame { left: fl, right: fr }
    }

    fn process_stereo_flange(&mut self, left: f32, right: f32) -> StereoFrame {
        let fl = self.process_stereo_flange_wet(left, right);
        let cl = left * self.configuration.dry_level + fl.left * self.configuration.flange_level_left;
        let cr = right * self.configuration.dry_level + fl.right * self.configuration.flange_level_right;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_mono_feedback_delay(&mut self, input: f32) -> f32 {
        let sr = self.processing_sample_rate;
        let delayed = read_fractional_delay(
            &self.mono_delay,
            self.mono_delay_index,
            self.configuration.delay_time_ms.max(0.0) * (sr / 1000.0),
        );
        let fb = self.configuration.delay_feedback.clamp(0.0, 0.99);
        self.mono_delay[self.mono_delay_index] = Self::bound_feedback(input + delayed * fb);
        self.mono_delay_index += 1;
        if self.mono_delay_index == self.mono_delay.len() {
            self.mono_delay_index = 0;
        }
        delayed
    }

    fn process_stereo_delay(&mut self, left: f32, right: f32) -> StereoFrame {
        let delay_samples = self.configuration.delay_time_ms.clamp(0.0, 750.0) * (self.processing_sample_rate / 1000.0);
        let dl = read_fractional_delay(&self.stereo_delay_left, self.stereo_delay_index, delay_samples);
        let dr = read_fractional_delay(&self.stereo_delay_right, self.stereo_delay_index, delay_samples);
        let fb = self.configuration.delay_feedback.clamp(0.0, 0.99);
        self.stereo_delay_left[self.stereo_delay_index] = Self::bound_feedback(left + dl * fb);
        self.stereo_delay_right[self.stereo_delay_index] = Self::bound_feedback(right + dr * fb);
        self.stereo_delay_index += 1;
        if self.stereo_delay_index == self.stereo_delay_left.len() {
            self.stereo_delay_index = 0;
        }
        let cl = left * self.configuration.dry_level + dl * self.configuration.delay_level_left;
        let cr = right * self.configuration.dry_level + dr * self.configuration.delay_level_right;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_delay_hall_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let mono = (left + right) * 0.5;
        let delay = self.process_mono_feedback_delay(mono);
        let hi = mono * self.configuration.reverb_input_dry + delay * self.configuration.reverb_input_delay;
        let hall = self.process_hall_wet(hi, hi, true);
        let cl = (left * self.configuration.dry_level
            + delay * self.configuration.delay_level_left
            + hall.left * self.configuration.hall_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + delay * self.configuration.delay_level_right
            + hall.right * self.configuration.hall_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_delay_room_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let mono = (left + right) * 0.5;
        let delay = self.process_mono_feedback_delay(mono);
        let ri = mono * self.configuration.reverb_input_dry + delay * self.configuration.reverb_input_delay;
        let pre = self.process_configured_pre_delay(ri);
        let room = self.process_room_wet(pre, pre);
        let cl = (left * self.configuration.dry_level
            + delay * self.configuration.delay_level_left
            + room.left * self.configuration.room_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + delay * self.configuration.delay_level_right
            + room.right * self.configuration.room_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_flange_delay_room_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let mono = (left + right) * 0.5;
        let fl = self.process_stereo_flange_wet(left, right);
        let fl_mono = (fl.left + fl.right) * 0.5;
        let delay = self.process_mono_feedback_delay(
            mono * self.configuration.delay_input_dry + fl_mono * self.configuration.delay_input_flange,
        );
        let ri = mono * self.configuration.reverb_input_dry
            + fl_mono * self.configuration.reverb_input_flange
            + delay * self.configuration.reverb_input_delay;
        let pre = self.process_configured_pre_delay(ri);
        let room = self.process_room_wet(pre, pre);
        let cl = (left * self.configuration.dry_level
            + fl.left * self.configuration.flange_level_left
            + delay * self.configuration.delay_level_left
            + room.left * self.configuration.room_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + fl.right * self.configuration.flange_level_right
            + delay * self.configuration.delay_level_right
            + room.right * self.configuration.room_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_flange_delay_hall_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let mono = (left + right) * 0.5;
        let fl = self.process_stereo_flange_wet(left, right);
        let fl_mono = (fl.left + fl.right) * 0.5;
        let delay = self.process_mono_feedback_delay(
            mono * self.configuration.delay_input_dry + fl_mono * self.configuration.delay_input_flange,
        );
        let hil = left * self.configuration.reverb_input_dry
            + fl.left * self.configuration.reverb_input_flange
            + delay * self.configuration.reverb_input_delay;
        let hir = right * self.configuration.reverb_input_dry
            + fl.right * self.configuration.reverb_input_flange
            + delay * self.configuration.reverb_input_delay;
        let hall = self.process_hall_wet(hil, hir, true);
        let cl = (left * self.configuration.dry_level
            + fl.left * self.configuration.flange_level_left
            + delay * self.configuration.delay_level_left
            + hall.left * self.configuration.hall_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + fl.right * self.configuration.flange_level_right
            + delay * self.configuration.delay_level_right
            + hall.right * self.configuration.hall_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_chorus_delay_room_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let mono = (left + right) * 0.5;
        let ch = self.process_stereo_chorus_wet(left, right);
        let ch_mono = (ch.left + ch.right) * 0.5;
        let delay = self.process_mono_feedback_delay(
            mono * self.configuration.delay_input_dry + ch_mono * self.configuration.delay_input_chorus,
        );
        let ri = mono * self.configuration.reverb_input_dry
            + ch_mono * self.configuration.reverb_input_chorus
            + delay * self.configuration.reverb_input_delay;
        let pre = self.process_configured_pre_delay(ri);
        let room = self.process_room_wet(pre, pre);
        let cl = (left * self.configuration.dry_level
            + ch.left * self.configuration.chorus_level_left
            + delay * self.configuration.delay_level_left
            + room.left * self.configuration.room_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + ch.right * self.configuration.chorus_level_right
            + delay * self.configuration.delay_level_right
            + room.right * self.configuration.room_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_chorus_delay_hall_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let mono = (left + right) * 0.5;
        let ch = self.process_stereo_chorus_wet(left, right);
        let ch_mono = (ch.left + ch.right) * 0.5;
        let delay = self.process_mono_feedback_delay(
            mono * self.configuration.delay_input_dry + ch_mono * self.configuration.delay_input_chorus,
        );
        let hil = left * self.configuration.reverb_input_dry
            + ch.left * self.configuration.reverb_input_chorus
            + delay * self.configuration.reverb_input_delay;
        let hir = right * self.configuration.reverb_input_dry
            + ch.right * self.configuration.reverb_input_chorus
            + delay * self.configuration.reverb_input_delay;
        let hall = self.process_hall_wet(hil, hir, true);
        let cl = (left * self.configuration.dry_level
            + ch.left * self.configuration.chorus_level_left
            + delay * self.configuration.delay_level_left
            + hall.left * self.configuration.hall_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + ch.right * self.configuration.chorus_level_right
            + delay * self.configuration.delay_level_right
            + hall.right * self.configuration.hall_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_effect_lowpass(&mut self, left: f32, right: f32) -> StereoFrame {
        let nyquist_max = 18_000.0f32.min(self.processing_sample_rate * 0.45);
        let cutoff = self.configuration.effect_lowpass_cutoff_hz.clamp(100.0, nyquist_max);
        let alpha = 1.0 - (-2.0 * std::f32::consts::PI * cutoff / self.processing_sample_rate).exp();
        self.effect_eq_state_left += alpha * (left - self.effect_eq_state_left);
        self.effect_eq_state_right += alpha * (right - self.effect_eq_state_right);
        StereoFrame {
            left: self.effect_eq_state_left,
            right: self.effect_eq_state_right,
        }
    }

    fn process_effect_parametric_eq(&mut self, left: f32, right: f32) -> StereoFrame {
        let mut fl = left;
        let mut fr = right;
        for i in 0..3 {
            fl = self.effect_parametric_left[i].process_f32(fl);
            fr = self.effect_parametric_right[i].process_f32(fr);
        }
        StereoFrame { left: fl, right: fr }
    }

    fn process_parametric_eq_flange_delay_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let eq = self.process_effect_parametric_eq(left, right);
        let fl_in = if self.configuration.flange_uses_eq { eq } else { StereoFrame { left, right } };
        let fl = self.process_stereo_flange_wet(fl_in.left, fl_in.right);
        let d_eq_in = if self.configuration.delay_uses_eq {
            (eq.left + eq.right) * 0.5
        } else {
            (left + right) * 0.5
        };
        let fl_mono = (fl.left + fl.right) * 0.5;
        let delay = self.process_mono_feedback_delay(
            d_eq_in * self.configuration.delay_input_eq + fl_mono * self.configuration.delay_input_flange,
        );
        let cl = (left * self.configuration.dry_level
            + eq.left * self.configuration.eq_level
            + delay * self.configuration.delay_level_left
            + fl.left * self.configuration.flange_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + eq.right * self.configuration.eq_level
            + delay * self.configuration.delay_level_right
            + fl.right * self.configuration.flange_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_parametric_eq_chorus_delay_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let eq = self.process_effect_parametric_eq(left, right);
        let ch_in = if self.configuration.chorus_uses_eq { eq } else { StereoFrame { left, right } };
        let ch = self.process_stereo_chorus_wet(ch_in.left, ch_in.right);
        let d_in = if self.configuration.delay_uses_eq {
            (eq.left + eq.right) * 0.5
        } else {
            (left + right) * 0.5
        };
        let delay = self.process_mono_feedback_delay(
            d_in * self.configuration.delay_input_eq
                + (ch.left + ch.right) * 0.5 * self.configuration.delay_input_chorus,
        );
        let cl = (left * self.configuration.dry_level
            + eq.left * self.configuration.eq_level
            + ch.left * self.configuration.chorus_level_left
            + delay * self.configuration.delay_level_left)
            * self.configuration.mixer_headroom;
        let cr = (right * self.configuration.dry_level
            + eq.right * self.configuration.eq_level
            + ch.right * self.configuration.chorus_level_right
            + delay * self.configuration.delay_level_right)
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_four_tap_delay(&mut self, input: f32) -> [f32; 4] {
        let sr = self.processing_sample_rate;
        let fb_tap = read_fractional_delay(
            &self.four_tap_delay,
            self.four_tap_delay_index,
            self.configuration.feedback_delay_ms * (sr / 1000.0),
        );
        let fb = self.configuration.delay_feedback.clamp(0.0, 0.99);
        let written = Self::bound_feedback(input + fb_tap * fb);
        self.four_tap_delay[self.four_tap_delay_index] = written;

        let mut taps = [0.0f32; 4];
        for i in 0..4 {
            let ms = self.configuration.tap_delay_ms[i];
            taps[i] = if ms > 0.0 {
                read_age_interpolated_delay(&self.four_tap_delay, self.four_tap_delay_index, ms * (sr / 1000.0), 0.0)
            } else {
                written
            };
        }
        self.four_tap_delay_index += 1;
        if self.four_tap_delay_index == self.four_tap_delay.len() {
            self.four_tap_delay_index = 0;
        }
        taps
    }

    fn process_standalone_four_tap(&mut self, left: f32, right: f32) -> StereoFrame {
        let taps = self.process_four_tap_delay((left + right) * 0.5);
        let mut ol = left * self.configuration.dry_level;
        let mut or = right * self.configuration.dry_level;
        for i in 0..4 {
            ol += taps[i] * self.configuration.tap_level_left[i];
            or += taps[i] * self.configuration.tap_level_right[i];
        }
        self.mix_configured(left, right, ol, or)
    }

    fn process_eq_chorus_four_tap_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let eq = self.process_effect_lowpass(left, right);
        let ch = self.process_stereo_chorus_wet(left, right);
        let d_in = (eq.left + eq.right) * 0.5 * self.configuration.delay_input_eq
            + (ch.left + ch.right) * 0.5 * self.configuration.delay_input_chorus;
        let taps = self.process_four_tap_delay(d_in);
        let cl = (eq.left * self.configuration.eq_level
            + ch.left * self.configuration.chorus_level_left
            + taps[0] * self.configuration.tap_level_left[0]
            + taps[1] * self.configuration.tap_level_left[1]
            + taps[2] * self.configuration.tap_level_left[2]
            + taps[3] * self.configuration.tap_level_left[3])
            * self.configuration.mixer_headroom;
        let cr = (eq.right * self.configuration.eq_level
            + ch.right * self.configuration.chorus_level_right
            + taps[0] * self.configuration.tap_level_right[0]
            + taps[1] * self.configuration.tap_level_right[1]
            + taps[2] * self.configuration.tap_level_right[2]
            + taps[3] * self.configuration.tap_level_right[3])
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_eq_flange_four_tap_mixer(&mut self, left: f32, right: f32) -> StereoFrame {
        let eq = self.process_effect_lowpass(left, right);
        let fl = self.process_stereo_flange_wet(left, right);
        let d_in = (eq.left + eq.right) * 0.5 * self.configuration.delay_input_eq
            + (fl.left + fl.right) * 0.5 * self.configuration.delay_input_flange;
        let taps = self.process_four_tap_delay(d_in);
        let cl = (eq.left * self.configuration.eq_level
            + fl.left * self.configuration.flange_level_left
            + taps[0] * self.configuration.tap_level_left[0]
            + taps[1] * self.configuration.tap_level_left[1]
            + taps[2] * self.configuration.tap_level_left[2]
            + taps[3] * self.configuration.tap_level_left[3])
            * self.configuration.mixer_headroom;
        let cr = (eq.right * self.configuration.eq_level
            + fl.right * self.configuration.flange_level_right
            + taps[0] * self.configuration.tap_level_right[0]
            + taps[1] * self.configuration.tap_level_right[1]
            + taps[2] * self.configuration.tap_level_right[2]
            + taps[3] * self.configuration.tap_level_right[3])
            * self.configuration.mixer_headroom;
        self.mix_configured(left, right, cl, cr)
    }

    fn process_additional_graph(&mut self, left: f32, right: f32) -> StereoFrame {
        if matches!(
            self.configuration.kind,
            GlobalEffectKind::EqGatedReverbMixer | GlobalEffectKind::EqReverseReverbMixer
        ) {
            let eq = self.process_effect_lowpass(left, right);
            let field = self.process_finite_envelope_wet(eq.left, eq.right);
            let finite = if self.configuration.kind == GlobalEffectKind::EqGatedReverbMixer {
                self.configuration.gated_decay_ms
            } else {
                self.configuration.reverse_time_ms
            };
            let max_i = (self.additional_accent_buffer.len() - 1) as i32;
            let time = (((self.configuration.pre_delay_ms + finite + self.configuration.accent_delay_ms)
                * (self.processing_sample_rate / 1000.0)) as i32)
                .clamp(1, max_i) as usize;
            self.additional_accent_buffer[self.additional_accent_index] = (eq.left + eq.right) * 0.5;
            let accent = read_delay(&self.additional_accent_buffer, self.additional_accent_index, time);
            self.additional_accent_index =
                (self.additional_accent_index + 1) % self.additional_accent_buffer.len();
            let (lvl_l, lvl_r) = if self.configuration.kind == GlobalEffectKind::EqGatedReverbMixer {
                (self.configuration.gated_level_left, self.configuration.gated_level_right)
            } else {
                (self.configuration.reverse_level_left, self.configuration.reverse_level_right)
            };
            return StereoFrame {
                left: (eq.left * self.configuration.eq_level_left
                    + field.left * lvl_l
                    + accent * self.configuration.accent_level_left)
                    * self.configuration.mixer_headroom,
                right: (eq.right * self.configuration.eq_level_right
                    + field.right * lvl_r
                    + accent * self.configuration.accent_level_right)
                    * self.configuration.mixer_headroom,
            };
        }

        let eq = if self.configuration.kind == GlobalEffectKind::GraphicEQ {
            let mut l = left;
            let mut r = right;
            for i in 0..9 {
                l = self.graphic_left[i].process_f32(l);
                r = self.graphic_right[i].process_f32(r);
            }
            StereoFrame { left: l, right: r }
        } else {
            self.process_effect_parametric_eq(left, right)
        };
        let mut l = eq.left * self.configuration.eq_level + left * self.configuration.dry_level;
        let mut r = eq.right * self.configuration.eq_level + right * self.configuration.dry_level;
        if self.configuration.kind == GlobalEffectKind::ParametricEQDelayMixer {
            let input = if self.configuration.delay_uses_eq {
                (eq.left + eq.right) * 0.5
            } else {
                (left + right) * 0.5
            };
            let delayed = self.process_mono_feedback_delay(input * self.configuration.delay_input_eq);
            l += delayed * self.configuration.delay_level_left;
            r += delayed * self.configuration.delay_level_right;
            return StereoFrame {
                left: l * self.configuration.mixer_headroom,
                right: r * self.configuration.mixer_headroom,
            };
        }
        if self.configuration.kind == GlobalEffectKind::ParametricEQChorusMixer {
            let input = if self.configuration.chorus_uses_eq {
                eq
            } else {
                StereoFrame { left, right }
            };
            let ch = self.process_stereo_chorus_wet(input.left, input.right);
            l += ch.left * self.configuration.chorus_level_left;
            r += ch.right * self.configuration.chorus_level_right;
            return StereoFrame {
                left: l * self.configuration.mixer_headroom,
                right: r * self.configuration.mixer_headroom,
            };
        }
        StereoFrame { left: l, right: r }
    }
}
