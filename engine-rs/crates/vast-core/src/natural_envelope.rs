//! Recovered K2000 Natural envelope, amplitude projection, pitch/FineHz/portamento
//! laws, and voice flags18 policy (`NaturalEnvelope.swift`, `NaturalAmplitudeProjection.swift`,
//! `NaturalTimingClock.swift`, `NaturalReleaseBoundary.swift`).

use serde::{Deserialize, Serialize};

use crate::envelope_control::EnvelopeRateControl;
use crate::firmware_control::FirmwareControl;
use crate::fixed_point::VastSample;
use crate::owner_tables::{OriginalOwnerCommandTables, OwnerTable};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NaturalEnvelopeSegment {
    pub slope_raw: i32,
    pub slope_db_per_second: f32,
    pub time_ticks: i32,
}

pub struct NaturalAmplitudeProjection;

impl NaturalAmplitudeProjection {
    #[inline]
    pub fn binary_coefficient(command: u16) -> f64 {
        let signed = (command as i16) as i32;
        let exponent = signed >> 11;
        let mantissa = (command & 0x07ff) as i32;
        (exponent as f64).exp2() * ((2048 + mantissa) as f64) / 2048.0
    }

    #[inline]
    pub fn binary_coefficient_q23(command: u16) -> i32 {
        (Self::binary_coefficient(command) * ((1u32 << 23) as f64)).trunc() as i32
    }

    #[inline]
    pub fn envelope_gain(level: i32) -> f64 {
        Self::binary_coefficient(NaturalFirmwareTrajectory::amplitude_code(
            (level >> 16) as i16,
            0,
        ))
    }

    #[inline]
    pub fn envelope_gain_q23(level: i32) -> i32 {
        (Self::envelope_gain(level) * ((1u32 << 23) as f64)).trunc() as i32
    }

    #[inline]
    pub fn combined_gain(level: i32, authored_gain: i32) -> f64 {
        Self::binary_coefficient(NaturalFirmwareTrajectory::amplitude_code(
            (level >> 16) as i16,
            authored_gain,
        ))
    }

    #[inline]
    pub fn combined_gain_q23(level: i32, authored_gain: i32) -> i32 {
        (Self::combined_gain(level, authored_gain) * ((1u32 << 23) as f64)).trunc() as i32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NaturalTimingClock {
    remainder: i32,
    pub sample_rate: i32,
}

impl Default for NaturalTimingClock {
    fn default() -> Self {
        Self::new(44_100)
    }
}

impl NaturalTimingClock {
    pub const UPDATES_PER_SECOND: i32 = 50;
    pub const DURATION_UNITS_PER_UPDATE: u32 = 1920;
    pub const DURATION_FRACTION_DIVISOR: f64 = 65536.0;

    pub fn new(sample_rate: i32) -> Self {
        assert!(sample_rate >= Self::UPDATES_PER_SECOND);
        Self {
            remainder: 0,
            sample_rate,
        }
    }

    #[inline]
    pub fn remainder(&self) -> i32 {
        self.remainder
    }

    #[inline]
    pub fn advance_frame(&mut self) -> bool {
        self.remainder += Self::UPDATES_PER_SECOND;
        if self.remainder < self.sample_rate {
            return false;
        }
        self.remainder -= self.sample_rate;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaturalReleaseBoundary {
    Active,
    CommandZero,
    CpuComplete,
}

impl NaturalReleaseBoundary {
    pub fn from_trajectory(trajectory: &NaturalFirmwareTrajectory) -> Self {
        if trajectory.mode == NaturalTrajectoryMode::Finished {
            Self::CpuComplete
        } else if trajectory.output_word == 0 {
            Self::CommandZero
        } else {
            Self::Active
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NaturalReleaseRetirement {
    counter: i16,
    slot_available: bool,
    remainder: i32,
    pub sample_rate: i32,
}

impl NaturalReleaseRetirement {
    pub const VISITS_PER_SECOND: i32 = 500;

    pub fn new(initial_counter: i16, sample_rate: i32) -> Self {
        assert!(sample_rate >= Self::VISITS_PER_SECOND);
        Self {
            counter: initial_counter,
            slot_available: false,
            remainder: 0,
            sample_rate,
        }
    }

    pub fn counter(&self) -> i16 {
        self.counter
    }

    pub fn slot_available(&self) -> bool {
        self.slot_available
    }

    /// Original 3EE8: ADDQ.W 1 then signed CMPI.W 10/BLE; freeing resets counter.
    pub fn visit(&mut self) {
        if self.slot_available {
            return;
        }
        self.counter = self.counter.wrapping_add(1);
        if self.counter > 10 {
            self.counter = 0;
            self.slot_available = true;
        }
    }

    pub fn advance_frame(&mut self) {
        if self.slot_available {
            return;
        }
        self.remainder += Self::VISITS_PER_SECOND;
        if self.remainder >= self.sample_rate {
            self.remainder -= self.sample_rate;
            self.visit();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaturalTrajectoryMode {
    Timed,
    TimedRelease,
    Sustain,
    Idle,
    Release,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaturalEnvelopeSelection {
    Primary,
    Alternate,
    BuiltIn,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NaturalFirmwareTrajectory {
    pub segments: Vec<NaturalEnvelopeSegment>,
    pub coefficient: u16,
    pub mode: NaturalTrajectoryMode,
    pub level: i32,
    pub output_word: u16,
    pub duration: u32,
    pub next_record: usize,
    pub raw_slope: i16,
    pub slope_word: i32,
    pub release_slope: i32,
    release_slope_written: bool,
    retained_release_slope_high_word: Option<u16>,
    pub decay_cents: i32,
    pub release_cents: i32,
    active_record: usize,
    hold_clear_mask: u8,
    loop_state_reached: bool,
}

impl NaturalFirmwareTrajectory {
    pub const FLOOR: i32 = -19200 * 65536;
    pub const CEILING: i32 = 4800 * 65536;

    pub const BUILT_IN_SEGMENTS: [NaturalEnvelopeSegment; 2] = [
        NaturalEnvelopeSegment {
            slope_raw: 0,
            slope_db_per_second: 0.0,
            time_ticks: 0,
        },
        NaturalEnvelopeSegment {
            slope_raw: -32767,
            slope_db_per_second: -8191.75,
            time_ticks: 0,
        },
    ];

    pub fn new(
        segments: Vec<NaturalEnvelopeSegment>,
        coefficient: u16,
        decay_cents: i32,
        release_cents: i32,
        retained_release_slope_high_word: Option<u16>,
    ) -> Option<Self> {
        if segments.len() < 2 {
            return None;
        }
        if !segments.iter().all(|s| {
            i16::try_from(s.slope_raw).is_ok() && (0..=65535).contains(&s.time_ticks)
        }) {
            return None;
        }
        let sustain = segments.iter().position(|s| s.time_ticks == 0)?;
        if sustain + 1 >= segments.len() {
            return None;
        }
        let mut traj = Self {
            segments,
            coefficient,
            mode: NaturalTrajectoryMode::Idle,
            level: 0,
            output_word: 1,
            duration: 0,
            next_record: 0,
            raw_slope: 0,
            slope_word: 0,
            release_slope: 0,
            release_slope_written: false,
            retained_release_slope_high_word,
            decay_cents,
            release_cents,
            active_record: 0,
            hold_clear_mask: 0,
            loop_state_reached: false,
        };
        let first = traj.segments[0];
        if first.time_ticks == 0 {
            traj.enter_sustain();
        } else {
            traj.raw_slope = first.slope_raw as i16;
            traj.slope_word = (traj.raw_slope as i32) << 16;
            if traj.raw_slope > 0 {
                traj.level = Self::FLOOR;
                traj.output_word = 0;
            }
            traj.duration = (first.time_ticks as u32) << 16;
            traj.next_record = 1;
            traj.mode = NaturalTrajectoryMode::Timed;
            traj.step();
        }
        Some(traj)
    }

    pub fn release_slope_written(&self) -> bool {
        self.release_slope_written
    }

    pub fn source120_low_word(&self) -> Option<u16> {
        if self.release_slope_written {
            Some(((self.release_slope as u32) >> 16) as u16)
        } else {
            self.retained_release_slope_high_word
        }
    }

    pub fn active_record(&self) -> usize {
        self.active_record
    }

    pub fn hold_clear_mask(&self) -> u8 {
        self.hold_clear_mask
    }

    pub fn loop_state_reached(&self) -> bool {
        self.loop_state_reached
    }

    pub fn note_off(&mut self) {
        if self.mode == NaturalTrajectoryMode::Finished {
            return;
        }
        match self.mode {
            NaturalTrajectoryMode::Timed => {
                while self.next_record < self.segments.len()
                    && self.segments[self.next_record].time_ticks != 0
                {
                    self.next_record += 1;
                }
                if self.next_record + 1 >= self.segments.len() {
                    return;
                }
                self.release_slope = NaturalEnvelope::scaled_slope_word(
                    self.segments[self.next_record + 1].slope_raw as i16,
                    self.release_cents,
                );
                self.release_slope_written = true;
                self.mode = NaturalTrajectoryMode::TimedRelease;
                self.step();
            }
            NaturalTrajectoryMode::Sustain | NaturalTrajectoryMode::Idle => {
                self.enter_release();
            }
            NaturalTrajectoryMode::TimedRelease | NaturalTrajectoryMode::Release => {
                self.step();
            }
            NaturalTrajectoryMode::Finished => {}
        }
    }

    pub fn resume(&mut self) {
        if self.mode == NaturalTrajectoryMode::TimedRelease {
            self.mode = NaturalTrajectoryMode::Timed;
            self.step();
        } else if self.mode == NaturalTrajectoryMode::Release {
            self.loop_state_reached = true;
            self.active_record = self.next_record;
            let raw = self.segments[self.next_record].slope_raw as i16;
            if raw < 0 {
                self.slope_word = NaturalEnvelope::scaled_slope_word(raw, self.decay_cents);
                self.mode = if self.slope_word < 0 {
                    NaturalTrajectoryMode::Sustain
                } else {
                    NaturalTrajectoryMode::Idle
                };
            } else {
                self.mode = NaturalTrajectoryMode::Idle;
            }
        }
    }

    pub fn step(&mut self) {
        match self.mode {
            NaturalTrajectoryMode::Timed | NaturalTrajectoryMode::TimedRelease => {
                let decrement =
                    (self.coefficient as u32) * NaturalTimingClock::DURATION_UNITS_PER_UPDATE;
                let expired = self.duration <= decrement;
                self.duration = self.duration.wrapping_sub(decrement);
                if expired {
                    if self.mode == NaturalTrajectoryMode::Timed {
                        self.hold_clear_mask |= 16;
                    }
                    let record = self.segments[self.next_record];
                    if record.time_ticks == 0 {
                        if self.mode == NaturalTrajectoryMode::Timed {
                            self.hold_clear_mask |= 48;
                        }
                        if self.mode == NaturalTrajectoryMode::TimedRelease {
                            self.enter_release();
                        } else {
                            self.enter_sustain();
                        }
                        return;
                    }
                    self.active_record = self.next_record;
                    self.next_record += 1;
                    let hi = ((self.duration >> 16).wrapping_add(record.time_ticks as u32)) as u16;
                    self.duration = ((hi as u32) << 16) | (self.duration & 65535);
                    self.raw_slope = record.slope_raw as i16;
                    self.slope_word = (self.raw_slope as i32) << 16;
                }
                let increment = if self.raw_slope < 0 {
                    ((self.raw_slope as i32 + 1) as i64) * (self.coefficient as i64)
                } else {
                    (self.raw_slope as i64) * (self.coefficient as i64)
                };
                self.level = ((self.level as i64) + increment)
                    .clamp(Self::FLOOR as i64, Self::CEILING as i64) as i32;
                if self.mode == NaturalTrajectoryMode::TimedRelease {
                    self.add_release();
                } else {
                    self.update_output();
                }
            }
            NaturalTrajectoryMode::Sustain => {
                let sw = self.slope_word;
                self.add_and_terminate(sw);
            }
            NaturalTrajectoryMode::Release => {
                self.add_release();
            }
            NaturalTrajectoryMode::Idle | NaturalTrajectoryMode::Finished => {}
        }
    }

    fn enter_sustain(&mut self) {
        self.loop_state_reached = true;
        self.hold_clear_mask |= 48;
        self.active_record = self.next_record;
        self.slope_word = NaturalEnvelope::scaled_slope_word(
            self.segments[self.next_record].slope_raw as i16,
            self.decay_cents,
        );
        if self.slope_word < 0 {
            self.mode = NaturalTrajectoryMode::Sustain;
            let sw = self.slope_word;
            self.add_and_terminate(sw);
        } else {
            self.mode = NaturalTrajectoryMode::Idle;
        }
    }

    fn enter_release(&mut self) {
        self.active_record = self.next_record + 1;
        self.release_slope = NaturalEnvelope::scaled_slope_word(
            self.segments[self.next_record + 1].slope_raw as i16,
            self.release_cents,
        );
        self.release_slope_written = true;
        self.mode = NaturalTrajectoryMode::Release;
    }

    fn add_release(&mut self) {
        let rs = self.release_slope;
        self.add_and_terminate(rs);
    }

    fn add_and_terminate(&mut self, increment: i32) {
        let sum = (self.level as i64) + (increment as i64);
        if sum < Self::FLOOR as i64 || sum > i32::MAX as i64 || sum < i32::MIN as i64 {
            self.mode = NaturalTrajectoryMode::Finished;
            self.level = Self::FLOOR;
            self.output_word = 0;
        } else {
            self.level = sum as i32;
            self.update_output();
        }
    }

    fn update_output(&mut self) {
        self.output_word = Self::level_word(self.level);
    }

    pub const fn selection(
        playback_mode: i32,
        soundfile_flags: u8,
        source_word: i16,
        natural: bool,
    ) -> NaturalEnvelopeSelection {
        let mode = playback_mode & 6;
        if mode != 6 && (mode != 0 || (soundfile_flags & 3) == 1) {
            return NaturalEnvelopeSelection::BuiltIn;
        }
        let alternate = (source_word >= 16384) != ((soundfile_flags & 8) != 0);
        if natural && alternate {
            NaturalEnvelopeSelection::Alternate
        } else {
            NaturalEnvelopeSelection::Primary
        }
    }

    #[inline]
    pub const fn level_word(level: i32) -> u16 {
        let shifted = (level >> 16) + 16383;
        if shifted < 0 {
            0
        } else {
            (shifted as u16).wrapping_mul(2)
        }
    }

    #[inline]
    pub fn pitch_coefficient(
        base: i32,
        fixed: i16,
        source1: i16,
        scale1: i16,
        depth_source: i16,
        depth_scale: i16,
        minimum: i16,
        source2: i16,
    ) -> u16 {
        let first = FirmwareControl::modulation(source1, scale1);
        let depth = FirmwareControl::modulation(depth_source, depth_scale).wrapping_add(minimum);
        let second = FirmwareControl::modulation(source2, depth);
        let cents = base
            .wrapping_add(first as i32)
            .wrapping_add(second as i32)
            .wrapping_add(fixed as i32);
        EnvelopeRateControl::stage_coefficient(cents.clamp(-14400, -1))
    }

    #[inline]
    pub fn amplitude_code(level: i16, authored_gain: i32) -> u16 {
        let units = ((authored_gain as i64) + (level as i64)).clamp(-19200, 4800) as i32;
        let exponent = ((units as f64) / 1200.0).floor() as i32;
        let remainder = units - exponent * 1200;
        let mantissa = ((((remainder as f64) / 1200.0).exp2() - 1.0) * 2048.0).floor() as i32;
        (exponent * 2048 + mantissa) as u16
    }

    #[inline]
    pub const fn ticks_per_host_callback(&self) -> u32 {
        (self.coefficient as u32) * NaturalTimingClock::DURATION_UNITS_PER_UPDATE
    }
}

#[derive(Debug, Clone)]
pub struct NaturalEnvelope {
    pub segments: Vec<NaturalEnvelopeSegment>,
    pub segment_index: usize,
    pub elapsed_ticks: f64,
    pub level_db: f64,
    pub released: bool,
    pub finished: bool,
    pub firmware_trajectory: Option<NaturalFirmwareTrajectory>,
    pub original_cpu_trajectory: Option<NaturalFirmwareTrajectory>,
    pub original_release_callback_invoked: bool,
    original_cpu_provider_consumed_tick: bool,
    original_cpu_frozen_callback: bool,
    host_clock: NaturalTimingClock,
    legacy_loop_state_reached: bool,
}

impl NaturalEnvelope {
    pub const TIMING_CLOCK: f64 = 96_000.0;

    pub fn new(segments: Vec<NaturalEnvelopeSegment>) -> Self {
        let legacy_loop_state_reached = segments.first().map(|s| s.time_ticks == 0).unwrap_or(false);
        Self {
            segments,
            segment_index: 0,
            elapsed_ticks: 0.0,
            level_db: 0.0,
            released: false,
            finished: false,
            firmware_trajectory: None,
            original_cpu_trajectory: None,
            original_release_callback_invoked: true,
            original_cpu_provider_consumed_tick: false,
            original_cpu_frozen_callback: false,
            host_clock: NaturalTimingClock::default(),
            legacy_loop_state_reached,
        }
    }

    pub fn loop_state_reached(&self) -> bool {
        self.original_cpu_trajectory
            .as_ref()
            .or(self.firmware_trajectory.as_ref())
            .map(|t| t.loop_state_reached())
            .unwrap_or(self.legacy_loop_state_reached)
    }

    pub fn configure_firmware_host(
        &mut self,
        coefficient: u16,
        decay_cents: i32,
        release_cents: i32,
        retained_release_slope_high_word: Option<u16>,
        original_inputs_qualified: bool,
    ) -> bool {
        let Some(state) = NaturalFirmwareTrajectory::new(
            self.segments.clone(),
            coefficient,
            decay_cents,
            release_cents,
            retained_release_slope_high_word,
        ) else {
            return false;
        };
        self.segment_index = state.active_record();
        self.finished = state.mode == NaturalTrajectoryMode::Finished;
        self.original_cpu_trajectory = if original_inputs_qualified {
            Some(state.clone())
        } else {
            None
        };
        self.firmware_trajectory = Some(state);
        self.original_release_callback_invoked = true;
        self.original_cpu_provider_consumed_tick = false;
        self.original_cpu_frozen_callback = false;
        self.host_clock = NaturalTimingClock::default();
        let _ = self.current_gain();
        true
    }

    pub fn invalidate_firmware_host(&mut self) {
        self.firmware_trajectory = None;
        self.original_cpu_trajectory = None;
        self.original_cpu_provider_consumed_tick = false;
        self.original_cpu_frozen_callback = false;
        self.host_clock = NaturalTimingClock::default();
    }

    pub fn invalidate_original_cpu_qualification(&mut self) {
        self.original_cpu_trajectory = None;
        self.original_cpu_provider_consumed_tick = false;
        self.original_cpu_frozen_callback = false;
    }

    pub fn update_firmware_coefficient(&mut self, coefficient: u16) {
        if let Some(t) = self.firmware_trajectory.as_mut() {
            t.coefficient = coefficient;
        }
        if let Some(t) = self.original_cpu_trajectory.as_mut() {
            t.coefficient = coefficient;
        }
    }

    pub fn advance_original_cpu_while_host_frozen(&mut self, decay_rate: f32, release_rate: f32) {
        let Some(mut state) = self.original_cpu_trajectory.take() else {
            return;
        };
        state.decay_cents = Self::firmware_control_cents(decay_rate);
        state.release_cents = Self::firmware_control_cents(release_rate);
        if self.original_cpu_provider_consumed_tick {
            self.original_cpu_provider_consumed_tick = false;
        } else if matches!(
            state.mode,
            NaturalTrajectoryMode::Timed | NaturalTrajectoryMode::TimedRelease
        ) {
            let was_timed = state.mode == NaturalTrajectoryMode::Timed;
            state.step();
            if was_timed
                && matches!(
                    state.mode,
                    NaturalTrajectoryMode::Sustain | NaturalTrajectoryMode::Idle
                )
            {
                self.original_cpu_frozen_callback = true;
            }
        } else if state.mode != NaturalTrajectoryMode::Finished {
            self.original_cpu_frozen_callback = true;
        }
        self.original_cpu_trajectory = Some(state);
        self.synchronize_provider_trajectory();
    }

    pub fn invoke_original_release_provider(&mut self) {
        let Some(mut state) = self.original_cpu_trajectory.take() else {
            return;
        };
        self.original_release_callback_invoked = true;
        if !(self.original_cpu_frozen_callback
            || matches!(
                state.mode,
                NaturalTrajectoryMode::Timed
                    | NaturalTrajectoryMode::Sustain
                    | NaturalTrajectoryMode::Idle
            ))
        {
            self.original_cpu_trajectory = Some(state);
            return;
        }
        self.original_cpu_frozen_callback = false;
        state.note_off();
        self.original_cpu_trajectory = Some(state);
        self.original_cpu_provider_consumed_tick = true;
        self.synchronize_provider_trajectory();
    }

    pub fn invoke_original_resume_provider(&mut self) {
        let Some(mut state) = self.original_cpu_trajectory.take() else {
            return;
        };
        if self.original_cpu_frozen_callback {
            self.original_cpu_frozen_callback = false;
            state.step();
        } else {
            if !matches!(
                state.mode,
                NaturalTrajectoryMode::TimedRelease | NaturalTrajectoryMode::Release
            ) {
                self.original_cpu_trajectory = Some(state);
                return;
            }
            state.resume();
        }
        self.original_cpu_trajectory = Some(state);
        self.original_cpu_provider_consumed_tick = true;
        self.synchronize_provider_trajectory();
    }

    pub fn advance_original_cpu_provider_tick(&mut self) {
        if self.original_cpu_provider_consumed_tick {
            self.original_cpu_provider_consumed_tick = false;
        } else if let Some(t) = self.original_cpu_trajectory.as_mut() {
            t.step();
        }
        self.synchronize_provider_trajectory();
    }

    fn synchronize_provider_trajectory(&mut self) {
        if let Some(state) = self.original_cpu_trajectory.clone() {
            self.segment_index = state.active_record();
            self.finished = NaturalReleaseBoundary::from_trajectory(&state)
                == NaturalReleaseBoundary::CpuComplete;
            self.firmware_trajectory = Some(state);
        }
    }

    #[inline]
    pub fn firmware_control_cents(rate: f32) -> i32 {
        if rate.is_finite() && rate > 0.0 {
            (1200.0 * (rate as f64).log2()).round() as i32
        } else {
            0
        }
    }

    pub fn update_firmware_rates(&mut self, decay_rate: f32, release_rate: f32) {
        let dc = Self::firmware_control_cents(decay_rate);
        let rc = Self::firmware_control_cents(release_rate);
        if let Some(t) = self.firmware_trajectory.as_mut() {
            t.decay_cents = dc;
            t.release_cents = rc;
        }
        if let Some(t) = self.original_cpu_trajectory.as_mut() {
            t.decay_cents = dc;
            t.release_cents = rc;
        }
    }

    pub fn release(&mut self, original_callback_invoked: bool) {
        if self.segments.is_empty() {
            return;
        }
        self.released = true;
        self.original_release_callback_invoked = original_callback_invoked;
        if self.original_cpu_trajectory.is_some() {
            if original_callback_invoked {
                if let Some(t) = self.original_cpu_trajectory.as_mut() {
                    t.note_off();
                }
                self.synchronize_provider_trajectory();
            }
            return;
        }
        if let Some(state) = self.firmware_trajectory.as_mut() {
            state.note_off();
            self.segment_index = state.active_record();
            self.finished = state.mode == NaturalTrajectoryMode::Finished;
            return;
        }
        self.segment_index = self.segments.len() - 1;
        self.elapsed_ticks = 0.0;
    }

    pub fn next_sample(
        &mut self,
        decay_rate: f32,
        release_rate: f32,
        control_tick: Option<bool>,
        advance_original_cpu: bool,
    ) -> VastSample {
        if self.finished || self.segments.len() < 2 {
            return VastSample::ZERO;
        }
        if let Some(mut state) = self.firmware_trajectory.take() {
            state.decay_cents = Self::firmware_control_cents(decay_rate);
            state.release_cents = Self::firmware_control_cents(release_rate);
            let step_now = control_tick.unwrap_or_else(|| self.host_clock.advance_frame());
            if advance_original_cpu {
                if let Some(t) = self.original_cpu_trajectory.as_mut() {
                    t.decay_cents = state.decay_cents;
                    t.release_cents = state.release_cents;
                }
            }
            if self.original_cpu_trajectory.is_some() {
                if step_now && advance_original_cpu {
                    self.advance_original_cpu_provider_tick();
                }
                state = self.original_cpu_trajectory.clone().unwrap();
            } else if step_now {
                state.step();
            }
            self.segment_index = state.active_record();
            let is_done = state.mode == NaturalTrajectoryMode::Finished;
            self.firmware_trajectory = Some(state);
            if is_done {
                self.finished = true;
                return VastSample::ZERO;
            }
            return self.current_gain();
        }
        let segment = self.segments[self.segment_index];
        if !self.released && segment.time_ticks == 0 {
            self.legacy_loop_state_reached = true;
        }
        let mut rate = if self.released {
            release_rate
        } else if self.segment_index == self.segments.len() - 2 {
            decay_rate
        } else {
            1.0
        };
        if (self.released || self.segment_index == self.segments.len() - 2)
            && rate.is_finite()
            && rate > 0.0
        {
            if let Ok(raw16) = i16::try_from(segment.slope_raw) {
                let cents = (1200.0 * (rate as f64).log2()).round() as i32;
                let neutral = Self::scaled_slope_word(raw16, 0);
                if neutral != 0 {
                    rate = (Self::scaled_slope_word(raw16, cents) as f64 / neutral as f64) as f32;
                }
            }
        }
        let modeled_slope = (segment.slope_db_per_second * rate) as f64;
        self.level_db = (self.level_db + modeled_slope / 44_100.0).min(0.0);
        if self.firmware_trajectory.is_none() && !self.released && segment.time_ticks > 0 {
            self.elapsed_ticks += Self::TIMING_CLOCK / 44_100.0;
            if self.elapsed_ticks >= segment.time_ticks as f64
                && self.segment_index < self.segments.len() - 2
            {
                self.elapsed_ticks -= segment.time_ticks as f64;
                self.segment_index += 1;
            }
        }
        if self.firmware_trajectory.is_none() && self.level_db <= -144.0 {
            self.finished = true;
            return VastSample::ZERO;
        }
        VastSample::from_f32((10.0f64.powf(self.level_db / 20.0)) as f32)
    }

    pub fn current_gain(&mut self) -> VastSample {
        if self.finished {
            return VastSample::ZERO;
        }
        let Some(state) = self.firmware_trajectory.as_ref() else {
            return VastSample::from_f32((10.0f64.powf(self.level_db / 20.0)) as f32);
        };
        let gain = NaturalAmplitudeProjection::envelope_gain(state.level);
        self.level_db = 20.0 * gain.log10();
        VastSample::new(NaturalAmplitudeProjection::envelope_gain_q23(state.level))
    }

    /// Original Natural sustain/release slope conversion, Calvin A07C4/A081E.
    #[inline]
    pub fn scaled_slope_word(raw: i16, control_cents: i32) -> i32 {
        let cents = control_cents.clamp(-6955, 6807);
        let coefficient = EnvelopeRateControl::stage_coefficient(cents - 7200) as i64;
        let unshifted = if raw >= 0 {
            (raw as i64) * coefficient
        } else {
            -((( -(raw as i32) - 1) as i64) * coefficient) - 1
        };
        (unshifted * 64).clamp(i32::MIN as i64, i32::MAX as i64) as i32
    }
}

/// Original Calvin A089A compiler and A0A50 initializer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NaturalFirmwarePitchParameters {
    pub keymap_coarse: i16,
    pub keymap_key: i16,
    pub keymap_velocity: i16,
    pub pitch_coarse: i16,
    pub pitch_key: i16,
    pub pitch_velocity: i16,
    pub shape: i16,
    pub source1: usize,
    pub depth_source: usize,
    pub source2: usize,
    pub scale1: i16,
    pub depth_scale: i16,
    pub minimum: i16,
}

impl NaturalFirmwarePitchParameters {
    pub fn from_raw_calvin(raw: &[u8]) -> Option<Self> {
        if raw.len() != 32 || raw[0] != 0x40 || raw[1] != 0x7f {
            return None;
        }
        let signed = |idx: usize| (raw[idx] as i8) as i32;
        let minimum = Self::CENT_TABLE[raw[25] as usize];
        Some(Self {
            keymap_coarse: (signed(2) * 100 + signed(3)) as i16,
            keymap_key: Self::KEY_TABLE[raw[4] as usize],
            keymap_velocity: Self::CENT_TABLE[raw[5] as usize],
            pitch_coarse: (signed(18) * 100 + signed(19)) as i16,
            pitch_key: Self::KEY_TABLE[raw[20] as usize],
            pitch_velocity: Self::CENT_TABLE[raw[21] as usize],
            shape: Self::SHAPE_TABLE[raw[31] as usize],
            source1: raw[22] as usize,
            depth_source: raw[24] as usize,
            source2: raw[27] as usize,
            scale1: Self::CENT_TABLE[raw[23] as usize],
            depth_scale: Self::CENT_TABLE[raw[26] as usize].wrapping_sub(minimum),
            minimum,
        })
    }

    #[inline]
    fn stage(
        coarse: i16,
        key: i16,
        velocity: i16,
        note_word: i16,
        velocity_word: i16,
    ) -> i32 {
        let key_word = note_word.wrapping_sub(15360);
        let bipolar = (((velocity_word as i32) - 16384) * 2) as i16;
        (coarse as i32)
            + (((key_word as i32) * (key as i32)) >> 8)
            + (FirmwareControl::modulation(bipolar, velocity) as i32)
    }

    pub fn selection_cents_note(&self, note: i32, velocity_word: i16, voice40: i16) -> i32 {
        self.selection_cents((note * 256) as i16, velocity_word, voice40)
    }

    pub fn selection_cents(&self, note_word: i16, velocity_word: i16, voice40: i16) -> i32 {
        Self::stage(
            self.keymap_coarse,
            self.keymap_key,
            self.keymap_velocity,
            note_word,
            velocity_word,
        ) + 4800
            + (voice40 as i32)
    }

    pub fn pretrim_cents(
        &self,
        note_word: i16,
        velocity_word: i16,
        voice40: i16,
        keymap_tuning: i16,
        keymap_absolute: Option<i16>,
    ) -> i32 {
        let selected = keymap_absolute.map(|v| v as i32).unwrap_or_else(|| {
            self.selection_cents(note_word, velocity_word, voice40) + (keymap_tuning as i32)
        });
        selected
            + Self::stage(
                self.pitch_coarse,
                self.pitch_key,
                self.pitch_velocity,
                note_word,
                velocity_word,
            )
    }

    pub fn fine_hz_correction_cents(
        &self,
        note_word: i16,
        velocity_word: i16,
        voice40: i16,
        keymap_tuning: i16,
        keymap_absolute: Option<i16>,
    ) -> i32 {
        OriginalFineHzCorrection::cents(
            self.shape,
            self.pretrim_cents(
                note_word,
                velocity_word,
                voice40,
                keymap_tuning,
                keymap_absolute,
            ),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn initial_cents(
        &self,
        note_word: i16,
        velocity_word: i16,
        voice40: i16,
        header_max_pitch: i16,
        master: i16,
        intonation: i16,
        keymap_tuning: i16,
        keymap_absolute: Option<i16>,
    ) -> i32 {
        let cents = self.pretrim_cents(
            note_word,
            velocity_word,
            voice40,
            keymap_tuning,
            keymap_absolute,
        );
        cents
            + OriginalFineHzCorrection::cents(self.shape, cents)
            - (header_max_pitch as i32)
            + (master as i32)
            + (intonation as i32)
    }

    pub fn coefficient(
        &self,
        initial_cents: i32,
        voice84: i16,
        source1_word: i16,
        depth_source_word: i16,
        source2_word: i16,
    ) -> u16 {
        NaturalFirmwareTrajectory::pitch_coefficient(
            initial_cents,
            voice84,
            source1_word,
            self.scale1,
            depth_source_word,
            self.depth_scale,
            self.minimum,
            source2_word,
        )
    }

    pub const KEY_TABLE: [i16; 256] = [
        0,5,10,15,20,25,30,35,40,42,44,46,48,50,52,54,56,58,60,62,64,66,68,70,72,74,76,78,80,82,84,86,
        88,90,91,92,93,94,95,96,97,98,99,100,101,102,103,104,105,106,107,108,109,110,112,114,116,118,120,122,124,126,128,130,
        132,134,136,138,140,142,144,146,148,150,152,154,156,158,160,165,170,175,180,185,190,195,200,220,240,260,280,300,320,340,360,380,
        400,450,500,550,600,650,700,750,800,850,900,950,1000,1050,1100,1150,1200,1300,1400,1500,1600,1800,2000,2200,2400,2400,2400,2400,2400,2400,2400,2400,
        -2400,-2400,-2400,-2400,-2400,-2400,-2400,-2400,-2400,-2200,-2000,-1800,-1600,-1500,-1400,-1300,-1200,-1150,-1100,-1050,-1000,-950,-900,-850,-800,-750,-700,-650,-600,-550,-500,-450,
        -400,-380,-360,-340,-320,-300,-280,-260,-240,-220,-200,-195,-190,-185,-180,-175,-170,-165,-160,-158,-156,-154,-152,-150,-148,-146,-144,-142,-140,-138,-136,-134,
        -132,-130,-128,-126,-124,-122,-120,-118,-116,-114,-112,-110,-109,-108,-107,-106,-105,-104,-103,-102,-101,-100,-99,-98,-97,-96,-95,-94,-93,-92,-91,-90,
        -88,-86,-84,-82,-80,-78,-76,-74,-72,-70,-68,-66,-64,-62,-60,-58,-56,-54,-52,-50,-48,-46,-44,-42,-40,-35,-30,-25,-20,-15,-10,-5,
    ];

    pub const CENT_TABLE: [i16; 256] = [
        0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,22,24,26,28,30,32,34,36,38,40,42,
        44,46,48,50,55,60,65,70,75,80,85,90,95,100,110,120,130,140,150,160,170,180,190,200,220,240,260,280,300,320,340,360,
        380,400,450,500,550,600,650,700,750,800,850,900,950,1000,1100,1200,1300,1400,1500,1600,1700,1800,1900,2000,2100,2200,2300,2400,2500,2600,2700,2800,
        2900,3000,3100,3200,3300,3400,3500,3600,3700,3800,3900,4000,4100,4200,4300,4400,4500,4600,4700,4800,4900,5000,5300,5500,6000,6500,6700,7200,7200,7200,7200,7200,
        -7200,-7200,-7200,-7200,-7200,-7200,-6700,-6500,-6000,-5500,-5300,-5000,-4900,-4800,-4700,-4600,-4500,-4400,-4300,-4200,-4100,-4000,-3900,-3800,-3700,-3600,-3500,-3400,-3300,-3200,-3100,-3000,
        -2900,-2800,-2700,-2600,-2500,-2400,-2300,-2200,-2100,-2000,-1900,-1800,-1700,-1600,-1500,-1400,-1300,-1200,-1100,-1000,-950,-900,-850,-800,-750,-700,-650,-600,-550,-500,-450,-400,
        -380,-360,-340,-320,-300,-280,-260,-240,-220,-200,-190,-180,-170,-160,-150,-140,-130,-120,-110,-100,-95,-90,-85,-80,-75,-70,-65,-60,-55,-50,-48,-46,
        -44,-42,-40,-38,-36,-34,-32,-30,-28,-26,-24,-22,-20,-19,-18,-17,-16,-15,-14,-13,-12,-11,-10,-9,-8,-7,-6,-5,-4,-3,-2,-1,
    ];

    pub const SHAPE_TABLE: [i16; 256] = [
        -27021,-7089,-5889,-5187,-4689,-4303,-3987,-3720,-3489,-3285,-3103,-2938,-2787,-2649,-2520,-2401,
        -2289,-2184,-2085,-1992,-1903,-1819,-1738,-1661,-1587,-1517,-1449,-1383,-1320,-1260,-1201,-1144,
        -1089,-1036,-984,-934,-885,-838,-792,-747,-703,-660,-619,-578,-538,-499,-461,-424,
        -387,-352,-317,-282,-249,-216,-183,-152,-120,-90,-60,-30,-1,-1,-1,-1,
        -1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,
        -1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,
        -1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,
        -1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,-1,
        1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,
        1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,
        1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,
        1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,
        1,1,1,1,1,30,60,90,120,152,183,216,249,282,317,352,
        387,424,461,499,538,578,619,660,703,747,792,838,885,934,984,1036,
        1089,1144,1201,1260,1320,1383,1449,1517,1587,1661,1738,1819,1903,1992,2085,2184,
        2289,2401,2520,2649,2787,2938,3103,3285,3489,3720,3987,4303,4689,5187,5889,7089,
    ];
}

pub struct OriginalFineHzCorrection;

impl OriginalFineHzCorrection {
    #[inline]
    pub fn cents(shape: i16, pitch: i32) -> i32 {
        let z = if shape < 0 { shape as i32 } else { -(shape as i32) };
        let index = z.wrapping_sub(pitch).clamp(-14768, -4800);
        let l = OriginalOwnerCommandTables::shared()
            .unsigned8(OwnerTable::OscillatorCorrection, index) as i32;
        if shape < 0 { l } else { -l }
    }
}

pub struct NaturalFirmwarePortamento;

impl NaturalFirmwarePortamento {
    pub const STEP_TABLE: [i16; 128] = [
        5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,
        22,23,24,25,26,27,29,31,33,36,38,41,44,46,49,51,
        56,61,67,72,77,82,87,92,97,102,108,113,118,123,128,133,
        143,154,164,174,184,195,205,215,225,235,245,255,270,286,306,332,
        357,383,409,434,460,485,511,562,613,664,716,767,818,869,921,972,
        1023,1074,1125,1177,1228,1279,1330,1432,1534,1636,1739,1841,1943,2045,2147,2250,
        2352,2454,2556,2710,2863,3068,3324,3580,3836,4092,4348,4604,4860,5116,5628,6140,
        6652,7164,7676,8188,8700,9212,9724,10236,10748,11260,11772,12284,12796,13308,14332,15356,
    ];

    pub fn step(current: i16, target: i16, rate_raw: u8, enable_word: i16) -> i16 {
        if current == target {
            return current;
        }
        if enable_word < 16384 {
            return target;
        }
        let rate = ((rate_raw as i8) as i32).max(0) as usize;
        let amount = Self::STEP_TABLE[rate] as i32;
        let candidate = (current as i32) + if current < target { amount } else { -amount };
        if candidate < i16::MIN as i32 || candidate > i16::MAX as i32 {
            return target;
        }
        if current < target {
            candidate.min(target as i32) as i16
        } else {
            candidate.max(target as i32) as i16
        }
    }

    pub const fn note_start_word(
        current: i16,
        target: i16,
        enable_word: i16,
        attack_portamento: bool,
        legato: bool,
        prior_key_held: bool,
        reuses_active_voice: bool,
    ) -> i16 {
        if reuses_active_voice {
            return current;
        }
        if enable_word >= 16384 {
            if attack_portamento || prior_key_held {
                current
            } else {
                target
            }
        } else if legato && prior_key_held {
            current
        } else {
            target
        }
    }

    pub fn clamp_to_mono_range(current: i16, minimum: i16, maximum: i16) -> Option<i16> {
        if current < 0 || minimum < 0 || maximum < minimum || maximum > 32512 {
            return None;
        }
        let mut word = current as i32;
        let lower = minimum as i32;
        let upper = maximum as i32;
        if word < lower {
            if upper - lower < 3072 {
                return Some(minimum);
            }
            while word < lower {
                word += 3072;
            }
        } else if word > upper {
            if upper - lower < 3072 {
                return Some(maximum);
            }
            while word > upper {
                word -= 3072;
            }
        }
        Some(word as i16)
    }

    #[inline]
    pub const fn rate_after_common(previous: u8, raw: u8) -> u8 {
        if raw < 128 { raw } else { previous }
    }

    #[inline]
    pub fn keys_per_second(rate_raw: u8) -> f32 {
        let idx = (rate_raw as usize).min(127);
        (Self::STEP_TABLE[idx] as f32) / 256.0 * 50.0
    }
}

pub struct NaturalFirmwareAmplitude;

impl NaturalFirmwareAmplitude {
    #[inline]
    pub const fn natural_marker(
        incoming_mode_word: i16,
        header_flags: u8,
        voice17_bit0: bool,
    ) -> bool {
        let mode = incoming_mode_word & 6;
        voice17_bit0
            && (header_flags & 4) != 0
            && (mode == 6 || (mode == 0 && (header_flags & 3) != 1))
    }

    #[inline]
    pub const fn header_volume(
        primary: i8,
        alternate: i8,
        incoming_mode_word: i16,
        header_flags: u8,
        voice17_bit0: bool,
        source_word: i16,
    ) -> i8 {
        let mode = incoming_mode_word & 6;
        if mode == 2 || mode == 4 || (mode == 0 && (header_flags & 3) == 1) {
            return 0;
        }
        let alternate_active = (source_word >= 16384) != ((header_flags & 8) != 0);
        if alternate_active && voice17_bit0 {
            alternate
        } else {
            primary
        }
    }

    #[inline]
    pub const fn selected_volume_word(
        keymap: i8,
        primary: i8,
        alternate: i8,
        use_alternate: bool,
    ) -> i16 {
        let chosen = if use_alternate { alternate } else { primary };
        (((keymap as i32) + (chosen as i32)) * 100) as i16
    }

    #[inline]
    pub const fn initial_gain(
        base: i16,
        key_scale: i16,
        velocity_scale: i16,
        key_word: i16,
        inverse_velocity_word: i16,
        selected_volume: i16,
    ) -> i32 {
        (base as i32)
            .wrapping_add(((key_word as i32) * (key_scale as i32)) >> 8)
            .wrapping_sub(FirmwareControl::modulation(inverse_velocity_word, velocity_scale) as i32)
            .wrapping_add(selected_volume as i32)
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub const fn effective_gain(
        initial: i32,
        voice82: i16,
        source1: i16,
        scale1: i16,
        depth_source: i16,
        depth_scale: i16,
        minimum: i16,
        source2: i16,
        fixed: i16,
    ) -> i32 {
        let depth = FirmwareControl::modulation(depth_source, depth_scale).wrapping_add(minimum);
        initial
            .wrapping_add(voice82 as i32)
            .wrapping_add(FirmwareControl::modulation(source1, scale1) as i32)
            .wrapping_add(FirmwareControl::modulation(source2, depth) as i32)
            .wrapping_add(fixed as i32)
    }

    #[inline]
    pub fn command_pair(gain: i32, first_envelope: i16, second_envelope: i16) -> [u16; 2] {
        [
            NaturalFirmwareTrajectory::amplitude_code(first_envelope, gain),
            NaturalFirmwareTrajectory::amplitude_code(second_envelope, gain),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VoiceEnvelopeCallback {
    Normal = 0,
    Release = -8,
    Frozen = -16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceFlagsNaturalEvent {
    Hold,
    TimedRecordAdvance,
    ZeroDurationRecord,
}

pub struct OriginalVoiceFlags18;

impl OriginalVoiceFlags18 {
    #[inline]
    pub const fn envelope_callback(flags: u8) -> VoiceEnvelopeCallback {
        if flags == 0 {
            VoiceEnvelopeCallback::Release
        } else if (flags & 8) != 0 {
            VoiceEnvelopeCallback::Frozen
        } else {
            VoiceEnvelopeCallback::Normal
        }
    }

    #[inline]
    pub const fn constructor(raw_layer19: u8, channel_pedal_flags: u8) -> u8 {
        let sustain = if (raw_layer19 & 2) == 0 && (channel_pedal_flags & 2) != 0 {
            2
        } else {
            0
        };
        1 | sustain | (raw_layer19 & 0x30)
    }

    #[inline]
    pub const fn entering_user_stage(index: usize, flags: u8) -> u8 {
        match index {
            4 => flags & 0xEF,
            8 => flags & 0xCF,
            _ => flags,
        }
    }

    #[inline]
    pub const fn natural(event: VoiceFlagsNaturalEvent, flags: u8) -> u8 {
        match event {
            VoiceFlagsNaturalEvent::Hold => flags,
            VoiceFlagsNaturalEvent::TimedRecordAdvance => flags & 0xEF,
            VoiceFlagsNaturalEvent::ZeroDurationRecord => flags & 0xCF,
        }
    }
}
