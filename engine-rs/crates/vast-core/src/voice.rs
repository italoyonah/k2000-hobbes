//! Single K2000 VAST polyphonic voice (`Voice.swift`).
//!
//! Zero-allocation per-sample audio path using Wave 1-3 fixed-point subsystems
//! and handle-based `SampleArena` reads.

use crate::algorithm::{resolved_vast_algorithm, AlgorithmDef, SlotInput};
use crate::asr::Asr;
use crate::control_schedule::{
    OriginalLocalControlClock, OriginalLocalControlCursor, OriginalLocalControlGroup,
};
use crate::control_sources::{
    depth_byte_to_real, BlockMod, CommonJson, ControlSources, CtlSrc, FunConfig, FunState,
    LayerControls, ModTarget,
};
use crate::dsp::{
    balance::HobbesBalanceVoice,
    dist_wrap::HobbesDistWrapVoice,
    four_pole::HobbesFourPoleVoice,
    gain_mix::HobbesGainMixVoice,
    lp_shapemod69::HobbesLowpassShapeModVoice,
    oscillators::{HobbesOscillatorVoice, HobbesWaveKind},
    owner64_74::{HobbesShape2Voice, HobbesShapeModVoice, HobbesTwoParamVoice},
    pwm22::HobbesPwmVoice,
    shaper19::HobbesShaperVoice,
};
use crate::envelope::Envelope;
use crate::envelope_control::{EnvelopeControls, EnvelopeFirmwareBases, EnvelopeRateControl};
use crate::fixed_point::VastSample;
use crate::fun::{FunCallbackScratch, FunConstants, FunFunctions, FunSourceMemory};
use crate::hobbes_frame::{HobbesCommandPublication, HobbesControlStep};
use crate::lfo::{LfoConfig, LfoControlWords};
use crate::natural_envelope::{
    NaturalAmplitudeProjection, NaturalEnvelope, NaturalEnvelopeSegment, NaturalFirmwareAmplitude,
    NaturalFirmwarePitchParameters, NaturalFirmwareTrajectory, NaturalReleaseRetirement,
    OriginalVoiceFlags18, VoiceEnvelopeCallback,
};
use crate::owner_command::{OriginalOwnerCommandContext, OriginalOwnerCommandParameters, OwnerFamily};
use crate::patch::{velocity_trigger_value, PatchConfig, SlotType};
use crate::sample_player::{PlaybackMode, SampleArena, SamplePlayer, SampleZone};
use crate::terminal_output::{
    NaturalFirmwareAmpParameters, OriginalAmpContextDefaults, OriginalAmpGetter, OriginalChannelVolume,
    OriginalOutputPan, OriginalTerminalAmpParameters, OriginalVoiceSelectionWord, StereoFrame,
    VoiceSelectionInputs,
};

pub const CONTROL_RATE: usize = 882;
const UNITY_Q23: i32 = 1 << 23;

#[inline]
fn pad_gain_q23(pad_idx: i32) -> i32 {
    const PAD_DB: [f32; 4] = [0.0, 6.0, 12.0, 18.0];
    let db = PAD_DB[pad_idx.clamp(0, 3) as usize];
    (10.0f32.powf(-db / 20.0) * (UNITY_Q23 as f32)) as i32
}

#[inline]
fn gain_q23_from_db(db: f32) -> i32 {
    let clamped = db.clamp(-96.0, 48.0);
    let linear = 10.0f64.powf((clamped as f64) / 20.0);
    let scaled = linear * (UNITY_Q23 as f64);
    scaled.clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

#[inline]
fn apply_gain_q23(sample: VastSample, gain: i32) -> VastSample {
    let wide = ((sample.raw as i64) * (gain as i64)) >> 23;
    VastSample::new(VastSample::clamp(
        wide.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
    ))
}

#[inline]
fn extended_terminal_gain(db: f32) -> Option<f64> {
    if db > 48.0 {
        Some(10.0f64.powf((db as f64) / 20.0))
    } else {
        None
    }
}

#[inline]
fn extended_terminal_sample(
    sample: VastSample,
    gain: f64,
    envelope_raw: i32,
    wire_gain: f64,
) -> VastSample {
    let env = (envelope_raw as f64) / (UNITY_Q23 as f64);
    let scaled = ((sample.raw as f64) * gain * env * wire_gain).floor();
    let clamped = scaled.clamp(VastSample::MIN_RAW as f64, VastSample::MAX_RAW as f64) as i32;
    VastSample::new(clamped)
}

#[derive(Debug, Clone, Copy)]
struct SampleGainBinding {
    keymap: i8,
    header_normal: Option<i8>,
    header_alt: Option<i8>,
    flags: u8,
}

#[derive(Clone)]
pub struct Voice {
    pub note: i32,
    pub midi_channel: usize,
    pub patch_id: usize,
    pub allocation_serial: u64,
    pub base_note: i32,
    pub note_velocity: f32,

    pub algorithm: &'static AlgorithmDef,
    pub slot_types: [SlotType; 4],
    pub slot_functions: [Option<i32>; 4],
    pub slot_input_pads: [i32; 4],
    pub mixer_pad_gains: [i32; 4],
    pub slot_gains: [i32; 4],
    pub velocity_gain: f32,

    pub has_panner: bool,
    pub has_dual_amp: bool,
    pub has_balance_amp: bool,
    pub has_output_assignment: bool,
    pub panner_position: f32,
    pub balance_amp_position: f32,
    pub balance_amp_gain: i32,
    pub balance_amp_extended_gain: Option<f64>,
    pub balance_amp_pad_gain: i32,
    pub dual_amp_lower_gain: i32,
    pub dual_amp_upper_gain: i32,
    pub dual_amp_lower_extended_gain: Option<f64>,
    pub dual_amp_upper_extended_gain: Option<f64>,
    pub dual_amp_lower_pad_gain: i32,
    pub dual_amp_upper_pad_gain: i32,
    pub dual_amp_getter_parameters: Vec<NaturalFirmwareAmpParameters>,
    pub dual_amp_getter_routes: [u32; 2],

    pub output_upper_pair: usize,
    pub output_lower_pair: usize,
    pub output_upper_mode: String,
    pub output_lower_mode: String,
    pub output_upper_pan: f32,
    pub output_lower_pan: f32,
    pub output_upper_gain: f32,
    pub output_lower_gain: f32,

    pub effect_input: StereoFrame,
    pub separate_output_b: StereoFrame,
    pub separate_output_c: StereoFrame,
    pub separate_output_d: StereoFrame,
    pub host_dry_output: StereoFrame,

    pub sample_player: SamplePlayer,
    pub sample_source_expected: bool,
    pub amp_env: Envelope,
    pub env2: Envelope,
    pub filter_env: Envelope,
    pub natural_envelope: Option<NaturalEnvelope>,
    pub natural_retirement: Option<NaturalReleaseRetirement>,
    pub natural_retirement_counter: i16,
    pub envelope_controls: EnvelopeControls,
    pub captured_envelope_firmware_bases: Option<EnvelopeFirmwareBases>,
    pub envelope_rates_dirty: bool,

    pub control_sources: ControlSources,
    pub lfo1_config: LfoConfig,
    pub lfo2_config: LfoConfig,
    pub original_lfo1: Option<LfoControlWords>,
    pub original_lfo2: Option<LfoControlWords>,
    pub lfo_scratch: FunCallbackScratch,
    pub asr1: Asr,
    pub asr2: Asr,
    pub fun_configs: [FunConfig; 4],
    pub fun_states: [FunState; 4],
    pub original_fun_pair_ingress: [Option<FunCallbackScratch>; 2],
    pub original_fun_pair_exits: [Option<FunCallbackScratch>; 2],
    pub original_fun_constructor_aux_longs: [Option<i32>; 2],
    pub original_fun_constructor_source120_long: Option<i32>,
    pub original_aux_sources_published: bool,
    pub original_aux_provider_init_pending: bool,
    pub program_globals_active: bool,
    pub rand_v1_state: u64,
    pub rand_v2_state: u64,

    pub common: CommonJson,
    pub layer_controls: LayerControls,
    pub block_mods: Vec<BlockMod>,
    pub delay_samples_remaining: usize,
    pub physical_key_released: bool,
    pub pending_release: bool,
    pub frozen: bool,
    pub sostenuto_held: bool,
    pub attack_state_pending_clear: bool,
    pub alternate_start_control: usize,
    pub alternate_start_continuous: bool,
    pub alternate_sense_reversed: bool,
    pub normal_natural_segments: Option<Vec<NaturalEnvelopeSegment>>,
    pub alternate_natural_segments: Option<Vec<NaturalEnvelopeSegment>>,

    pub current_bend_cents: f32,
    pub master_pitch_cents: f32,
    pub glide_cents: f32,
    pub glide_step_cents: f32,
    pub routed_source_pitch: f32,
    pub source_ratio_base_frequency_hz: f32,
    pub source_noise_state: Option<u32>,
    pub control_counter: usize,

    pub original_local_control_graph: bool,
    pub original_local_control_clock: OriginalLocalControlClock,
    pub original_local_control_cursor: OriginalLocalControlCursor,
    pub original_voice_selection_cursor: OriginalLocalControlCursor,
    pub original_note_word: i16,
    pub natural_attack_velocity_word: Option<i16>,
    pub original_release_velocity_word: u16,
    pub original_channel_d2_word: i16,
    pub original_channel_d4_word: i16,
    pub original_note_on_d2_byte: i8,
    pub original_channel_key_boundary: u8,
    pub original_channel_volume_word: i16,
    pub original_channel_volume_linear: f64,
    pub original_pedal_mask: u8,
    pub original_held_stage_mask: u8,
    pub original_portamento_eligible: bool,
    pub original_natural_release_marker: bool,
    pub original_natural_retained_release_slope_hi: Option<u16>,
    pub original_voice_selection_word: OriginalVoiceSelectionWord,
    pub original_voice_82_source_offset: Option<usize>,
    pub original_voice82_channel_word: Option<i16>,
    pub original_voice82: Option<i16>,
    pub original_terminal_selection_gain_word: Option<i16>,

    pub natural_pitch_parameters: Option<NaturalFirmwarePitchParameters>,
    pub natural_coefficient_base: Option<i32>,
    pub natural_header_max_pitch: Option<i16>,
    pub natural_header_flags: Option<u8>,
    pub natural_channel_pitch_word: i16,
    pub natural_keymap_tuning_word: i16,
    pub natural_keymap_absolute_word: Option<i16>,
    pub natural_master_word: Option<i16>,
    pub natural_intonation_word: i16,
    pub natural_intonation_qualified: bool,
    pub natural_playback_mode: u8,
    pub natural_bend_word: i16,

    sample_gain_binding: Option<SampleGainBinding>,
    pub original_sample_gain_word: Option<i16>,
    pub original_sample_linear_gain: f32,
    pub original_sample_marker_flags: Option<u8>,

    pub original_amp_parameters: Option<NaturalFirmwareAmpParameters>,
    pub original_amp_compiler_class: Option<i32>,
    pub original_amp_initial_gain_word: Option<i32>,
    pub original_amp_getter_word: Option<u32>,
    pub original_amp_last_command_word: Option<u16>,
    pub original_combined_amp_gain_q23: Option<i32>,
    pub original_amp_refresh_pending: bool,
    pub original_terminal_amp_parameters: Option<OriginalTerminalAmpParameters>,
    pub original_terminal_initial_gains: Option<[i32; 2]>,
    pub original_terminal_gain_q23: Option<[i32; 2]>,

    pub original_owner_command_parameters: Option<OriginalOwnerCommandParameters>,
    pub original_lowpass2_parameters: Option<OriginalOwnerCommandParameters>,
    pub original_shelf_f2_parameters: Option<OriginalOwnerCommandParameters>,
    pub original_lowpass_shape_mod69_parameters: Option<OriginalOwnerCommandParameters>,
    pub original_two_param_parameters: Option<OriginalOwnerCommandParameters>,
    pub original_one_pole_parameters: Vec<OriginalOwnerCommandParameters>,
    pub original_shaper_parameters: Vec<OriginalOwnerCommandParameters>,
    pub original_dist_wrap_parameters: Vec<OriginalOwnerCommandParameters>,
    pub original_pwm_parameters: Vec<OriginalOwnerCommandParameters>,
    pub original_gain_mix_parameters: Vec<OriginalOwnerCommandParameters>,
    pub original_oscillator_parameters: Vec<OriginalOwnerCommandParameters>,

    pub hobbes_four_pole: Option<HobbesFourPoleVoice>,
    pub hobbes_four_pole_host_context: bool,
    pub hobbes_lowpass2: Option<HobbesFourPoleVoice>,
    pub hobbes_shelf_f2: Option<HobbesFourPoleVoice>,
    pub hobbes_two_param: Option<HobbesTwoParamVoice>,
    pub hobbes_lowpass_shape_mod: Option<HobbesLowpassShapeModVoice>,
    pub hobbes_shape_mod: Option<HobbesShapeModVoice>,
    pub hobbes_shape_mod_host_context: bool,
    pub hobbes_shape2: Option<HobbesShape2Voice>,
    pub hobbes_shape2_host_context: bool,
    pub hobbes_balance: Option<HobbesBalanceVoice>,
    pub hobbes_shaper: [Option<HobbesShaperVoice>; 3],
    pub hobbes_one_pole: [Option<HobbesFourPoleVoice>; 3],
    pub hobbes_dist_wrap: [Option<HobbesDistWrapVoice>; 3],
    pub hobbes_pwm: [Option<HobbesPwmVoice>; 3],
    pub hobbes_gain_mix: [Option<HobbesGainMixVoice>; 3],
    pub hobbes_oscillator: [Option<HobbesOscillatorVoice>; 3],

    pub source_signal: VastSample,
    pub bus: [VastSample; 4],
    pub dual_amp_lower_input: VastSample,
    pub dual_amp_upper_input: VastSample,
    pub dual_amp_lower_output: VastSample,
    pub dual_amp_upper_output: VastSample,
}

impl Default for Voice {
    fn default() -> Self {
        Self::new()
    }
}

impl Voice {
    pub fn new() -> Self {
        Self {
            note: -1,
            midi_channel: 0,
            patch_id: 0,
            allocation_serial: 0,
            base_note: 60,
            note_velocity: 0.0,
            algorithm: resolved_vast_algorithm(1),
            slot_types: [SlotType::Passthrough; 4],
            slot_functions: [None; 4],
            slot_input_pads: [UNITY_Q23; 4],
            mixer_pad_gains: [UNITY_Q23; 4],
            slot_gains: [UNITY_Q23; 4],
            velocity_gain: 1.0,
            has_panner: false,
            has_dual_amp: false,
            has_balance_amp: false,
            has_output_assignment: false,
            panner_position: 0.0,
            balance_amp_position: 0.0,
            balance_amp_gain: UNITY_Q23,
            balance_amp_extended_gain: None,
            balance_amp_pad_gain: UNITY_Q23,
            dual_amp_lower_gain: UNITY_Q23,
            dual_amp_upper_gain: UNITY_Q23,
            dual_amp_lower_extended_gain: None,
            dual_amp_upper_extended_gain: None,
            dual_amp_lower_pad_gain: UNITY_Q23,
            dual_amp_upper_pad_gain: UNITY_Q23,
            dual_amp_getter_parameters: Vec::new(),
            dual_amp_getter_routes: [0, 0],
            output_upper_pair: 0,
            output_lower_pair: 0,
            output_upper_mode: "Fixed".to_string(),
            output_lower_mode: "Fixed".to_string(),
            output_upper_pan: 0.0,
            output_lower_pan: 0.0,
            output_upper_gain: 1.0,
            output_lower_gain: 1.0,
            effect_input: StereoFrame::ZERO,
            separate_output_b: StereoFrame::ZERO,
            separate_output_c: StereoFrame::ZERO,
            separate_output_d: StereoFrame::ZERO,
            host_dry_output: StereoFrame::ZERO,
            sample_player: SamplePlayer::new(),
            sample_source_expected: false,
            amp_env: Envelope::new(),
            env2: Envelope::new(),
            filter_env: Envelope::new(),
            natural_envelope: None,
            natural_retirement: None,
            natural_retirement_counter: 0,
            envelope_controls: EnvelopeControls::default(),
            captured_envelope_firmware_bases: None,
            envelope_rates_dirty: false,
            control_sources: ControlSources::new(),
            lfo1_config: LfoConfig::default(),
            lfo2_config: LfoConfig::default(),
            original_lfo1: None,
            original_lfo2: None,
            lfo_scratch: FunCallbackScratch::default(),
            asr1: Asr::new(),
            asr2: Asr::new(),
            fun_configs: [FunConfig::default(); 4],
            fun_states: [FunState::default(); 4],
            original_fun_pair_ingress: [None, None],
            original_fun_pair_exits: [None, None],
            original_fun_constructor_aux_longs: [None, None],
            original_fun_constructor_source120_long: None,
            original_aux_sources_published: false,
            original_aux_provider_init_pending: false,
            program_globals_active: false,
            rand_v1_state: 0x1234_5678,
            rand_v2_state: 0x8765_4321,
            common: CommonJson::default(),
            layer_controls: LayerControls::default(),
            block_mods: Vec::new(),
            delay_samples_remaining: 0,
            physical_key_released: false,
            pending_release: false,
            frozen: false,
            sostenuto_held: false,
            attack_state_pending_clear: false,
            alternate_start_control: CtlSrc::OFF,
            alternate_start_continuous: false,
            alternate_sense_reversed: false,
            normal_natural_segments: None,
            alternate_natural_segments: None,
            current_bend_cents: 0.0,
            master_pitch_cents: 0.0,
            glide_cents: 0.0,
            glide_step_cents: 0.0,
            routed_source_pitch: 0.0,
            source_ratio_base_frequency_hz: 440.0,
            source_noise_state: None,
            control_counter: 0,
            original_local_control_graph: false,
            original_local_control_clock: OriginalLocalControlClock::new(44_100),
            original_local_control_cursor: OriginalLocalControlCursor::default(),
            original_voice_selection_cursor: OriginalLocalControlCursor::default(),
            original_note_word: 60 * 256,
            natural_attack_velocity_word: None,
            original_release_velocity_word: 0,
            original_channel_d2_word: 0,
            original_channel_d4_word: 0,
            original_note_on_d2_byte: 0,
            original_channel_key_boundary: 0,
            original_channel_volume_word: 0,
            original_channel_volume_linear: 1.0,
            original_pedal_mask: 0,
            original_held_stage_mask: 0,
            original_portamento_eligible: false,
            original_natural_release_marker: false,
            original_natural_retained_release_slope_hi: None,
            original_voice_selection_word: OriginalVoiceSelectionWord::default(),
            original_voice_82_source_offset: None,
            original_voice82_channel_word: None,
            original_voice82: None,
            original_terminal_selection_gain_word: None,
            natural_pitch_parameters: None,
            natural_coefficient_base: None,
            natural_header_max_pitch: None,
            natural_header_flags: None,
            natural_channel_pitch_word: 0,
            natural_keymap_tuning_word: 0,
            natural_keymap_absolute_word: None,
            natural_master_word: Some(0),
            natural_intonation_word: 0,
            natural_intonation_qualified: true,
            natural_playback_mode: 0,
            natural_bend_word: 0,
            sample_gain_binding: None,
            original_sample_gain_word: None,
            original_sample_linear_gain: 1.0,
            original_sample_marker_flags: None,
            original_amp_parameters: None,
            original_amp_compiler_class: None,
            original_amp_initial_gain_word: None,
            original_amp_getter_word: None,
            original_amp_last_command_word: None,
            original_combined_amp_gain_q23: None,
            original_amp_refresh_pending: false,
            original_terminal_amp_parameters: None,
            original_terminal_initial_gains: None,
            original_terminal_gain_q23: None,
            original_owner_command_parameters: None,
            original_lowpass2_parameters: None,
            original_shelf_f2_parameters: None,
            original_lowpass_shape_mod69_parameters: None,
            original_two_param_parameters: None,
            original_one_pole_parameters: Vec::new(),
            original_shaper_parameters: Vec::new(),
            original_dist_wrap_parameters: Vec::new(),
            original_pwm_parameters: Vec::new(),
            original_gain_mix_parameters: Vec::new(),
            original_oscillator_parameters: Vec::new(),
            hobbes_four_pole: None,
            hobbes_four_pole_host_context: false,
            hobbes_lowpass2: None,
            hobbes_shelf_f2: None,
            hobbes_two_param: None,
            hobbes_lowpass_shape_mod: None,
            hobbes_shape_mod: None,
            hobbes_shape_mod_host_context: false,
            hobbes_shape2: None,
            hobbes_shape2_host_context: false,
            hobbes_balance: None,
            hobbes_shaper: [None, None, None],
            hobbes_one_pole: [None, None, None],
            hobbes_dist_wrap: [None, None, None],
            hobbes_pwm: [None, None, None],
            hobbes_gain_mix: [None, None, None],
            hobbes_oscillator: [None, None, None],
            source_signal: VastSample::ZERO,
            bus: [VastSample::ZERO; 4],
            dual_amp_lower_input: VastSample::ZERO,
            dual_amp_upper_input: VastSample::ZERO,
            dual_amp_lower_output: VastSample::ZERO,
            dual_amp_upper_output: VastSample::ZERO,
        }
    }

    #[inline]
    pub fn active(&self) -> bool {
        self.note >= 0
    }

    #[inline]
    pub fn original_voice_flags18(&self) -> u8 {
        let mut flags = self.original_pedal_mask & !1u8;
        if !self.physical_key_released || self.original_natural_release_marker {
            flags |= 1;
        }
        flags |= self.original_held_stage_mask & 48;
        flags
    }

    #[inline]
    fn has_f4_hobbes_owner(&self) -> bool {
        self.hobbes_four_pole.is_some()
            || self.hobbes_balance.is_some()
            || self.hobbes_shape_mod.is_some()
            || self.hobbes_shape2.is_some()
    }

    #[inline]
    fn combined_amp_owns_gain(&self) -> bool {
        if self.has_f4_hobbes_owner() || self.has_dual_amp || self.has_balance_amp {
            return false;
        }
        let last_page = self.algorithm.nodes.last().map(|n| n.page).unwrap_or(4);
        if last_page != 4 {
            return false;
        }
        let st = self.slot_types[3];
        matches!(
            st,
            SlotType::Amp | SlotType::Mixer | SlotType::MultiplyAmp | SlotType::ShaperAmp
        ) && self.original_amp_parameters.is_some()
    }

    #[inline]
    fn original_terminal_owns_gain(&self) -> bool {
        if self.hobbes_balance.is_some() {
            return false;
        }
        (self.has_dual_amp || self.has_balance_amp)
            && self.original_terminal_amp_parameters.is_some()
            && self.original_sample_gain_word.is_some()
            && self.original_terminal_initial_gains.is_some()
            && self.natural_attack_velocity_word.is_some()
            && self.original_amplitude_level().is_some()
    }

    #[inline]
    fn sample_reader_applies_zone_volume(&self) -> bool {
        !(self.has_f4_hobbes_owner()
            || self.combined_amp_owns_gain()
            || self.original_terminal_gain_q23.is_some())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn note_on(
        &mut self,
        midi: i32,
        velocity: f32,
        patch: &PatchConfig,
        channel: usize,
        defer_fun_init: bool,
        attack_velocity_word: Option<i16>,
        original_channel_pitch: i16,
        note_word: Option<i16>,
        original_voice82_channel_word: Option<i16>,
    ) {
        self.original_voice_selection_word.reserve();
        self.original_voice82 = None;
        self.original_terminal_selection_gain_word = None;
        self.original_release_velocity_word = 0;
        self.original_voice_82_source_offset = patch
            .layer_controls
            .original_voice_82_source
            .map(|s| (s as usize) << 3);
        self.original_voice82_channel_word = original_voice82_channel_word.or_else(|| {
            patch.layer_controls.original_voice_82_source.and_then(|src| {
                if src as usize == CtlSrc::OFF {
                    Some(0)
                } else {
                    FunConstants::word(src as i32).map(|w| w as i16)
                }
            })
        });
        self.natural_retirement = None;

        self.original_owner_command_parameters = patch.original_owner_command_parameters.clone();
        self.original_lowpass2_parameters = patch.original_lowpass2_parameters.clone();
        self.original_shelf_f2_parameters = patch.original_shelf_f2_parameters.clone();
        self.original_lowpass_shape_mod69_parameters =
            patch.original_lowpass_shape_mod69_parameters.clone();
        self.original_two_param_parameters = patch.original_two_param_parameters.clone();
        self.original_one_pole_parameters = patch.original_one_pole_parameters.clone();
        self.original_shaper_parameters = patch.original_shaper_parameters.clone();
        self.original_dist_wrap_parameters = patch.original_dist_wrap_parameters.clone();
        self.original_pwm_parameters = patch.original_pwm_parameters.clone();
        self.original_gain_mix_parameters = patch.original_gain_mix_parameters.clone();
        self.original_oscillator_parameters = patch.original_oscillator_parameters.clone();

        self.hobbes_four_pole = None;
        self.hobbes_lowpass2 = None;
        self.hobbes_shelf_f2 = None;
        self.hobbes_two_param = None;
        self.hobbes_lowpass_shape_mod = None;
        self.hobbes_shape_mod = None;
        self.hobbes_shape2 = None;
        self.hobbes_balance = None;
        self.hobbes_shaper = [None, None, None];
        self.hobbes_one_pole = [None, None, None];
        self.hobbes_dist_wrap = [None, None, None];
        self.hobbes_pwm = [None, None, None];
        self.hobbes_gain_mix = [None, None, None];
        self.hobbes_oscillator = [None, None, None];

        self.original_local_control_graph = patch.original_local_control_graph;
        self.original_local_control_clock = OriginalLocalControlClock::new(44_100);
        self.original_local_control_cursor = OriginalLocalControlCursor::default();
        self.original_voice_selection_cursor = OriginalLocalControlCursor::default();

        if self.original_aux_sources_published {
            self.original_fun_constructor_aux_longs[0] =
                self.env2.original_auxiliary.as_ref().map(|a| a.level);
            self.original_fun_constructor_aux_longs[1] =
                self.filter_env.original_auxiliary.as_ref().map(|a| a.level);
        }
        let prior_source120 = self.modeled_fun_source_long(CtlSrc::AMP_ENV);
        self.original_fun_constructor_source120_long = prior_source120;
        self.original_natural_retained_release_slope_hi = prior_source120.map(|l| l as u16);

        let scaled_vel = velocity.clamp(0.0, 1.0) * 127.0;
        let prior_lfo1 = self.original_lfo1.clone();
        let prior_lfo2 = self.original_lfo2.clone();
        let orig_vel_word = attack_velocity_word.or_else(|| {
            if (scaled_vel - scaled_vel.round()).abs() < 0.0001 {
                Some(EnvelopeRateControl::midi_velocity_word(
                    scaled_vel.round() as i32
                ))
            } else {
                None
            }
        });
        self.note = midi;
        self.original_note_word = note_word.unwrap_or((midi * 256) as i16);
        self.midi_channel = channel.min(15);
        self.base_note = midi;
        self.note_velocity = velocity;

        self.dual_amp_lower_input = VastSample::ZERO;
        self.dual_amp_upper_input = VastSample::ZERO;
        self.dual_amp_lower_output = VastSample::ZERO;
        self.dual_amp_upper_output = VastSample::ZERO;

        self.algorithm = resolved_vast_algorithm(patch.algorithm_number);
        self.slot_types = patch.slot_types;
        self.slot_functions = patch.slot_functions;
        self.has_panner = patch.has_panner;
        self.has_dual_amp = patch.has_dual_amp;
        self.dual_amp_getter_parameters = patch.dual_amp_getter_parameters.clone();
        self.dual_amp_getter_routes = [0, 0];
        self.has_balance_amp = patch.has_balance_amp;
        self.panner_position = patch.panner_position;

        self.has_output_assignment = patch.has_output_assignment;
        self.output_upper_pair = patch.output_upper_pair;
        self.output_lower_pair = patch.output_lower_pair;
        self.output_upper_mode = patch.output_upper_mode.clone();
        self.output_lower_mode = patch.output_lower_mode.clone();
        self.output_upper_pan = patch.output_upper_pan;
        self.output_lower_pan = patch.output_lower_pan;
        self.output_upper_gain = patch.output_upper_gain;
        self.output_lower_gain = patch.output_lower_gain;

        if self.has_dual_amp {
            let lower_db = patch.dual_amp_lower_db
                + (patch.dual_amp_lower_kscale as f32 / 50.0) * ((midi - 60) as f32)
                + (patch.dual_amp_lower_vscale as f32) * (velocity - 1.0);
            let upper_db = patch.dual_amp_upper_db
                + (patch.dual_amp_upper_kscale as f32 / 50.0) * ((midi - 60) as f32)
                + (patch.dual_amp_upper_vscale as f32) * (velocity - 1.0);
            self.dual_amp_lower_gain = gain_q23_from_db(lower_db);
            self.dual_amp_lower_extended_gain = extended_terminal_gain(lower_db);
            self.dual_amp_upper_gain = gain_q23_from_db(upper_db);
            self.dual_amp_upper_extended_gain = extended_terminal_gain(upper_db);
            self.dual_amp_lower_pad_gain = pad_gain_q23(patch.dual_amp_lower_pad);
            self.dual_amp_upper_pad_gain = pad_gain_q23(patch.dual_amp_upper_pad);
        }
        if self.has_balance_amp {
            let key_pct = (patch.balance_amp_kscale as f32 / 5.0) * ((midi - 60) as f32);
            let vel_pct = depth_byte_to_real(patch.balance_amp_vscale, 9) * velocity;
            self.balance_amp_position =
                (patch.balance_amp_position + key_pct + vel_pct).clamp(-100.0, 100.0);
            let amp_db = patch.balance_amp_gain_db
                + (patch.balance_amp_gain_kscale as f32 / 50.0) * ((midi - 60) as f32)
                + (patch.balance_amp_gain_vscale as f32) * (velocity - 1.0);
            self.balance_amp_gain = gain_q23_from_db(amp_db);
            self.balance_amp_extended_gain = extended_terminal_gain(amp_db);
            self.balance_amp_pad_gain = pad_gain_q23(patch.balance_amp_pad);
        }

        self.slot_input_pads = [UNITY_Q23; 4];
        self.mixer_pad_gains = [UNITY_Q23; 4];
        self.slot_gains = [UNITY_Q23; 4];
        for p in 0..4 {
            let pg = pad_gain_q23(patch.page_pads[p]);
            let fid = patch.slot_functions[p].unwrap_or(0);
            let is_two_wire = matches!(fid, 41 | 42 | 43 | 44 | 48 | 49 | 75 | 38 | 39 | 66 | 67);
            if is_two_wire {
                self.mixer_pad_gains[p] = pg;
            } else {
                self.slot_input_pads[p] = pg;
            }
            if matches!(
                self.slot_types[p],
                SlotType::Amp | SlotType::Mixer | SlotType::MultiplyAmp | SlotType::ShaperAmp
            ) {
                let db = patch.amp_coarse_db
                    + (patch.amp_kscale as f32 / 50.0) * ((midi - 60) as f32);
                self.slot_gains[p] = gain_q23_from_db(db);
            }
        }
        let vel_db = (patch.amp_vscale as f32) * (velocity.clamp(0.0, 1.0) - 1.0);
        self.velocity_gain = 10.0f32.powf(vel_db / 20.0);

        self.original_amp_parameters = patch.original_amp_parameters;
        self.original_amp_compiler_class = patch.original_amp_compiler_class;
        self.original_amp_initial_gain_word = None;
        self.original_amp_getter_word = None;
        self.original_amp_last_command_word = None;
        self.original_combined_amp_gain_q23 = None;
        self.original_amp_refresh_pending = false;
        self.original_terminal_amp_parameters = patch.original_terminal_amp_parameters;
        self.original_terminal_initial_gains = None;
        self.original_terminal_gain_q23 = None;

        self.control_sources.reset();
        if let Some(ref l1) = prior_lfo1 {
            self.control_sources.values[CtlSrc::LFO1] = l1.value();
            self.control_sources.values[CtlSrc::LFO1_PHASE] = l1.phase_value();
        }
        if let Some(ref l2) = prior_lfo2 {
            self.control_sources.values[CtlSrc::LFO2] = l2.value();
            self.control_sources.values[CtlSrc::LFO2_PHASE] = l2.phase_value();
        }
        let norm_vel = velocity.clamp(0.0, 1.0);
        self.control_sources.values[CtlSrc::ATT_VEL] = orig_vel_word
            .map(|w| (w as f32) / 32_768.0)
            .unwrap_or(norm_vel);
        self.control_sources.values[CtlSrc::BI_ATT_VEL] = orig_vel_word
            .map(|w| (((w as i32) - 16_384) * 2) as f32 / 32_768.0)
            .unwrap_or(norm_vel * 2.0 - 1.0);
        self.control_sources.values[CtlSrc::KEY_NUM] = (midi as f32) / 127.0;
        self.control_sources.values[CtlSrc::KEY_STATE] = 1.0;
        self.control_sources.values[CtlSrc::NOTE_ST] = 1.0;
        self.control_sources.values[CtlSrc::ATTACK_ST] = 1.0;
        self.control_sources.values[CtlSrc::RELEASE_ST] = 0.0;
        self.control_sources.values[CtlSrc::VTRIG1] =
            velocity_trigger_value(patch.vtrig1_level, patch.vtrig1_reversed, norm_vel);
        self.control_sources.values[CtlSrc::VTRIG2] =
            velocity_trigger_value(patch.vtrig2_level, patch.vtrig2_reversed, norm_vel);
        self.attack_state_pending_clear = true;
        self.rand_v1_state = ((midi as u64).wrapping_mul(2_654_435_761)) ^ 0x1234_5678;
        self.rand_v2_state = ((midi as u64).wrapping_mul(2_246_822_519)) ^ 0x8765_4321;

        self.physical_key_released = false;
        self.original_pedal_mask = 0;
        self.original_held_stage_mask = (if patch.layer_controls.hold_attack { 16 } else { 0 })
            | (if patch.layer_controls.hold_sustain { 32 } else { 0 });
        self.original_portamento_eligible = true;
        self.original_natural_release_marker = false;
        self.original_note_on_d2_byte = ((self.original_channel_d2_word as u16) >> 8) as i8;

        self.sample_player = SamplePlayer::new();
        self.sample_source_expected = patch.expects_sample_source;
        self.source_noise_state = None;
        self.sample_gain_binding = None;
        self.original_sample_gain_word = None;
        self.original_sample_linear_gain = 1.0;
        self.original_sample_marker_flags = None;
        self.alternate_start_control = patch.alternate_start_control;
        self.alternate_start_continuous = patch.alternate_start_continuous;
        self.alternate_sense_reversed = false;
        self.normal_natural_segments = None;
        self.alternate_natural_segments = None;

        self.natural_playback_mode = match patch.playback_mode {
            PlaybackMode::Normal => 0,
            PlaybackMode::Reverse => 2,
            PlaybackMode::Bidirect => 4,
            PlaybackMode::Noise => 6,
        };

        if let Some(zone_idx) = patch.sample_zone_index(
            midi,
            velocity,
            original_channel_pitch,
            orig_vel_word,
            Some(self.original_note_word),
        ) {
            let zone = &patch.sample_zones[zone_idx];
            let played_note = patch.sample_playback_note(midi, velocity);
            self.source_ratio_base_frequency_hz = 440.0 * 2.0f32.powf((played_note - 69.0) / 12.0);
            let fine_hz = Self::original_sample_fine_hz_cents(
                patch,
                self.original_note_word,
                orig_vel_word,
                velocity,
                original_channel_pitch,
                Some(zone),
            );
            let static_index = Self::sample_pitch_index_without_fine_hz(
                patch,
                zone,
                midi,
                played_note,
                velocity,
                orig_vel_word,
            );
            self.sample_player.configure(
                zone,
                played_note,
                fine_hz,
                patch.playback_mode,
                static_index,
            );
            self.bind_original_sample_gain(zone, patch.keymap_lookup.and_then(|l| l.method));
            self.normal_natural_segments = zone.natural_envelope.clone();
            self.alternate_natural_segments = zone.alternate_natural_envelope.clone();
            self.alternate_sense_reversed = zone.alternate_sense_reversed;
        }
        if patch.playback_mode == PlaybackMode::Noise {
            self.sample_source_expected = false;
            self.sample_player = SamplePlayer::new();
            let hz = 440.0f32 * 2.0f32.powf(((midi - 69) as f32) / 12.0);
            let inc = ((hz / 44_100.0) * 4_294_967_296.0) as u32;
            self.source_noise_state = Some(inc | 1);
        }
        self.control_sources.values[CtlSrc::PB_RATE] = self.sample_player.playback_rate_control();

        self.lfo1_config = patch.lfo1;
        self.lfo2_config = patch.lfo2;
        self.original_lfo1 = LfoControlWords::new(
            patch.lfo1.shape_raw,
            patch.lfo1.min_rate,
            patch.lfo1.max_rate,
            patch.lfo1.phase,
        );
        self.original_lfo2 = LfoControlWords::new(
            patch.lfo2.shape_raw,
            patch.lfo2.min_rate,
            patch.lfo2.max_rate,
            patch.lfo2.phase,
        );
        self.lfo_scratch = FunCallbackScratch::default();

        self.asr1.configure(patch.asr1);
        self.asr2.configure(patch.asr2);
        self.fun_configs = patch.funs;
        self.fun_states = [FunState::default(); 4];
        self.original_fun_pair_ingress = [None, None];
        self.original_fun_pair_exits = [None, None];
        self.block_mods = patch.block_mods.clone();
        for m in &mut self.block_mods {
            match m.target {
                ModTarget::DualAmpLowerGainDB => {
                    let key_db = (patch.dual_amp_lower_kscale as f32 / 50.0) * ((midi - 60) as f32);
                    let vel_db = (patch.dual_amp_lower_vscale as f32) * (velocity - 1.0);
                    m.base_value += key_db + vel_db;
                }
                ModTarget::DualAmpUpperGainDB => {
                    let key_db = (patch.dual_amp_upper_kscale as f32 / 50.0) * ((midi - 60) as f32);
                    let vel_db = (patch.dual_amp_upper_vscale as f32) * (velocity - 1.0);
                    m.base_value += key_db + vel_db;
                }
                ModTarget::BalanceAmpGainDB => {
                    let key_db = (patch.balance_amp_gain_kscale as f32 / 50.0) * ((midi - 60) as f32);
                    let vel_db = (patch.balance_amp_gain_vscale as f32) * (velocity - 1.0);
                    m.base_value += key_db + vel_db;
                }
                ModTarget::AmpGainDB => {
                    let key_db = (patch.amp_kscale as f32 / 50.0) * ((midi - 60) as f32);
                    m.base_value += key_db;
                }
                _ => {}
            }
        }

        self.bus = [VastSample::ZERO; 4];
        self.source_signal = VastSample::ZERO;

        self.natural_envelope = None;
        self.natural_coefficient_base = None;
        self.natural_pitch_parameters = None;
        self.natural_header_max_pitch = None;
        self.natural_header_flags = None;
        self.natural_channel_pitch_word = original_channel_pitch;
        self.natural_keymap_tuning_word = 0;
        self.natural_keymap_absolute_word = None;
        self.natural_master_word = Some(0);
        self.natural_intonation_word = 0;
        self.natural_intonation_qualified = true;
        self.natural_attack_velocity_word = orig_vel_word;
        self.natural_bend_word = 0;

        if patch.envelope_controls.natural {
            if let Some(zone_idx) = patch.sample_zone_index(
                midi,
                velocity,
                original_channel_pitch,
                orig_vel_word,
                Some(self.original_note_word),
            ) {
                let zone = &patch.sample_zones[zone_idx];
                if (!patch.common.portamento || patch.common.original_portamento_rate().is_some())
                    && zone.keymap_tuning_cents.is_some()
                    && zone.soundfile_max_pitch.is_some()
                    && zone.soundfile_flags.is_some()
                {
                    let tuning = zone.keymap_tuning_cents.unwrap() as i16;
                    let max_pitch = zone.soundfile_max_pitch.unwrap() as i16;
                    let flags = zone.soundfile_flags.unwrap() as u8;
                    if let (Some(params), Some(vw), Some(method)) = (
                        patch.original_pitch_parameters(),
                        orig_vel_word,
                        patch.keymap_lookup.and_then(|l| l.method),
                    ) {
                        if method > 0 && method < 32 && (method & 1) == 1 {
                            self.natural_pitch_parameters = Some(params);
                            self.natural_keymap_tuning_word = tuning;
                            self.natural_keymap_absolute_word = if (method & 0x18) == 0x18 {
                                Some(tuning)
                            } else {
                                None
                            };
                            self.natural_header_max_pitch = Some(max_pitch);
                            self.natural_coefficient_base = Some(params.initial_cents(
                                self.original_note_word,
                                vw,
                                original_channel_pitch,
                                max_pitch,
                                0,
                                0,
                                tuning,
                                self.natural_keymap_absolute_word,
                            ));
                            self.natural_header_flags = Some(flags);
                        }
                    } else if patch.canonical_natural_pitch
                        && tuning == 0
                        && original_channel_pitch == 0
                    {
                        self.natural_coefficient_base =
                            Some(midi * 100 - 1200 - (max_pitch as i32));
                        self.natural_header_flags = Some(flags);
                    }
                }
                if let Some(segs) = zone.natural_envelope.as_ref() {
                    if segs.len() >= 2 {
                        self.natural_envelope = Some(NaturalEnvelope::new(segs.clone()));
                    }
                }
            }
        }

        self.program_globals_active = patch.common.globals && patch.global_modulators.is_some();
        if self.natural_envelope.is_some() {
            if let Some(prior) = self.original_fun_constructor_source120_long {
                self.control_sources.values[CtlSrc::AMP_ENV] =
                    (((prior as u32) >> 16) as f32) / 32_768.0;
            }
        } else {
            self.original_fun_constructor_source120_long = None;
            self.original_natural_retained_release_slope_hi = None;
        }

        self.common = patch.common.clone();
        self.layer_controls = patch.layer_controls.clone();
        self.pending_release = false;
        self.frozen = false;
        self.sostenuto_held = false;
        self.current_bend_cents = 0.0;
        self.master_pitch_cents = 0.0;
        self.glide_cents = 0.0;
        self.routed_source_pitch = 0.0;
        self.control_counter = 0;
        self.envelope_rates_dirty = true;
        self.envelope_controls = patch.envelope_controls.clone();
        self.captured_envelope_firmware_bases = orig_vel_word.and_then(|vw| {
            self.envelope_controls
                .firmware_bases(self.original_note_word, vw)
        });

        self.env2 = patch.env2_envelope.clone();
        self.filter_env = patch.filter_envelope.clone();
        if self.env2.original_auxiliary.is_some() {
            self.envelope_controls.apply(
                &mut self.env2,
                false,
                self.note,
                self.note_velocity,
                &self.control_sources.values,
                self.captured_envelope_firmware_bases,
            );
            self.env2.prepare_original_auxiliary_constructor();
        } else {
            self.env2.trigger();
        }
        if self.filter_env.original_auxiliary.is_some() {
            self.envelope_controls.apply(
                &mut self.filter_env,
                false,
                self.note,
                self.note_velocity,
                &self.control_sources.values,
                self.captured_envelope_firmware_bases,
            );
            self.filter_env.prepare_original_auxiliary_constructor();
        } else {
            self.filter_env.trigger();
        }
        self.original_aux_provider_init_pending = true;
        self.original_aux_sources_published = false;

        self.amp_env = patch.amp_envelope.clone();
        if self.amp_env.original_user_targets.is_some() {
            self.envelope_controls.apply(
                &mut self.amp_env,
                true,
                self.note,
                self.note_velocity,
                &self.control_sources.values,
                self.captured_envelope_firmware_bases,
            );
        }

        self.delay_samples_remaining = (patch.delay_seconds * 44_100.0).max(0.0) as usize;
        if self.delay_samples_remaining == 0 {
            self.amp_env.trigger();
            if self.natural_envelope.is_none() {
                if self.amp_env.segment_index == 1 || self.amp_env.segment_index == 2 {
                    self.original_held_stage_mask &= !16u8;
                }
                if self.amp_env.segment_index == 3 {
                    self.original_held_stage_mask &= !48u8;
                }
            }
        }
        if !defer_fun_init {
            self.complete_deferred_note_on();
        }
    }

    pub fn complete_deferred_note_on(&mut self) {
        self.initialize_funs();
        self.latch_alternate_sample_start();
        self.capture_original_amp_initial_gain();
        self.capture_original_voice_selection_constructor();
        self.configure_hobbes_four_pole();
        self.configure_hobbes_lowpass2();
        self.configure_hobbes_balance();
        self.configure_hobbes_shapers();
        self.configure_hobbes_one_poles();
        self.configure_hobbes_dist_wraps();
        self.configure_hobbes_pwms();
        self.configure_hobbes_oscillators();
        self.configure_hobbes_gain_mixes();
        self.configure_hobbes_part_b_owners();
    }

    pub fn apply_performance_pitch(&mut self) {
        let bend = self.current_bend_cents + self.glide_cents + self.master_pitch_cents;
        let source_cents = self.routed_source_pitch + bend;
        self.sample_player.set_pitch_modulation(source_cents);
    }

    pub fn preserve_legato(&mut self, previous: &Voice) {
        if self.hobbes_four_pole.is_some() && previous.hobbes_four_pole.is_some() {
            self.hobbes_four_pole = previous.hobbes_four_pole.clone();
            self.hobbes_four_pole_host_context = previous.hobbes_four_pole_host_context;
        }
        if self.hobbes_lowpass2.is_some() && previous.hobbes_lowpass2.is_some() {
            self.hobbes_lowpass2 = previous.hobbes_lowpass2.clone();
        }
        if self.hobbes_shelf_f2.is_some() && previous.hobbes_shelf_f2.is_some() {
            self.hobbes_shelf_f2 = previous.hobbes_shelf_f2.clone();
        }
        if self.hobbes_two_param.is_some() && previous.hobbes_two_param.is_some() {
            self.hobbes_two_param = previous.hobbes_two_param.clone();
        }
        if self.hobbes_lowpass_shape_mod.is_some() && previous.hobbes_lowpass_shape_mod.is_some() {
            self.hobbes_lowpass_shape_mod = previous.hobbes_lowpass_shape_mod.clone();
        }
        if let (Some(a), Some(b)) = (&self.hobbes_shape_mod, &previous.hobbes_shape_mod) {
            if a.function_id == b.function_id {
                self.hobbes_shape_mod = previous.hobbes_shape_mod.clone();
                self.hobbes_shape_mod_host_context = previous.hobbes_shape_mod_host_context;
            }
        }
        if self.hobbes_shape2.is_some() && previous.hobbes_shape2.is_some() {
            self.hobbes_shape2 = previous.hobbes_shape2.clone();
            self.hobbes_shape2_host_context = previous.hobbes_shape2_host_context;
        }
        if self.hobbes_balance.is_some() && previous.hobbes_balance.is_some() {
            self.hobbes_balance = previous.hobbes_balance.clone();
        }
        for i in 0..3 {
            if self.hobbes_one_pole[i].is_some() && previous.hobbes_one_pole[i].is_some() {
                self.hobbes_one_pole[i] = previous.hobbes_one_pole[i].clone();
            }
            if self.hobbes_oscillator[i].is_some() && previous.hobbes_oscillator[i].is_some() {
                self.hobbes_oscillator[i] = previous.hobbes_oscillator[i].clone();
            }
        }
        self.amp_env = previous.amp_env.clone();
        self.env2 = previous.env2.clone();
        self.filter_env = previous.filter_env.clone();
        self.natural_envelope = previous.natural_envelope.clone();
        if self.original_lfo1.is_some() && previous.original_lfo1.is_some() {
            self.original_lfo1 = previous.original_lfo1;
        }
        if self.original_lfo2.is_some() && previous.original_lfo2.is_some() {
            self.original_lfo2 = previous.original_lfo2;
        }
    }

    pub fn latch_alternate_sample_start(&mut self) {
        let ctl_val = if self.alternate_start_control != CtlSrc::OFF {
            self.control_sources.values[self.alternate_start_control]
        } else {
            0.0
        };
        if self.alternate_start_continuous {
            self.sample_player.latch_continuous_alternate_start(ctl_val);
        } else {
            self.sample_player.latch_alternate_start(ctl_val);
        }
        let use_alt = self.sample_player.latched_use_alternate;
        if use_alt {
            if let Some(alt_segs) = self.alternate_natural_segments.as_ref() {
                if alt_segs.len() >= 2 && self.natural_envelope.is_some() {
                    self.natural_envelope = Some(NaturalEnvelope::new(alt_segs.clone()));
                }
            }
        }
        self.refresh_original_sample_gain_word();
        self.configure_natural_timing();
        self.publish_original_user_amplitude_source();
        self.publish_loop_state();
        self.original_aux_sources_published = true;
        if self.env2.original_auxiliary.is_some() {
            self.control_sources.values[CtlSrc::ENV2] = self.env2.current_level.to_f32();
        }
        if self.filter_env.original_auxiliary.is_some() {
            self.control_sources.values[CtlSrc::ENV3] = self.filter_env.current_level.to_f32();
        }
    }

    fn bind_original_sample_gain(&mut self, zone: &SampleZone, method: Option<i32>) {
        self.sample_gain_binding = None;
        self.original_sample_gain_word = None;
        self.original_sample_linear_gain = 10.0f32.powf(zone.volume_db / 20.0);
        self.original_sample_marker_flags = zone.soundfile_flags.map(|f| f as u8);
        let Some(m) = method else { return };
        if m <= 0 || m >= 32 || (m & 1) == 0 {
            return;
        }
        let Some(flags) = zone.soundfile_flags.map(|f| f as u8) else { return };
        let keymap = if (m & 4) == 0 {
            Some(0i8)
        } else {
            zone.keymap_volume_raw.map(|v| v as i8)
        };
        if let Some(km) = keymap {
            self.sample_gain_binding = Some(SampleGainBinding {
                keymap: km,
                header_normal: zone.soundfile_volume_raw.map(|v| v as i8),
                header_alt: zone.soundfile_alt_volume_raw.map(|v| v as i8),
                flags,
            });
        }
    }

    fn refresh_original_sample_gain_word(&mut self) {
        if let Some(flags) = self.original_sample_marker_flags {
            self.original_natural_release_marker = self.original_natural_release_marker
                || NaturalFirmwareAmplitude::natural_marker(
                    self.natural_playback_mode as i16,
                    flags,
                    self.envelope_controls.natural,
                );
        }
        let Some(b) = self.sample_gain_binding else { return };
        let primary = b.header_normal.unwrap_or(0);
        let alt = b.header_alt.unwrap_or(primary);
        let src_val = if self.alternate_start_control != CtlSrc::OFF {
            self.control_sources.values[self.alternate_start_control]
        } else {
            0.0
        };
        let src_word = FunFunctions::encode(src_val) as i16;
        let header_vol = NaturalFirmwareAmplitude::header_volume(
            primary,
            alt,
            self.natural_playback_mode as i16,
            b.flags,
            self.envelope_controls.natural,
            src_word,
        );
        self.original_sample_gain_word = Some(NaturalFirmwareAmplitude::selected_volume_word(
            b.keymap,
            header_vol,
            header_vol,
            false,
        ));
    }

    pub fn configure_natural_timing(&mut self) {
        let Some(base) = self.natural_coefficient_base else { return };
        let Some(flags) = self.natural_header_flags else { return };
        if self.natural_envelope.is_none() {
            return;
        }
        let coeff = self.natural_modeled_coefficient_for(base, flags);
        self.envelope_controls.apply(
            &mut self.amp_env,
            true,
            self.note,
            self.note_velocity,
            &self.control_sources.values,
            self.captured_envelope_firmware_bases,
        );
        let decay_cents = NaturalEnvelope::firmware_control_cents(self.amp_env.decay_rate);
        let rel_cents = NaturalEnvelope::firmware_control_cents(self.amp_env.release_rate);
        let nat = self.natural_envelope.as_mut().unwrap();
        nat.configure_firmware_host(
            coeff,
            decay_cents,
            rel_cents,
            self.original_natural_retained_release_slope_hi,
            true,
        );
        if let Some(traj) = nat.original_cpu_trajectory.as_ref() {
            self.control_sources.values[CtlSrc::AMP_ENV] = (traj.output_word as f32) / 32_768.0;
        }
    }

    fn natural_current_bend_word(&self) -> i16 {
        if self.layer_controls.pitch_bend_mode == 1 {
            return 0;
        }
        let pw = self.control_sources.values[CtlSrc::P_WHEEL];
        let bend_word = FunFunctions::encode(pw);
        let range = self.common.bend_range_cents.round() as i32;
        ((bend_word * range) >> 15) as i16
    }

    fn natural_modeled_coefficient_for(&self, base: i32, _flags: u8) -> u16 {
        if let Some(params) = self.natural_pitch_parameters {
            let s1 = FunFunctions::encode(self.control_sources.values[params.source1 as usize]) as i16;
            let ds = FunFunctions::encode(self.control_sources.values[params.depth_source as usize]) as i16;
            let s2 = FunFunctions::encode(self.control_sources.values[params.source2 as usize]) as i16;
            let adjusted_base = base
                + (self.natural_master_word.unwrap_or(0) as i32)
                + (self.natural_intonation_word as i32);
            return params.coefficient(adjusted_base, self.natural_bend_word, s1, ds, s2);
        }
        let total_cents = base
            + (self.natural_master_word.unwrap_or(0) as i32)
            + (self.natural_intonation_word as i32)
            + (self.natural_bend_word as i32)
            + (self.routed_source_pitch.round() as i32);
        EnvelopeRateControl::stage_coefficient(total_cents.clamp(-14400, -1))
    }

    fn refresh_natural_coefficient(&mut self) {
        let (Some(base), Some(flags)) = (self.natural_coefficient_base, self.natural_header_flags) else {
            return;
        };
        self.natural_bend_word = self.natural_current_bend_word();
        let coeff = self.natural_modeled_coefficient_for(base, flags);
        if let Some(nat) = self.natural_envelope.as_mut() {
            nat.update_firmware_coefficient(coeff);
        }
    }

    pub fn refresh_original_portamento(&mut self, note_word: i16, _patch: &PatchConfig) {
        self.original_note_word = note_word;
        self.glide_cents = ((note_word as i32 - self.note * 256) as f32) * 100.0 / 256.0;
        if let (Some(params), Some(vel), Some(max_p), Some(master)) = (
            self.natural_pitch_parameters,
            self.natural_attack_velocity_word,
            self.natural_header_max_pitch,
            self.natural_master_word,
        ) {
            self.natural_coefficient_base = Some(params.initial_cents(
                note_word,
                vel,
                self.natural_channel_pitch_word,
                max_p,
                master,
                self.natural_intonation_word,
                self.natural_keymap_tuning_word,
                self.natural_keymap_absolute_word,
            ));
        }
        self.refresh_hobbes_owner_pitch();
        self.apply_performance_pitch();
    }

    pub fn refresh_hobbes_owner_pitch(&mut self) {
        let centered_key = self.original_note_word.wrapping_sub(15_360);
        let phys_note = self.note.clamp(0, 127) as u8;
        let rem_word = self.natural_intonation_word;
        let vel = self.combined_amp_velocity_word();
        let bi_vel = self.original_bipolar_velocity_word();
        let pitch_base = self.natural_channel_pitch_word;
        let global_pitch = self.natural_master_word.unwrap_or(0);
        for osc in self.hobbes_oscillator.iter_mut().flatten() {
            osc.refresh_pitch(centered_key, phys_note, rem_word, bi_vel, pitch_base, global_pitch);
        }
        let abs_key = self.original_note_word;
        let inv_vel = vel ^ 32_767;
        let sel_vol = self.combined_amp_selected_volume_word();
        if let Some(sm) = self.hobbes_shape_mod.as_mut() {
            sm.refresh_pitch(centered_key, abs_key, phys_note, rem_word, bi_vel, inv_vel, sel_vol, pitch_base, global_pitch);
        }
        if let Some(lp) = self.hobbes_lowpass_shape_mod.as_mut() {
            lp.refresh_pitch(centered_key, abs_key, phys_note, rem_word, vel, bi_vel, inv_vel, pitch_base, global_pitch);
        }
    }

    pub fn sample_pitch_index_without_fine_hz(
        patch: &PatchConfig,
        zone: &SampleZone,
        midi: i32,
        played_note: f32,
        velocity: f32,
        velocity_word: Option<i16>,
    ) -> Option<f64> {
        let max_pitch = zone.soundfile_max_pitch?;
        if let (Some(params), Some(method)) = (
            patch.original_pitch_parameters(),
            patch.keymap_lookup.and_then(|l| l.method),
        ) {
            if method > 0 && method < 32 && (method & 1) == 1 {
                let word = velocity_word.unwrap_or_else(|| {
                    EnvelopeRateControl::midi_velocity_word(
                        (velocity.clamp(0.0, 1.0) * 127.0).round() as i32,
                    )
                });
                let tuning = zone.keymap_tuning_cents.unwrap_or(0) as i16;
                let abs = if zone.keymap_tuning_cents.is_some() && (method & 0x18) == 0x18 {
                    Some(tuning)
                } else {
                    None
                };
                let unglided_nw = (midi * 256) as i16;
                let pretrim = params.pretrim_cents(unglided_nw, word, 0, tuning, abs);
                return Some((pretrim - max_pitch) as f64);
            }
        }
        Some(
            (played_note as f64) * 100.0
                + (zone.keymap_tuning_cents.unwrap_or(0) as f64)
                - 1200.0
                - (max_pitch as f64),
        )
    }

    pub fn original_sample_fine_hz_cents(
        patch: &PatchConfig,
        note_word: i16,
        velocity_word: Option<i16>,
        velocity: f32,
        voice40: i16,
        zone: Option<&SampleZone>,
    ) -> i32 {
        let Some(params) = patch.original_pitch_parameters() else {
            return 0;
        };
        let word = velocity_word.unwrap_or_else(|| {
            EnvelopeRateControl::midi_velocity_word(
                (velocity.clamp(0.0, 1.0) * 127.0).round() as i32,
            )
        });
        let tuning = zone.and_then(|z| z.keymap_tuning_cents).unwrap_or(0) as i16;
        let abs = if zone.and_then(|z| z.keymap_tuning_cents).is_some()
            && (patch.keymap_lookup.and_then(|l| l.method).unwrap_or(0) & 0x18) == 0x18
        {
            Some(tuning)
        } else {
            None
        };
        params.fine_hz_correction_cents(note_word, word, voice40, tuning, abs)
    }

    // MARK: - Hobbes owner context & configuration

    #[inline]
    fn combined_amp_velocity_word(&self) -> i16 {
        self.natural_attack_velocity_word.unwrap_or_else(|| {
            EnvelopeRateControl::midi_velocity_word(
                (self.note_velocity.clamp(0.0, 1.0) * 127.0).round() as i32,
            )
        })
    }

    #[inline]
    fn combined_amp_selected_volume_word(&self) -> i16 {
        if let Some(w) = self.original_sample_gain_word {
            return w;
        }
        (1200.0 * (self.original_sample_linear_gain as f64).log2()).floor() as i16
    }

    #[inline]
    fn original_bipolar_velocity_word(&self) -> i16 {
        (((self.combined_amp_velocity_word() as i32) - 16_384) * 2) as i16
    }

    #[inline]
    fn original_oscillator_bend_word(&self) -> i16 {
        if self.layer_controls.pitch_bend_mode == 1 {
            0
        } else {
            self.natural_current_bend_word()
        }
    }

    #[inline]
    fn original_amplitude_level(&self) -> Option<i32> {
        if let Some(traj) = self
            .natural_envelope
            .as_ref()
            .and_then(|n| n.original_cpu_trajectory.as_ref())
        {
            return Some(traj.level);
        }
        if self.natural_envelope.is_none() && !self.amp_env.finished {
            if let Some(traj) = self.amp_env.original_user_trajectory.as_ref() {
                return Some(traj.level);
            }
        }
        None
    }

    #[inline]
    fn combined_amp_level(&self, env_gain: VastSample) -> i32 {
        if let Some(lvl) = self.original_amplitude_level() {
            return lvl;
        }
        let gain = env_gain.to_f32() as f64;
        let high_word = if gain > 0.0 && gain.is_finite() {
            ((1200.0 * gain.log2()).floor() as i32).max(-19_200)
        } else {
            -19_200
        };
        high_word << 16
    }

    fn hobbes_owner_context(
        &self,
        params: &OriginalOwnerCommandParameters,
    ) -> OriginalOwnerCommandContext {
        let velocity = self.combined_amp_velocity_word();
        let envelope = (self.combined_amp_level(self.amp_env.current_level) >> 16) as i16;
        let mut ctx = OriginalOwnerCommandContext {
            centered_key_cache: self.original_note_word.wrapping_sub(15_360),
            absolute_key_word: self.original_note_word,
            physical_voice_note: self.note.clamp(0, 127) as u8,
            positive_velocity: velocity,
            inverse_velocity: velocity ^ 32_767,
            selected_volume: self.combined_amp_selected_volume_word(),
            initial_envelope: self.original_channel_volume_word,
            envelope_before: envelope,
            envelope_after: envelope,
            live_envelope: envelope,
            voice82: self.original_channel_volume_word,
            getter_flags: OriginalAmpContextDefaults::GETTER_FLAGS,
            getter_sample: self.original_note_on_d2_byte,
            ..Default::default()
        };
        for idx in params.source_indices() {
            if idx < 256 {
                ctx.sources[idx] = FunFunctions::encode(self.control_sources.values[idx]) as i16;
            }
        }
        ctx
    }

    fn hobbes_oscillator_context(
        &self,
        params: &OriginalOwnerCommandParameters,
    ) -> OriginalOwnerCommandContext {
        let mut ctx = self.hobbes_owner_context(params);
        ctx.positive_velocity = self.original_bipolar_velocity_word();
        ctx.pitch_base = self.natural_channel_pitch_word;
        ctx.global_pitch = self.natural_master_word.unwrap_or(0);
        ctx.sample_root_and_remainder_minus_one = 0;
        let rem = (self.note.clamp(0, 127) as i32) % 12;
        ctx.set_remainder_word(rem, self.natural_intonation_word);
        ctx.record1_live = self.original_oscillator_bend_word();
        ctx
    }

    fn hobbes_shape_mod_context(
        &self,
        params: &OriginalOwnerCommandParameters,
    ) -> OriginalOwnerCommandContext {
        let mut ctx = self.hobbes_oscillator_context(params);
        ctx.positive_velocity = self.combined_amp_velocity_word();
        ctx
    }

    fn hobbes_pwm_context(
        &self,
        params: &OriginalOwnerCommandParameters,
    ) -> OriginalOwnerCommandContext {
        let mut ctx = self.hobbes_owner_context(params);
        ctx.positive_velocity = self.original_bipolar_velocity_word();
        ctx
    }

    fn original_balance_owner_context(&self) -> Option<OriginalOwnerCommandContext> {
        let params = self.original_owner_command_parameters.as_ref()?;
        let mut ctx = self.hobbes_owner_context(params);
        let flags1a = self.layer_controls.original_voice_flags_1a.unwrap_or(0);
        let d2 = ((self.original_channel_d2_word as u16) >> 8) as i8;
        let key_byte = ((self.original_note_word.wrapping_sub(15_360) as u16) >> 8) as i8;
        let route_high = |block: &[u8; 14]| -> i16 {
            let val = OriginalAmpGetter::value(
                ((block[13] & 0x0c) >> 2) as i32,
                OriginalAmpGetter::seed(block),
                flags1a,
                d2,
                key_byte,
            );
            (val >> 16) as i16
        };
        let v82 = OriginalChannelVolume::voice82(
            self.original_voice82.unwrap_or(0),
            self.original_channel_volume_word,
        );
        let env = (self.combined_amp_level(self.amp_env.current_level) >> 16) as i16;
        ctx.positive_velocity = self.original_bipolar_velocity_word();
        ctx.getter_flags = flags1a;
        ctx.getter_sample = d2;
        ctx.channel_d2 = self.original_channel_d2_word;
        ctx.channel_d4 = self.original_channel_d4_word;
        ctx.voice82 = v82;
        ctx.initial_envelope = 0;
        ctx.mid_chain_gain = v82;
        if params.blocks.len() >= 2 {
            ctx.position_route_high = route_high(&params.blocks[0]);
            ctx.gain_route_high = route_high(&params.blocks[1]);
        }
        ctx.startup_addition_a = env;
        ctx.startup_addition_b = env;
        Some(ctx)
    }

    fn configure_hobbes_four_pole(&mut self) {
        let Some(params) = self.original_owner_command_parameters.clone() else {
            return;
        };
        let ok = matches!(
            params.family,
            OwnerFamily::ParametricEq13
                | OwnerFamily::FourPole50
                | OwnerFamily::FourPole54
                | OwnerFamily::TwinPeaks55
                | OwnerFamily::TwinPeaks56
                | OwnerFamily::Lp2Res73
                | OwnerFamily::SteepBass14
                | OwnerFamily::Stim12
                | OwnerFamily::LpGate57
                | OwnerFamily::Band2Pair
        );
        if !ok {
            return;
        }
        let ctx = self.hobbes_owner_context(&params);
        self.hobbes_four_pole_host_context = true;
        self.hobbes_four_pole = Some(HobbesFourPoleVoice::new(
            &params,
            ctx,
            self.slot_input_pads[3],
            44_100.0,
        ));
        self.original_combined_amp_gain_q23 = None;
    }

    fn configure_hobbes_lowpass2(&mut self) {
        if let Some(params) = self.original_shelf_f2_parameters.clone() {
            let ctx = self.hobbes_owner_context(&params);
            self.hobbes_shelf_f2 = Some(HobbesFourPoleVoice::new(&params, ctx, UNITY_Q23, 44_100.0));
        }
        if let Some(params) = self.original_lowpass2_parameters.clone() {
            let ctx = self.hobbes_owner_context(&params);
            self.hobbes_lowpass2 = Some(HobbesFourPoleVoice::new(&params, ctx, UNITY_Q23, 44_100.0));
        }
    }

    fn configure_hobbes_balance(&mut self) {
        let Some(params) = self.original_owner_command_parameters.clone() else {
            return;
        };
        if !matches!(params.family, OwnerFamily::Balance39 | OwnerFamily::Panner40) {
            return;
        }
        let Some(ctx) = self.original_balance_owner_context() else {
            return;
        };
        self.hobbes_balance = Some(HobbesBalanceVoice::new(&params, ctx, self.slot_input_pads[3]));
        self.original_combined_amp_gain_q23 = None;
        self.original_terminal_gain_q23 = None;
    }

    fn configure_hobbes_part_b_owners(&mut self) {
        if let Some(params) = self.original_lowpass_shape_mod69_parameters.clone() {
            let ctx = self.hobbes_shape_mod_context(&params);
            let vel = self.combined_amp_velocity_word();
            self.hobbes_lowpass_shape_mod = Some(HobbesLowpassShapeModVoice::new(
                &params,
                ctx,
                vel,
                self.original_local_control_clock.sample_rate as f64,
            ));
        }
        if let Some(params) = self.original_two_param_parameters.clone() {
            let ctx = self.hobbes_owner_context(&params);
            self.hobbes_two_param = Some(HobbesTwoParamVoice::new(&params, ctx));
        }
        let Some(params) = self.original_owner_command_parameters.clone() else {
            return;
        };
        match params.family {
            OwnerFamily::Oscillator66
            | OwnerFamily::Oscillator67
            | OwnerFamily::Oscillator68
            | OwnerFamily::AmpMod72 => {
                let ctx = self.hobbes_shape_mod_context(&params);
                self.hobbes_shape_mod_host_context = true;
                self.hobbes_shape_mod = Some(HobbesShapeModVoice::new(
                    &params,
                    ctx,
                    self.slot_input_pads[3],
                    44_100.0,
                ));
                self.original_combined_amp_gain_q23 = None;
            }
            OwnerFamily::Shape2_74 => {
                let ctx = self.hobbes_owner_context(&params);
                self.hobbes_shape2_host_context = true;
                self.hobbes_shape2 = Some(HobbesShape2Voice::new(&params, ctx, self.slot_input_pads[3]));
                self.original_combined_amp_gain_q23 = None;
            }
            _ => {}
        }
    }

    fn configure_hobbes_shapers(&mut self) {
        let list = self.original_shaper_parameters.clone();
        for p in list {
            if p.start_page < 3 {
                let ctx = self.hobbes_owner_context(&p);
                self.hobbes_shaper[p.start_page] = Some(HobbesShaperVoice::new(&p, ctx));
            }
        }
    }

    fn configure_hobbes_one_poles(&mut self) {
        let list = self.original_one_pole_parameters.clone();
        for p in list {
            if p.start_page < 3 {
                let ctx = self.hobbes_owner_context(&p);
                self.hobbes_one_pole[p.start_page] =
                    Some(HobbesFourPoleVoice::new(&p, ctx, UNITY_Q23, 44_100.0));
            }
        }
    }

    fn configure_hobbes_dist_wraps(&mut self) {
        let list = self.original_dist_wrap_parameters.clone();
        for p in list {
            if p.start_page < 3 {
                let ctx = self.hobbes_owner_context(&p);
                self.hobbes_dist_wrap[p.start_page] = Some(HobbesDistWrapVoice::new(&p, ctx));
            }
        }
    }

    fn configure_hobbes_pwms(&mut self) {
        let list = self.original_pwm_parameters.clone();
        for p in list {
            if p.start_page < 3 {
                let ctx = self.hobbes_pwm_context(&p);
                self.hobbes_pwm[p.start_page] = Some(HobbesPwmVoice::new(&p, ctx));
            }
        }
    }

    fn configure_hobbes_oscillators(&mut self) {
        let list = self.original_oscillator_parameters.clone();
        for p in list {
            if p.start_page < 3 {
                let ctx = self.hobbes_oscillator_context(&p);
                self.hobbes_oscillator[p.start_page] =
                    Some(HobbesOscillatorVoice::new(&p, ctx, 44_100.0));
            }
        }
    }

    fn configure_hobbes_gain_mixes(&mut self) {
        let list = self.original_gain_mix_parameters.clone();
        for p in list {
            if p.start_page < 3 {
                let ctx = self.hobbes_owner_context(&p);
                self.hobbes_gain_mix[p.start_page] =
                    Some(HobbesGainMixVoice::new(&p, ctx, self.note));
            }
        }
    }

    // MARK: - Combined AMP & Voice Selection

    pub fn capture_original_amp_initial_gain(&mut self) {
        if let (Some(term), Some(vol)) = (
            self.original_terminal_amp_parameters,
            self.original_sample_gain_word,
        ) {
            let vel = self.combined_amp_velocity_word();
            self.original_terminal_initial_gains =
                Some(term.initial_gains(self.original_note_word, vel, vol));
        }
        let Some(params) = self.original_amp_parameters else {
            return;
        };
        let vel = self.combined_amp_velocity_word();
        let vol = self.combined_amp_selected_volume_word();
        let initial = params.initial_gain(self.original_note_word, vel, vol);
        self.original_amp_initial_gain_word = Some(initial);
        if self.original_amp_getter_word.is_none() {
            self.original_amp_getter_word = Some(params.route(
                OriginalAmpContextDefaults::GETTER_FLAGS,
                self.original_note_on_d2_byte,
                (self.note - 60) as i8,
            ));
        }
        if self.original_amp_last_command_word.is_none() {
            let authored = self.combined_amp_authored_gain(&params, initial);
            let level = self.combined_amp_level(self.amp_env.current_level);
            self.original_amp_last_command_word = Some(
                NaturalFirmwareTrajectory::amplitude_code((level >> 16) as i16, authored),
            );
        }
    }

    pub fn capture_original_voice_selection_constructor(&mut self) {
        let (Some(params), Some(initial), Some(flags1a), Some(src_off), Some(ch_word)) = (
            self.original_amp_parameters,
            self.original_amp_initial_gain_word,
            self.layer_controls.original_voice_flags_1a,
            self.original_voice_82_source_offset,
            self.original_voice82_channel_word,
        ) else {
            self.original_voice82 = None;
            self.original_terminal_selection_gain_word = None;
            return;
        };
        let voice82 = OriginalVoiceSelectionWord::voice82(src_off, flags1a, |off| {
            if off == src_off { ch_word } else { 0 }
        });
        let ch_d2 = ((self.original_channel_d2_word as u16) >> 8) as i8;
        let key5c = ((self.original_note_word.wrapping_sub(15_360) as u16) >> 8) as i8;
        let route = params.route(flags1a, ch_d2, key5c);
        let s1 = FunFunctions::encode(self.control_sources.values[params.source1()]) as i16;
        let ds = FunFunctions::encode(self.control_sources.values[params.depth_source()]) as i16;
        let s2 = FunFunctions::encode(self.control_sources.values[params.source2()]) as i16;
        let terminal = params.effective_gain(
            initial,
            OriginalChannelVolume::voice82(voice82, self.original_channel_volume_word),
            s1,
            ds,
            s2,
            route,
        );
        self.original_voice82 = Some(voice82);
        self.original_terminal_selection_gain_word = Some(terminal as i16);
    }

    fn update_original_voice_selection_at_dsp4(&mut self) {
        let level = self.combined_amp_level(self.amp_env.current_level);
        let terminal = self
            .original_terminal_selection_gain_word
            .unwrap_or(0)
            .clamp(-12_000, 12_000);
        self.original_voice_selection_word.update(VoiceSelectionInputs {
            amplitude_level: level,
            terminal_gain: terminal,
            flags18: self.original_voice_flags18(),
            release_velocity_word: self.original_release_velocity_word,
            key: self.note.clamp(0, 127) as u8,
            channel_key_boundary: self.original_channel_key_boundary,
        });
    }

    pub fn release_original_voice_selection_to_free_pool(&mut self) {
        self.original_voice_selection_word.release_to_free_pool();
    }

    fn combined_amp_authored_gain(
        &self,
        params: &NaturalFirmwareAmpParameters,
        initial: i32,
    ) -> i32 {
        let s1 = FunFunctions::encode(self.control_sources.values[params.source1()]) as i16;
        let ds = FunFunctions::encode(self.control_sources.values[params.depth_source()]) as i16;
        let s2 = FunFunctions::encode(self.control_sources.values[params.source2()]) as i16;
        let route = self.original_amp_getter_word.unwrap_or_else(|| {
            params.route(
                OriginalAmpContextDefaults::GETTER_FLAGS,
                self.original_note_on_d2_byte,
                (self.note - 60) as i8,
            )
        });
        params.effective_gain(
            initial,
            self.original_channel_volume_word,
            s1,
            ds,
            s2,
            route,
        )
    }

    fn refresh_original_combined_amp_gain(&mut self, env_gain: VastSample) {
        if !self.combined_amp_owns_gain() {
            self.original_combined_amp_gain_q23 = None;
            return;
        }
        let Some(params) = self.original_amp_parameters else {
            self.original_combined_amp_gain_q23 = None;
            return;
        };
        if self.original_amp_initial_gain_word.is_none() {
            self.capture_original_amp_initial_gain();
        }
        let Some(initial) = self.original_amp_initial_gain_word else {
            self.original_combined_amp_gain_q23 = None;
            return;
        };
        let authored = self.combined_amp_authored_gain(&params, initial);
        let level = self.combined_amp_level(env_gain);
        let cmd = NaturalFirmwareTrajectory::amplitude_code((level >> 16) as i16, authored);
        let prev = self.original_amp_last_command_word.unwrap_or(cmd);
        let published = HobbesCommandPublication::half_sum(prev as i16, cmd as i16) as u16;
        self.original_amp_last_command_word = Some(cmd);
        self.original_combined_amp_gain_q23 =
            Some(NaturalAmplitudeProjection::binary_coefficient_q23(published));
    }

    fn compute_dual_amp_getter_routes(&self) -> [u32; 2] {
        if self.dual_amp_getter_parameters.len() != 2 {
            return [0, 0];
        }
        let key5c = (self.note - 60) as i8;
        [
            self.dual_amp_getter_parameters[0].route(
                OriginalAmpContextDefaults::GETTER_FLAGS,
                self.original_note_on_d2_byte,
                key5c,
            ),
            self.dual_amp_getter_parameters[1].route(
                OriginalAmpContextDefaults::GETTER_FLAGS,
                self.original_note_on_d2_byte,
                key5c,
            ),
        ]
    }

    fn refresh_original_terminal_gain(&mut self) {
        if !self.original_terminal_owns_gain() {
            self.original_terminal_gain_q23 = None;
            return;
        }
        let Some(term) = self.original_terminal_amp_parameters else {
            self.original_terminal_gain_q23 = None;
            return;
        };
        if self.original_terminal_initial_gains.is_none() {
            self.capture_original_amp_initial_gain();
        }
        let Some(initials) = self.original_terminal_initial_gains else {
            self.original_terminal_gain_q23 = None;
            return;
        };
        let (Some(level), Some(vel)) = (self.original_amplitude_level(), self.natural_attack_velocity_word) else {
            self.original_terminal_gain_q23 = None;
            return;
        };
        let routes = self.compute_dual_amp_getter_routes();
        self.dual_amp_getter_routes = routes;
        let vals = &self.control_sources.values;
        let gains = term.gains_q23(
            level,
            initials,
            self.original_note_word,
            vel,
            self.original_channel_volume_word,
            routes,
            |idx| FunFunctions::encode(vals[idx]) as i16,
        );
        self.original_terminal_gain_q23 = Some(gains);
    }

    // MARK: - Note off / release

    pub fn note_off(&mut self, sustained: bool) {
        if !self.note_off_key_mutation() {
            return;
        }
        self.note_off_release(sustained);
    }

    pub fn note_off_key_mutation(&mut self) -> bool {
        if self.layer_controls.ignore_release {
            return false;
        }
        let first = !self.physical_key_released;
        self.physical_key_released = true;
        if first {
            self.sample_player.note_off();
        }
        if !self.original_natural_release_marker {
            self.control_sources.values[CtlSrc::KEY_STATE] = 0.0;
            self.original_portamento_eligible = false;
        }
        true
    }

    pub fn note_off_release(&mut self, sustained: bool) {
        if (sustained && (self.layer_controls.sustain_mode & 2) == 0)
            || self.sostenuto_held
            || self.frozen
        {
            return;
        }
        let held_by_stage = if self
            .natural_envelope
            .as_ref()
            .and_then(|n| n.original_cpu_trajectory.as_ref())
            .is_some()
        {
            self.original_held_stage_mask != 0
        } else {
            (self.layer_controls.hold_attack && self.amp_env.segment_index == 0)
                || (self.layer_controls.hold_sustain && self.amp_env.segment_index < 3)
                || (self.delay_samples_remaining > 0
                    && (self.layer_controls.hold_attack || self.layer_controls.hold_sustain))
        };
        if held_by_stage {
            self.pending_release = true;
            self.amp_env.loop_type = 0;
            return;
        }
        if self.delay_samples_remaining > 0 {
            self.note = -1;
            self.release_original_voice_selection_to_free_pool();
            self.delay_samples_remaining = 0;
            self.control_sources.values[CtlSrc::RELEASE_ST] = 0.0;
            return;
        }
        if self.natural_envelope.is_some() {
            self.envelope_controls.apply(
                &mut self.amp_env,
                true,
                self.note,
                self.note_velocity,
                &self.control_sources.values,
                self.captured_envelope_firmware_bases,
            );
            let dr = self.amp_env.decay_rate;
            let rr = self.amp_env.release_rate;
            let nat = self.natural_envelope.as_mut().unwrap();
            nat.update_firmware_rates(dr, rr);
            nat.release(false);
        }
        if self.amp_env.original_user_trajectory.is_none() {
            self.amp_env.release();
        }
        if self.filter_env.original_auxiliary.is_none() {
            self.filter_env.release();
        }
        if self.env2.original_auxiliary.is_none() {
            self.env2.release();
        }
    }

    pub fn release_sustained_note(&mut self) {
        if self.physical_key_released && self.control_sources.values[CtlSrc::NOTE_ST] > 0.0 {
            self.note_off(false);
        }
    }

    // MARK: - LFO / FUN / Loop state

    fn publish_original_lfos(&mut self) {
        if let Some(l1) = self.original_lfo1 {
            self.control_sources.values[CtlSrc::LFO1] = l1.value();
            self.control_sources.values[CtlSrc::LFO1_PHASE] = l1.phase_value();
        }
        if let Some(l2) = self.original_lfo2 {
            if !self.program_globals_active {
                self.control_sources.values[CtlSrc::LFO2] = l2.value();
                self.control_sources.values[CtlSrc::LFO2_PHASE] = l2.phase_value();
            }
        }
    }

    fn publish_original_user_amplitude_source(&mut self) {
        if let Some(traj) = self.amp_env.original_user_trajectory.as_ref() {
            self.control_sources.values[CtlSrc::AMP_ENV] = (traj.output_word() as f32) / 32_768.0;
        } else {
            self.control_sources.values[CtlSrc::AMP_ENV] = self.amp_env.current_level.to_f32();
        }
    }

    fn publish_loop_state(&mut self) {
        let env_released = if let Some(nat) = self.natural_envelope.as_ref() {
            nat.released
        } else {
            self.amp_env.segment_index >= 4
        };
        let note_on = !env_released && self.active();
        self.control_sources.values[CtlSrc::NOTE_ST] = if note_on { 1.0 } else { 0.0 };
        self.control_sources.values[CtlSrc::RELEASE_ST] =
            if env_released && self.active() { 1.0 } else { 0.0 };
    }

    fn modeled_fun_source_long(&self, raw_source: usize) -> Option<i32> {
        if let Some(lit) = FunSourceMemory::literal_long(raw_source as i32, false) {
            return Some(lit);
        }
        if raw_source == CtlSrc::AMP_ENV {
            if let Some(traj) = self
                .natural_envelope
                .as_ref()
                .and_then(|n| n.original_cpu_trajectory.as_ref().or(n.firmware_trajectory.as_ref()))
            {
                if let Some(lo) = traj.source120_low_word() {
                    return Some(FunSourceMemory::packed(traj.output_word as i32, lo as i32));
                }
            }
            if let Some(traj) = self.amp_env.original_user_trajectory.as_ref() {
                return Some(traj.level);
            }
        }
        if raw_source == CtlSrc::ENV2 {
            return self.env2.original_auxiliary.as_ref().map(|a| a.level);
        }
        if raw_source == CtlSrc::ENV3 {
            return self.filter_env.original_auxiliary.as_ref().map(|a| a.level);
        }
        if raw_source == CtlSrc::LFO1 {
            return self.original_lfo1.map(|l| l.phase_and_output_long());
        }
        if raw_source == CtlSrc::LFO2 && !self.program_globals_active {
            return self.original_lfo2.map(|l| l.phase_and_output_long());
        }
        None
    }

    pub fn initialize_funs(&mut self) {
        if self.asr1.original_trajectory.is_some() {
            self.asr1
                .set_initial_trigger(self.control_sources.values[self.asr1.config.trigger_source]);
            self.control_sources.values[CtlSrc::ASR1] = self.asr1.value;
        }
        if self.asr2.original_trajectory.is_some() && !self.program_globals_active {
            self.asr2
                .set_initial_trigger(self.control_sources.values[self.asr2.config.trigger_source]);
            self.control_sources.values[CtlSrc::ASR2] = self.asr2.value;
        }
        if self.original_lfo1.is_some() || self.original_lfo2.is_some() {
            self.update_funs(true, Some(0));
            self.update_funs(true, Some(1));
            self.publish_original_lfos();
            self.update_funs(true, Some(2));
            self.update_funs(true, Some(3));
        } else {
            self.update_funs(true, None);
        }
        self.original_fun_constructor_source120_long = None;
    }

    fn update_funs(&mut self, initializing: bool, only: Option<usize>) {
        let sources = [CtlSrc::FUN1, CtlSrc::FUN2, CtlSrc::FUN3, CtlSrc::FUN4];
        let range = match only {
            Some(s) => s..=s,
            None => 0..=3,
        };
        for slot in range {
            if self.program_globals_active && (slot == 1 || slot == 3) {
                continue;
            }
            let cfg = self.fun_configs[slot];
            if !cfg.active {
                self.control_sources.values[sources[slot]] = 0.0;
                continue;
            }
            let a_word = FunFunctions::encode(self.control_sources.values[cfg.arg_a]);
            let b_word = FunFunctions::encode(self.control_sources.values[cfg.arg_b]);
            let b_long = self.modeled_fun_source_long(cfg.arg_b);
            let out_word = if initializing {
                FunFunctions::initialize_word(
                    cfg.op,
                    a_word,
                    b_word,
                    &mut self.fun_states[slot].word_state,
                    b_long,
                )
            } else {
                FunFunctions::evaluate_word(
                    cfg.op,
                    a_word,
                    b_word,
                    &mut self.fun_states[slot].word_state,
                    b_long,
                )
            };
            let out = (out_word as f32) / 32_768.0;
            self.fun_states[slot].output = out;
            self.control_sources.values[sources[slot]] = out;
        }
    }

    fn advance_original_fun_pair(&mut self, pair: usize) {
        let first = pair * 2;
        if let Some(mut scratch) = self.original_fun_pair_ingress[pair] {
            let sources = [CtlSrc::FUN1, CtlSrc::FUN2, CtlSrc::FUN3, CtlSrc::FUN4];
            for slot in first..=(first + 1) {
                if self.program_globals_active && (slot == 1 || slot == 3) {
                    continue;
                }
                let cfg = self.fun_configs[slot];
                if !cfg.active {
                    self.control_sources.values[sources[slot]] = 0.0;
                    continue;
                }
                let a = FunFunctions::encode(self.control_sources.values[cfg.arg_a]);
                let b = FunFunctions::encode(self.control_sources.values[cfg.arg_b]);
                let src_long = self.modeled_fun_source_long(cfg.arg_b);
                if let Some(output) = scratch.evaluate(
                    cfg.op,
                    a,
                    b,
                    &mut self.fun_states[slot].word_state,
                    src_long,
                ) {
                    let val = (output as f32) / 32_768.0;
                    self.fun_states[slot].output = val;
                    self.control_sources.values[sources[slot]] = val;
                } else {
                    self.original_fun_pair_exits[pair] = None;
                    return;
                }
            }
            self.original_fun_pair_exits[pair] = Some(scratch);
        } else {
            self.original_fun_pair_exits[pair] = None;
            self.update_funs(false, Some(first));
            self.update_funs(false, Some(first + 1));
        }
    }

    fn update_routed_block_mods(&mut self, owner_page: Option<i32>) {
        let mut src_pitch = 0.0f32;
        for m in &self.block_mods {
            if let Some(op) = owner_page {
                if (m.owner_page as i32) != op {
                    continue;
                }
            }
            let mut mod_val = 0.0f32;
            if m.src1_idx != CtlSrc::OFF && m.range_real != 0.0 {
                mod_val += self.control_sources.values[m.src1_idx] * m.range_real;
            }
            if m.src2_idx != CtlSrc::OFF && (m.min_depth_real != 0.0 || m.max_depth_real != 0.0) {
                let d_ctl = if m.dpt_ctl_idx != CtlSrc::OFF {
                    self.control_sources.values[m.dpt_ctl_idx].clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let depth = m.min_depth_real + d_ctl * (m.max_depth_real - m.min_depth_real);
                mod_val += self.control_sources.values[m.src2_idx] * depth;
            }
            match m.target {
                ModTarget::SourcePitchCents => src_pitch += mod_val,
                ModTarget::PannerPosition => {
                    if self.hobbes_balance.is_none() {
                        self.panner_position = (m.base_value + mod_val).clamp(-100.0, 100.0);
                    }
                }
                ModTarget::BalanceAmpPosition => {
                    if self.hobbes_balance.is_none() {
                        self.balance_amp_position = (m.base_value + mod_val).clamp(-100.0, 100.0);
                    }
                }
                ModTarget::BalanceAmpGainDB => {
                    if self.hobbes_balance.is_none() && !self.original_terminal_owns_gain() {
                        let db = m.base_value + mod_val;
                        self.balance_amp_gain = gain_q23_from_db(db);
                        self.balance_amp_extended_gain = extended_terminal_gain(db);
                    }
                }
                ModTarget::DualAmpLowerGainDB => {
                    if !self.original_terminal_owns_gain() {
                        let db = m.base_value + mod_val;
                        self.dual_amp_lower_gain = gain_q23_from_db(db);
                        self.dual_amp_lower_extended_gain = extended_terminal_gain(db);
                    }
                }
                ModTarget::DualAmpUpperGainDB => {
                    if !self.original_terminal_owns_gain() {
                        let db = m.base_value + mod_val;
                        self.dual_amp_upper_gain = gain_q23_from_db(db);
                        self.dual_amp_upper_extended_gain = extended_terminal_gain(db);
                    }
                }
                ModTarget::AmpGainDB => {
                    if !self.combined_amp_owns_gain() && !self.has_f4_hobbes_owner() {
                        let db = m.base_value + mod_val;
                        let p = m.owner_page.clamp(1, 4) - 1;
                        self.slot_gains[p] = gain_q23_from_db(db);
                    }
                }
                _ => {}
            }
        }
        if owner_page.is_none() || owner_page == Some(0) {
            self.routed_source_pitch = src_pitch;
        }
    }

    // MARK: - Graph evaluation

    #[inline]
    fn resolve_input(&self, input: SlotInput) -> VastSample {
        match input {
            SlotInput::Source => self.source_signal,
            SlotInput::Page(p) => self.bus[(p - 1).min(3)],
            SlotInput::Mix(a, b) => {
                let sa = self.bus[(a - 1).min(3)];
                let sb = self.bus[(b - 1).min(3)];
                sa.shifted_right(1) + sb.shifted_right(1)
            }
        }
    }

    fn process_hobbes_oscillator(&mut self, page_idx: usize, input: VastSample) -> Option<VastSample> {
        if page_idx >= 3 || self.hobbes_oscillator[page_idx].is_none() {
            return None;
        }
        let is_slave = self.hobbes_oscillator[page_idx]
            .as_ref()
            .map(|o| o.block.kind == HobbesWaveKind::SyncSlave)
            .unwrap_or(false);
        if is_slave && page_idx > 0 {
            let (left, right) = self.hobbes_oscillator.split_at_mut(page_idx);
            let master_block = left[page_idx - 1]
                .as_ref()
                .filter(|m| m.block.kind == HobbesWaveKind::SyncMaster)
                .map(|m| &m.block);
            return Some(right[0].as_mut().unwrap().process_slave(master_block));
        }
        Some(self.hobbes_oscillator[page_idx].as_mut().unwrap().process(input))
    }

    fn process_algorithm_graph(&mut self) -> VastSample {
        let nodes = self.algorithm.nodes;
        for node in nodes {
            let page = node.page; // 1..=4
            let idx = page - 1;
            let unpadded = self.resolve_input(node.input);

            if page == 3 && self.hobbes_balance.is_some() {
                let is_panner = self
                    .original_owner_command_parameters
                    .as_ref()
                    .map(|p| p.family == OwnerFamily::Panner40)
                    .unwrap_or(false);
                let (upper, lower) = if is_panner {
                    let s = apply_gain_q23(unpadded, self.slot_input_pads[2]);
                    (s, s)
                } else {
                    let u = apply_gain_q23(unpadded, self.balance_amp_pad_gain);
                    let b = node
                        .bypass
                        .map(|bp| self.resolve_input(bp))
                        .unwrap_or(VastSample::ZERO);
                    let l = apply_gain_q23(b, self.balance_amp_pad_gain);
                    (u, l)
                };
                let (lo, up) = self.hobbes_balance.as_mut().unwrap().process_wires(lower, upper);
                self.dual_amp_lower_output = lo;
                self.dual_amp_upper_output = up;
                let out = lo + up;
                self.bus[2] = out;
                self.bus[3] = out;
                return out;
            }
            if page <= 2 && self.hobbes_two_param.is_some() {
                if page == 1 {
                    let out = self
                        .hobbes_two_param
                        .as_mut()
                        .unwrap()
                        .process(apply_gain_q23(unpadded, self.slot_input_pads[0]));
                    self.bus[0] = out;
                    self.bus[1] = out;
                }
                continue;
            }
            if page <= 3 && self.hobbes_lowpass_shape_mod.is_some() {
                if page == 1 {
                    let out = self
                        .hobbes_lowpass_shape_mod
                        .as_mut()
                        .unwrap()
                        .process(apply_gain_q23(unpadded, self.slot_input_pads[0]));
                    self.bus[0] = out;
                    self.bus[1] = out;
                    self.bus[2] = out;
                }
                continue;
            }
            if page == 2 && self.hobbes_shape_mod.is_some() {
                let two_wire = self.hobbes_shape_mod.as_ref().unwrap().two_wire();
                let (upper, lower) = if two_wire {
                    let b = node
                        .bypass
                        .map(|bp| self.resolve_input(bp))
                        .unwrap_or(VastSample::ZERO);
                    (unpadded, apply_gain_q23(b, self.mixer_pad_gains[1]))
                } else {
                    (apply_gain_q23(unpadded, self.slot_input_pads[1]), VastSample::ZERO)
                };
                let out = self.hobbes_shape_mod.as_mut().unwrap().process(upper, lower);
                self.bus[1] = out;
                self.bus[2] = out;
                self.bus[3] = out;
                return out;
            }
            if page == 3 && self.hobbes_shape2.is_some() {
                let out = self
                    .hobbes_shape2
                    .as_mut()
                    .unwrap()
                    .process(apply_gain_q23(unpadded, self.slot_input_pads[2]));
                self.bus[2] = out;
                self.bus[3] = out;
                return out;
            }
            if page <= 2 && self.hobbes_lowpass2.is_some() {
                if page == 1 {
                    let out = self
                        .hobbes_lowpass2
                        .as_mut()
                        .unwrap()
                        .process(apply_gain_q23(unpadded, self.slot_input_pads[0]));
                    self.bus[0] = out;
                    self.bus[1] = out;
                }
                continue;
            }
            if (page == 2 || page == 3) && self.hobbes_shelf_f2.is_some() {
                if page == 2 {
                    let out = self
                        .hobbes_shelf_f2
                        .as_mut()
                        .unwrap()
                        .process(apply_gain_q23(unpadded, self.slot_input_pads[1]));
                    self.bus[1] = out;
                    self.bus[2] = out;
                }
                continue;
            }
            if page == 3 {
                if let Some(fp) = self.hobbes_four_pole.as_mut() {
                    if fp.start_page == 3 {
                        let out = fp.process(apply_gain_q23(unpadded, self.slot_input_pads[2]));
                        self.bus[2] = out;
                        self.bus[3] = out;
                        return out;
                    }
                }
            }
            if idx < 3 {
                if let Some(sh) = self.hobbes_shaper[idx].as_mut() {
                    let out = sh.process(apply_gain_q23(unpadded, self.slot_input_pads[idx]));
                    self.bus[idx] = out;
                    continue;
                }
                if let Some(op) = self.hobbes_one_pole[idx].as_mut() {
                    let out = op.process(apply_gain_q23(unpadded, self.slot_input_pads[idx]));
                    self.bus[idx] = out;
                    continue;
                }
                if let Some(dw) = self.hobbes_dist_wrap[idx].as_mut() {
                    let out = dw.process(apply_gain_q23(unpadded, self.slot_input_pads[idx]));
                    self.bus[idx] = out;
                    continue;
                }
                if let Some(pwm) = self.hobbes_pwm[idx].as_mut() {
                    let out = pwm.process(apply_gain_q23(unpadded, self.slot_input_pads[idx]));
                    self.bus[idx] = out;
                    continue;
                }
                if let Some(out) =
                    self.process_hobbes_oscillator(idx, apply_gain_q23(unpadded, self.slot_input_pads[idx]))
                {
                    self.bus[idx] = out;
                    continue;
                }
                if self.hobbes_gain_mix[idx].is_some() {
                    let two_wire = self.hobbes_gain_mix[idx].as_ref().unwrap().two_wire();
                    let (upper, lower) = if two_wire {
                        let b = node
                            .bypass
                            .map(|bp| self.resolve_input(bp))
                            .unwrap_or(VastSample::ZERO);
                        (unpadded, apply_gain_q23(b, self.mixer_pad_gains[idx]))
                    } else {
                        (apply_gain_q23(unpadded, self.slot_input_pads[idx]), VastSample::ZERO)
                    };
                    let out = self.hobbes_gain_mix[idx].as_mut().unwrap().process(upper, lower);
                    self.bus[idx] = out;
                    continue;
                }
            }

            let st = self.slot_types[idx];
            let bypass = node
                .bypass
                .map(|bp| self.resolve_input(bp))
                .unwrap_or(VastSample::ZERO);
            let output = match st {
                SlotType::Amp => apply_gain_q23(unpadded, self.slot_input_pads[idx]),
                SlotType::Mixer => {
                    let padded_bypass = apply_gain_q23(bypass, self.mixer_pad_gains[idx]);
                    unpadded.shifted_right(1) + padded_bypass.shifted_right(1)
                }
                SlotType::MultiplyAmp => {
                    let padded_bypass = apply_gain_q23(bypass, self.mixer_pad_gains[idx]);
                    let prod = ((unpadded.raw as i64) * (padded_bypass.raw as i64)) >> 23;
                    VastSample::new(VastSample::clamp(prod as i32))
                }
                SlotType::ShaperAmp => {
                    let padded_bypass = apply_gain_q23(bypass, self.mixer_pad_gains[idx]);
                    let sum = (unpadded + padded_bypass).to_f32();
                    VastSample::from_f32((sum * std::f32::consts::PI).sin())
                }
                SlotType::DualAmp => {
                    let lo = apply_gain_q23(bypass, self.dual_amp_lower_pad_gain);
                    let up = apply_gain_q23(unpadded, self.dual_amp_upper_pad_gain);
                    self.dual_amp_lower_input = lo;
                    self.dual_amp_upper_input = up;
                    lo.shifted_right(1) + up.shifted_right(1)
                }
                SlotType::BalanceAmp => {
                    let lo = apply_gain_q23(bypass, self.balance_amp_pad_gain);
                    let up = apply_gain_q23(unpadded, self.balance_amp_pad_gain);
                    self.dual_amp_lower_input = lo;
                    self.dual_amp_upper_input = up;
                    lo.shifted_right(1) + up.shifted_right(1)
                }
                SlotType::Panner | SlotType::Passthrough | SlotType::Inactive => {
                    apply_gain_q23(unpadded, self.slot_input_pads[idx])
                }
            };
            self.bus[idx] = output;
        }
        let last_page = nodes.last().map(|n| n.page).unwrap_or(4);
        self.bus[(last_page - 1).min(3)]
    }

    // MARK: - Sample & stereo render

    pub fn next_sample(
        &mut self,
        arena: &SampleArena,
        external_control_tick: Option<bool>,
        local_control_interrupt: Option<bool>,
    ) -> VastSample {
        self.dual_amp_lower_output = VastSample::ZERO;
        self.dual_amp_upper_output = VastSample::ZERO;
        if !self.active() {
            return VastSample::ZERO;
        }
        if let Some(mut ret) = self.natural_retirement {
            if let Some(lci) = local_control_interrupt {
                if lci {
                    ret.visit();
                }
            } else {
                ret.advance_frame();
            }
            self.natural_retirement_counter = ret.counter();
            let done = ret.slot_available();
            self.natural_retirement = Some(ret);
            if done {
                self.sample_player.finished = true;
                self.control_sources.values[CtlSrc::RELEASE_ST] = 0.0;
                self.note = -1;
                self.release_original_voice_selection_to_free_pool();
                self.natural_retirement = None;
            }
            return VastSample::ZERO;
        }
        if self.delay_samples_remaining > 0 {
            self.delay_samples_remaining -= 1;
            if self.delay_samples_remaining == 0 {
                if self.amp_env.original_user_targets.is_some() {
                    self.envelope_controls.apply(
                        &mut self.amp_env,
                        true,
                        self.note,
                        self.note_velocity,
                        &self.control_sources.values,
                        self.captured_envelope_firmware_bases,
                    );
                }
                self.amp_env.trigger();
                self.publish_original_user_amplitude_source();
                self.publish_loop_state();
            }
            return VastSample::ZERO;
        }

        let original_provider_flags = self.original_voice_flags18();
        let has_orig_nat_cpu = self
            .natural_envelope
            .as_ref()
            .and_then(|n| n.original_cpu_trajectory.as_ref())
            .is_some();
        let phased = self.original_local_control_graph
            && has_orig_nat_cpu
            && (local_control_interrupt.is_some() || external_control_tick.is_none());
        let group = if phased {
            let fire = local_control_interrupt
                .unwrap_or_else(|| self.original_local_control_clock.advance());
            if fire {
                Some(self.original_local_control_cursor.advance())
            } else {
                None
            }
        } else {
            None
        };
        let selection_group = if phased {
            group
        } else if local_control_interrupt == Some(true) {
            Some(self.original_voice_selection_cursor.advance())
        } else {
            None
        };

        let is_control_tick = if phased {
            group.is_some()
        } else {
            external_control_tick.unwrap_or(self.control_counter == 0)
        };
        let original_provider_tick = if phased {
            group == Some(OriginalLocalControlGroup::Envelope)
        } else {
            external_control_tick == Some(true)
                || (external_control_tick.is_none() && self.control_counter == CONTROL_RATE - 1)
        };
        let original_gain_commit_tick = if phased {
            group == Some(OriginalLocalControlGroup::Dsp4)
        } else {
            original_provider_tick
        };
        let hobbes_step = if phased {
            HobbesControlStep::Phased(group)
        } else {
            HobbesControlStep::Fallback(original_provider_tick)
        };

        if let HobbesControlStep::Phased(Some(_)) = hobbes_step {
            if let Some(x) = self.hobbes_four_pole.as_mut() { x.before_providers(hobbes_step); }
            if let Some(x) = self.hobbes_lowpass2.as_mut() { x.before_providers(hobbes_step); }
            if let Some(x) = self.hobbes_shelf_f2.as_mut() { x.before_providers(hobbes_step); }
            if let Some(x) = self.hobbes_two_param.as_mut() { x.before_providers(hobbes_step); }
            if let Some(x) = self.hobbes_lowpass_shape_mod.as_mut() { x.before_providers(hobbes_step); }
            if let Some(x) = self.hobbes_shape_mod.as_mut() { x.before_providers(hobbes_step); }
            if let Some(x) = self.hobbes_shape2.as_mut() { x.before_providers(hobbes_step); }
            if let Some(x) = self.hobbes_balance.as_mut() { x.before_providers(hobbes_step); }
            for x in self.hobbes_shaper.iter_mut().flatten() { x.before_providers(hobbes_step); }
            for x in self.hobbes_one_pole.iter_mut().flatten() { x.before_providers(hobbes_step); }
            for x in self.hobbes_dist_wrap.iter_mut().flatten() { x.before_providers(hobbes_step); }
            for x in self.hobbes_pwm.iter_mut().flatten() { x.before_providers(hobbes_step); }
            for x in self.hobbes_gain_mix.iter_mut().flatten() { x.before_providers(hobbes_step); }
            for x in self.hobbes_oscillator.iter_mut().flatten() { x.before_providers(hobbes_step); }
        }

        if self.envelope_rates_dirty || (!phased && is_control_tick) {
            if !has_orig_nat_cpu {
                self.envelope_controls.apply(
                    &mut self.amp_env,
                    true,
                    self.note,
                    self.note_velocity,
                    &self.control_sources.values,
                    self.captured_envelope_firmware_bases,
                );
            }
            if self.env2.original_auxiliary.is_none() {
                self.envelope_controls.apply(
                    &mut self.env2,
                    false,
                    self.note,
                    self.note_velocity,
                    &self.control_sources.values,
                    self.captured_envelope_firmware_bases,
                );
            }
            if self.filter_env.original_auxiliary.is_none() {
                self.envelope_controls.apply(
                    &mut self.filter_env,
                    false,
                    self.note,
                    self.note_velocity,
                    &self.control_sources.values,
                    self.captured_envelope_firmware_bases,
                );
            }
            self.envelope_rates_dirty = false;
        }

        let mut env_level = if has_orig_nat_cpu {
            self.natural_envelope.as_mut().unwrap().current_gain()
        } else if let Some(nat) = self.natural_envelope.as_mut() {
            let g = nat.next_sample(self.amp_env.decay_rate, self.amp_env.release_rate, Some(original_provider_tick), !has_orig_nat_cpu);
            self.amp_env.current_level = g;
            self.amp_env.finished = nat.finished;
            self.amp_env.segment_index = if nat.released { 4 } else { 3 };
            self.amp_env.holding = !nat.released;
            g
        } else if self.frozen {
            self.amp_env.current_level
        } else {
            self.amp_env.next_sample(if self.amp_env.original_user_trajectory.is_none() { None } else { Some(false) })
        };

        // Advance ASR control generators at audio rate (original trajectory ticks only in Asr group).
        let asr1_out = self.asr1.next_sample(if self.asr1.original_trajectory.is_none() { None } else { Some(false) });
        let asr2_out = self.asr2.next_sample(if self.asr2.original_trajectory.is_none() { None } else { Some(false) });

        let should_update_controls = if phased {
            group.is_some()
        } else {
            original_provider_tick
        };

        if should_update_controls {
            if !phased || group == Some(OriginalLocalControlGroup::Asr) {
                if self.asr1.original_trajectory.is_some() {
                    let trig = self.control_sources.values[self.asr1.config.trigger_source];
                    self.asr1.set_trigger(trig);
                    self.control_sources.values[CtlSrc::ASR1] = self.asr1.next_sample(Some(true));
                } else {
                    self.control_sources.values[CtlSrc::ASR1] = asr1_out;
                }
                if !self.program_globals_active {
                    if self.asr2.original_trajectory.is_some() {
                        let trig = self.control_sources.values[self.asr2.config.trigger_source];
                        self.asr2.set_trigger(trig);
                        self.control_sources.values[CtlSrc::ASR2] = self.asr2.next_sample(Some(true));
                    } else {
                        self.control_sources.values[CtlSrc::ASR2] = asr2_out;
                    }
                }
                self.control_sources.values[CtlSrc::PB_RATE] = self.sample_player.playback_rate_control();
                self.rand_v1_state ^= self.rand_v1_state << 13;
                self.rand_v1_state ^= self.rand_v1_state >> 7;
                self.rand_v1_state ^= self.rand_v1_state << 17;
                self.control_sources.values[CtlSrc::RAND_V1] = ((self.rand_v1_state as i64 % 10_000) as f32) / 10_000.0;
                self.rand_v2_state ^= self.rand_v2_state << 7;
                self.rand_v2_state ^= self.rand_v2_state >> 9;
                self.rand_v2_state ^= self.rand_v2_state << 8;
                self.control_sources.values[CtlSrc::RAND_V2] = ((self.rand_v2_state as i64 % 10_000) as f32) / 10_000.0;
            }

            // Original local groups visit ASR1/2, FUN1/2, LFO1/2, then FUN3/4.
            if !phased || group == Some(OriginalLocalControlGroup::Fun12) {
                self.advance_original_fun_pair(0);
            }
            if !phased || group == Some(OriginalLocalControlGroup::Lfo) {
                if let Some(l1) = self.original_lfo1.as_mut() {
                    let rw = FunFunctions::encode(
                        self.control_sources.values[self.lfo1_config.rate_control],
                    );
                    let _ = l1.tick(rw, &mut self.lfo_scratch);
                }
                if let Some(l2) = self.original_lfo2.as_mut() {
                    if !self.program_globals_active {
                        let rw = FunFunctions::encode(
                            self.control_sources.values[self.lfo2_config.rate_control],
                        );
                        let _ = l2.tick(rw, &mut self.lfo_scratch);
                    }
                }
                self.publish_original_lfos();
            }
            if !phased || group == Some(OriginalLocalControlGroup::Fun34) {
                self.advance_original_fun_pair(1);
            }

            if self.attack_state_pending_clear
                && (!phased || group == Some(OriginalLocalControlGroup::Envelope))
            {
                self.control_sources.values[CtlSrc::ATTACK_ST] = 0.0;
                self.attack_state_pending_clear = false;
            }

            if !phased || group == Some(OriginalLocalControlGroup::Asr) {
                if self.asr1.original_trajectory.is_none() {
                    let trig = self.control_sources.values[self.asr1.config.trigger_source];
                    self.asr1.set_trigger(trig);
                }
                if self.asr2.original_trajectory.is_none() {
                    let trig = self.control_sources.values[self.asr2.config.trigger_source];
                    self.asr2.set_trigger(trig);
                }
            }

            if !phased || group == Some(OriginalLocalControlGroup::Envelope) {
                if has_orig_nat_cpu {
                    self.envelope_controls.apply(
                        &mut self.amp_env,
                        true,
                        self.note,
                        self.note_velocity,
                        &self.control_sources.values,
                        self.captured_envelope_firmware_bases,
                    );
                    let decay_r = self.amp_env.decay_rate;
                    let rel_r = self.amp_env.release_rate;
                    let nat = self.natural_envelope.as_mut().unwrap();
                    nat.update_firmware_rates(decay_r, rel_r);
                    match OriginalVoiceFlags18::envelope_callback(original_provider_flags) {
                        VoiceEnvelopeCallback::Release => {
                            if self.physical_key_released {
                                nat.invoke_original_release_provider();
                            }
                        }
                        VoiceEnvelopeCallback::Normal => {
                            nat.invoke_original_resume_provider();
                        }
                        VoiceEnvelopeCallback::Frozen => {}
                    }
                    if self.frozen {
                        nat.advance_original_cpu_while_host_frozen(decay_r, rel_r);
                    } else {
                        nat.advance_original_cpu_provider_tick();
                    }
                    if let Some(traj) = nat.original_cpu_trajectory.as_ref() {
                        self.original_held_stage_mask &= !traj.hold_clear_mask();
                        self.original_natural_retained_release_slope_hi = traj.source120_low_word();
                        self.control_sources.values[CtlSrc::AMP_ENV] =
                            (traj.output_word as f32) / 32_768.0;
                    }
                    self.publish_loop_state();
                    if self.pending_release && self.original_held_stage_mask == 0 {
                        self.pending_release = false;
                        self.note_off(false);
                    }
                    if !phased {
                        self.refresh_natural_coefficient();
                    }
                }
            }

            if self.original_amp_refresh_pending
                && (!phased || group == Some(OriginalLocalControlGroup::Header))
            {
                self.original_amp_refresh_pending = false;
                self.capture_original_amp_initial_gain();
            }

            if !phased || group == Some(OriginalLocalControlGroup::Envelope) {
                let flags = original_provider_flags | if self.frozen { 8 } else { 0 };
                if self.amp_env.original_user_trajectory.is_some() && self.natural_envelope.is_none()
                {
                    env_level = self.amp_env.advance_original_user_provider(flags);
                    if self.amp_env.segment_index == 1 || self.amp_env.segment_index == 2 {
                        self.original_held_stage_mask &= !16u8;
                    }
                    if self.amp_env.segment_index >= 3 {
                        self.original_held_stage_mask &= !48u8;
                    }
                }
                if self.env2.original_auxiliary.is_some() {
                    self.envelope_controls.apply(
                        &mut self.env2,
                        false,
                        self.note,
                        self.note_velocity,
                        &self.control_sources.values,
                        self.captured_envelope_firmware_bases,
                    );
                    let _ = self
                        .env2
                        .advance_original_auxiliary_provider(flags, self.original_aux_provider_init_pending);
                    self.original_aux_sources_published = true;
                }
                if self.filter_env.original_auxiliary.is_some() {
                    self.envelope_controls.apply(
                        &mut self.filter_env,
                        false,
                        self.note,
                        self.note_velocity,
                        &self.control_sources.values,
                        self.captured_envelope_firmware_bases,
                    );
                    let _ = self.filter_env.advance_original_auxiliary_provider(
                        flags,
                        self.original_aux_provider_init_pending,
                    );
                    self.original_aux_sources_published = true;
                }
                self.original_aux_provider_init_pending = false;

                if let Some(traj) = self
                    .natural_envelope
                    .as_ref()
                    .and_then(|n| n.original_cpu_trajectory.as_ref().or(n.firmware_trajectory.as_ref()))
                {
                    self.control_sources.values[CtlSrc::AMP_ENV] =
                        (traj.output_word as f32) / 32_768.0;
                } else if let Some(traj) = self.amp_env.original_user_trajectory.as_ref() {
                    self.control_sources.values[CtlSrc::AMP_ENV] =
                        (traj.output_word() as f32) / 32_768.0;
                } else {
                    self.control_sources.values[CtlSrc::AMP_ENV] =
                        self.amp_env.current_level.to_f32();
                }
                self.publish_loop_state();
                self.control_sources.values[CtlSrc::ENV2] = self.env2.current_level.to_f32();
                self.control_sources.values[CtlSrc::ENV3] = self.filter_env.current_level.to_f32();
            }

            if !phased || group == Some(OriginalLocalControlGroup::Sample) {
                if self.layer_controls.pitch_bend_mode == 0
                    || (self.layer_controls.pitch_bend_mode == 2
                        && self.control_sources.values[CtlSrc::KEY_STATE] > 0.0)
                {
                    self.current_bend_cents =
                        self.common.bend_range_cents * self.control_sources.values[CtlSrc::P_WHEEL];
                }
                if self.layer_controls.pitch_bend_mode == 1 {
                    self.current_bend_cents = 0.0;
                }
                self.routed_source_pitch = 0.0;
            }

            let owner_page = if phased {
                Some(if group == Some(OriginalLocalControlGroup::Sample) {
                    0
                } else {
                    group.and_then(|g| g.page()).map(|p| p as i32).unwrap_or(-1)
                })
            } else {
                None
            };
            self.update_routed_block_mods(owner_page);

            if !phased || group == Some(OriginalLocalControlGroup::Sample) {
                if self.common.bend_range_cents != 0.0
                    || self.glide_cents != 0.0
                    || self.master_pitch_cents != 0.0
                    || self.routed_source_pitch != 0.0
                {
                    self.apply_performance_pitch();
                }
                if phased && has_orig_nat_cpu {
                    self.refresh_natural_coefficient();
                }
            }
        }

        if !phased {
            self.control_counter += 1;
            if self.control_counter >= CONTROL_RATE {
                self.control_counter = 0;
            }
        }

        if has_orig_nat_cpu {
            let nat = self.natural_envelope.as_mut().unwrap();
            env_level = nat.current_gain();
            self.amp_env.current_level = env_level;
            self.amp_env.finished = nat.finished;
            self.amp_env.segment_index = if nat.released { 4 } else { 3 };
            self.amp_env.holding = !nat.released;
        }

        if should_update_controls {
            let envelope_word = (self.combined_amp_level(env_level) >> 16) as i16;
            let bend_word = self.original_oscillator_bend_word();
            let controls = &self.control_sources.values;
            if let Some(fp) = self.hobbes_four_pole.as_mut() {
                let v82 = if self.hobbes_four_pole_host_context {
                    Some(self.original_channel_volume_word)
                } else {
                    None
                };
                fp.after_providers(hobbes_step, controls, envelope_word, v82);
            }
            if let Some(tp) = self.hobbes_two_param.as_mut() {
                tp.after_providers(hobbes_step, controls);
            }
            if let Some(lp) = self.hobbes_lowpass_shape_mod.as_mut() {
                lp.after_providers(hobbes_step, controls, bend_word);
            }
            if let Some(sm) = self.hobbes_shape_mod.as_mut() {
                let v82 = if self.hobbes_shape_mod_host_context {
                    self.original_channel_volume_word
                } else {
                    OriginalAmpContextDefaults::VOICE82
                };
                sm.after_providers(hobbes_step, controls, envelope_word, bend_word, v82);
            }
            if let Some(s2) = self.hobbes_shape2.as_mut() {
                let v82 = if self.hobbes_shape2_host_context {
                    Some(self.original_channel_volume_word)
                } else {
                    None
                };
                s2.after_providers(hobbes_step, controls, envelope_word, v82);
            }
            if let Some(lp2) = self.hobbes_lowpass2.as_mut() {
                lp2.after_providers(hobbes_step, controls, envelope_word, None);
            }
            if let Some(sf2) = self.hobbes_shelf_f2.as_mut() {
                sf2.after_providers(hobbes_step, controls, envelope_word, None);
            }
            if let Some(bal) = self.hobbes_balance.as_mut() {
                let v82 = OriginalChannelVolume::voice82(
                    self.original_voice82.unwrap_or(0),
                    self.original_channel_volume_word,
                );
                bal.after_providers(
                    hobbes_step,
                    controls,
                    envelope_word,
                    self.original_channel_d2_word,
                    self.original_channel_d4_word,
                    v82,
                );
            }
            for x in self.hobbes_shaper.iter_mut().flatten() {
                x.after_providers(hobbes_step, controls);
            }
            for x in self.hobbes_one_pole.iter_mut().flatten() {
                x.after_providers(hobbes_step, controls, envelope_word, None);
            }
            for x in self.hobbes_dist_wrap.iter_mut().flatten() {
                x.after_providers(hobbes_step, controls);
            }
            for x in self.hobbes_pwm.iter_mut().flatten() {
                x.after_providers(hobbes_step, controls);
            }
            for x in self.hobbes_gain_mix.iter_mut().flatten() {
                x.after_providers(hobbes_step, controls);
            }
            for x in self.hobbes_oscillator.iter_mut().flatten() {
                x.after_providers(hobbes_step, controls, bend_word);
            }
        }

        if !self.combined_amp_owns_gain() {
            self.original_combined_amp_gain_q23 = None;
        } else if self.original_combined_amp_gain_q23.is_none() || original_gain_commit_tick {
            self.refresh_original_combined_amp_gain(env_level);
        }

        if !self.original_terminal_owns_gain() {
            self.original_terminal_gain_q23 = None;
        } else if self.original_terminal_gain_q23.is_none() || original_gain_commit_tick {
            self.refresh_original_terminal_gain();
        }

        if phased
            && group == Some(OriginalLocalControlGroup::Dsp4)
            && self.original_amp_refresh_pending
        {
            self.original_amp_refresh_pending = false;
            self.capture_original_amp_initial_gain();
        }
        if selection_group == Some(OriginalLocalControlGroup::Dsp4) {
            self.update_original_voice_selection_at_dsp4();
        }

        if self.amp_env.finished {
            if has_orig_nat_cpu {
                self.natural_retirement = Some(NaturalReleaseRetirement::new(28, 44_100));
                self.natural_retirement_counter = 28;
                return VastSample::ZERO;
            }
            self.control_sources.values[CtlSrc::RELEASE_ST] = 0.0;
            self.note = -1;
            self.release_original_voice_selection_to_free_pool();
            return VastSample::ZERO;
        }

        if self.glide_cents != 0.0 {
            let amt = self.glide_cents.abs().min(self.glide_step_cents);
            self.glide_cents += if self.glide_cents < 0.0 { amt } else { -amt };
            self.apply_performance_pitch();
        }

        if self.filter_env.original_auxiliary.is_none() {
            let _ = self.filter_env.next_sample(external_control_tick);
        }
        if self.env2.original_auxiliary.is_none() {
            let _ = self.env2.next_sample(external_control_tick);
        }

        let apply_zone_vol = self.sample_reader_applies_zone_volume();
        if let Some(ref mut st) = self.source_noise_state {
            let mut x = *st;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *st = x;
            let signed = ((x >> 9) as i32) - (1 << 22);
            self.source_signal = VastSample::new(VastSample::clamp(signed << 1));
        } else if self.sample_player.active() && !self.sample_player.finished {
            self.source_signal = self.sample_player.next_sample_arena(arena, apply_zone_vol);
        } else {
            self.source_signal = VastSample::ZERO;
        }

        if self.hobbes_balance.is_some()
            || self.hobbes_shape_mod.is_some()
            || self.hobbes_shape2.is_some()
        {
            return self.process_algorithm_graph();
        }
        if let Some(fp) = self.hobbes_four_pole.as_mut() {
            if fp.start_page == 3 {
                return self.process_algorithm_graph();
            }
            let input = apply_gain_q23(self.source_signal, self.slot_input_pads[0]);
            return fp.process(input);
        }

        let signal = self.process_algorithm_graph();
        let last_page = self.algorithm.nodes.last().map(|n| n.page).unwrap_or(4);
        let last_idx = (last_page - 1).min(3);
        let last_type = self.slot_types[last_idx];

        if let Some([g0, g1]) = self.original_terminal_gain_q23 {
            let lo = apply_gain_q23(self.dual_amp_lower_input, g0);
            let up = apply_gain_q23(self.dual_amp_upper_input, g1);
            self.dual_amp_lower_output = lo;
            self.dual_amp_upper_output = up;
            return if self.has_balance_amp {
                lo + up
            } else {
                lo.shifted_right(1) + up.shifted_right(1)
            };
        }

        if self.has_balance_amp {
            let (gl, gu) = Self::balance_wire_gains(self.balance_amp_position);
            if let Some(ext) = self.balance_amp_extended_gain {
                self.dual_amp_lower_output = extended_terminal_sample(
                    self.dual_amp_lower_input,
                    ext * self.original_channel_volume_linear,
                    env_level.raw,
                    gl as f64,
                );
                self.dual_amp_upper_output = extended_terminal_sample(
                    self.dual_amp_upper_input,
                    ext * self.original_channel_volume_linear,
                    env_level.raw,
                    gu as f64,
                );
            } else {
                let common = |s: VastSample| -> f64 {
                    let w1 = ((s.raw as i64) * (self.balance_amp_gain as i64)) >> 23;
                    let w2 = (w1 * (env_level.raw as i64)) >> 23;
                    (w2 as f64) / (UNITY_Q23 as f64)
                };
                self.dual_amp_lower_output = VastSample::from_f32(
                    (common(self.dual_amp_lower_input) * self.original_channel_volume_linear) as f32
                        * gl,
                );
                self.dual_amp_upper_output = VastSample::from_f32(
                    (common(self.dual_amp_upper_input) * self.original_channel_volume_linear) as f32
                        * gu,
                );
            }
            return self.dual_amp_lower_output + self.dual_amp_upper_output;
        }

        if self.has_dual_amp {
            let routes = self.compute_dual_amp_getter_routes();
            let lw = OriginalOutputPan::linear(routes[0]);
            let uw = OriginalOutputPan::linear(routes[1]);
            let apply_dual = |s: VastSample, g: i32, ext: Option<f64>, wire: f64| -> VastSample {
                if let Some(e) = ext {
                    return extended_terminal_sample(
                        s,
                        e * self.original_channel_volume_linear * wire,
                        env_level.raw,
                        1.0,
                    );
                }
                let w1 = ((s.raw as i64) * (g as i64)) >> 23;
                let w2 = (w1 * (env_level.raw as i64)) >> 23;
                let scaled = ((w2 as f64) * self.original_channel_volume_linear * wire).floor();
                VastSample::new(VastSample::clamp(
                    scaled.clamp(i32::MIN as f64, i32::MAX as f64) as i32,
                ))
            };
            self.dual_amp_lower_output = apply_dual(
                self.dual_amp_lower_input,
                self.dual_amp_lower_gain,
                self.dual_amp_lower_extended_gain,
                lw,
            );
            self.dual_amp_upper_output = apply_dual(
                self.dual_amp_upper_input,
                self.dual_amp_upper_gain,
                self.dual_amp_upper_extended_gain,
                uw,
            );
            return self.dual_amp_lower_output.shifted_right(1)
                + self.dual_amp_upper_output.shifted_right(1);
        }

        if matches!(
            last_type,
            SlotType::Amp | SlotType::Mixer | SlotType::MultiplyAmp | SlotType::ShaperAmp
        ) {
            if let Some(combined) = self.original_combined_amp_gain_q23 {
                let coeff = (combined as i64) * if last_type == SlotType::Mixer { 2 } else { 1 };
                let res = ((signal.raw as i64) * coeff) >> 23;
                return VastSample::new(VastSample::clamp(
                    res.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                ));
            }
            let amp_gain = self.slot_gains[last_idx];
            let eff_gain = if last_type == SlotType::Mixer {
                (amp_gain as i64) * 2
            } else {
                amp_gain as i64
            };
            let w1 = ((signal.raw as i64) * eff_gain) >> 23;
            let w2 = (w1 * (env_level.raw as i64)) >> 23;
            let w3 = (w2 as f64) * (self.velocity_gain as f64) * self.original_channel_volume_linear;
            let bounded = w3.clamp(VastSample::MIN_RAW as f64, VastSample::MAX_RAW as f64);
            VastSample::new(bounded.floor() as i32)
        } else {
            let w = ((signal.raw as i64) * (env_level.raw as i64)) >> 23;
            let scaled = ((w as f64) * self.original_channel_volume_linear).floor();
            VastSample::new(VastSample::clamp(
                scaled.clamp(i32::MIN as f64, i32::MAX as f64) as i32,
            ))
        }
    }

    pub fn next_stereo_sample(
        &mut self,
        arena: &SampleArena,
        control_tick: Option<bool>,
        local_control_interrupt: Option<bool>,
    ) -> StereoFrame {
        let amp = self
            .next_sample(arena, control_tick, local_control_interrupt)
            .to_f32();
        let xfade = self.layer_controls.crossfade_gain(&self.control_sources);
        let mono = amp * xfade;
        self.effect_input = StereoFrame::ZERO;
        self.separate_output_b = StereoFrame::ZERO;
        self.separate_output_c = StereoFrame::ZERO;
        self.separate_output_d = StereoFrame::ZERO;
        self.host_dry_output = StereoFrame::ZERO;

        if !self.has_output_assignment && !self.has_panner && !self.has_dual_amp && !self.has_balance_amp {
            self.effect_input = StereoFrame { left: mono, right: mono };
            return self.effect_input;
        }
        let (upper, lower) =
            if self.has_dual_amp || self.has_balance_amp || self.hobbes_balance.is_some() {
                (
                    self.dual_amp_upper_output.to_f32() * self.output_upper_gain * xfade,
                    self.dual_amp_lower_output.to_f32() * self.output_lower_gain * xfade,
                )
            } else if self.has_panner {
                let pos = (self.panner_position / 100.0).clamp(-1.0, 1.0);
                (
                    mono * (pos + 1.0) * 0.5 * self.output_upper_gain,
                    mono * (1.0 - pos) * 0.5 * self.output_lower_gain,
                )
            } else {
                (mono * self.output_upper_gain, 0.0)
            };
        let (ul, ur) = OriginalOutputPan::gains_nibble(
            self.output_pan_nibble(self.output_upper_pan, &self.output_upper_mode),
        );
        let (ll, lr) = OriginalOutputPan::gains_nibble(
            self.output_pan_nibble(self.output_lower_pan, &self.output_lower_mode),
        );
        let u = StereoFrame {
            left: upper * ul,
            right: upper * ur,
        };
        let l = StereoFrame {
            left: lower * ll,
            right: lower * lr,
        };

        match self.output_upper_pair {
            0 => {
                self.effect_input.left += u.left;
                self.effect_input.right += u.right;
            }
            1 => {
                self.separate_output_b.left += u.left;
                self.separate_output_b.right += u.right;
            }
            2 => {
                self.separate_output_c.left += u.left;
                self.separate_output_c.right += u.right;
            }
            3 => {
                self.separate_output_d.left += u.left;
                self.separate_output_d.right += u.right;
            }
            _ => {}
        }
        match self.output_lower_pair {
            0 => {
                self.effect_input.left += l.left;
                self.effect_input.right += l.right;
            }
            1 => {
                self.separate_output_b.left += l.left;
                self.separate_output_b.right += l.right;
            }
            2 => {
                self.separate_output_c.left += l.left;
                self.separate_output_c.right += l.right;
            }
            3 => {
                self.separate_output_d.left += l.left;
                self.separate_output_d.right += l.right;
            }
            _ => {}
        }
        self.host_dry_output = StereoFrame {
            left: self.separate_output_c.left + self.separate_output_d.left,
            right: self.separate_output_c.right + self.separate_output_d.right,
        };
        StereoFrame {
            left: u.left + l.left,
            right: u.right + l.right,
        }
    }

    #[inline]
    fn output_pan_nibble(&self, base: f32, mode: &str) -> i32 {
        if let Some(getter) = OriginalOutputPan::getter_mode(mode) {
            if getter != 0 {
                return OriginalOutputPan::getter_nibble(
                    (base * 7.0).round() as i32,
                    getter,
                    self.original_note_on_d2_byte,
                    (self.note - 60) as i8,
                );
            }
        }
        OriginalOutputPan::nibble(self.effective_output_pan(base, mode))
    }

    #[inline]
    fn effective_output_pan(&self, base: f32, mode: &str) -> f32 {
        if mode == "Fixed" && (!self.has_panner || self.hobbes_balance.is_some()) {
            return base;
        }
        let midi = self.control_sources.values[10] * 127.0 - 64.0;
        let midi_pan = if midi < 0.0 { midi / 64.0 } else { midi / 63.0 };
        let key_pan = ((self.note - 60) as f32) / 60.0;
        let extra = match mode {
            "Auto" => key_pan,
            "Reverse" => -key_pan,
            _ => 0.0,
        };
        (base + midi_pan + extra).clamp(-1.0, 1.0)
    }

    #[inline]
    pub fn balance_wire_gains(position: f32) -> (f32, f32) {
        let p = position.clamp(-100.0, 100.0);
        ((100.0 - p) / 200.0, (p + 100.0) / 200.0)
    }
}
