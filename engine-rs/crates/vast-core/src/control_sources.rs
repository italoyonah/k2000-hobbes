//! K2000 control sources, source name resolution, FUN/LFO/DSP metadata tables,
//! and performance/layer controls (`Voice.swift`, `PatchLoader.swift`, `PerformanceControls.swift`,
//! `ProgramGlobals.swift`).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::asr::{AsrConfig, AsrMode};
use crate::fun::{FunConstants, FunFunctions, FunWordState};
use crate::lfo::LfoConfig;
use crate::owner_command::{CENT_VALUES, PITCH_KEY_TRACK, VEL_TRACK, WIDTH_VEL};
use crate::receive_maps::ReceiveMap;

pub struct CtlSrc;

impl CtlSrc {
    pub const OFF: usize = 0;
    pub const MOD_WHEEL: usize = 1;
    pub const PORT_TIM: usize = 5;
    pub const DATA: usize = 6;
    pub const VOLUME: usize = 7;
    pub const BALANCE: usize = 8;
    pub const PAN: usize = 10;
    pub const EXPRESS: usize = 11;
    pub const MIDI14: usize = 14;
    pub const CHAN_STATE: usize = 32;
    pub const M_PRESS: usize = 33;
    pub const BM_PRES: usize = 34;
    pub const P_WHEEL: usize = 35;
    pub const BI_MWL: usize = 36;
    pub const ABS_PWL: usize = 37;
    pub const G_ASR2: usize = 38;
    pub const G_FUN2: usize = 39;
    pub const G_LFO2: usize = 40;
    pub const G_LFO2_PHASE: usize = 41;
    pub const G_FUN4: usize = 42;
    pub const VOL_CTL: usize = 43;
    pub const BAL_CTL: usize = 44;
    pub const PAN_CTL: usize = 45;
    pub const CHAN_CNT: usize = 46;
    pub const A_CLK4: usize = 47;
    pub const NEG_A_CLK4: usize = 48;
    pub const B_CLK4: usize = 49;
    pub const NEG_B_CLK4: usize = 50;
    pub const A_CLK2: usize = 51;
    pub const NEG_A_CLK2: usize = 52;
    pub const B_CLK2: usize = 53;
    pub const NEG_B_CLK2: usize = 54;
    pub const SYNC_ST: usize = 55;
    pub const A_CLOCK: usize = 56;
    pub const NEG_A_CLK: usize = 57;
    pub const B_CLOCK: usize = 58;
    pub const NEG_B_CLK: usize = 59;
    pub const G_PHASE1: usize = 60;
    pub const G_PHASE2: usize = 61;
    pub const G_RAND1: usize = 62;
    pub const G_RAND2: usize = 63;
    pub const SUSTAIN: usize = 64;
    pub const PORT_SW: usize = 65;
    pub const SOST_PD: usize = 66;
    pub const SOFT_PD: usize = 67;
    pub const LEGATO_SW: usize = 68;
    pub const FREZ_PD: usize = 69;
    pub const MIDI70: usize = 70;
    pub const CC_LEGATO_SW: usize = 75;
    pub const NOTE_ST: usize = 96;
    pub const KEY_STATE: usize = 97;
    pub const KEY_NUM: usize = 98;
    pub const B_KEY_NUM: usize = 99;
    pub const ATT_VEL: usize = 100;
    pub const INV_ATT_VEL: usize = 101;
    pub const P_PRESS: usize = 102;
    pub const BP_PRESS: usize = 103;
    pub const REL_VEL: usize = 104;
    pub const BI_ATT_VEL: usize = 105;
    pub const VTRIG1: usize = 106;
    pub const VTRIG2: usize = 107;
    pub const RAND_V1: usize = 108;
    pub const RAND_V2: usize = 109;
    pub const ASR1: usize = 110;
    pub const ASR2: usize = 111;
    pub const FUN1: usize = 112;
    pub const FUN2: usize = 113;
    pub const LFO1: usize = 114;
    pub const LFO1_PHASE: usize = 115;
    pub const LFO2: usize = 116;
    pub const LFO2_PHASE: usize = 117;
    pub const FUN3: usize = 118;
    pub const FUN4: usize = 119;
    pub const AMP_ENV: usize = 120;
    pub const ENV2: usize = 121;
    pub const ENV3: usize = 122;
    pub const LOOP_ST: usize = 123;
    pub const PB_RATE: usize = 124;
    pub const ATTACK_ST: usize = 125;
    pub const RELEASE_ST: usize = 126;
    pub const ON: usize = 127;
    pub const NEG_ON: usize = 128;
    pub const G_KEY_NUM: usize = 129;
    pub const G_ATT_VEL: usize = 130;
    pub const G_LOW_KEY: usize = 131;
    pub const G_HI_KEY: usize = 132;
    pub const COUNT: usize = 256;
}

#[inline]
pub fn fun_constant_value(index: usize) -> f32 {
    FunConstants::value(index as i32).unwrap_or(0.0)
}

#[derive(Debug, Clone)]
pub struct ControlSources {
    pub values: [f32; CtlSrc::COUNT],
}

impl Default for ControlSources {
    fn default() -> Self {
        let mut s = Self {
            values: [0.0; CtlSrc::COUNT],
        };
        s.reset();
        s
    }
}

impl ControlSources {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.values.fill(0.0);
        self.values[7] = 1.0;
        self.values[11] = 1.0;
        self.values[34] = 0.0;
        self.values[36] = -1.0;
        self.values[103] = 0.0;
        self.values[10] = 64.0 / 127.0;
        self.values[CtlSrc::ON] = 1.0;
        self.values[CtlSrc::NEG_ON] = FunConstants::value(CtlSrc::NEG_ON as i32).unwrap_or(-1.0);
        for i in 133..=255 {
            self.values[i] = fun_constant_value(i);
        }
    }
}

pub const PRIMARY_SOURCE_NAMES: [&str; 133] = [
    "Off", "ModWheel", "Breath", "Midi03", "Foot",
    "PortTim", "Data", "Volume", "Balance", "Midi09",
    "Pan", "Express", "Midi12", "Midi13", "Midi14",
    "Midi15", "Ctl A", "Ctl B", "Ctl C", "Ctl D",
    "Midi20", "Midi21", "Midi22", "Midi23", "Midi24",
    "Midi25", "Midi26", "Midi27", "Midi28", "Midi29",
    "Midi30", "Midi31", "Chan St", "MPress", "BMPres",
    "PWHeel", "Bi-Mwl", "AbsPwl", "ASR2", "FUN2",
    "LFO2", "LFO2ph", "FUN4", "Vol Ctl", "Bal Ctl",
    "Pan Ctl", "ChanCnt", "A Clk4", "~AClk4", "B Clk4",
    "~BClk4", "A Clk2", "~AClk2", "B Clk2", "~BClk2",
    "Tempo", "AClock", "~A Clk", "BClock", "~B Clk",
    "GPhas1", "GPhas2", "GRand1", "GRand2", "Sustain",
    "PortSw", "SostPd", "SoftPd", "LegatoSW", "FrezPd",
    "Midi70", "Midi71", "Midi72", "Midi73", "Midi74",
    "Midi75", "Midi76", "Midi77", "Midi78", "Midi79",
    "Ctl E", "Ctl F", "Ctl G", "Ctl H", "Midi84",
    "Midi85", "Midi86", "Midi87", "Midi88", "Midi89",
    "Midi90", "FX Depth", "Midi92", "Midi93", "Midi94",
    "Midi95", "Note St", "Key St", "KeyNum", "BKeyNum",
    "AttVel", "InvAVel", "PPress", "BPPress", "RelVel",
    "Bi-AVel", "Vtrig1", "Vtrig2", "RandV1", "RandV2",
    "ASR1", "ASR2", "FUN1", "FUN2", "LFO1",
    "LFO1ph", "LFO2", "LFO2ph", "FUN3", "FUN4",
    "AMPENV", "ENV2", "ENV3", "Loop St", "PB Rate",
    "Atk Stat", "Rel Stat", "On", "-On", "GKeyNum",
    "GAttVel", "GLowKey", "GHiKey",
];

fn source_name_map() -> &'static HashMap<String, usize> {
    static MAP: OnceLock<HashMap<String, usize>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::with_capacity(320);
        for (i, &name) in PRIMARY_SOURCE_NAMES.iter().enumerate() {
            m.insert(name.to_string(), i);
        }
        let aliases: [(&str, usize); 18] = [
            ("GASR2", 38), ("G-ASR2", 38),
            ("GFUN2", 39), ("G-FUN2", 39),
            ("GLFO2", 40), ("G-LFO2", 40),
            ("GLFO2ph", 41), ("G-LFO2ph", 41),
            ("GFUN4", 42), ("G-FUN4", 42),
            ("VolCtl", 43), ("BalCtl", 44), ("PanCtl", 45),
            ("Sync St", 55), ("SyncSt", 55),
            ("A Clock", 56), ("~A Clock", 57),
            ("B Clock", 58),
        ];
        for (k, v) in aliases {
            m.insert(k.to_string(), v);
        }
        m.insert("~B Clock".to_string(), 59);
        m.insert("G Phase 1".to_string(), 60);
        m.insert("G Phase 2".to_string(), 61);
        m.insert("LegatoSw".to_string(), 75);
        m.insert("GLoKey".to_string(), 131);
        m.insert("PolyPr".to_string(), 102);
        for i in 133..=251 {
            if i == 192 {
                continue;
            }
            m.insert(format!("{:.2}", fun_constant_value(i)), i);
        }
        m
    })
}

pub fn resolve_source_index(name: Option<&str>) -> usize {
    let Some(name) = name else {
        return CtlSrc::OFF;
    };
    if let Some(&idx) = source_name_map().get(name) {
        return idx;
    }
    if let Some(rest) = name.strip_prefix('?') {
        if let Ok(num) = rest.parse::<usize>() {
            if num < CtlSrc::COUNT {
                return num;
            }
        }
    }
    CtlSrc::OFF
}

pub fn control_source_name(index: usize) -> String {
    if index < PRIMARY_SOURCE_NAMES.len() {
        let primary = PRIMARY_SOURCE_NAMES[index];
        if source_name_map().get(primary).copied() == Some(index) {
            return primary.to_string();
        }
    }
    match index {
        38 => "GASR2".to_string(),
        39 => "GFUN2".to_string(),
        40 => "GLFO2".to_string(),
        41 => "GLFO2ph".to_string(),
        42 => "GFUN4".to_string(),
        _ => {
            if (133..=251).contains(&index) && index != 192 {
                format!("{:.2}", fun_constant_value(index))
            } else {
                format!("?{index}")
            }
        }
    }
}

pub fn fun_op_name_to_byte(name: &str) -> Option<i32> {
    Some(match name {
        "None" => 0, "a+b" => 1, "a-b" => 2, "(a+b)/2" => 3, "a/2+b" => 4,
        "a/4+b/2" => 5, "(a+2b)/3" => 6, "a*b" => 9, "-a*b" => 10,
        "a*10^b" => 13, "|a+b|" => 16, "|a-b|" => 17, "min(a,b)" => 18,
        "max(a,b)" => 19, "Quantize B to A" => 20, "lowpass(f=a,b)" => 22,
        "hipass(f=a,b)" => 23, "b/(1-a)" => 25, "a(b-y)" => 27,
        "(a+b)^2" => 29, "sin(a+b)" => 31, "cos(a+b)" => 32,
        "tri(a+b)" => 33, "warp1(a,b)" => 35, "warp2(a,b)" => 36,
        "warp3(a,b)" => 37, "warp4(a,b)" => 38, "warp8(a,b)" => 39,
        "a AND b" => 41, "a OR b" => 42, "b>a" => 43,
        "ramp(f=a+b)" => 47, "ramp(f=a-b)" => 48, "ramp(f=(a+b)/2)" => 49,
        "ramp(f=a*b)" => 50, "ramp(f=-a*b)" => 51, "ramp(f=a*10^b)" => 52,
        "ramp(f=(a+b)/4)" => 53, "a(y+b)" => 54, "ay+b" => 55,
        "(a+1)y+b" => 56, "y+a(y+b)" => 57, "a|y|+b" => 58,
        "Sample B on A" => 61, "Sample B on ~A" => 62, "Track B while A" => 63,
        "diode(a-b)" => 64, "diode(a-b+.5)" => 65, "diode(a-b-.5)" => 66,
        "diode(a-b+.25)" => 67, "diode(a-b-.25)" => 68,
        "Track B while ~A" => 69,
        _ => return None,
    })
}

pub fn lfo_shape_to_raw(name: &str) -> i32 {
    match name {
        "None" => 0,
        "Sine" => 1, "+Sine" => 2, "Square" => 3, "+Square" => 4,
        "Triangle" => 5, "+Triangle" => 6, "Rise Saw" => 7, "+Rise Saw" => 8,
        "Fall Saw" => 9, "+Fall Saw" => 10, "3 Step" => 20, "+3 Step" => 21,
        "4 Step" => 22, "+4 Step" => 23, "5 Step" => 24, "+5 Step" => 25,
        "6 Step" => 26, "+6 Step" => 27, "7 Step" => 28, "+7 Step" => 29,
        "8 Step" => 30, "+8 Step" => 31, "10 Step" => 34, "+10 Step" => 35,
        "12 Step" => 38, "+12 Step" => 39,
        _ => 1,
    }
}

#[inline]
pub fn pitch_key_track_cents(raw: i32) -> f32 {
    let sign = if raw < 0 { -1.0 } else { 1.0 };
    let idx = (raw.unsigned_abs() as usize).min(PITCH_KEY_TRACK.len() - 1);
    sign * PITCH_KEY_TRACK[idx]
}

#[inline]
pub fn depth_byte_to_real(raw_byte: i32, block_type: i32) -> f32 {
    let signed = if raw_byte < 128 { raw_byte } else { raw_byte - 256 };
    let sign = if signed < 0 { -1.0 } else { 1.0 };
    let mag = signed.unsigned_abs() as usize;
    match block_type {
        2 | 13 => sign * VEL_TRACK[mag.min(VEL_TRACK.len() - 1)],
        7 => sign * CENT_VALUES[mag.min(CENT_VALUES.len() - 1)],
        6 => sign * WIDTH_VEL[mag.min(WIDTH_VEL.len() - 1)],
        1 | 5 | 11 | 12 | 14 => signed as f32,
        3 | 8 => (signed as f32) / 2.0,
        4 => (signed as f32) / 20.0,
        9 | 10 => (signed as f32) * 2.0,
        15 => signed as f32,
        _ => 0.0,
    }
}

pub const FB_INT: [[usize; 3]; 79] = [
    [0,0,0],[1,0,0],[2,3,0],[2,6,0],[2,6,0],
    [2,6,0],[0,0,0],[0,0,0],[2,1,0],[2,1,0],
    [2,1,0],[2,1,0],[2,5,1],[2,6,1],[2,3,1],
    [2,0,0],[2,0,0],[2,0,0],[1,0,0],[4,0,0],
    [5,0,0],[0,0,0],[15,0,0],[7,0,0],[16,0,0],
    [7,0,0],[7,0,0],[7,0,0],[16,0,0],[7,0,0],
    [16,0,0],[8,0,0],[0,0,0],[7,0,0],[7,0,0],
    [2,0,0],[2,0,0],[2,0,0],[1,1,0],[9,1,0],
    [9,0,0],[1,0,0],[1,0,0],[10,0,0],[1,0,0],
    [0,0,0],[0,0,0],[0,0,0],[1,0,0],[1,0,0],
    [2,3,13],[2,1,0],[2,0,0],[7,0,0],[2,3,13],
    [2,6,13],[2,6,13],[2,0,0],[0,0,0],[0,0,0],
    [17,0,0],[17,17,0],[17,17,17],[17,0,0],
    [11,12,0],[0,0,0],[7,14,0],[7,14,0],
    [7,14,0],[2,0,0],[2,0,0],[7,0,0],
    [7,14,0],[2,0,0],[4,0,0],[1,0,0],
    [1,0,0],[2,0,0],[2,0,0],
];

pub const FUNCTION_NAMES: [&str; 79] = [
    "PITCH", "AMP", "2POLE LOWPASS", "BANDPASS FILT", "NOTCH FILTER", "2POLE ALLPASS", "", "",
    "PARA BASS", "PARA TREBLE", "PARA BASS", "PARA TREBLE", "HIFREQ STIMULATOR", "PARAMETRIC EQ", "STEEP RESONANT BASS", "LOPASS",
    "HIPASS", "ALPASS", "GAIN", "SHAPER", "DIST", "", "PWM", "SINE",
    "LF SIN", "SW+SHP", "SAW+", "SAW", "LF SAW", "SQUARE", "LF SQR", "WRAP",
    "", "SYNC M", "SYNC S", "BAND2", "NOTCH2", "LOPAS2", "AMP U/AMP L", "BAL/AMP",
    "PANNER", "x GAIN", "+ GAIN", "XFADE", "AMPMOD", "", "", "",
    "x AMP", "+ AMP", "4POLE LOPASS W/SEP", "PARA MID", "HIPAS2", "SW+DIST", "4POLE HIPASS W/SEP", "TWIN PEAKS BANDPASS",
    "DOUBLE NOTCH W/SEP", "LPGATE", "", "", "NONE", "NONE", "NONE", "NONE",
    "2PARAM SHAPER", "", "x SHAPEMOD OSC", "+ SHAPEMOD OSC", "SHAPE MOD OSC", "LOPAS2", "LPCLIP", "SINE+",
    "AMP MOD OSC", "LP2RES", "SHAPE2", "! AMP", "NOISE+", "MASTER", "SLAVE",
];

pub const BLOCK_NAMES: [&str; 18] = [
    "Off", "Amp", "Frequency", "Resonance", "Amount", "Drive", "Width", "Pitch",
    "Wrap", "Position", "Crossfade", "Even", "Odd", "Separation", "Depth", "Width(PWM)",
    "Pitch(LF)", "Off",
];

pub const ENV_TIMES: [f32; 256] = [
    0.0, 0.002, 0.005, 0.01, 0.02, 0.04, 0.06, 0.08,
    0.1, 0.12, 0.14, 0.16, 0.18, 0.2, 0.22, 0.24,
    0.26, 0.28, 0.3, 0.32, 0.34, 0.36, 0.38, 0.4,
    0.42, 0.44, 0.46, 0.48, 0.5, 0.52, 0.54, 0.56,
    0.58, 0.6, 0.62, 0.64, 0.66, 0.68, 0.7, 0.72,
    0.74, 0.76, 0.78, 0.8, 0.82, 0.84, 0.86, 0.88,
    0.9, 0.92, 0.94, 0.96, 0.98, 1.0, 1.02, 1.04,
    1.06, 1.08, 1.1, 1.12, 1.14, 1.16, 1.18, 1.2,
    1.22, 1.24, 1.26, 1.28, 1.3, 1.32, 1.34, 1.36,
    1.38, 1.4, 1.42, 1.44, 1.46, 1.48, 1.5, 1.52,
    1.54, 1.56, 1.58, 1.6, 1.62, 1.64, 1.66, 1.68,
    1.7, 1.72, 1.74, 1.76, 1.78, 1.8, 1.82, 1.84,
    1.86, 1.88, 1.9, 1.92, 1.94, 1.96, 1.98, 2.0,
    2.04, 2.08, 2.12, 2.16, 2.2, 2.24, 2.28, 2.32,
    2.36, 2.4, 2.44, 2.48, 2.52, 2.56, 2.6, 2.64,
    2.68, 2.72, 2.76, 2.8, 2.84, 2.88, 2.92, 2.96,
    3.0, 3.04, 3.08, 3.12, 3.16, 3.2, 3.24, 3.28,
    3.32, 3.36, 3.4, 3.44, 3.48, 3.52, 3.56, 3.6,
    3.64, 3.68, 3.72, 3.76, 3.8, 3.84, 3.88, 3.92,
    3.96, 4.0, 4.04, 4.08, 4.12, 4.16, 4.2, 4.24,
    4.28, 4.32, 4.36, 4.4, 4.44, 4.48, 4.52, 4.56,
    4.6, 4.64, 4.68, 4.72, 4.76, 4.8, 4.84, 4.88,
    4.92, 4.96, 5.0, 5.1, 5.2, 5.3, 5.4, 5.5,
    5.6, 5.7, 5.8, 5.9, 6.0, 6.1, 6.2, 6.3,
    6.4, 6.5, 6.6, 6.7, 6.8, 6.9, 7.0, 7.1,
    7.2, 7.3, 7.4, 7.5, 7.6, 7.7, 7.8, 7.9,
    8.0, 8.1, 8.2, 8.3, 8.4, 8.5, 8.6, 8.7,
    8.8, 8.9, 9.0, 9.1, 9.2, 9.3, 9.4, 9.5,
    9.6, 9.7, 9.8, 9.9, 10.0, 10.5, 11.0, 11.5,
    12.0, 12.5, 13.0, 13.5, 14.0, 14.5, 15.0, 16.0,
    17.0, 18.0, 19.0, 20.0, 21.0, 22.0, 23.0, 24.0,
    25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FunConfig {
    pub op: i32,
    pub arg_a: usize,
    pub arg_b: usize,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FunState {
    pub word_state: FunWordState,
    pub output: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModTarget {
    SourcePitchCents,
    AmpGainDB,
    DualAmpLowerGainDB,
    DualAmpUpperGainDB,
    BalanceAmpGainDB,
    BalanceAmpPosition,
    PannerPosition,
    SlotGain1DB,
    SlotGain2DB,
    SlotGain3DB,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockMod {
    pub target: ModTarget,
    pub owner_page: usize,
    pub block_type: i32,
    pub src1_idx: usize,
    pub range_real: f32,
    pub src2_idx: usize,
    pub dpt_ctl_idx: usize,
    pub min_depth_real: f32,
    pub max_depth_real: f32,
    pub base_value: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommonJson {
    #[serde(default)]
    pub mono: bool,
    #[serde(default)]
    pub portamento: bool,
    #[serde(default)]
    pub globals: bool,
    #[serde(default = "default_true")]
    pub attack_portamento: bool,
    #[serde(default = "default_true")]
    pub legato: bool,
    #[serde(default)]
    pub bend_range_cents: f32,
    #[serde(default = "default_70")]
    pub portamento_keys_per_second: f32,
    #[serde(default)]
    pub raw: Option<Vec<i32>>,
}

fn default_true() -> bool { true }
fn default_70() -> f32 { 70.0 }
fn default_on() -> String { "On".to_string() }
fn default_off() -> String { "Off".to_string() }
fn default_64() -> i32 { 64 }
fn default_127() -> i32 { 127 }

impl Default for CommonJson {
    fn default() -> Self {
        Self {
            mono: false,
            portamento: false,
            globals: false,
            attack_portamento: true,
            legato: true,
            bend_range_cents: 0.0,
            portamento_keys_per_second: 70.0,
            raw: None,
        }
    }
}

impl CommonJson {
    pub fn original_portamento_rate(&self) -> Option<u8> {
        let raw = self.raw.as_ref()?;
        if raw.len() == 16 && raw[0] == 8 && raw.iter().all(|&b| (0..=255).contains(&b)) {
            Some(raw[5] as u8)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerControlsJson {
    #[serde(default)]
    pub opaque: Option<bool>,
    #[serde(default)]
    pub raw: Option<Vec<i32>>,
    #[serde(default)]
    pub ignore_release: bool,
    #[serde(default)]
    pub hold_attack: bool,
    #[serde(default)]
    pub hold_sustain: bool,
    #[serde(default)]
    pub sustain_mode: i32,
    #[serde(default = "default_true")]
    pub sostenuto: bool,
    #[serde(default = "default_true")]
    pub freeze: bool,
    #[serde(default)]
    pub pitch_bend_mode: i32,
    #[serde(default)]
    pub reverse_trigger: bool,
    #[serde(default = "default_on")]
    pub enable_control: String,
    #[serde(default)]
    pub enable_reversed: bool,
    #[serde(default = "default_64")]
    pub enable_min: i32,
    #[serde(default = "default_127")]
    pub enable_max: i32,
    #[serde(default = "default_off")]
    pub crossfade_control: String,
    #[serde(default)]
    pub crossfade_reversed: bool,
    #[serde(default = "default_off")]
    pub delay_control: String,
    #[serde(default)]
    pub delay_min_seconds: f32,
    #[serde(default)]
    pub delay_max_seconds: f32,
}

impl Default for LayerControlsJson {
    fn default() -> Self {
        Self {
            opaque: None,
            raw: None,
            ignore_release: false,
            hold_attack: false,
            hold_sustain: false,
            sustain_mode: 0,
            sostenuto: true,
            freeze: true,
            pitch_bend_mode: 0,
            reverse_trigger: false,
            enable_control: "On".to_string(),
            enable_reversed: false,
            enable_min: 64,
            enable_max: 127,
            crossfade_control: "Off".to_string(),
            crossfade_reversed: false,
            delay_control: "Off".to_string(),
            delay_min_seconds: 0.0,
            delay_max_seconds: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LayerControls {
    pub original_voice_flags_1a: Option<u8>,
    pub original_voice_82_source: Option<u8>,
    pub opaque: bool,
    pub ignore_release: bool,
    pub hold_attack: bool,
    pub hold_sustain: bool,
    pub sustain_mode: i32,
    pub sostenuto: bool,
    pub freeze: bool,
    pub pitch_bend_mode: i32,
    pub reverse_trigger: bool,
    pub enable_source: usize,
    pub enable_reversed: bool,
    pub enable_min: f32,
    pub enable_max: f32,
    pub crossfade_source: usize,
    pub crossfade_reversed: bool,
    pub delay_source: usize,
    pub delay_min: f32,
    pub delay_max: f32,
    pub has_delay_control: bool,
}

impl Default for LayerControls {
    fn default() -> Self {
        Self {
            original_voice_flags_1a: None,
            original_voice_82_source: None,
            opaque: false,
            ignore_release: false,
            hold_attack: false,
            hold_sustain: false,
            sustain_mode: 0,
            sostenuto: true,
            freeze: true,
            pitch_bend_mode: 0,
            reverse_trigger: false,
            enable_source: CtlSrc::ON,
            enable_reversed: false,
            enable_min: 0.5,
            enable_max: 127.0 / 128.0,
            crossfade_source: CtlSrc::OFF,
            crossfade_reversed: false,
            delay_source: CtlSrc::OFF,
            delay_min: 0.0,
            delay_max: 0.0,
            has_delay_control: false,
        }
    }
}

impl LayerControls {
    pub fn from_json(json: &LayerControlsJson) -> Self {
        let valid_raw = json.raw.as_ref().filter(|b| {
            b.len() == 15 && b.iter().all(|&x| (0..=255).contains(&x))
        });
        let raw_opaque = valid_raw.map(|b| (b[8] & 8) != 0);
        Self {
            original_voice_flags_1a: valid_raw.map(|b| b[8] as u8),
            original_voice_82_source: valid_raw.map(|b| b[14] as u8),
            opaque: json.opaque.or(raw_opaque).unwrap_or(false),
            ignore_release: json.ignore_release,
            hold_attack: json.hold_attack,
            hold_sustain: json.hold_sustain,
            sustain_mode: json.sustain_mode,
            sostenuto: json.sostenuto,
            freeze: json.freeze,
            pitch_bend_mode: json.pitch_bend_mode,
            reverse_trigger: json.reverse_trigger,
            enable_source: resolve_source_index(Some(&json.enable_control)),
            enable_reversed: json.enable_reversed,
            enable_min: (json.enable_min as f32) / 128.0,
            enable_max: (json.enable_max as f32) / 128.0,
            crossfade_source: resolve_source_index(Some(&json.crossfade_control)),
            crossfade_reversed: json.crossfade_reversed,
            delay_source: resolve_source_index(Some(&json.delay_control)),
            delay_min: json.delay_min_seconds,
            delay_max: json.delay_max_seconds,
            has_delay_control: true,
        }
    }

    pub fn enabled(&self, sources: &ControlSources) -> bool {
        let value = FunFunctions::encode(sources.values[self.enable_source]) & !255;
        let minimum = FunFunctions::encode(self.enable_min);
        let maximum = FunFunctions::encode(self.enable_max);
        let inside = value >= minimum && value <= maximum;
        if self.enable_reversed { !inside } else { inside }
    }

    #[inline]
    fn endpoint_control(value: f32) -> f32 {
        if value >= ReceiveMap::control_value(127) {
            1.0
        } else {
            value.max(0.0)
        }
    }

    #[inline]
    pub fn crossfade_gain(&self, sources: &ControlSources) -> f32 {
        if self.crossfade_source == CtlSrc::OFF {
            return 1.0;
        }
        let control = Self::endpoint_control(sources.values[self.crossfade_source]);
        if self.crossfade_reversed {
            control.sqrt()
        } else {
            (1.0 - control).sqrt()
        }
    }

    pub fn delay_seconds(&self, sources: &ControlSources) -> f32 {
        let control = Self::endpoint_control(sources.values[self.delay_source]);
        self.delay_min + control * (self.delay_max - self.delay_min)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LfoJson {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub shape: String,
    #[serde(default)]
    pub rate_ctrl: Option<String>,
    #[serde(default)]
    pub min_rate: i32,
    #[serde(default)]
    pub max_rate: i32,
    #[serde(default)]
    pub phase: i32,
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AsrJson {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub trigger: Option<String>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub delay_rate: i32,
    #[serde(default)]
    pub delay_s: f32,
    #[serde(default)]
    pub attack_rate: i32,
    #[serde(default)]
    pub attack_s: f32,
    #[serde(default)]
    pub release_rate: i32,
    #[serde(default)]
    pub release_s: f32,
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunJson {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub operation: String,
    #[serde(default)]
    pub arg_a: String,
    #[serde(default)]
    pub arg_b: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub arg_a_raw: Option<i32>,
    #[serde(default)]
    pub arg_b_raw: Option<i32>,
    #[serde(default)]
    pub operation_raw: Option<i32>,
}

impl FunJson {
    pub fn operation_byte(&self) -> i32 {
        self.operation_raw
            .unwrap_or_else(|| fun_op_name_to_byte(&self.operation).unwrap_or(0))
    }
    pub fn source_a(&self) -> usize {
        self.arg_a_raw
            .map(|x| x.clamp(0, 255) as usize)
            .unwrap_or_else(|| resolve_source_index(Some(&self.arg_a)))
    }
    pub fn source_b(&self) -> usize {
        self.arg_b_raw
            .map(|x| x.clamp(0, 255) as usize)
            .unwrap_or_else(|| resolve_source_index(Some(&self.arg_b)))
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct GlobalModulatorsJson {
    #[serde(default)]
    pub lfos: Vec<LfoJson>,
    #[serde(default)]
    pub asrs: Vec<AsrJson>,
    #[serde(default)]
    pub fun_generators: Vec<FunJson>,
}

#[derive(Debug, Clone)]
pub struct ProgramGlobalConfig {
    pub lfo: LfoConfig,
    pub asr: AsrConfig,
    pub funs: [FunConfig; 4],
}

impl ProgramGlobalConfig {
    pub fn from_json(json: &GlobalModulatorsJson) -> Self {
        let mut lfo = LfoConfig::default();
        if let Some(l) = json.lfos.first() {
            lfo = LfoConfig {
                active: l.active && l.shape != "None",
                shape_raw: lfo_shape_to_raw(&l.shape),
                min_rate: l.min_rate,
                max_rate: l.max_rate,
                phase: l.phase,
                rate_control: resolve_source_index(l.rate_ctrl.as_deref()),
            };
        }
        let mut asr = AsrConfig::default();
        if let Some(a) = json.asrs.first() {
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
            asr = AsrConfig {
                active: a.active,
                trigger_source: resolve_source_index(a.trigger.as_deref()),
                mode,
                delay_seconds: a.delay_s,
                attack_seconds: a.attack_s,
                release_seconds: a.release_s,
                encoded_times: encoded.map(|(a, b, c)| (a as usize, b as usize, c as usize)),
            };
        }
        let mut funs = [FunConfig::default(); 4];
        for f in &json.fun_generators {
            let idx = if f.name == "fun2" { 1 } else { 3 };
            funs[idx] = FunConfig {
                op: f.operation_byte(),
                arg_a: f.source_a(),
                arg_b: f.source_b(),
                active: f.active,
            };
        }
        Self { lfo, asr, funs }
    }
}
