//! 32-voice polyphonic K2000 VAST VoicePool (`Voice.swift` VoicePool).
//!
//! Manages 16 MIDI channels, voice allocation/stealing, mono/legato/portamento,
//! program globals (GLFO2/GASR2/GFUN2/GFUN4), global clock & note trackers,
//! multi-bus A/B/C/D accumulation, and DAC coupling.

use std::collections::HashMap;

use crate::asr::Asr;
use crate::control_schedule::OriginalLocalControlClock;
use crate::control_sources::{
    CommonJson, CtlSrc, FunConfig, FunState, ProgramGlobalConfig,
};
use crate::envelope_control::EnvelopeRateControl;
use crate::fun::{FunCallbackScratch, FunConstants, FunFunctions, FunSourceMemory, FunSourceScope};
use crate::global_clock::GlobalClock;
use crate::intonation::IntonationTable;
use crate::lfo::{LfoConfig, LfoControlWords};
use crate::natural_envelope::NaturalFirmwarePortamento;
use crate::patch::PatchConfig;
use crate::effect::{EffectWetCommandPair, GlobalEffectConfig, GlobalEffectProcessor, ProgramEffectControls};
use crate::plan::{EffectControlMode, ResolvedEngineEvent, ScheduledEventKind};
use crate::receive_maps::ReceiveMap;
use crate::sample_player::SampleArena;
use crate::terminal_output::{
    OriginalChannelVolume, OriginalDacOutputCoupling, OriginalVoiceSelectionWord, StereoFrame,
};
use crate::voice::{Voice, CONTROL_RATE};

pub const NUM_CHANNELS: usize = 16;
pub const DEFAULT_VOICE_CAPACITY: usize = 32;

/// Deterministic min-ordered event queue sorted by `(sample_frame, seq)`.
#[derive(Debug, Clone, Default)]
pub struct ScheduledEventQueue {
    events: Vec<ResolvedEngineEvent>,
    cursor: usize,
}

impl ScheduledEventQueue {
    pub fn from_events(mut events: Vec<ResolvedEngineEvent>) -> Self {
        events.sort_by_key(|e| (e.sample_frame, e.seq));
        Self { events, cursor: 0 }
    }

    #[inline]
    pub fn pop_if_due(&mut self, frame: u64) -> Option<ResolvedEngineEvent> {
        if self.cursor < self.events.len() && self.events[self.cursor].sample_frame <= frame {
            let ev = self.events[self.cursor];
            self.cursor += 1;
            Some(ev)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MultiBusFrame {
    pub mix: StereoFrame,
    pub dry_a: StereoFrame,
    pub dry_b: StereoFrame,
    pub dry_c: StereoFrame,
    pub dry_d: StereoFrame,
}

#[derive(Debug, Clone, Copy, Default)]
struct VoiceOutputAccumulator {
    sum: f64,
    comp: f64,
}

impl VoiceOutputAccumulator {
    #[inline]
    fn add(&mut self, value: f32) {
        let y = (value as f64) - self.comp;
        let t = self.sum + y;
        self.comp = (t - self.sum) - y;
        self.sum = t;
    }

    #[inline]
    fn to_f32(self) -> f32 {
        self.sum as f32
    }
}

#[derive(Clone)]
pub struct ProgramGlobalState {
    pub lfo2_config: LfoConfig,
    pub lfo2: Option<LfoControlWords>,
    pub lfo_scratch: FunCallbackScratch,
    pub asr2: Asr,
    pub fun2_config: FunConfig,
    pub fun4_config: FunConfig,
    pub fun2_state: FunState,
    pub fun4_state: FunState,
    pub controls: crate::control_sources::ControlSources,
    pub funs_initialized: bool,
    pub active: bool,
}

impl ProgramGlobalState {
    pub fn from_config(cfg: &ProgramGlobalConfig) -> Self {
        let lfo2 = LfoControlWords::new(
            cfg.lfo.shape_raw,
            cfg.lfo.min_rate,
            cfg.lfo.max_rate,
            cfg.lfo.phase,
        );
        let mut asr2 = Asr::new();
        asr2.configure(cfg.asr);
        Self {
            lfo2_config: cfg.lfo,
            lfo2,
            lfo_scratch: FunCallbackScratch::default(),
            asr2,
            fun2_config: cfg.funs[1],
            fun4_config: cfg.funs[3],
            fun2_state: FunState::default(),
            fun4_state: FunState::default(),
            controls: crate::control_sources::ControlSources::new(),
            funs_initialized: false,
            active: true,
        }
    }
}

pub struct VoicePool {
    pub voices: Vec<Voice>,
    pub capacity: usize,
    pub arena: SampleArena,

    pub control_counter: usize,
    pub local_control_clock: OriginalLocalControlClock,
    pub allocation_serial: u64,

    // Per-channel patch / layer plans
    pub selected_patches: Vec<Option<PatchConfig>>,
    pub scheduled_layer_plans: Vec<Vec<(PatchConfig, usize)>>,
    pub channel_layer_mute_masks: [u32; NUM_CHANNELS],
    pub channel_output_gains: [f32; NUM_CHANNELS],
    pub channel_output_pans: [f32; NUM_CHANNELS],
    pub channel_output_pair_overrides: [Option<usize>; NUM_CHANNELS],
    pub bus_folddown_b: bool,
    pub bus_folddown_c: bool,
    pub bus_folddown_d: bool,

    // Per-channel MIDI controllers & state
    pub channel_controls: Vec<[f32; CtlSrc::COUNT]>,
    pub channel_source_words: Vec<[Option<i16>; CtlSrc::COUNT]>,
    pub channel_d2_words: [i16; NUM_CHANNELS],
    pub channel_d4_words: [i16; NUM_CHANNELS],
    pub channel_key_boundaries: [u8; NUM_CHANNELS],
    pub channel_volume_words: [i16; NUM_CHANNELS],
    pub channel_volume_linears: [f64; NUM_CHANNELS],
    pub channel_coarse_semitones: [i32; NUM_CHANNELS],
    pub channel_fine_cents: [i32; NUM_CHANNELS],
    pub channel_legato_switch: [bool; NUM_CHANNELS],
    pub channel_portamento_time_overrides: [Option<u8>; NUM_CHANNELS],
    pub channel_common_portamento_rates: [Option<u8>; NUM_CHANNELS],
    pub channel_note_words: [Option<i16>; NUM_CHANNELS],
    pub channel_target_words: [Option<i16>; NUM_CHANNELS],

    pub sustain_pedals: [bool; NUM_CHANNELS],
    pub sostenuto_pedals: [bool; NUM_CHANNELS],
    pub freeze_pedals: [bool; NUM_CHANNELS],
    pub channel_note_held: Vec<bool>,       // 16 * 128
    pub held_velocities: Vec<f32>,          // 16 * 128
    pub held_note_serials: Vec<u64>,        // 16 * 128
    pub held_note_serial_counter: u64,
    pub mono_patches: HashMap<usize, PatchConfig>,
    pub last_mono_notes: HashMap<usize, i32>,

    // Program globals per channel
    pub program_globals: Vec<Option<ProgramGlobalState>>,

    // Global master state
    pub master_tuning_cents: f32,
    pub master_transpose_semitones: i32,
    pub master_intonation: IntonationTable,
    pub intonation_tonic: i32,
    pub intonation_key_switching: bool,
    pub velocity_map: ReceiveMap,
    pub pressure_map: ReceiveMap,
    pub global_clock: GlobalClock,
    pub g_rand1_state: u64,
    pub g_rand2_state: u64,
    pub g_rand1_value: f32,
    pub g_rand2_value: f32,

    // DAC output coupling (Bus A & Bus B)
    pub output_coupling_a: OriginalDacOutputCoupling,
    pub output_coupling_b: OriginalDacOutputCoupling,

    // Wave 5: DigiTech Global Effects Processor
    pub global_effect: GlobalEffectProcessor,
    pub selected_effect_base: GlobalEffectConfig,
    pub selected_effect_controls: ProgramEffectControls,
    pub effect_control_mode: EffectControlMode,
    pub effect_owner_channel: Option<usize>,
    pub effect_bypassed: bool,
    pub effect_wet_command_pair: Option<EffectWetCommandPair>,
}

impl VoicePool {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        let mut channel_controls = Vec::with_capacity(NUM_CHANNELS);
        let mut channel_source_words = Vec::with_capacity(NUM_CHANNELS);
        for _ in 0..NUM_CHANNELS {
            let mut vals = [f32::NAN; CtlSrc::COUNT];
            vals[7] = 1.0;  // CC7 Volume default 127
            vals[11] = 1.0; // CC11 Expression default 127
            vals[10] = 64.0 / 127.0; // CC10 Pan center
            vals[CtlSrc::CHAN_STATE] = 0.0;
            channel_controls.push(vals);
            channel_source_words.push([None; CtlSrc::COUNT]);
        }

        let mut pool = Self {
            voices: (0..cap).map(|_| Voice::new()).collect(),
            capacity: cap,
            arena: SampleArena::new(),
            control_counter: 0,
            local_control_clock: OriginalLocalControlClock::new(44_100),
            allocation_serial: 0,
            selected_patches: vec![None; NUM_CHANNELS],
            scheduled_layer_plans: vec![Vec::new(); NUM_CHANNELS],
            channel_layer_mute_masks: [0; NUM_CHANNELS],
            channel_output_gains: [1.0; NUM_CHANNELS],
            channel_output_pans: [0.0; NUM_CHANNELS],
            channel_output_pair_overrides: [None; NUM_CHANNELS],
            bus_folddown_b: true,
            bus_folddown_c: true,
            bus_folddown_d: true,
            channel_controls,
            channel_source_words,
            channel_d2_words: [0; NUM_CHANNELS],
            channel_d4_words: [0; NUM_CHANNELS],
            channel_key_boundaries: [0; NUM_CHANNELS],
            channel_volume_words: [0; NUM_CHANNELS],
            channel_volume_linears: [1.0; NUM_CHANNELS],
            channel_coarse_semitones: [0; NUM_CHANNELS],
            channel_fine_cents: [0; NUM_CHANNELS],
            channel_legato_switch: [false; NUM_CHANNELS],
            channel_portamento_time_overrides: [None; NUM_CHANNELS],
            channel_common_portamento_rates: [None; NUM_CHANNELS],
            channel_note_words: [None; NUM_CHANNELS],
            channel_target_words: [None; NUM_CHANNELS],
            sustain_pedals: [false; NUM_CHANNELS],
            sostenuto_pedals: [false; NUM_CHANNELS],
            freeze_pedals: [false; NUM_CHANNELS],
            channel_note_held: vec![false; NUM_CHANNELS * 128],
            held_velocities: vec![0.0; NUM_CHANNELS * 128],
            held_note_serials: vec![0; NUM_CHANNELS * 128],
            held_note_serial_counter: 0,
            mono_patches: HashMap::new(),
            last_mono_notes: HashMap::new(),
            program_globals: vec![None; NUM_CHANNELS],
            master_tuning_cents: 0.0,
            master_transpose_semitones: 0,
            master_intonation: IntonationTable::EQUAL,
            intonation_tonic: 0,
            intonation_key_switching: false,
            velocity_map: ReceiveMap::factory_velocity(1).unwrap(),
            pressure_map: ReceiveMap::factory_velocity(1).unwrap(),
            global_clock: GlobalClock::new(),
            g_rand1_state: 0x243F_6A88_85A3_08D3,
            g_rand2_state: 0x1319_8A2E_0370_7344,
            g_rand1_value: 0.0,
            g_rand2_value: 0.0,
            output_coupling_a: OriginalDacOutputCoupling::default(),
            output_coupling_b: OriginalDacOutputCoupling::default(),
            global_effect: GlobalEffectProcessor::default(),
            selected_effect_base: GlobalEffectConfig::disabled(),
            selected_effect_controls: ProgramEffectControls::default(),
            effect_control_mode: EffectControlMode::Program,
            effect_owner_channel: None,
            effect_bypassed: false,
            effect_wet_command_pair: None,
        };
        for ch in 0..NUM_CHANNELS {
            pool.publish_channel_volume_control(ch);
        }
        pool
    }

    #[inline]
    pub fn dac_word(sample: f32) -> f32 {
        (sample * (1.0 / 32.0)).clamp(-1.0, 1.0)
    }

    #[inline]
    pub fn dac_frame(frame: StereoFrame) -> StereoFrame {
        StereoFrame {
            left: Self::dac_word(frame.left),
            right: Self::dac_word(frame.right),
        }
    }

    #[inline]
    pub fn channel_pan_gains(pan: f32) -> (f32, f32) {
        let p = pan.clamp(-1.0, 1.0);
        if p < 0.0 {
            (1.0, (1.0 + p).sqrt())
        } else if p > 0.0 {
            ((1.0 - p).sqrt(), 1.0)
        } else {
            (1.0, 1.0)
        }
    }

    pub fn set_channel_output_pair(&mut self, pair: Option<usize>, channel: usize) {
        if channel < NUM_CHANNELS {
            self.channel_output_pair_overrides[channel] = pair;
        }
    }

    pub fn set_bus_folddown(&mut self, b: bool, c: bool, d: bool) {
        self.bus_folddown_b = b;
        self.bus_folddown_c = c;
        self.bus_folddown_d = d;
    }

    pub fn set_master_tuning(&mut self, cents: f32) {
        self.master_tuning_cents = cents;
    }

    pub fn set_master_transpose(&mut self, semitones: i32) {
        self.master_transpose_semitones = semitones;
    }

    pub fn set_channel_tuning(
        &mut self,
        channel: usize,
        coarse_semitones: Option<i32>,
        fine_cents: Option<i32>,
    ) {
        if channel >= NUM_CHANNELS {
            return;
        }
        if let Some(c) = coarse_semitones {
            self.channel_coarse_semitones[channel] = c;
        }
        if let Some(f) = fine_cents {
            self.channel_fine_cents[channel] = f;
        }
    }

    pub fn set_intonation(
        &mut self,
        table: Option<IntonationTable>,
        tonic: Option<i32>,
        key_switching: Option<bool>,
    ) {
        if let Some(t) = table {
            self.master_intonation = t;
        }
        if let Some(ton) = tonic {
            self.intonation_tonic = ton.rem_euclid(12);
        }
        if let Some(ks) = key_switching {
            self.intonation_key_switching = ks;
        }
    }

    pub fn set_receive_velocity_map(&mut self, map: ReceiveMap) {
        self.velocity_map = map;
    }

    pub fn set_receive_pressure_map(&mut self, map: ReceiveMap) {
        self.pressure_map = map;
    }

    pub fn set_tempo(&mut self, bpm: f32) {
        self.global_clock.set_tempo(bpm);
    }

    pub fn start_clock(&mut self) {
        self.global_clock.start();
    }

    pub fn stop_clock(&mut self) {
        self.global_clock.stop();
    }

    pub fn set_channel_mix(&mut self, channel: usize, gain_db: f32, pan: f32) {
        if channel >= NUM_CHANNELS {
            return;
        }
        self.channel_output_gains[channel] = 10.0f32.powf(gain_db / 20.0);
        self.channel_output_pans[channel] = pan.clamp(-1.0, 1.0);
    }

    pub fn set_channel_layer_plan(
        &mut self,
        channel: usize,
        layers: Vec<(PatchConfig, usize)>,
        mute_mask: u32,
    ) {
        if channel >= NUM_CHANNELS {
            return;
        }
        self.scheduled_layer_plans[channel] = layers;
        self.channel_layer_mute_masks[channel] = mute_mask;
    }

    pub fn set_channel_layer_mute_mask(&mut self, channel: usize, mask: u32) {
        if channel < NUM_CHANNELS {
            self.channel_layer_mute_masks[channel] = mask;
        }
    }

    pub fn select_program(&mut self, patch: PatchConfig, channel: usize) {
        if channel >= NUM_CHANNELS {
            return;
        }
        self.configure_original_common(&patch.common, channel);
        if patch.common.globals {
            if let Some(gm) = patch.global_modulators.as_ref() {
                self.program_globals[channel] = Some(ProgramGlobalState::from_config(gm));
                self.initialize_program_globals(channel);
            } else {
                self.program_globals[channel] = None;
            }
        } else {
            self.program_globals[channel] = None;
        }
        if self.effect_control_mode == EffectControlMode::Auto
            || (self.effect_control_mode == EffectControlMode::Program
                && (self.effect_owner_channel.is_none()
                    || self.effect_owner_channel == Some(channel)))
        {
            let prev_mode = self.effect_control_mode;
            self.select_program_effect(patch.global_effect.clone(), channel);
            self.effect_control_mode = prev_mode;
            self.selected_effect_controls = patch.program_effect_controls.clone();
            self.advance_effect_controls();
        }
        let layers = patch.live_layer_plan(0, self.channel_layer_mute_masks[channel]);
        self.scheduled_layer_plans[channel] = layers;
        self.selected_patches[channel] = Some(patch);
    }

    pub fn panic_reset(&mut self) {
        for ch in 0..NUM_CHANNELS {
            self.sustain_pedals[ch] = false;
            self.channel_controls[ch].fill(f32::NAN);
            self.channel_controls[ch][7] = 1.0;
            self.channel_controls[ch][11] = 1.0;
            self.channel_controls[ch][10] = 64.0 / 127.0;
            self.channel_controls[ch][CtlSrc::CHAN_STATE] = 0.0;
            self.channel_source_words[ch].fill(None);
            self.publish_channel_volume_control(ch);
        }
        self.all_sound_off(None);
        self.output_coupling_a.reset();
        self.output_coupling_b.reset();
        self.global_effect.clear_memories();
        self.mono_patches.clear();
        self.last_mono_notes.clear();
    }

    fn configure_original_common(&mut self, common: &CommonJson, channel: usize) {
        if let Some(rate) = common.original_portamento_rate() {
            let prev = self.channel_common_portamento_rates[channel].unwrap_or(0);
            self.channel_common_portamento_rates[channel] =
                Some(NaturalFirmwarePortamento::rate_after_common(prev, rate));
        }
    }

    fn original_channel_pitch_word(&self, channel: usize) -> i16 {
        let ch = channel.min(NUM_CHANNELS - 1);
        let coarse = (self.channel_coarse_semitones[ch] as i8) as i32;
        let fine = (self.channel_fine_cents[ch] as i8) as i32;
        let trans = (self.master_transpose_semitones as i8) as i32;
        (coarse * 100 + fine + trans * 100) as i16
    }

    fn original_intonation_offset(&self, note: i32) -> Option<i16> {
        let off = self.master_intonation.offset(note, self.intonation_tonic);
        if off.is_finite() && (off - off.round()).abs() < 1e-4 {
            Some(off.round() as i16)
        } else {
            None
        }
    }

    fn midi_word(normalized: f32) -> Option<i16> {
        if !normalized.is_finite() || !(0.0..=1.0).contains(&normalized) {
            return None;
        }
        let scaled = normalized.clamp(0.0, 1.0) * 127.0;
        let integer = scaled.round();
        if (scaled - integer).abs() < 0.0001 {
            Some(EnvelopeRateControl::midi_velocity_word(integer as i32))
        } else {
            None
        }
    }

    fn received_value(value: f32, map: &ReceiveMap) -> f32 {
        let v = value.clamp(0.0, 1.0);
        if map.knots == ReceiveMap::factory_velocity(1).unwrap().knots {
            return v;
        }
        (map.mapped((v * 127.0).round() as i32) as f32) / 127.0
    }

    fn publish_channel_volume_control(&mut self, channel: usize) {
        let vol = self.channel_controls[channel][7];
        let expr = self.channel_controls[channel][11];
        let word = OriginalChannelVolume::word(vol, expr);
        let lin = OriginalChannelVolume::linear(vol, expr);
        self.channel_volume_words[channel] = word;
        self.channel_volume_linears[channel] = lin;
        for v in &mut self.voices {
            if v.active() && v.midi_channel == channel {
                v.original_channel_volume_word = word;
                v.original_channel_volume_linear = lin;
            }
        }
    }

    fn publish_channel_state(&mut self, channel: usize) {
        let eligible = self.voices.iter().any(|v| {
            v.active() && v.midi_channel == channel && (v.original_voice_flags18() & 1) != 0
        });
        let val = if eligible { 1.0 } else { 0.0 };
        self.channel_controls[channel][CtlSrc::CHAN_STATE] = val;
        for v in &mut self.voices {
            if v.active() && v.midi_channel == channel {
                v.control_sources.values[CtlSrc::CHAN_STATE] = val;
            }
        }
    }

    fn channel_has_held_notes(&self, channel: usize) -> bool {
        let base = channel * 128;
        self.channel_note_held[base..base + 128].iter().any(|&h| h)
    }

    fn publish_channel_voice_count(&mut self, channel: usize) {
        let count = self
            .voices
            .iter()
            .filter(|v| v.active() && v.midi_channel == channel)
            .count();
        let word = (count.min(24) as i32 * 0x0555) as i16;
        let val = (word as f32) / 32_768.0;
        self.channel_controls[channel][CtlSrc::CHAN_CNT] = val;
        self.channel_source_words[channel][CtlSrc::CHAN_CNT] = Some(word);
        for v in &mut self.voices {
            if v.active() && v.midi_channel == channel {
                v.control_sources.values[CtlSrc::CHAN_CNT] = val;
            }
        }
    }

    fn update_global_note_trackers_on_note_on(&mut self, channel: usize, midi: i32, velocity: f32) {
        let base = channel * 128;
        let mut lo = 127i32;
        let mut hi = 0i32;
        let mut any = false;
        for k in 0..128 {
            if self.channel_note_held[base + k] {
                lo = lo.min(k as i32);
                hi = hi.max(k as i32);
                any = true;
            }
        }
        if any {
            self.channel_controls[channel][CtlSrc::G_LOW_KEY] = (lo as f32) / 127.0;
            self.channel_controls[channel][CtlSrc::G_HI_KEY] = (hi as f32) / 127.0;
            self.channel_key_boundaries[channel] = lo as u8;
        }
        self.channel_controls[channel][CtlSrc::G_KEY_NUM] = (midi as f32) / 127.0;
        self.channel_controls[channel][CtlSrc::G_ATT_VEL] = velocity;
        self.publish_global_note_trackers(channel);
    }

    fn update_global_note_trackers_on_note_off(&mut self, channel: usize) {
        let base = channel * 128;
        let mut lo = 127i32;
        let mut hi = 0i32;
        let mut any = false;
        for k in 0..128 {
            if self.channel_note_held[base + k] {
                lo = lo.min(k as i32);
                hi = hi.max(k as i32);
                any = true;
            }
        }
        if any {
            self.channel_controls[channel][CtlSrc::G_LOW_KEY] = (lo as f32) / 127.0;
            self.channel_controls[channel][CtlSrc::G_HI_KEY] = (hi as f32) / 127.0;
            self.channel_key_boundaries[channel] = lo as u8;
        }
        self.publish_global_note_trackers(channel);
    }

    fn publish_global_note_trackers(&mut self, channel: usize) {
        let rd = |x: f32| if x.is_nan() { 0.0 } else { x };
        let lo = rd(self.channel_controls[channel][CtlSrc::G_LOW_KEY]);
        let hi = rd(self.channel_controls[channel][CtlSrc::G_HI_KEY]);
        let last_k = rd(self.channel_controls[channel][CtlSrc::G_KEY_NUM]);
        let last_v = rd(self.channel_controls[channel][CtlSrc::G_ATT_VEL]);
        let kb = self.channel_key_boundaries[channel];
        for v in &mut self.voices {
            if v.active() && v.midi_channel == channel {
                v.control_sources.values[CtlSrc::G_LOW_KEY] = lo;
                v.control_sources.values[CtlSrc::G_HI_KEY] = hi;
                v.control_sources.values[CtlSrc::G_KEY_NUM] = last_k;
                v.control_sources.values[CtlSrc::G_ATT_VEL] = last_v;
                v.original_channel_key_boundary = kb;
            }
        }
    }

    fn initialize_program_globals(&mut self, channel: usize) {
        let Some(pg) = self.program_globals[channel].as_mut() else {
            return;
        };
        if let Some(l2) = pg.lfo2 {
            self.channel_controls[channel][CtlSrc::G_LFO2] = l2.value();
            self.channel_controls[channel][CtlSrc::G_PHASE2] = l2.phase_value();
            self.channel_controls[channel][CtlSrc::LFO2] = l2.value();
            self.channel_controls[channel][CtlSrc::LFO2_PHASE] = l2.phase_value();
        }
        if pg.asr2.original_trajectory.is_some() {
            let trig_src = FunSourceScope::global_index(pg.asr2.config.trigger_source as i32) as usize;
            let trig = { let x = self.channel_controls[channel][trig_src]; if x.is_nan() { 0.0 } else { x } };
            pg.asr2.set_initial_trigger(trig);
            self.channel_controls[channel][CtlSrc::G_ASR2] = pg.asr2.value;
            self.channel_controls[channel][CtlSrc::ASR2] = pg.asr2.value;
        }
        for (slot_idx, cfg, state, ctl_g, ctl_l) in [
            (0, pg.fun2_config, &mut pg.fun2_state, CtlSrc::G_FUN2, CtlSrc::FUN2),
            (1, pg.fun4_config, &mut pg.fun4_state, CtlSrc::G_FUN4, CtlSrc::FUN4),
        ] {
            let _ = slot_idx;
            if cfg.active {
                let a = FunFunctions::encode({ let x = self.channel_controls[channel][FunSourceScope::global_index(cfg.arg_a as i32) as usize]; if x.is_nan() { 0.0 } else { x } });
                let b = FunFunctions::encode({ let x = self.channel_controls[channel][FunSourceScope::global_index(cfg.arg_b as i32) as usize]; if x.is_nan() { 0.0 } else { x } });
                let b_long = FunSourceMemory::literal_long(cfg.arg_b as i32, true);
                let w = FunFunctions::initialize_word(cfg.op, a, b, &mut state.word_state, b_long);
                let val = (w as f32) / 32_768.0;
                state.output = val;
                self.channel_controls[channel][ctl_g] = val;
                self.channel_controls[channel][ctl_l] = val;
            }
        }
    }

    fn advance_program_globals(&mut self, tick: bool) {
        for ch in 0..NUM_CHANNELS {
            let Some(pg) = self.program_globals[ch].as_mut() else {
                continue;
            };
            if tick {
                for src in 0..CtlSrc::COUNT {
                    let x = self.channel_controls[ch][src];
                    if !x.is_nan() {
                        pg.controls.values[src] = x;
                    }
                }
            }
            if tick {
                let trig_src = FunSourceScope::global_index(pg.asr2.config.trigger_source as i32) as usize;
                let trig = pg.controls.values[trig_src];
                pg.asr2.set_trigger(trig);
            }
            let asr_tick = if pg.asr2.original_trajectory.is_none() { None } else { Some(tick) };
            let asr_val = pg.asr2.next_sample(asr_tick);
            if !tick {
                continue;
            }
            pg.controls.values[CtlSrc::ASR2] = asr_val;
            pg.controls.values[CtlSrc::G_ASR2] = asr_val;

            let init = !pg.funs_initialized;
            // FUN2 runs BEFORE LFO2 (matching ProgramGlobals.swift)
            if pg.fun2_config.active {
                let cfg = pg.fun2_config;
                let ia = FunSourceScope::global_index(cfg.arg_a as i32) as usize;
                let ib = FunSourceScope::global_index(cfg.arg_b as i32) as usize;
                let a = FunFunctions::encode(pg.controls.values[ia]);
                let b = FunFunctions::encode(pg.controls.values[ib]);
                let b_long = FunSourceMemory::literal_long(cfg.arg_b as i32, true);
                let w = if init {
                    FunFunctions::initialize_word(cfg.op, a, b, &mut pg.fun2_state.word_state, b_long)
                } else {
                    FunFunctions::evaluate_word(cfg.op, a, b, &mut pg.fun2_state.word_state, b_long)
                };
                let val = (w as f32) / 32_768.0;
                pg.fun2_state.output = val;
                pg.controls.values[CtlSrc::FUN2] = val;
                pg.controls.values[CtlSrc::G_FUN2] = val;
            }

            if let Some(l2) = pg.lfo2.as_mut() {
                let rate_src = FunSourceScope::global_index(pg.lfo2_config.rate_control as i32) as usize;
                let rw = FunFunctions::encode(pg.controls.values[rate_src]);
                let _ = l2.tick(rw, &mut pg.lfo_scratch);
                let v = l2.value();
                let p = l2.phase_value();
                pg.controls.values[CtlSrc::LFO2] = v;
                pg.controls.values[CtlSrc::LFO2_PHASE] = p;
                pg.controls.values[CtlSrc::G_LFO2] = v;
                pg.controls.values[CtlSrc::G_PHASE2] = p;
            }

            // FUN4 runs AFTER LFO2
            if pg.fun4_config.active {
                let cfg = pg.fun4_config;
                let ia = FunSourceScope::global_index(cfg.arg_a as i32) as usize;
                let ib = FunSourceScope::global_index(cfg.arg_b as i32) as usize;
                let a = FunFunctions::encode(pg.controls.values[ia]);
                let b = FunFunctions::encode(pg.controls.values[ib]);
                let b_long = FunSourceMemory::literal_long(cfg.arg_b as i32, true);
                let w = if init {
                    FunFunctions::initialize_word(cfg.op, a, b, &mut pg.fun4_state.word_state, b_long)
                } else {
                    FunFunctions::evaluate_word(cfg.op, a, b, &mut pg.fun4_state.word_state, b_long)
                };
                let val = (w as f32) / 32_768.0;
                pg.fun4_state.output = val;
                pg.controls.values[CtlSrc::FUN4] = val;
                pg.controls.values[CtlSrc::G_FUN4] = val;
            }
            pg.funs_initialized = true;

            for (g, l) in [
                (CtlSrc::G_ASR2, CtlSrc::ASR2),
                (CtlSrc::G_FUN2, CtlSrc::FUN2),
                (CtlSrc::G_LFO2, CtlSrc::LFO2),
                (CtlSrc::G_PHASE2, CtlSrc::LFO2_PHASE),
                (CtlSrc::G_FUN4, CtlSrc::FUN4),
            ] {
                let v = pg.controls.values[l];
                self.channel_controls[ch][g] = v;
                self.channel_controls[ch][l] = v;
            }

            for v in &mut self.voices {
                if v.active() && v.midi_channel == ch {
                    v.control_sources.values[CtlSrc::G_LFO2] = self.channel_controls[ch][CtlSrc::G_LFO2];
                    v.control_sources.values[CtlSrc::G_PHASE2] = self.channel_controls[ch][CtlSrc::G_PHASE2];
                    v.control_sources.values[CtlSrc::G_ASR2] = self.channel_controls[ch][CtlSrc::G_ASR2];
                    v.control_sources.values[CtlSrc::G_FUN2] = self.channel_controls[ch][CtlSrc::G_FUN2];
                    v.control_sources.values[CtlSrc::G_FUN4] = self.channel_controls[ch][CtlSrc::G_FUN4];
                    if v.program_globals_active {
                        v.control_sources.values[CtlSrc::LFO2] = self.channel_controls[ch][CtlSrc::G_LFO2];
                        v.control_sources.values[CtlSrc::LFO2_PHASE] = self.channel_controls[ch][CtlSrc::G_PHASE2];
                        v.control_sources.values[CtlSrc::ASR2] = self.channel_controls[ch][CtlSrc::G_ASR2];
                        v.control_sources.values[CtlSrc::FUN2] = self.channel_controls[ch][CtlSrc::G_FUN2];
                        v.control_sources.values[CtlSrc::FUN4] = self.channel_controls[ch][CtlSrc::G_FUN4];
                    }
                }
            }
        }
    }

    fn apply_global_controls(&mut self, voice_index: usize) {
        let ch = self.voices[voice_index].midi_channel;
        let cc = &self.channel_controls[ch];
        let v = &mut self.voices[voice_index];
        for idx in 0..CtlSrc::COUNT {
            if !cc[idx].is_nan()
                && idx != CtlSrc::PB_RATE
                && idx != CtlSrc::RAND_V1
                && idx != CtlSrc::RAND_V2
            {
                v.control_sources.values[idx] = cc[idx];
            }
        }
        v.control_sources.values[CtlSrc::G_RAND1] = self.g_rand1_value;
        v.control_sources.values[CtlSrc::G_RAND2] = self.g_rand2_value;
        if v.program_globals_active {
            for (dst, src) in [
                (CtlSrc::LFO2, CtlSrc::G_LFO2),
                (CtlSrc::LFO2_PHASE, CtlSrc::G_PHASE2),
                (CtlSrc::ASR2, CtlSrc::G_ASR2),
                (CtlSrc::FUN2, CtlSrc::G_FUN2),
                (CtlSrc::FUN4, CtlSrc::G_FUN4),
            ] {
                if !cc[src].is_nan() {
                    v.control_sources.values[dst] = cc[src];
                }
            }
        }
        v.original_channel_volume_word = self.channel_volume_words[ch];
        v.original_channel_volume_linear = self.channel_volume_linears[ch];
        if self.sustain_pedals[ch] && (v.layer_controls.sustain_mode & 2) == 0 {
            v.original_pedal_mask |= 2;
        }
        if self.freeze_pedals[ch] && v.layer_controls.freeze {
            v.frozen = true;
        }
        v.complete_deferred_note_on();
        if !v.layer_controls.enabled(&v.control_sources) {
            v.note = -1;
            v.release_original_voice_selection_to_free_pool();
            return;
        }
        if v.layer_controls.has_delay_control {
            let secs = v.layer_controls.delay_seconds(&v.control_sources);
            v.delay_samples_remaining = (44_100.0 * secs).max(0.0) as usize;
            if v.delay_samples_remaining == 0 {
                v.amp_env.trigger();
            }
        }
    }

    // MARK: - Note On / Note Off / MIDI Events

    pub fn note_on_cached_channel(&mut self, midi: i32, velocity: f32, channel: usize) {
        if channel >= NUM_CHANNELS {
            return;
        }
        let layers = self.scheduled_layer_plans[channel].clone();
        let mute_mask = self.channel_layer_mute_masks[channel];
        self.trigger_layers(midi, velocity, &layers, channel, mute_mask);
    }

    pub fn trigger_layers(
        &mut self,
        midi: i32,
        velocity: f32,
        layers: &[(PatchConfig, usize)],
        channel: usize,
        mute_mask: u32,
    ) {
        if channel >= NUM_CHANNELS {
            return;
        }
        let mapped_vel = Self::received_value(velocity, &self.velocity_map);
        let key = midi.clamp(0, 127) as usize;
        let previously_held = self.channel_has_held_notes(channel);
        self.held_note_serial_counter += 1;
        self.channel_note_held[channel * 128 + key] = true;
        self.held_velocities[channel * 128 + key] = mapped_vel;
        self.held_note_serials[channel * 128 + key] = self.held_note_serial_counter;
        if self.intonation_key_switching {
            self.intonation_tonic = (midi.rem_euclid(12)) as i32;
        }
        self.update_global_note_trackers_on_note_on(channel, midi, mapped_vel);
        let vel_word = Self::midi_word(mapped_vel);

        for (idx, (patch, patch_id)) in layers.iter().enumerate() {
            if idx < 32 && ((mute_mask >> idx) & 1) != 0 {
                continue;
            }
            if patch.layer_controls.reverse_trigger {
                continue;
            }
            if !patch.accepts(midi, mapped_vel) {
                continue;
            }
            let admitted = self.allocate_note(midi, mapped_vel, patch, *patch_id, channel, previously_held, vel_word);
            if admitted && patch.layer_controls.opaque {
                break;
            }
        }
        self.publish_channel_state(channel);
    }

    #[allow(clippy::too_many_arguments)]
    fn allocate_note(
        &mut self,
        midi: i32,
        velocity: f32,
        patch: &PatchConfig,
        patch_id: usize,
        channel: usize,
        previously_held: bool,
        attack_velocity_word: Option<i16>,
    ) -> bool {
        if let Some(companion) = patch.stereo_companion.first() {
            let mut left_only = patch.clone();
            left_only.stereo_companion.clear();
            let a = self.allocate_note(midi, velocity, &left_only, patch_id, channel, previously_held, attack_velocity_word);
            let b = self.allocate_note(midi, velocity, companion, patch_id + 100_000, channel, previously_held, attack_velocity_word);
            return a || b;
        }

        self.allocation_serial += 1;
        let effective_mono = patch.common.mono || self.channel_legato_switch[channel];
        let effective_legato = patch.common.legato || self.channel_legato_switch[channel];
        let mono_key = channel * 1_000_000 + patch_id;
        let previous_mono_note = self.last_mono_notes.get(&mono_key).copied();

        let mono_index = if effective_mono {
            self.voices
                .iter()
                .position(|v| v.active() && v.midi_channel == channel && v.patch_id == patch_id)
        } else {
            None
        };

        // Pick voice slot: reuse mono voice, else first free, else steal lowest selection word
        let index = if let Some(mi) = mono_index {
            mi
        } else if let Some(free) = self.voices.iter().position(|v| !v.active()) {
            free
        } else {
            // Steal voice with lowest selection priority (free/quietest/oldest)
            let mut best = 0usize;
            for i in 1..self.capacity {
                let a = self.voices[i].original_voice_selection_word.raw_value();
                let b = self.voices[best].original_voice_selection_word.raw_value();
                if a < b || (a == b && self.voices[i].allocation_serial < self.voices[best].allocation_serial) {
                    best = i;
                }
            }
            best
        };

        let previous = self.voices[index].clone();
        let prev_ch_nw = self.channel_note_words[channel];
        let prev_ch_tw = self.channel_target_words[channel];

        let target_word = (midi * 256) as i16;
        let original_mono = effective_mono && patch.common.original_portamento_rate().is_some();
        let reuses_original_voice = original_mono && mono_index.is_some() && effective_legato;
        let enable_word: i16 = if patch.common.portamento { 32767 } else { 0 };
        let mut start_word = target_word;
        if original_mono {
            let cur = self.channel_note_words[channel].unwrap_or(target_word);
            start_word = NaturalFirmwarePortamento::note_start_word(
                cur,
                target_word,
                enable_word,
                patch.common.attack_portamento,
                effective_legato,
                previously_held,
                reuses_original_voice,
            );
            if !reuses_original_voice {
                let layers = &self.scheduled_layer_plans[channel];
                let min_k = layers.iter().map(|l| l.0.lo_key).min().unwrap_or(patch.lo_key);
                let max_k = layers.iter().map(|l| l.0.hi_key).max().unwrap_or(patch.hi_key);
                start_word = NaturalFirmwarePortamento::clamp_to_mono_range(
                    start_word,
                    (min_k * 256) as i16,
                    (max_k * 256) as i16,
                )
                .unwrap_or(target_word);
            }
        }
        self.channel_note_words[channel] = Some(start_word);
        self.channel_target_words[channel] = Some(target_word);
        if reuses_original_voice {
            let incoming_vel_word = attack_velocity_word.or_else(|| Self::midi_word(velocity));
            let mut incoming_controls = previous.control_sources;
            if let Some(word) = incoming_vel_word {
                incoming_controls.values[CtlSrc::ATT_VEL] = (word as f32) / 32_768.0;
                incoming_controls.values[CtlSrc::INV_ATT_VEL] = ((word ^ 32_767) as f32) / 32_768.0;
                incoming_controls.values[CtlSrc::BI_ATT_VEL] = (word.wrapping_sub(16_384) as f32) / 32_768.0;
            } else {
                incoming_controls.values[CtlSrc::ATT_VEL] = velocity;
                incoming_controls.values[CtlSrc::INV_ATT_VEL] = 1.0 - velocity;
                incoming_controls.values[CtlSrc::BI_ATT_VEL] = velocity - 0.5;
            }
            if !patch.layer_controls.enabled(&incoming_controls) {
                self.channel_note_words[channel] = prev_ch_nw;
                self.channel_target_words[channel] = prev_ch_tw;
                return false;
            }
            let v = &mut self.voices[index];
            v.note = midi;
            v.base_note = midi;
            v.note_velocity = velocity;
            let playback_note = patch.sample_playback_note(midi, velocity);
            let frequency = 440.0 * 2.0f32.powf((playback_note - 69.0) / 12.0);
            v.sample_player.retune_relative(
                1200.0 * (frequency / v.source_ratio_base_frequency_hz.max(0.001)).log2(),
            );
            v.source_ratio_base_frequency_hz = frequency;
            v.glide_cents = ((start_word as i32 - midi * 256) as f32) * 100.0 / 256.0;
            v.glide_step_cents = 0.0;
            v.natural_attack_velocity_word = incoming_vel_word;
            v.control_sources = incoming_controls;
            v.physical_key_released = false;
            v.original_portamento_eligible = true;
            v.apply_performance_pitch();
            v.allocation_serial = self.allocation_serial;
            self.mono_patches.insert(mono_key, patch.clone());
            self.last_mono_notes.insert(mono_key, midi);
            return true;
        }

        let voice82_ch_word = patch.layer_controls.original_voice_82_source.and_then(|s| {
            self.channel_source_words[channel][s as usize]
        });

        self.voices[index].original_channel_d2_word = self.channel_d2_words[channel];
        self.voices[index].original_channel_d4_word = self.channel_d4_words[channel];
        self.voices[index].original_channel_key_boundary = self.channel_key_boundaries[channel];

        let ch_pitch = self.original_channel_pitch_word(channel);
        self.voices[index].note_on(
            midi,
            velocity,
            patch,
            channel,
            true,
            attack_velocity_word.or_else(|| Self::midi_word(velocity)),
            ch_pitch,
            Some(start_word),
            voice82_ch_word,
        );

        if original_mono {
            self.voices[index].glide_cents = ((start_word as i32 - midi * 256) as f32) * 100.0 / 256.0;
        }

        let intonation_word = self.original_intonation_offset(midi);
        let intonation_f32 = intonation_word
            .map(|w| w as f32)
            .unwrap_or_else(|| self.master_intonation.offset(midi, self.intonation_tonic));
        self.voices[index].master_pitch_cents =
            self.master_tuning_cents + intonation_f32 + (ch_pitch as f32);
        self.voices[index].natural_master_word = if self.master_tuning_cents.is_finite()
            && self.master_tuning_cents == self.master_tuning_cents.round()
            && (-32768.0..=32767.0).contains(&self.master_tuning_cents)
        {
            Some(self.master_tuning_cents as i16)
        } else {
            None
        };
        self.voices[index].natural_intonation_word =
            intonation_word.unwrap_or(intonation_f32.round() as i16);
        self.voices[index].natural_intonation_qualified = intonation_word.is_some();
        self.voices[index].apply_performance_pitch();

        self.publish_channel_voice_count(channel);
        if previous.active() && previous.midi_channel != channel {
            self.publish_channel_voice_count(previous.midi_channel);
        }
        self.apply_global_controls(index);

        if self.voices[index].note == -1 {
            self.voices[index] = previous;
            self.channel_note_words[channel] = prev_ch_nw;
            self.channel_target_words[channel] = prev_ch_tw;
            self.publish_channel_voice_count(channel);
            return false;
        }

        self.voices[index].patch_id = patch_id;
        self.voices[index].allocation_serial = self.allocation_serial;

        if effective_mono {
            self.mono_patches.insert(mono_key, patch.clone());
            self.last_mono_notes.insert(mono_key, midi);
            if mono_index.is_some() && previously_held && effective_legato {
                self.voices[index].preserve_legato(&previous);
            }
            if let Some(w) = self.voices[index].natural_attack_velocity_word {
                self.voices[index].control_sources.values[CtlSrc::BI_ATT_VEL] =
                    (w.wrapping_sub(16_384) as f32) / 32_768.0;
            }
            if !original_mono && patch.common.portamento {
                if let Some(prev_note) = previous_mono_note {
                    if previously_held || patch.common.attack_portamento {
                        let prev_glide = if mono_index.is_some() { previous.glide_cents } else { 0.0 };
                        self.voices[index].glide_cents = ((prev_note - midi) as f32) * 100.0 + prev_glide;
                        let kps = self.channel_portamento_time_overrides[channel]
                            .map(NaturalFirmwarePortamento::keys_per_second)
                            .unwrap_or(patch.common.portamento_keys_per_second);
                        self.voices[index].glide_step_cents = kps * 100.0 / 44_100.0;
                        self.voices[index].apply_performance_pitch();
                    }
                }
            }
        }
        true
    }

    pub fn note_off(&mut self, midi: i32, channel: usize, release_velocity: f32) {
        if channel >= NUM_CHANNELS {
            return;
        }
        let layers = self.scheduled_layer_plans[channel].clone();
        let mask = self.channel_layer_mute_masks[channel];
        self.release_key(midi, channel, release_velocity, &layers, mask);
    }

    fn release_key(
        &mut self,
        midi: i32,
        channel: usize,
        release_velocity: f32,
        layers: &[(PatchConfig, usize)],
        mute_mask: u32,
    ) {
        let key = midi.clamp(0, 127) as usize;
        self.channel_note_held[channel * 128 + key] = false;
        let rel = release_velocity.clamp(0.0, 1.0);

        // Reverse-trigger layers fire on note-off
        for (idx, (patch, patch_id)) in layers.iter().enumerate() {
            if idx < 32 && ((mute_mask >> idx) & 1) != 0 {
                continue;
            }
            if patch.layer_controls.reverse_trigger && patch.accepts(midi, rel) {
                self.allocate_note(midi, rel, patch, *patch_id, channel, false, Self::midi_word(rel));
            }
        }

        let mut release_indices = Vec::new();
        for i in 0..self.capacity {
            if self.voices[i].active()
                && self.voices[i].midi_channel == channel
                && self.voices[i].note == midi
            {
                let rel_word = Self::midi_word(rel)
                    .unwrap_or_else(|| FunFunctions::encode(rel) as i16);
                self.voices[i].original_release_velocity_word = rel_word as u16;
                self.voices[i].control_sources.values[CtlSrc::REL_VEL] =
                    Self::midi_word(rel).map(|w| (w.max(1) as f32) / 32_768.0).unwrap_or(rel);

                let mono_key = channel * 1_000_000 + self.voices[i].patch_id;
                let is_mono = (self.voices[i].common.mono || self.channel_legato_switch[channel])
                    && !self.voices[i].layer_controls.reverse_trigger;
                if is_mono {
                    if let Some(patch) = self.mono_patches.get(&mono_key).cloned() {
                        let mut last_held: Option<i32> = None;
                        let mut best_serial = 0u64;
                        for k in 0..128 {
                            if self.channel_note_held[channel * 128 + k]
                                && patch.accepts(k as i32, self.held_velocities[channel * 128 + k])
                            {
                                let ser = self.held_note_serials[channel * 128 + k];
                                if last_held.is_none() || ser > best_serial {
                                    last_held = Some(k as i32);
                                    best_serial = ser;
                                }
                            }
                        }
                        if let Some(k) = last_held {
                            let vel = self.held_velocities[channel * 128 + (k as usize)];
                            let pid = self.voices[i].patch_id;
                            if self.allocate_note(k, vel, &patch, pid, channel, true, Self::midi_word(vel)) {
                                continue;
                            }
                        }
                    }
                }
                if self.voices[i].note_off_key_mutation() {
                    release_indices.push(i);
                }
            }
        }

        self.publish_channel_state(channel);
        self.update_global_note_trackers_on_note_off(channel);

        let sustained = self.sustain_pedals[channel];
        let mut aborted = false;
        for i in release_indices {
            if self.voices[i].note == midi && self.voices[i].midi_channel == channel {
                self.voices[i].note_off_release(sustained);
                if !self.voices[i].active() {
                    aborted = true;
                }
            }
        }
        if aborted {
            self.publish_channel_voice_count(channel);
        }
    }

    pub fn set_sustain(&mut self, down: bool, channel: usize) {
        if channel >= NUM_CHANNELS {
            return;
        }
        let was_down = self.sustain_pedals[channel];
        self.sustain_pedals[channel] = down;
        for v in &mut self.voices {
            if v.active() && v.midi_channel == channel {
                if !down {
                    v.original_pedal_mask &= !2u8;
                } else if (v.layer_controls.sustain_mode & 2) == 0
                    && (v.original_portamento_eligible || (v.layer_controls.sustain_mode & 64) == 0)
                {
                    v.original_pedal_mask |= 2;
                }
            }
        }
        self.publish_channel_state(channel);
        if was_down && !down {
            let mut aborted = false;
            for v in &mut self.voices {
                if v.active() && v.midi_channel == channel {
                    v.release_sustained_note();
                    if !v.active() {
                        aborted = true;
                    }
                }
            }
            if aborted {
                self.publish_channel_voice_count(channel);
            }
        }
    }

    pub fn set_control_source(&mut self, index: usize, value: f32, channel: usize) {
        if channel >= NUM_CHANNELS || index >= CtlSrc::COUNT || index == CtlSrc::OFF {
            return;
        }
        if FunConstants::word(index as i32).is_some() {
            return;
        }
        let val = if index == CtlSrc::P_WHEEL || index == 36 {
            value.clamp(-1.0, 1.0)
        } else {
            value.clamp(0.0, 1.0)
        };
        self.channel_controls[channel][index] = val;
        self.channel_source_words[channel][index] = Some(FunFunctions::encode(val) as i16);

        if index == 7 || index == 11 {
            self.publish_channel_volume_control(channel);
        } else if index == 10 {
            let w = FunFunctions::encode(val) as i16;
            self.channel_d2_words[channel] = OriginalVoiceSelectionWord::channel_d2(w);
            for v in &mut self.voices {
                if v.active() && v.midi_channel == channel {
                    v.original_channel_d2_word = self.channel_d2_words[channel];
                }
            }
        } else if index == 66 {
            let down = val >= 0.5;
            self.sostenuto_pedals[channel] = down;
            for v in &mut self.voices {
                if v.active() && v.midi_channel == channel && v.layer_controls.sostenuto {
                    if down && !v.physical_key_released {
                        v.sostenuto_held = true;
                    } else if !down && v.sostenuto_held {
                        v.sostenuto_held = false;
                        if v.physical_key_released {
                            v.note_off_release(self.sustain_pedals[channel]);
                        }
                    }
                }
            }
        } else if index == 68 {
            self.channel_legato_switch[channel] = val >= 0.5;
        } else if index == 69 {
            let down = val >= 0.5;
            self.freeze_pedals[channel] = down;
            for v in &mut self.voices {
                if v.active() && v.midi_channel == channel && v.layer_controls.freeze {
                    v.frozen = down;
                    if !down && v.physical_key_released {
                        v.note_off_release(self.sustain_pedals[channel]);
                    }
                }
            }
        } else if index == 5 {
            let raw = (val * 127.0).round() as u8;
            self.channel_portamento_time_overrides[channel] = Some(raw);
        }

        for v in &mut self.voices {
            if v.active() && v.midi_channel == channel {
                v.control_sources.values[index] = val;
                v.envelope_rates_dirty = true;
            }
        }
    }

    pub fn set_poly_pressure(&mut self, note: i32, value: f32, channel: usize) {
        if channel >= NUM_CHANNELS {
            return;
        }
        let unipolar = Self::received_value(value, &self.pressure_map).clamp(0.0, 1.0);
        let bipolar = unipolar * 2.0 - 1.0;
        for v in &mut self.voices {
            if v.active() && v.midi_channel == channel && v.note == note {
                v.control_sources.values[CtlSrc::P_PRESS] = unipolar;
                v.control_sources.values[CtlSrc::BP_PRESS] = bipolar;
            }
        }
    }

    pub fn all_notes_off(&mut self, channel: Option<usize>) {
        for ch in 0..NUM_CHANNELS {
            if channel.is_some() && channel != Some(ch) {
                continue;
            }
            for k in 0..128 {
                self.channel_note_held[ch * 128 + k] = false;
            }
            self.sustain_pedals[ch] = false;
            self.publish_channel_state(ch);
        }
        for v in &mut self.voices {
            if v.active() && (channel.is_none() || channel == Some(v.midi_channel)) {
                v.note_off(false);
            }
        }
    }

    pub fn all_sound_off(&mut self, channel: Option<usize>) {
        for ch in 0..NUM_CHANNELS {
            if channel.is_some() && channel != Some(ch) {
                continue;
            }
            for k in 0..128 {
                self.channel_note_held[ch * 128 + k] = false;
            }
            self.sustain_pedals[ch] = false;
            self.publish_channel_state(ch);
        }
        for v in &mut self.voices {
            if v.active() && (channel.is_none() || channel == Some(v.midi_channel)) {
                v.note = -1;
                v.release_original_voice_selection_to_free_pool();
            }
        }
        for ch in 0..NUM_CHANNELS {
            if channel.is_none() || channel == Some(ch) {
                self.publish_channel_voice_count(ch);
            }
        }
    }

    pub fn apply_scheduled_event(&mut self, event: ResolvedEngineEvent) {
        let ch = event.channel as usize;
        let idx = event.data1 as usize;
        match event.kind {
            ScheduledEventKind::NoteOn => self.note_on_cached_channel(idx as i32, event.data2, ch),
            ScheduledEventKind::NoteOff => self.note_off(idx as i32, ch, event.data2),
            ScheduledEventKind::ControlSource => {
                if idx == 64 {
                    self.set_sustain(event.data2 >= 0.5, ch);
                }
                self.set_control_source(idx, event.data2, ch);
                if idx == CtlSrc::MOD_WHEEL {
                    self.set_control_source(36, event.data2.clamp(0.0, 1.0) * 2.0 - 1.0, ch);
                }
            }
            ScheduledEventKind::PolyPressure => self.set_poly_pressure(idx as i32, event.data2, ch),
            ScheduledEventKind::PitchBend => self.set_control_source(35, event.data2, ch),
            ScheduledEventKind::LayerMute => self.set_channel_layer_mute_mask(ch, event.data3),
            ScheduledEventKind::IntonationTonic => self.set_intonation(None, Some(idx as i32), None),
            ScheduledEventKind::FxController => {
                self.receive_effect_controller(idx as i32, (event.data2 * 127.0).round() as i32, ch);
            }
            ScheduledEventKind::FxWetDry => {
                self.set_effect_wet_dry_percent(idx as i32);
            }
        }
    }

    // MARK: - Frame & buffer rendering

    pub fn render_multi_bus_frame_with_fx<F>(&mut self, mut fx_process: F) -> MultiBusFrame
    where
        F: FnMut(f32, f32) -> (f32, f32),
    {
        self.render_multi_bus_frame_impl(Some(&mut fx_process))
    }

    fn render_multi_bus_frame_impl(
        &mut self,
        custom_fx: Option<&mut dyn FnMut(f32, f32) -> (f32, f32)>,
    ) -> MultiBusFrame {
        let tick = self.control_counter == CONTROL_RATE - 1;
        let local_int = self.local_control_clock.advance();
        self.control_counter += 1;
        if self.control_counter >= CONTROL_RATE {
            self.control_counter = 0;
        }

        // Advance global clock & global randoms
        self.global_clock.advance_sample();
        if tick {
            self.g_rand1_state = self
                .g_rand1_state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.g_rand2_state = self
                .g_rand2_state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.g_rand1_value = (((self.g_rand1_state >> 32) as i32) as f32) / (i32::MAX as f32);
            self.g_rand2_value = (((self.g_rand2_state >> 32) as i32) as f32) / (i32::MAX as f32);
            let a_clk = GlobalClock::float_value(self.global_clock.a_clock_word);
            let b_clk = GlobalClock::float_value(self.global_clock.b_clock_word);
            for ch in 0..NUM_CHANNELS {
                self.channel_controls[ch][CtlSrc::A_CLOCK] = a_clk;
                self.channel_controls[ch][CtlSrc::B_CLOCK] = b_clk;
                self.channel_controls[ch][CtlSrc::G_RAND1] = self.g_rand1_value;
                self.channel_controls[ch][CtlSrc::G_RAND2] = self.g_rand2_value;
            }
            for v in &mut self.voices {
                if v.active() {
                    v.control_sources.values[CtlSrc::A_CLOCK] = a_clk;
                    v.control_sources.values[CtlSrc::B_CLOCK] = b_clk;
                    v.control_sources.values[CtlSrc::G_RAND1] = self.g_rand1_value;
                    v.control_sources.values[CtlSrc::G_RAND2] = self.g_rand2_value;
                }
            }
        }
        self.advance_program_globals(tick);
        if tick {
            self.advance_effect_controls();
        }

        // Original channel mono portamento stepping on control ticks
        if tick {
            for ch in 0..NUM_CHANNELS {
                if let (Some(cur), Some(tgt)) =
                    (self.channel_note_words[ch], self.channel_target_words[ch])
                {
                    if let Some(rate) = self.channel_portamento_time_overrides[ch]
                        .or(self.channel_common_portamento_rates[ch])
                    {
                        let gate_w: i16 = if self.selected_patches[ch].as_ref().map(|p| p.common.portamento).unwrap_or(false) { 0x7fff } else { 0 };
                        let next_w = NaturalFirmwarePortamento::step(cur, tgt, rate, gate_w);
                        self.channel_note_words[ch] = Some(next_w);
                        if next_w != cur {
                            let ch_pitch = self.original_channel_pitch_word(ch);
                            for v in &mut self.voices {
                                if v.active()
                                    && v.midi_channel == ch
                                    && (v.common.mono || self.channel_legato_switch[ch])
                                    && v.common.original_portamento_rate().is_some()
                                    && v.original_portamento_eligible
                                {
                                    let mono_key = ch * 1_000_000 + v.patch_id;
                                    if let Some(patch) = self.mono_patches.get(&mono_key) {
                                        v.natural_channel_pitch_word = ch_pitch;
                                        v.refresh_original_portamento(next_w, patch);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut wet_l = VoiceOutputAccumulator::default();
        let mut wet_r = VoiceOutputAccumulator::default();
        let mut sep_l = VoiceOutputAccumulator::default();
        let mut sep_r = VoiceOutputAccumulator::default();
        let mut c_l = VoiceOutputAccumulator::default();
        let mut c_r = VoiceOutputAccumulator::default();
        let mut d_l = VoiceOutputAccumulator::default();
        let mut d_r = VoiceOutputAccumulator::default();
        let mut dry_l = VoiceOutputAccumulator::default();
        let mut dry_r = VoiceOutputAccumulator::default();
        let mut retired_mask: u16 = 0;

        for v in &mut self.voices {
            if !v.active() {
                continue;
            }
            let ch = v.midi_channel;
            let frame = v.next_stereo_sample(&self.arena, Some(tick), Some(local_int));
            if !v.active() {
                retired_mask |= 1u16 << ch;
            }
            let pair = self.channel_output_pair_overrides[ch];
            let input = match pair {
                None => v.effect_input,
                Some(0) => frame,
                _ => StereoFrame::ZERO,
            };
            let separate = match pair {
                None => v.separate_output_b,
                Some(1) => frame,
                _ => StereoFrame::ZERO,
            };
            let c = match pair {
                None => v.separate_output_c,
                Some(2) => frame,
                _ => StereoFrame::ZERO,
            };
            let d = match pair {
                None => v.separate_output_d,
                Some(3) => frame,
                _ => StereoFrame::ZERO,
            };
            let host_dry = match pair {
                None => v.host_dry_output,
                Some(2) | Some(3) => frame,
                _ => StereoFrame::ZERO,
            };
            let gain = self.channel_output_gains[ch];
            let (pl, pr) = Self::channel_pan_gains(self.channel_output_pans[ch]);
            let gl = gain * pl;
            let gr = gain * pr;
            wet_l.add(input.left * gl);
            wet_r.add(input.right * gr);
            sep_l.add(separate.left * gl);
            sep_r.add(separate.right * gr);
            c_l.add(c.left * gl);
            c_r.add(c.right * gr);
            d_l.add(d.left * gl);
            d_r.add(d.right * gr);
            dry_l.add(host_dry.left * gl);
            dry_r.add(host_dry.right * gr);
        }

        if retired_mask != 0 {
            for ch in 0..NUM_CHANNELS {
                if (retired_mask & (1u16 << ch)) != 0 {
                    self.publish_channel_voice_count(ch);
                }
            }
        }

        let bus_a = StereoFrame { left: wet_l.to_f32(), right: wet_r.to_f32() };
        let bus_b = StereoFrame { left: sep_l.to_f32(), right: sep_r.to_f32() };
        let bus_dry = StereoFrame { left: dry_l.to_f32(), right: dry_r.to_f32() };

        let out_a = self.output_coupling_a.process(Self::dac_frame(bus_a));
        let out_b = self.output_coupling_b.process(Self::dac_frame(bus_b));
        let dry = Self::dac_frame(bus_dry);
        let (ef_l, ef_r) = if let Some(f) = custom_fx {
            f(out_a.left, out_a.right)
        } else {
            let ef = self.global_effect.process(out_a.left, out_a.right);
            (ef.left, ef.right)
        };
        let effected = StereoFrame { left: ef_l, right: ef_r };
        let out_c = Self::dac_frame(StereoFrame { left: c_l.to_f32(), right: c_r.to_f32() });
        let out_d = Self::dac_frame(StereoFrame { left: d_l.to_f32(), right: d_r.to_f32() });

        let mix = if self.bus_folddown_b && self.bus_folddown_c && self.bus_folddown_d {
            StereoFrame {
                left: effected.left + out_b.left + dry.left,
                right: effected.right + out_b.right + dry.right,
            }
        } else {
            let b = if self.bus_folddown_b { out_b } else { StereoFrame::ZERO };
            let c = if self.bus_folddown_c { out_c } else { StereoFrame::ZERO };
            let d = if self.bus_folddown_d { out_d } else { StereoFrame::ZERO };
            StereoFrame {
                left: effected.left + b.left + c.left + d.left,
                right: effected.right + b.right + c.right + d.right,
            }
        };

        MultiBusFrame {
            mix,
            dry_a: out_a,
            dry_b: out_b,
            dry_c: out_c,
            dry_d: out_d,
        }
    }

    pub fn render_stereo_dry(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        mut heap: Option<&mut ScheduledEventQueue>,
        start_sample_frame: u64,
    ) {
        let n = left.len().min(right.len());
        for i in 0..n {
            if let Some(h) = heap.as_deref_mut() {
                let now = start_sample_frame.wrapping_add(i as u64);
                while let Some(ev) = h.pop_if_due(now) {
                    self.apply_scheduled_event(ev);
                }
            }
            let frame = self.render_multi_bus_frame_with_fx(|l, r| (l, r));
            left[i] = frame.mix.left;
            right[i] = frame.mix.right;
        }
    }
    // MARK: - Wave 5 Global Effects Control

    pub fn select_program_effect(&mut self, config: GlobalEffectConfig, channel: usize) {
        let ch = channel.min(15);
        self.effect_control_mode = EffectControlMode::Program;
        self.effect_owner_channel = Some(ch);
        self.selected_effect_base = config.clone();
        self.selected_effect_base.bypassed = self.selected_effect_base.bypassed || self.effect_bypassed;
        self.effect_wet_command_pair = self.selected_effect_base.original_wet_gain_pair;
        self.global_effect.configure(self.selected_effect_base.clone());
    }

    pub fn select_master_effect(&mut self, config: GlobalEffectConfig, channel: usize) {
        let ch = channel.min(15);
        self.effect_control_mode = EffectControlMode::Master;
        self.effect_owner_channel = Some(ch);
        self.selected_effect_controls = ProgramEffectControls::default();
        self.selected_effect_base = config;
        self.selected_effect_base.bypassed = self.selected_effect_base.bypassed || self.effect_bypassed;
        self.effect_wet_command_pair = self.selected_effect_base.original_wet_gain_pair;
        self.global_effect.configure(self.selected_effect_base.clone());
    }

    pub fn apply_effect_config(
        &mut self,
        config: GlobalEffectConfig,
        mode: Option<EffectControlMode>,
        channel: usize,
    ) {
        let ch = channel.min(15);
        let next_mode = mode.unwrap_or(if self.effect_control_mode == EffectControlMode::Setup {
            EffectControlMode::Setup
        } else {
            EffectControlMode::Master
        });
        self.effect_control_mode = next_mode;
        self.effect_owner_channel = Some(ch);
        self.selected_effect_controls = ProgramEffectControls::default();
        self.selected_effect_base = config;
        self.selected_effect_base.bypassed = self.selected_effect_base.bypassed || self.effect_bypassed;
        self.effect_wet_command_pair = self.selected_effect_base.original_wet_gain_pair;
        self.global_effect.configure(self.selected_effect_base.clone());
    }

    pub fn set_effect_mode(&mut self, mode: EffectControlMode, channel: Option<usize>) {
        self.effect_control_mode = mode;
        if let Some(ch) = channel {
            self.effect_owner_channel = Some(ch.min(15));
        } else if matches!(mode, EffectControlMode::Master | EffectControlMode::Setup)
            && self.effect_owner_channel.is_none()
        {
            self.effect_owner_channel = Some(0);
        }
        if matches!(mode, EffectControlMode::Master | EffectControlMode::Setup) {
            self.selected_effect_controls = ProgramEffectControls::default();
        }
    }

    pub fn set_effect_bypassed(&mut self, bypassed: bool) {
        self.effect_bypassed = bypassed;
        self.selected_effect_base.bypassed = bypassed;
        let mut active = self.global_effect.configuration.clone();
        active.bypassed = bypassed;
        self.global_effect.configure(active);
    }

    pub fn set_effect_wet_dry_percent(&mut self, percent: i32) {
        let clamped = percent.clamp(0, 100);
        self.selected_effect_base.original_wet_dry_percent = Some(clamped);
        self.selected_effect_base.wet_dry = (clamped as f32) / 100.0;
        let pair = EffectWetCommandPair::from_base(clamped);
        self.effect_wet_command_pair = Some(pair);
        self.selected_effect_base.bind_original_wet_gain(Some(pair));
        if matches!(
            self.effect_control_mode,
            EffectControlMode::Program | EffectControlMode::Auto
        ) && self.effect_owner_channel.is_some()
        {
            self.advance_effect_controls();
            return;
        }
        let mut active = self.global_effect.configuration.clone();
        active.original_wet_dry_percent = Some(clamped);
        active.wet_dry = (clamped as f32) / 100.0;
        active.bypassed = self.effect_bypassed || self.selected_effect_base.bypassed;
        active.bind_original_wet_gain(Some(pair));
        self.global_effect.configure(active);
    }

    pub fn receive_effect_controller(&mut self, controller: i32, value: i32, channel: usize) {
        if self.effect_control_mode != EffectControlMode::Master
            || self.effect_owner_channel != Some(channel)
        {
            return;
        }
        if controller == 91 {
            let pct = EffectWetCommandPair::master91_percent(value);
            self.selected_effect_base.original_wet_dry_percent = Some(pct);
            self.effect_wet_command_pair = Some(EffectWetCommandPair::from_base(pct));
        }
        self.selected_effect_base = self
            .selected_effect_base
            .applying_all_documented_realtime_controllers(controller, value);
        if controller == 9 {
            self.effect_bypassed = self.selected_effect_base.bypassed;
        } else {
            self.selected_effect_base.bypassed =
                self.effect_bypassed || self.selected_effect_base.bypassed;
        }
        self.selected_effect_base
            .bind_original_wet_gain(self.effect_wet_command_pair);
        if self.selected_effect_base != self.global_effect.configuration {
            self.global_effect.configure(self.selected_effect_base.clone());
        }
    }

    fn effect_control_value(&self, source: usize, channel: usize) -> f32 {
        let idx = FunSourceScope::global_index(source as i32) as usize;
        if idx == CtlSrc::OFF {
            return 0.0;
        }
        if idx == CtlSrc::ON {
            return 1.0;
        }
        if idx < CtlSrc::COUNT {
            let v = self.channel_controls[channel][idx];
            if !v.is_nan() {
                return v;
            }
        }
        0.0
    }

    pub fn advance_effect_controls(&mut self) {
        let Some(channel) = self.effect_owner_channel else {
            return;
        };
        let mut config = self.selected_effect_base.clone();
        config.bypassed = self.effect_bypassed || config.bypassed;
        if matches!(
            self.effect_control_mode,
            EffectControlMode::Program | EffectControlMode::Auto
        ) {
            let wet_src_val = self.effect_control_value(self.selected_effect_controls.wet_source, channel);
            let wet_word = FunFunctions::encode(wet_src_val) as i16;
            self.effect_wet_command_pair = self
                .selected_effect_controls
                .wet_command_pair(config.original_wet_dry_percent, wet_word);
            config.wet_dry = self.selected_effect_controls.wet_dry(config.wet_dry, wet_src_val);
            for ctl in self.selected_effect_controls.realtime.iter().take(2) {
                if ctl.parameter_raw == 0 {
                    continue;
                }
                let val = GlobalEffectConfig::modeled_realtime_value(
                    ctl.adjust,
                    self.effect_control_value(ctl.source, channel),
                    ctl.depth,
                );
                config = if config.configuration_id > 0 {
                    config.applying_all_documented_realtime_controllers(ctl.parameter_raw, val)
                } else {
                    config.applying_realtime_controller(ctl.parameter_raw, val)
                };
                if ctl.parameter_raw == 91 && self.effect_wet_command_pair.is_some() {
                    self.effect_wet_command_pair =
                        Some(EffectWetCommandPair::from_base(EffectWetCommandPair::master91_percent(val)));
                }
            }
        } else if let Some(pct) = config.original_wet_dry_percent {
            self.effect_wet_command_pair = Some(EffectWetCommandPair::from_base(pct));
        } else {
            self.effect_wet_command_pair = None;
        }
        config.bind_original_wet_gain(self.effect_wet_command_pair);
        if config != self.global_effect.configuration {
            self.global_effect.configure(config);
        }
    }

    pub fn render_multi_bus_frame(&mut self) -> MultiBusFrame {
        self.render_multi_bus_frame_impl(None)
    }

    pub fn render_stereo(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        mut heap: Option<&mut ScheduledEventQueue>,
        start_sample_frame: u64,
    ) {
        let n = left.len().min(right.len());
        for i in 0..n {
            let sample_frame = start_sample_frame + (i as u64);
            if let Some(q) = heap.as_deref_mut() {
                while let Some(ev) = q.pop_if_due(sample_frame) {
                    self.apply_scheduled_event(ev);
                }
            }
            let frame = self.render_multi_bus_frame();
            left[i] = frame.mix.left;
            right[i] = frame.mix.right;
        }
    }

}
