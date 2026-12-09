//! K2000 patch JSON schema, `PatchConfig`, and `configure_patch` (`PatchLoader.swift`).
//! Loads directly from `krz-bundle-v1` JSON (both native and WASM, zero filesystem coupling).

use serde::{Deserialize, Serialize};

use crate::asr::{AsrConfig, AsrMode};
use crate::effect::{global_effect_config_from_json, GlobalEffectConfig, ProgramEffectControls};
use crate::control_sources::{
    depth_byte_to_real, lfo_shape_to_raw, pitch_key_track_cents, resolve_source_index, AsrJson,
    BlockMod, CommonJson, CtlSrc, FunConfig, FunJson, GlobalModulatorsJson, LayerControls,
    LayerControlsJson, LfoJson, ModTarget, ProgramGlobalConfig,
};
use crate::dsp::{GainMixKind, HobbesWaveKind};
use crate::envelope::{Envelope, OriginalAuxiliaryEnvelope, OriginalUserAmplitudeTrajectory};
use crate::envelope_control::{EnvelopeControls, EnvelopeRateControl};
use crate::fixed_point::{decode_fine_cents, decode_signed_byte};
use crate::lfo::LfoConfig;
use crate::natural_envelope::{NaturalEnvelopeSegment, NaturalFirmwarePitchParameters};
use crate::owner_command::OriginalOwnerCommandParameters;
use crate::sample_player::{PlaybackMode, SampleArena, SampleZone};
use crate::terminal_output::{
    NaturalFirmwareAmpParameters, OriginalOutputPan, OriginalTerminalAmpParameters,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeymapLookupJson {
    pub base_pitch: i32,
    pub cents_per_entry: i32,
    pub entry_count: i32,
    #[serde(default)]
    pub method: Option<i32>,
}

impl KeymapLookupJson {
    pub fn entry_index(&self, selection_cents: i32) -> Option<usize> {
        if self.cents_per_entry <= 0
            || self.cents_per_entry > 32767
            || self.entry_count <= 0
            || self.entry_count > 128
            || !(-32768..=32767).contains(&self.base_pitch)
        {
            return None;
        }
        let difference = (selection_cents - self.base_pitch).max(0);
        Some(((difference / self.cents_per_entry).min(self.entry_count - 1)) as usize)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProgramEffectJson {
    #[serde(default)]
    pub preset_byte: Option<i32>,
    #[serde(default)]
    pub preset_id: i32,
    #[serde(default)]
    pub preset_name: Option<String>,
    #[serde(default)]
    pub configuration_id: Option<i32>,
    #[serde(default)]
    pub configuration: Option<String>,
    #[serde(default)]
    pub wet_dry_percent: i32,
    #[serde(default)]
    pub parameter_words: Option<Vec<i32>>,
    #[serde(default)]
    pub realtime_raw: Option<Vec<i32>>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub controls: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeymapPitchJson {
    #[serde(default)]
    pub kscale: i32,
    #[serde(default)]
    pub vscale: i32,
    #[serde(default)]
    pub control: Option<String>,
    #[serde(default)]
    pub range: i32,
    #[serde(default)]
    pub fine: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VelocityTriggersJson {
    #[serde(default)]
    pub level1: i32,
    #[serde(default)]
    pub reversed1: bool,
    #[serde(default)]
    pub level2: i32,
    #[serde(default)]
    pub reversed2: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputWireJson {
    #[serde(default)]
    pub pair: i32,
    #[serde(default)]
    pub gain_db: f32,
    #[serde(default)]
    pub pan: i32,
    #[serde(default)]
    pub pan2: i32,
    #[serde(default = "default_fixed")]
    pub mode: String,
}

fn default_fixed() -> String { "Fixed".to_string() }

impl Default for OutputWireJson {
    fn default() -> Self {
        Self { pair: 0, gain_db: 0.0, pan: 0, pan2: 0, mode: "Fixed".to_string() }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OutputJson {
    #[serde(default)]
    pub lower: OutputWireJson,
    #[serde(default)]
    pub upper: OutputWireJson,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlgorithmJson {
    pub number: i32,
    #[serde(default)]
    pub routing: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DspBlockJson {
    #[serde(default)]
    pub raw: Option<Vec<i32>>,
    #[serde(default)]
    pub r#type: String,
    #[serde(default)]
    pub coarse: i32,
    #[serde(default)]
    pub fine: i32,
    #[serde(default)]
    pub fine_hz: Option<f32>,
    #[serde(default)]
    pub kscale: i32,
    #[serde(default)]
    pub vscale: i32,
    #[serde(default)]
    pub control: Option<String>,
    #[serde(default)]
    pub range: i32,
    #[serde(default)]
    pub depth_ctrl: Option<String>,
    #[serde(default)]
    pub min_depth: Option<i32>,
    #[serde(default)]
    pub max_depth: Option<i32>,
    #[serde(default)]
    pub source2: Option<String>,
    #[serde(default)]
    pub pad: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DspSlotJson {
    pub slot: String,
    #[serde(default)]
    pub function: String,
    pub function_id: i32,
    #[serde(default)]
    pub blocks: Vec<DspBlockJson>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentJson {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub level: i32,
    #[serde(default)]
    pub level_pct: i32,
    #[serde(default)]
    pub rate: i32,
    #[serde(default)]
    pub time_s: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvelopeJson {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub bipolar: bool,
    #[serde(default)]
    pub r#loop: i32,
    #[serde(default)]
    pub segments: Vec<SegmentJson>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EnvelopesJson {
    #[serde(default)]
    pub ampenv: Option<EnvelopeJson>,
    #[serde(default)]
    pub env2: Option<EnvelopeJson>,
    #[serde(default)]
    pub env3: Option<EnvelopeJson>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvelopeRateJson {
    #[serde(default = "default_one")]
    pub adjust: f32,
    #[serde(default = "default_one")]
    pub key_tracking: f32,
    #[serde(default = "default_one")]
    pub velocity_tracking: f32,
    #[serde(default = "default_off")]
    pub control: String,
    #[serde(default = "default_one")]
    pub depth: f32,
}

fn default_one() -> f32 { 1.0 }
fn default_off() -> String { "Off".to_string() }

impl Default for EnvelopeRateJson {
    fn default() -> Self {
        Self {
            adjust: 1.0,
            key_tracking: 1.0,
            velocity_tracking: 1.0,
            control: "Off".to_string(),
            depth: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EnvelopeControlJson {
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub attack: EnvelopeRateJson,
    #[serde(default)]
    pub decay: EnvelopeRateJson,
    #[serde(default)]
    pub release: EnvelopeRateJson,
    #[serde(default)]
    pub raw: Option<Vec<i32>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleZoneJson {
    pub lo_key: i32,
    pub hi_key: i32,
    #[serde(default)]
    pub lo_vel: Option<i32>,
    #[serde(default)]
    pub hi_vel: Option<i32>,
    #[serde(default)]
    pub sample_id: i32,
    #[serde(default = "default_60")]
    pub root_key: i32,
    #[serde(default)]
    pub soundfile_root_key: Option<i32>,
    #[serde(default)]
    pub soundfile_max_pitch: Option<i32>,
    #[serde(default)]
    pub soundfile_period: Option<i32>,
    #[serde(default)]
    pub soundfile_header_index: Option<i32>,
    #[serde(default)]
    pub soundfile_flags: Option<i32>,
    #[serde(default)]
    pub keymap_tuning: Option<i32>,
    #[serde(default)]
    pub keymap_volume_raw: Option<i32>,
    #[serde(default)]
    pub soundfile_volume_raw: Option<i32>,
    #[serde(default)]
    pub soundfile_alt_volume_raw: Option<i32>,
    #[serde(default)]
    pub sample_name: Option<String>,
    #[serde(default)]
    pub sample_file: Option<String>,
    #[serde(default)]
    pub tuning: i32,
    #[serde(default)]
    pub volume: f32,
    #[serde(default)]
    pub rom_sample: Option<bool>,
    #[serde(default)]
    pub loop_start: Option<i32>,
    #[serde(default)]
    pub sample_start_offset: Option<i32>,
    #[serde(default)]
    pub sample_end_offset: Option<i32>,
    #[serde(default)]
    pub alt_sample_start_offset: Option<i32>,
    #[serde(default)]
    pub alt_sample_end_offset: Option<i32>,
    #[serde(default)]
    pub alt_sense_reversed: Option<bool>,
    #[serde(default)]
    pub sample_rate: Option<i32>,
    #[serde(default)]
    pub rom_waveform: Option<String>,
    #[serde(default)]
    pub rom_word_start: Option<i32>,
    #[serde(default)]
    pub rom_word_end: Option<i32>,
    #[serde(default)]
    pub intentional_silence: Option<bool>,
    #[serde(default)]
    pub natural_envelope: Option<Vec<NaturalEnvelopeSegment>>,
    #[serde(default)]
    pub alternate_natural_envelope: Option<Vec<NaturalEnvelopeSegment>>,
}

fn default_60() -> i32 { 60 }

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PatchFile {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub algorithm: Option<AlgorithmJson>,
    #[serde(default)]
    pub dsp_chain: Option<Vec<DspSlotJson>>,
    #[serde(default)]
    pub envelopes: Option<EnvelopesJson>,
    #[serde(default)]
    pub fun_generators: Option<Vec<FunJson>>,
    #[serde(default)]
    pub lfos: Option<Vec<LfoJson>>,
    #[serde(default)]
    pub asrs: Option<Vec<AsrJson>>,
    #[serde(default)]
    pub output: Option<OutputJson>,
    #[serde(default)]
    pub envelope_control: Option<EnvelopeControlJson>,
    #[serde(default)]
    pub common: Option<CommonJson>,
    #[serde(default)]
    pub global_modulators: Option<GlobalModulatorsJson>,
    #[serde(default)]
    pub layer_controls: Option<LayerControlsJson>,
    #[serde(default)]
    pub pitch: Option<DspBlockJson>,
    #[serde(default)]
    pub keymap_pitch: Option<KeymapPitchJson>,
    #[serde(default)]
    pub calvin_raw: Option<Vec<i32>>,
    #[serde(default)]
    pub program_header_raw: Option<Vec<i32>>,
    #[serde(default)]
    pub keymap_lookup: Option<KeymapLookupJson>,
    #[serde(default)]
    pub stereo_keymap_lookup: Option<KeymapLookupJson>,
    #[serde(default)]
    pub velocity_triggers: Option<VelocityTriggersJson>,
    #[serde(default)]
    pub sections: Option<i32>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(default)]
    pub sample_zones: Option<Vec<SampleZoneJson>>,
    #[serde(default)]
    pub stereo: Option<bool>,
    #[serde(default)]
    pub stereo_sample_zones: Option<Vec<SampleZoneJson>>,
    #[serde(default)]
    pub stereo_keymap_name: Option<String>,
    #[serde(default)]
    pub keymap_name: Option<String>,
    #[serde(default)]
    pub delay_seconds: Option<f64>,
    #[serde(default)]
    pub lo_vel: Option<i32>,
    #[serde(default)]
    pub hi_vel: Option<i32>,
    #[serde(default)]
    pub lo_key: Option<i32>,
    #[serde(default)]
    pub hi_key: Option<i32>,
    #[serde(default)]
    pub playback_mode: Option<String>,
    #[serde(default)]
    pub transpose: Option<i32>,
    #[serde(default)]
    pub timbre_shift: Option<i32>,
    #[serde(default)]
    pub alt_switch: Option<String>,
    #[serde(default)]
    pub alternate_method: Option<String>,
    #[serde(default)]
    pub sample_skipping: Option<i32>,
    #[serde(default)]
    pub multi_layer: Option<bool>,
    #[serde(default)]
    pub layers: Option<Vec<PatchFile>>,
    #[serde(default)]
    pub layer_index: Option<i32>,
    #[serde(default)]
    pub effect: Option<ProgramEffectJson>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotType {
    Amp,
    Mixer,
    MultiplyAmp,
    ShaperAmp,
    DualAmp,
    BalanceAmp,
    Panner,
    Passthrough,
    Inactive,
}

#[derive(Debug, Clone)]
pub struct PatchConfig {
    pub name: String,
    pub catalog_id: String,
    pub algorithm_number: i32,
    pub calvin_raw: Option<[u8; 32]>,
    pub common: CommonJson,
    pub global_modulators: Option<ProgramGlobalConfig>,
    pub layer_controls: LayerControls,
    pub delay_seconds: f32,
    pub envelope_controls: EnvelopeControls,
    pub lo_vel: i32,
    pub hi_vel: i32,
    pub lo_key: i32,
    pub hi_key: i32,
    pub vtrig1_level: i32,
    pub vtrig1_reversed: bool,
    pub vtrig2_level: i32,
    pub vtrig2_reversed: bool,
    pub transpose_semitones: i32,
    pub timbre_shift_semitones: i32,
    pub keymap_lookup: Option<KeymapLookupJson>,
    pub alternate_start_control: usize,
    pub alternate_start_continuous: bool,
    pub keymap_kscale: i32,
    pub keymap_fine_cents: i32,
    pub keymap_vscale: i32,
    pub keymap_control: usize,
    pub keymap_control_range: f32,
    pub pitch_coarse: i32,
    pub pitch_fine: i32,
    pub pitch_fine_hz: f32,
    pub pitch_kscale: i32,
    pub pitch_vscale: i32,
    pub playback_mode: PlaybackMode,
    pub sample_skipping: i32,
    pub canonical_natural_pitch: bool,
    pub original_local_control_graph: bool,
    pub expects_sample_source: bool,
    pub global_effect: GlobalEffectConfig,
    pub program_effect_controls: ProgramEffectControls,
    pub sample_zones: Vec<SampleZone>,
    pub key_velocity_to_zone: Vec<i32>, // 8 * 128 = 1024 entries (-1 = none)
    pub amp_envelope: Envelope,
    pub env2_envelope: Envelope,
    pub filter_envelope: Envelope,
    pub lfo1: LfoConfig,
    pub lfo2: LfoConfig,
    pub asr1: AsrConfig,
    pub asr2: AsrConfig,
    pub funs: [FunConfig; 4],
    pub slot_types: [SlotType; 4],
    pub page_pads: [i32; 4],
    pub amp_coarse_db: f32,
    pub amp_kscale: i32,
    pub amp_vscale: i32,
    pub dual_amp_lower_db: f32,
    pub dual_amp_upper_db: f32,
    pub dual_amp_lower_pad: i32,
    pub dual_amp_upper_pad: i32,
    pub dual_amp_lower_kscale: i32,
    pub dual_amp_lower_vscale: i32,
    pub dual_amp_upper_kscale: i32,
    pub dual_amp_upper_vscale: i32,
    pub dual_amp_getter_parameters: Vec<NaturalFirmwareAmpParameters>,
    pub balance_amp_pad: i32,
    pub balance_amp_position: f32,
    pub balance_amp_gain_db: f32,
    pub balance_amp_kscale: i32,
    pub balance_amp_vscale: i32,
    pub balance_amp_gain_kscale: i32,
    pub balance_amp_gain_vscale: i32,
    pub panner_position: f32,
    pub has_panner: bool,
    pub has_dual_amp: bool,
    pub has_balance_amp: bool,
    pub has_output_assignment: bool,
    pub output_lower_pair: usize,
    pub output_upper_pair: usize,
    pub output_lower_gain: f32,
    pub output_upper_gain: f32,
    pub output_lower_pan: f32,
    pub output_upper_pan: f32,
    pub output_lower_mode: String,
    pub output_upper_mode: String,
    pub block_mods: Vec<BlockMod>,
    pub original_amp_parameters: Option<NaturalFirmwareAmpParameters>,
    pub original_amp_compiler_class: Option<i32>,
    pub original_terminal_amp_parameters: Option<OriginalTerminalAmpParameters>,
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
    pub effect: Option<ProgramEffectJson>,
    pub program_header_raw: Option<Vec<i32>>,
    pub slot_functions: [Option<i32>; 4],
    pub stereo_companion: Vec<PatchConfig>,
    pub auto_layers: Vec<PatchConfig>,
}

impl Default for PatchConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            catalog_id: String::new(),
            algorithm_number: 1,
            calvin_raw: None,
            common: CommonJson::default(),
            global_modulators: None,
            layer_controls: LayerControls::default(),
            delay_seconds: 0.0,
            envelope_controls: EnvelopeControls::default(),
            lo_vel: 0,
            hi_vel: 7,
            lo_key: 0,
            hi_key: 127,
            vtrig1_level: 0,
            vtrig1_reversed: false,
            vtrig2_level: 0,
            vtrig2_reversed: false,
            transpose_semitones: 0,
            timbre_shift_semitones: 0,
            keymap_lookup: None,
            alternate_start_control: CtlSrc::OFF,
            alternate_start_continuous: false,
            keymap_kscale: 43,
            keymap_fine_cents: 0,
            keymap_vscale: 0,
            keymap_control: CtlSrc::OFF,
            keymap_control_range: 0.0,
            pitch_coarse: 0,
            pitch_fine: 0,
            pitch_fine_hz: 0.0,
            pitch_kscale: 0,
            pitch_vscale: 0,
            playback_mode: PlaybackMode::Normal,
            sample_skipping: 0,
            canonical_natural_pitch: false,
            original_local_control_graph: false,
            expects_sample_source: false,
            global_effect: GlobalEffectConfig::disabled(),
            program_effect_controls: ProgramEffectControls::default(),
            sample_zones: Vec::new(),
            key_velocity_to_zone: vec![-1; 1024],
            amp_envelope: Envelope::new(),
            env2_envelope: Envelope::new(),
            filter_envelope: Envelope::new(),
            lfo1: LfoConfig::default(),
            lfo2: LfoConfig::default(),
            asr1: AsrConfig::default(),
            asr2: AsrConfig::default(),
            funs: [FunConfig::default(); 4],
            slot_types: [SlotType::Passthrough, SlotType::Passthrough, SlotType::Passthrough, SlotType::Amp],
            page_pads: [0; 4],
            amp_coarse_db: 0.0,
            amp_kscale: 0,
            amp_vscale: 0,
            dual_amp_lower_db: 0.0,
            dual_amp_upper_db: 0.0,
            dual_amp_lower_pad: 0,
            dual_amp_upper_pad: 0,
            dual_amp_lower_kscale: 0,
            dual_amp_lower_vscale: 0,
            dual_amp_upper_kscale: 0,
            dual_amp_upper_vscale: 0,
            dual_amp_getter_parameters: Vec::new(),
            balance_amp_pad: 0,
            balance_amp_position: 0.0,
            balance_amp_gain_db: 0.0,
            balance_amp_kscale: 0,
            balance_amp_vscale: 0,
            balance_amp_gain_kscale: 0,
            balance_amp_gain_vscale: 0,
            panner_position: 0.0,
            has_panner: false,
            has_dual_amp: false,
            has_balance_amp: false,
            has_output_assignment: false,
            output_lower_pair: 0,
            output_upper_pair: 0,
            output_lower_gain: 1.0,
            output_upper_gain: 1.0,
            output_lower_pan: 0.0,
            output_upper_pan: 0.0,
            output_lower_mode: "Fixed".to_string(),
            output_upper_mode: "Fixed".to_string(),
            block_mods: Vec::new(),
            original_amp_parameters: None,
            original_amp_compiler_class: None,
            original_terminal_amp_parameters: None,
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
            effect: None,
            program_header_raw: None,
            slot_functions: [None; 4],
            stereo_companion: Vec::new(),
            auto_layers: Vec::new(),
        }
    }
}

#[inline]
pub fn midi_velocity_band(velocity: f32) -> i32 {
    let clamped = velocity.clamp(0.0, 1.0);
    let midi = (clamped * 127.0) as i32;
    (midi / 16).min(7)
}

#[inline]
pub fn velocity_trigger_value(level: i32, reversed: bool, velocity: f32) -> f32 {
    const CROSSOVERS: [i32; 8] = [15, 31, 47, 63, 79, 95, 111, 127];
    let threshold = CROSSOVERS[level.clamp(0, 7) as usize];
    let midi = (velocity.clamp(0.0, 1.0) * 127.0).round() as i32;
    let on = if reversed { midi < threshold } else { midi > threshold };
    if on { 1.0 } else { 0.0 }
}

impl PatchConfig {
    pub fn live_layer_plan(&self, first_id: usize, muted_mask: u32) -> Vec<(PatchConfig, usize)> {
        let mut out = Vec::new();
        if (muted_mask & 1) == 0 {
            out.push((self.clone(), first_id));
        }
        for (idx, layer) in self.auto_layers.iter().enumerate() {
            let bit = idx + 1;
            if bit < 32 && ((muted_mask >> bit) & 1) == 0 {
                out.push((layer.clone(), first_id + bit));
            }
        }
        out
    }

    pub fn has_samples(&self) -> bool {
        !self.sample_zones.is_empty()
    }

    pub fn original_pitch_parameters(&self) -> Option<NaturalFirmwarePitchParameters> {
        self.calvin_raw
            .as_ref()
            .and_then(|r| NaturalFirmwarePitchParameters::from_raw_calvin(r))
    }

    pub fn accepts(&self, midi: i32, velocity: f32) -> bool {
        let band = midi_velocity_band(velocity);
        self.lo_key <= midi && midi <= self.hi_key && self.lo_vel <= band && band <= self.hi_vel
    }

    pub fn keymap_tracked_note(&self, midi: i32, velocity: f32) -> f32 {
        let key_cents = pitch_key_track_cents(self.keymap_kscale) * ((midi - 60) as f32);
        let velocity_cents = depth_byte_to_real(self.keymap_vscale, 7) * velocity.clamp(0.0, 1.0);
        60.0 + (self.transpose_semitones as f32)
            + (key_cents + velocity_cents + (self.keymap_fine_cents as f32)) / 100.0
    }

    pub fn sample_selection_key(
        &self,
        midi: i32,
        velocity: f32,
        voice40: i16,
        velocity_word: Option<i16>,
        note_word: Option<i16>,
    ) -> usize {
        let virtual_key = self.keymap_tracked_note(midi, velocity) - (self.timbre_shift_semitones as f32);
        if let Some(lookup) = self.keymap_lookup {
            let scaled = velocity.clamp(0.0, 1.0) * 127.0;
            let integer = scaled.round();
            let orig_word = velocity_word.or_else(|| {
                if (scaled - integer).abs() < 0.0001 {
                    Some(EnvelopeRateControl::midi_velocity_word(integer as i32))
                } else {
                    None
                }
            });
            if let (Some(params), Some(word)) = (self.original_pitch_parameters(), orig_word) {
                let nw = note_word.unwrap_or((midi * 256) as i16);
                if let Some(entry) = lookup.entry_index(params.selection_cents(nw, word, voice40)) {
                    return entry;
                }
            }
            if let Some(entry) = lookup.entry_index(((virtual_key - 12.0) * 100.0) as i32) {
                return entry;
            }
        }
        (virtual_key.round() as i32).clamp(0, 127) as usize
    }

    pub fn sample_playback_note(&self, midi: i32, velocity: f32) -> f32 {
        let coarse = decode_signed_byte(self.pitch_coarse) as f32;
        let fine = decode_fine_cents(self.pitch_fine) / 100.0;
        let key = pitch_key_track_cents(self.pitch_kscale) * ((midi - 60) as f32) / 100.0;
        let vel = depth_byte_to_real(self.pitch_vscale, 7) * velocity.clamp(0.0, 1.0) / 100.0;
        self.keymap_tracked_note(midi, velocity) + coarse + fine + key + vel
    }

    pub fn sample_zone_index(
        &self,
        midi: i32,
        velocity: f32,
        voice40: i16,
        velocity_word: Option<i16>,
        note_word: Option<i16>,
    ) -> Option<usize> {
        let key = self.sample_selection_key(midi, velocity, voice40, velocity_word, note_word);
        let band = velocity_word
            .map(|w| (((w as u16) >> 12) & 7) as usize)
            .unwrap_or_else(|| midi_velocity_band(velocity) as usize);
        let idx = self.key_velocity_to_zone[band * 128 + key];
        if idx >= 0 && (idx as usize) < self.sample_zones.len() {
            Some(idx as usize)
        } else {
            None
        }
    }
}

pub fn build_envelope(json: &EnvelopeJson) -> Envelope {
    let mut env = Envelope::new();
    env.bipolar = json.bipolar;
    let loop_bits = json.r#loop & 0x07;
    env.loop_type = if matches!(loop_bits, 0 | 1 | 2 | 3 | 5 | 6 | 7) { loop_bits } else { 0 };
    env.num_loops = json.r#loop >> 3;
    for (i, seg) in json.segments.iter().enumerate().take(7) {
        let encoded_rate = if (0..=255).contains(&seg.rate) {
            Some(seg.rate as usize)
        } else {
            None
        };
        env.set_segment(i, seg.level, seg.time_s, encoded_rate);
    }
    env
}

fn qualify_user_amp(env: &mut Envelope, decoded: &EnvelopeJson, controls: &EnvelopeControls) {
    if controls.natural || controls.attack.encoded_adjust.is_none() || decoded.segments.len() != 7 {
        return;
    }
    if !decoded.segments.iter().all(|s| (0..=100).contains(&s.level) && (0..=255).contains(&s.rate)) {
        return;
    }
    let mut levels: [i32; 7] = core::array::from_fn(|i| decoded.segments[i].level);
    for idx in 1..=2 {
        if decoded.segments[idx].rate == 0 {
            levels[idx] = levels[idx - 1];
        }
    }
    if decoded.segments[4].rate == 0 {
        levels[4] = 100;
    }
    if decoded.segments[5].rate == 0 {
        levels[5] = levels[4];
    }
    let targets: [i16; 7] = core::array::from_fn(|i| OriginalUserAmplitudeTrajectory::TARGETS[levels[i] as usize]);
    env.original_user_targets = Some(targets);
}

fn qualify_auxiliary(env: &mut Envelope, decoded: &EnvelopeJson, controls: &EnvelopeControls) {
    if controls.attack.encoded_adjust.is_none() || decoded.segments.len() != 7 {
        return;
    }
    if !decoded.segments.iter().all(|s| (-100..=100).contains(&s.level) && (0..=255).contains(&s.rate)) {
        return;
    }
    let levels: [i32; 7] = core::array::from_fn(|i| decoded.segments[i].level);
    let times: [usize; 7] = core::array::from_fn(|i| decoded.segments[i].rate as usize);
    env.original_auxiliary = Some(OriginalAuxiliaryEnvelope::new(
        levels,
        times,
        env.loop_type,
        env.num_loops,
    ));
}

fn original_span(function_id: i32) -> Option<usize> {
    match function_id {
        60 | 63 | 247 | 1 | 48 | 49 | 75 | 15 | 16 | 17 | 70 | 18 | 76 | 41 | 42 | 44 | 24
        | 28 | 30 | 19 | 20 | 31 | 23 | 27 | 29 | 26 | 71 | 25 | 33 | 34 | 53 | 22 | 43 => Some(1),
        61 | 38 | 40 | 39 | 37 | 52 | 35 | 36 | 5 | 3 | 4 | 2 | 73 | 74 | 8 | 9 | 51 | 10 | 11
        | 64 | 57 => Some(2),
        62 | 69 | 68 | 72 | 66 | 67 => Some(3),
        55 | 56 | 14 | 12 | 50 | 54 | 13 => Some(4),
        _ => None,
    }
}

fn page_index(slot: &str) -> Option<usize> {
    match slot {
        "F1" => Some(0),
        "F2" => Some(1),
        "F3" => Some(2),
        "F4" => Some(3),
        _ => None,
    }
}

/// Compile a full program `PatchFile` (single or multi-layer) into a `PatchConfig`.
/// `load_ram_wav` is an optional callback that resolves `sample_file` -> raw WAV bytes.
pub fn configure_program(
    json: &PatchFile,
    arena: &mut SampleArena,
    load_ram_wav: &mut impl FnMut(&str) -> Option<Vec<u8>>,
) -> Option<PatchConfig> {
    if json.multi_layer == Some(true) {
        let layers = json.layers.as_ref()?;
        let mut compiled = Vec::new();
        for layer in layers {
            let mut merged = layer.clone();
            if merged.common.is_none() {
                merged.common = json.common.clone();
            }
            if merged.global_modulators.is_none() {
                merged.global_modulators = json.global_modulators.clone();
            }
            if merged.effect.is_none() {
                merged.effect = json.effect.clone();
            }
            if merged.program_header_raw.is_none() {
                merged.program_header_raw = json.program_header_raw.clone();
            }
            if let Some(cfg) = configure_single_layer(&merged, arena, load_ram_wav) {
                compiled.push(cfg);
            }
        }
        if compiled.is_empty() {
            return None;
        }
        let mut primary = compiled.remove(0);
        primary.name = json.name.clone();
        primary.auto_layers = compiled;
        return Some(primary);
    }
    configure_single_layer(json, arena, load_ram_wav)
}

pub fn configure_single_layer(
    json: &PatchFile,
    arena: &mut SampleArena,
    load_ram_wav: &mut impl FnMut(&str) -> Option<Vec<u8>>,
) -> Option<PatchConfig> {
    if json.multi_layer == Some(true) {
        return None;
    }
    let dsp_chain = json.dsp_chain.as_ref()?;
    let envelopes = json.envelopes.as_ref()?;
    let alg_num = json.algorithm.as_ref().map(|a| a.number).unwrap_or(1);

    let mut config = PatchConfig::default();
    config.name = json.name.clone();
    config.algorithm_number = alg_num;
    for slot in dsp_chain {
        if slot.function_id == 38 {
            if let Some(b0) = slot.blocks.first() {
                config.dual_amp_lower_kscale = b0.kscale;
                config.dual_amp_lower_vscale = b0.vscale;
            }
            if let Some(b1) = slot.blocks.get(1) {
                config.dual_amp_upper_kscale = b1.kscale;
                config.dual_amp_upper_vscale = b1.vscale;
            }
            if slot.blocks.len() >= 2 {
                let mut getters = Vec::new();
                for b in &slot.blocks[..2] {
                    if let Some(raw) = b.raw.as_ref() {
                        if raw.len() == 14 && raw.iter().all(|&v| (0..=255).contains(&v)) {
                            let arr: [u8; 14] = core::array::from_fn(|i| raw[i] as u8);
                            if let Some(g) = NaturalFirmwareAmpParameters::from_raw(&arr) {
                                getters.push(g);
                            }
                        }
                    }
                }
                if getters.len() == 2 {
                    config.dual_amp_getter_parameters = getters;
                }
            }
        } else if slot.function_id == 39 {
            if let Some(b0) = slot.blocks.first() {
                config.balance_amp_kscale = b0.kscale;
                config.balance_amp_vscale = b0.vscale;
            }
            if let Some(b1) = slot.blocks.get(1) {
                config.balance_amp_gain_kscale = b1.kscale;
                config.balance_amp_gain_vscale = b1.vscale;
            }
        }
    }
    config.original_local_control_graph = crate::algorithm::resolved_vast_algorithm_number(config.algorithm_number) == 1
        && config.slot_functions[0] == Some(12)
        && config.slot_functions[3] == Some(1)
        && config.calvin_raw.is_some()
        && config.envelope_controls.natural;
    config.effect = json.effect.clone();

    if let Some(raw) = json.calvin_raw.as_ref() {
        if raw.len() == 32 && raw.iter().all(|&b| (0..=255).contains(&b)) {
            let mut arr = [0u8; 32];
            for (i, &v) in raw.iter().enumerate() {
                arr[i] = v as u8;
            }
            config.calvin_raw = Some(arr);
        }
    }

    config.common = json.common.clone().unwrap_or_default();
    if config.common.globals {
        if let Some(gm) = json.global_modulators.as_ref() {
            config.global_modulators = Some(ProgramGlobalConfig::from_json(gm));
        }
    }
    if let Some(lc) = json.layer_controls.as_ref() {
        config.layer_controls = LayerControls::from_json(lc);
    }
    config.delay_seconds = json.delay_seconds.unwrap_or(0.0) as f32;
    if let Some(ec) = json.envelope_control.as_ref() {
        let mut ctrl = EnvelopeControls::default();
        ctrl.natural = ec.mode == "Natural";
        let map_rate = |r: &EnvelopeRateJson| EnvelopeRateControl {
            adjust: r.adjust,
            key_tracking: r.key_tracking,
            velocity_tracking: r.velocity_tracking,
            source: resolve_source_index(Some(&r.control)),
            depth: r.depth,
            ..Default::default()
        };
        ctrl.attack = map_rate(&ec.attack);
        ctrl.decay = map_rate(&ec.decay);
        ctrl.release = map_rate(&ec.release);
        if let Some(raw) = ec.raw.as_ref() {
            if raw.len() == 16 && raw.iter().all(|&b| (0..=255).contains(&b)) {
                let bytes: Vec<u8> = raw.iter().map(|&b| b as u8).collect();
                ctrl.apply_raw_bytes(&bytes);
            }
        }
        config.envelope_controls = ctrl;
    }

    config.lo_vel = json.lo_vel.unwrap_or(0);
    config.hi_vel = json.hi_vel.unwrap_or(7);
    if let Some(vt) = json.velocity_triggers.as_ref() {
        config.vtrig1_level = vt.level1;
        config.vtrig1_reversed = vt.reversed1;
        config.vtrig2_level = vt.level2;
        config.vtrig2_reversed = vt.reversed2;
    }
    config.lo_key = json.lo_key.unwrap_or(0);
    config.hi_key = json.hi_key.unwrap_or(127);
    config.transpose_semitones = json.transpose.unwrap_or(0);
    config.timbre_shift_semitones = json.timbre_shift.unwrap_or(0);
    config.keymap_lookup = json.keymap_lookup;
    config.alternate_start_control = resolve_source_index(json.alt_switch.as_deref());
    config.alternate_start_continuous = json.alternate_method.as_deref() == Some("continuous");

    if let Some(kp) = json.keymap_pitch.as_ref() {
        config.keymap_kscale = kp.kscale;
        config.keymap_fine_cents = kp.fine.unwrap_or(0);
        config.keymap_vscale = kp.vscale;
        config.keymap_control = resolve_source_index(kp.control.as_deref());
        config.keymap_control_range = depth_byte_to_real(kp.range, 7);
    }

    if let Some(pitch) = json.pitch.as_ref() {
        config.pitch_coarse = pitch.coarse;
        config.pitch_fine = pitch.fine;
        config.pitch_fine_hz = pitch.fine_hz.unwrap_or(0.0);
        config.pitch_kscale = pitch.kscale;
        config.pitch_vscale = pitch.vscale;
        if let Some(kp) = json.keymap_pitch.as_ref() {
            config.canonical_natural_pitch = kp.fine.unwrap_or(0) == 0
                && kp.kscale == 43
                && kp.vscale == 0
                && kp.range == 0
                && pitch.coarse == 0
                && pitch.fine == 0
                && pitch.fine_hz.unwrap_or(0.0) == 0.0
                && pitch.kscale == 0
                && pitch.vscale == 0
                && pitch.range == 0
                && pitch.min_depth.unwrap_or(0) == 0
                && pitch.max_depth.unwrap_or(0) == 0
                && config.transpose_semitones == 0
                && config.timbre_shift_semitones == 0
                && !config.common.portamento;
        }
        let src1 = resolve_source_index(pitch.control.as_deref());
        let src2 = resolve_source_index(pitch.source2.as_deref());
        let dpt = resolve_source_index(pitch.depth_ctrl.as_deref());
        let min_raw = pitch.min_depth.unwrap_or(0);
        let max_raw = pitch.max_depth.unwrap_or(0);
        let has1 = src1 != CtlSrc::OFF && pitch.range != 0;
        let has2 = src2 != CtlSrc::OFF && (min_raw != 0 || max_raw != 0);
        if has1 || has2 {
            config.block_mods.push(BlockMod {
                target: ModTarget::SourcePitchCents,
                owner_page: 0,
                block_type: 7,
                src1_idx: src1,
                range_real: if has1 { depth_byte_to_real(pitch.range, 7) } else { 0.0 },
                src2_idx: src2,
                dpt_ctl_idx: dpt,
                min_depth_real: depth_byte_to_real(min_raw, 7),
                max_depth_real: depth_byte_to_real(max_raw, 7),
                base_value: 0.0,
            });
        }
    }

    config.sample_skipping = json.sample_skipping.unwrap_or(0);
    config.program_header_raw = json.program_header_raw.clone();
    config.global_effect = global_effect_config_from_json(json.effect.as_ref());
    if let Some(ref raw) = json.program_header_raw {
        config.program_effect_controls = ProgramEffectControls::from_program_header_raw(raw);
    }
    config.playback_mode = match json.playback_mode.as_deref() {
        Some("noise") => PlaybackMode::Noise,
        Some("reverse") => PlaybackMode::Reverse,
        Some("bidirect") => PlaybackMode::Bidirect,
        _ => PlaybackMode::Normal,
    };

    // Qualify Hobbes owners & AMP recipes directly from the 4 raw 14-byte pages.
    if (1..=31).contains(&alg_num) {
        let mut pages: [Option<[u8; 14]>; 4] = [None; 4];
        let mut duplicate = false;
        for slot in dsp_chain {
            let Some(start) = page_index(&slot.slot) else { continue };
            for (offset, block) in slot.blocks.iter().enumerate() {
                if start + offset >= 4 {
                    continue;
                }
                if let Some(pad) = block.pad {
                    config.page_pads[start + offset] = pad;
                }
                if let Some(raw) = block.raw.as_ref() {
                    if raw.len() == 14 && raw.iter().all(|&b| (0..=255).contains(&b)) {
                        let mut arr = [0u8; 14];
                        for (i, &v) in raw.iter().enumerate() {
                            arr[i] = v as u8;
                        }
                        if pages[start + offset].is_some() {
                            duplicate = true;
                        }
                        pages[start + offset] = Some(arr);
                        // Also extract pad bits from byte 10 if block.pad was absent
                        if block.pad.is_none() {
                            config.page_pads[start + offset] = (arr[10] & 3) as i32;
                        }
                    }
                }
            }
        }

        if !duplicate {
            let mut sorted_slots: Vec<&DspSlotJson> = dsp_chain.iter().collect();
            sorted_slots.sort_by_key(|s| page_index(&s.slot).unwrap_or(9));

            for slot in &sorted_slots {
                let Some(page) = page_index(&slot.slot) else { continue };
                let Some(block) = pages[page] else { continue };
                if matches!(slot.function_id, 15 | 16 | 17 | 70) {
                    if let Some(node) = OriginalOwnerCommandParameters::new(slot.function_id, page, &[block]) {
                        config.original_one_pole_parameters.push(node);
                    }
                } else if matches!(slot.function_id, 20 | 31) {
                    if let Some(node) = OriginalOwnerCommandParameters::new(slot.function_id, page, &[block]) {
                        config.original_dist_wrap_parameters.push(node);
                    }
                } else if slot.function_id == 22 {
                    if let Some(node) = OriginalOwnerCommandParameters::new(22, page, &[block]) {
                        config.original_pwm_parameters.push(node);
                    }
                } else if HobbesWaveKind::from_function_id(slot.function_id).is_some() {
                    if let Some(node) = OriginalOwnerCommandParameters::new(slot.function_id, page, &[block]) {
                        config.original_oscillator_parameters.push(node);
                    }
                } else if GainMixKind::from_function_id(slot.function_id).is_some() && page <= 2 {
                    if let Some(node) = OriginalOwnerCommandParameters::new(slot.function_id, page, &[block]) {
                        config.original_gain_mix_parameters.push(node);
                    }
                }
            }

            // Walk executed consumption spans
            let mut cursor = 0usize;
            let mut compiler_class: Option<i32> = None;
            let mut terminal_class: Option<i32> = None;
            while cursor < 4 {
                let slot_name = ["F1", "F2", "F3", "F4"][cursor];
                let Some(slot) = dsp_chain.iter().find(|s| s.slot == slot_name) else { break };
                let Some(span) = original_span(slot.function_id) else { break };
                if cursor + span > 4 {
                    break;
                }
                if cursor == 0 && matches!(slot.function_id, 2 | 3 | 4 | 5 | 51 | 8 | 9 | 10 | 11) {
                    if let (Some(p0), Some(p1)) = (pages[0], pages[1]) {
                        config.original_lowpass2_parameters =
                            OriginalOwnerCommandParameters::new(slot.function_id, 0, &[p0, p1]);
                    }
                }
                if cursor == 1 && matches!(slot.function_id, 8 | 9 | 10 | 11) {
                    if let (Some(p1), Some(p2)) = (pages[1], pages[2]) {
                        config.original_shelf_f2_parameters =
                            OriginalOwnerCommandParameters::new(slot.function_id, 1, &[p1, p2]);
                    }
                }
                if cursor == 0 && slot.function_id == 69 {
                    if let (Some(p0), Some(p1), Some(p2)) = (pages[0], pages[1], pages[2]) {
                        config.original_lowpass_shape_mod69_parameters =
                            OriginalOwnerCommandParameters::new(69, 0, &[p0, p1, p2]);
                    }
                }
                if cursor == 0 && slot.function_id == 64 {
                    if let (Some(p0), Some(p1)) = (pages[0], pages[1]) {
                        config.original_two_param_parameters =
                            OriginalOwnerCommandParameters::new(64, 0, &[p0, p1]);
                    }
                }
                if slot.function_id == 19 {
                    if let Some(blk) = pages[cursor] {
                        if let Some(sh) = OriginalOwnerCommandParameters::new(19, cursor, &[blk]) {
                            config.original_shaper_parameters.push(sh);
                        }
                    }
                }
                if cursor + span == 4 {
                    if !duplicate {
                        let mut assembled = Vec::with_capacity(span);
                        for p in cursor..4 {
                            if let Some(blk) = pages[p] {
                                assembled.push(blk);
                            }
                        }
                        if assembled.len() == span {
                            if let Some(cand) = OriginalOwnerCommandParameters::new(slot.function_id, cursor, &assembled) {
                                config.original_owner_command_parameters = Some(cand);
                            }
                        }
                    }
                    if cursor == 2 && matches!(slot.function_id, 38 | 39) {
                        terminal_class = Some(slot.function_id);
                    } else if cursor == 2 && matches!(slot.function_id, 35 | 36 | 37 | 52) {
                        compiler_class = Some(1);
                    } else if span == 1 && NaturalFirmwareAmpParameters::accepts_compiler_class(slot.function_id) {
                        compiler_class = Some(slot.function_id);
                    } else if cursor == 0 && matches!(slot.function_id, 12 | 13 | 14) {
                        compiler_class = Some(49);
                    }
                    break;
                }
                cursor += span;
            }
            let f4_slot = dsp_chain.iter().find(|s| s.slot == "F4");
            if compiler_class.is_none() && config.calvin_raw.is_some() {
                if let Some(f4) = f4_slot {
                    if NaturalFirmwareAmpParameters::accepts_compiler_class(f4.function_id) {
                        compiler_class = Some(f4.function_id);
                    }
                }
            }
            if !duplicate && pages.iter().all(|p| p.is_some()) {
                if let (Some(tc), Some(p2), Some(p3)) = (terminal_class, pages[2], pages[3]) {
                    config.original_terminal_amp_parameters = OriginalTerminalAmpParameters::new(tc, &p2, &p3);
                }
            }
            if let Some(cc) = compiler_class {
                if let Some(raw) = f4_slot.and_then(|f4| f4.blocks.first()).and_then(|b| b.raw.as_ref()) {
                    if raw.len() == 14 && raw.iter().all(|&v| (0..=255).contains(&v)) {
                        let arr: [u8; 14] = core::array::from_fn(|i| raw[i] as u8);
                        config.original_amp_parameters = NaturalFirmwareAmpParameters::from_raw(&arr);
                        config.original_amp_compiler_class = Some(cc);
                    }
                }
            }
        }
    }
    if config.original_amp_parameters.is_none() && config.calvin_raw.is_some() {
        if let Some(f4) = dsp_chain.iter().find(|s| s.slot == "F4") {
            if NaturalFirmwareAmpParameters::accepts_compiler_class(f4.function_id) {
                if let Some(raw) = f4.blocks.first().and_then(|b| b.raw.as_ref()) {
                    if raw.len() == 14 && raw.iter().all(|&v| (0..=255).contains(&v)) {
                        let arr: [u8; 14] = core::array::from_fn(|i| raw[i] as u8);
                        config.original_amp_parameters = NaturalFirmwareAmpParameters::from_raw(&arr);
                        config.original_amp_compiler_class = Some(f4.function_id);
                    }
                }
            }
        }
    }

    // Slot types for plain terminal AMP / mixers / passthrough
    for slot in dsp_chain {
        let Some(p) = page_index(&slot.slot) else { continue };
        config.slot_functions[p] = Some(slot.function_id);
        match slot.function_id {
            1 => {
                config.slot_types[p] = SlotType::Amp;
                if let Some(b) = slot.blocks.first() {
                    config.amp_coarse_db = decode_signed_byte(b.coarse) as f32;
                    config.amp_kscale = b.kscale;
                    config.amp_vscale = b.vscale;
                }
            }
            49 => {
                config.slot_types[p] = SlotType::Mixer;
                if let Some(b) = slot.blocks.first() {
                    config.amp_coarse_db = decode_signed_byte(b.coarse) as f32;
                    config.amp_kscale = b.kscale;
                    config.amp_vscale = b.vscale;
                }
            }
            48 => {
                config.slot_types[p] = SlotType::MultiplyAmp;
                if let Some(b) = slot.blocks.first() {
                    config.amp_coarse_db = decode_signed_byte(b.coarse) as f32;
                    config.amp_kscale = b.kscale;
                    config.amp_vscale = b.vscale;
                }
            }
            75 => {
                config.slot_types[p] = SlotType::ShaperAmp;
                if let Some(b) = slot.blocks.first() {
                    config.amp_coarse_db = decode_signed_byte(b.coarse) as f32;
                    config.amp_kscale = b.kscale;
                    config.amp_vscale = b.vscale;
                }
            }
            38 => {
                config.has_dual_amp = true;
                config.slot_types[p] = SlotType::DualAmp;
                if p + 1 < 4 {
                    config.slot_types[p + 1] = SlotType::Inactive;
                }
                if let Some(b0) = slot.blocks.first() {
                    config.dual_amp_lower_db = decode_signed_byte(b0.coarse) as f32;
                    config.dual_amp_lower_kscale = b0.kscale;
                    config.dual_amp_lower_vscale = b0.vscale;
                    config.dual_amp_lower_pad = b0.pad.unwrap_or(config.page_pads[p]);
                    config.dual_amp_upper_pad = config.dual_amp_lower_pad;
                }
                if let Some(b1) = slot.blocks.get(1) {
                    config.dual_amp_upper_db = decode_signed_byte(b1.coarse) as f32;
                    config.dual_amp_upper_kscale = b1.kscale;
                    config.dual_amp_upper_vscale = b1.vscale;
                }
            }
            39 => {
                config.has_balance_amp = true;
                config.slot_types[p] = SlotType::BalanceAmp;
                if p + 1 < 4 {
                    config.slot_types[p + 1] = SlotType::Inactive;
                }
                if let Some(b0) = slot.blocks.first() {
                    config.balance_amp_position = decode_signed_byte(b0.coarse) as f32;
                    config.balance_amp_kscale = b0.kscale;
                    config.balance_amp_vscale = b0.vscale;
                    config.balance_amp_pad = b0.pad.unwrap_or(config.page_pads[p]);
                }
                if let Some(b1) = slot.blocks.get(1) {
                    config.balance_amp_gain_db = decode_signed_byte(b1.coarse) as f32;
                    config.balance_amp_gain_kscale = b1.kscale;
                    config.balance_amp_gain_vscale = b1.vscale;
                }
            }
            40 => {
                config.has_panner = true;
                config.slot_types[p] = SlotType::Panner;
                if let Some(b0) = slot.blocks.first() {
                    config.panner_position = decode_signed_byte(b0.coarse) as f32;
                }
            }
            60 | 61 | 62 | 63 => {
                config.slot_types[p] = SlotType::Passthrough;
            }
            _ => {
                config.slot_types[p] = SlotType::Passthrough;
            }
        }
    }

    // Envelopes
    if let Some(ae) = envelopes.ampenv.as_ref() {
        config.amp_envelope = build_envelope(ae);
        qualify_user_amp(&mut config.amp_envelope, ae, &config.envelope_controls);
    }
    if let Some(e2) = envelopes.env2.as_ref() {
        config.env2_envelope = build_envelope(e2);
        qualify_auxiliary(&mut config.env2_envelope, e2, &config.envelope_controls);
    }
    if let Some(e3) = envelopes.env3.as_ref() {
        config.filter_envelope = build_envelope(e3);
        qualify_auxiliary(&mut config.filter_envelope, e3, &config.envelope_controls);
    }

    // LFOs
    if let Some(lfos) = json.lfos.as_ref() {
        for l in lfos {
            let cfg = LfoConfig {
                active: l.active && l.shape != "None",
                shape_raw: lfo_shape_to_raw(&l.shape),
                min_rate: l.min_rate,
                max_rate: l.max_rate,
                phase: l.phase,
                rate_control: resolve_source_index(l.rate_ctrl.as_deref()),
            };
            if l.name == "lfo1" {
                config.lfo1 = cfg;
            } else if l.name == "lfo2" {
                config.lfo2 = cfg;
            }
        }
    }

    // ASRs
    if let Some(asrs) = json.asrs.as_ref() {
        for a in asrs {
            let mode = match a.mode.as_str() {
                "Hold" => AsrMode::Hold,
                "Repeat" => AsrMode::Repeat,
                _ => AsrMode::Normal,
            };
            let encoded = if (0..=240).contains(&a.delay_rate)
                && (0..=240).contains(&a.attack_rate)
                && (0..=240).contains(&a.release_rate)
            {
                Some((a.delay_rate, a.attack_rate, a.release_rate))
            } else {
                None
            };
            let cfg = AsrConfig {
                active: a.active,
                trigger_source: resolve_source_index(a.trigger.as_deref()),
                mode,
                delay_seconds: a.delay_s,
                attack_seconds: a.attack_s,
                release_seconds: a.release_s,
                encoded_times: encoded.map(|(a, b, c)| (a as usize, b as usize, c as usize)),
            };
            if a.name == "asr1" {
                config.asr1 = cfg;
            } else if a.name == "asr2" {
                config.asr2 = cfg;
            }
        }
    }

    // FUNs
    if let Some(funs) = json.fun_generators.as_ref() {
        for f in funs {
            let idx = match f.name.as_str() {
                "fun1" => 0,
                "fun2" => 1,
                "fun3" => 2,
                "fun4" => 3,
                _ => continue,
            };
            config.funs[idx] = FunConfig {
                op: f.operation_byte(),
                arg_a: f.source_a(),
                arg_b: f.source_b(),
                active: f.active,
            };
        }
    }

    // Output
    if let Some(out) = json.output.as_ref() {
        config.has_output_assignment = true;
        config.output_lower_pair = out.lower.pair.clamp(0, 3) as usize;
        config.output_upper_pair = out.upper.pair.clamp(0, 3) as usize;
        config.output_lower_gain = OriginalOutputPan::output_gain(out.lower.gain_db);
        config.output_upper_gain = OriginalOutputPan::output_gain(out.upper.gain_db);
        config.output_lower_pan = (out.lower.pan as f32) / 7.0;
        config.output_upper_pan = (out.upper.pan as f32) / 7.0;
        config.output_lower_mode = out.lower.mode.clone();
        config.output_upper_mode = out.upper.mode.clone();
    }

    // Sample zones
    if let Some(zones) = json.sample_zones.as_ref() {
        config.expects_sample_source = !zones.is_empty();
        for zj in zones {
            if zj.intentional_silence == Some(true) || (zj.sample_id == 0 && zj.rom_word_start.is_none() && zj.sample_file.is_none()) {
                continue;
            }
            let mut handle = None;
            let mut count = 0usize;
            if let (Some(ws), Some(we)) = (zj.rom_word_start, zj.rom_word_end) {
                if ws >= 0 && we >= ws {
                    if let Some(h) = arena.register_rom_range(ws as usize, we as usize) {
                        count = arena.len_of(h);
                        handle = Some(h);
                    }
                }
            } else if let Some(sf) = zj.sample_file.as_deref() {
                let keyed = format!("{}:{sf}", zj.sample_id);
                if let Some(wav_bytes) = load_ram_wav(&keyed).or_else(|| load_ram_wav(sf)) {
                    if let Some(h) = arena.register_wav_bytes(&wav_bytes) {
                        count = arena.len_of(h);
                        handle = Some(h);
                    }
                }
            }
            if handle.is_none() && zj.soundfile_flags != Some(SampleZone::USER_NOISE_SOURCE) {
                continue;
            }
            let zone_idx = config.sample_zones.len() as i32;
            let lo_key = zj.lo_key.clamp(0, 127);
            let hi_key = zj.hi_key.clamp(0, 127);
            let lo_vel = zj.lo_vel.unwrap_or(0).clamp(0, 7);
            let hi_vel = zj.hi_vel.unwrap_or(7).clamp(0, 7);
            let zone = SampleZone {
                lo_key,
                hi_key,
                lo_vel,
                hi_vel,
                root_key: zj.root_key,
                tuning_cents: zj.tuning,
                soundfile_root_key: zj.soundfile_root_key,
                soundfile_max_pitch: zj.soundfile_max_pitch,
                soundfile_period: zj.soundfile_period,
                soundfile_header_index: zj.soundfile_header_index,
                soundfile_flags: zj.soundfile_flags,
                keymap_tuning_cents: zj.keymap_tuning,
                keymap_volume_raw: zj.keymap_volume_raw,
                soundfile_volume_raw: zj.soundfile_volume_raw,
                soundfile_alt_volume_raw: zj.soundfile_alt_volume_raw,
                volume_db: zj.volume,
                handle,
                sample_count: count,
                loop_start: zj.loop_start.unwrap_or(-1),
                sample_start_offset: zj.sample_start_offset.unwrap_or(0),
                sample_end_offset: zj.sample_end_offset,
                alternate_start_offset: zj.alt_sample_start_offset,
                alternate_end_offset: zj.alt_sample_end_offset,
                alternate_sense_reversed: zj.alt_sense_reversed.unwrap_or(false),
                sample_rate: zj.sample_rate.unwrap_or(44_100) as f32,
                natural_envelope: zj.natural_envelope.clone(),
                alternate_natural_envelope: zj.alternate_natural_envelope.clone(),
            };
            config.sample_zones.push(zone);
            for band in lo_vel..=hi_vel {
                for key in lo_key..=hi_key {
                    config.key_velocity_to_zone[(band as usize) * 128 + (key as usize)] = zone_idx;
                }
            }
        }
    }

    // Emit BlockMod entries for non-Hobbes DSP slots (especially 38 AMP U/L, 39 BAL/AMP, 40 PANNER,
    // and plain AMP/mixer slots not owned by Hobbes owners).
    let has_hobbes_f4 = config
        .original_owner_command_parameters
        .as_ref()
        .map(|p| p.owns_f4())
        .unwrap_or(false);
    for slot in dsp_chain {
        let Some(start_page) = page_index(&slot.slot) else { continue };
        let fid = slot.function_id;
        for (block_idx, block) in slot.blocks.iter().enumerate() {
            let btype = match block.r#type.as_str() {
                "Amp" | "AMP" => 1,
                "Pan" | "PAN" | "Pos" | "POS" | "Bal" | "BAL" => 2,
                _ => continue,
            };
            let target = if btype == 1 {
                if fid == 38 {
                    if block_idx == 0 {
                        ModTarget::DualAmpLowerGainDB
                    } else {
                        ModTarget::DualAmpUpperGainDB
                    }
                } else if fid == 39 && block_idx == 1 {
                    if config
                        .original_owner_command_parameters
                        .as_ref()
                        .map(|p| p.family == crate::owner_command::OwnerFamily::Balance39)
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    ModTarget::BalanceAmpGainDB
                } else if matches!(fid, 1 | 48 | 49 | 75) && start_page + block_idx == 3 {
                    if has_hobbes_f4 || config.original_amp_parameters.is_some() {
                        continue;
                    }
                    ModTarget::AmpGainDB
                } else {
                    continue;
                }
            } else if btype == 2 {
                if fid == 39 && block_idx == 0 {
                    if config
                        .original_owner_command_parameters
                        .as_ref()
                        .map(|p| p.family == crate::owner_command::OwnerFamily::Balance39)
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    ModTarget::BalanceAmpPosition
                } else if fid == 40 && block_idx == 0 {
                    if config
                        .original_owner_command_parameters
                        .as_ref()
                        .map(|p| p.family == crate::owner_command::OwnerFamily::Panner40)
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    ModTarget::PannerPosition
                } else {
                    continue;
                }
            } else {
                continue;
            };
            let src1 = resolve_source_index(block.control.as_deref());
            let src2 = resolve_source_index(block.source2.as_deref());
            let dpt = resolve_source_index(block.depth_ctrl.as_deref());
            let has1 = src1 != CtlSrc::OFF && block.range != 0;
            let min_raw = block.min_depth.unwrap_or(0);
            let max_raw = block.max_depth.unwrap_or(0);
            let has2 = src2 != CtlSrc::OFF && (min_raw != 0 || max_raw != 0);
            if !has1 && !has2 {
                continue;
            }
            let base_value = decode_signed_byte(block.coarse) as f32;
            config.block_mods.push(BlockMod {
                target,
                owner_page: start_page + block_idx + 1,
                block_type: btype,
                src1_idx: src1,
                range_real: if has1 { depth_byte_to_real(block.range, btype) } else { 0.0 },
                src2_idx: src2,
                dpt_ctl_idx: dpt,
                min_depth_real: depth_byte_to_real(min_raw, btype),
                max_depth_real: depth_byte_to_real(max_raw, btype),
                base_value,
            });
        }
    }

    // Stereo companion
    if json.stereo == Some(true) {
        let mut sec_json = json.clone();
        sec_json.stereo = Some(false);
        sec_json.sample_zones = json.stereo_sample_zones.clone();
        sec_json.keymap_lookup = json.stereo_keymap_lookup;
        if let Some(mut secondary) = configure_single_layer(&sec_json, arena, load_ram_wav) {
            if let Some(out) = json.output.as_ref() {
                secondary.output_upper_pan = (out.upper.pan2 as f32) / 7.0;
                secondary.output_lower_pan = (out.lower.pan2 as f32) / 7.0;
            }
            secondary.expects_sample_source = true;
            config.stereo_companion = vec![secondary];
        }
    }

    Some(config)
}
