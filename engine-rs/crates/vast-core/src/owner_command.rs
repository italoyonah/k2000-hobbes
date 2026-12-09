//! Complete K2000 OS 3.54 CPU-side command owners for all 57 non-AMP / non-NONE VAST DSP functions
//! (`OriginalOnePoleCommand.swift`, `OriginalOwnerCommand.swift`).

use crate::firmware_control::FirmwareControl;
use crate::hobbes_frame::HobbesCommandPublication;
use crate::lfo::OriginalLowFrequencyOscillator;
use crate::natural_envelope::{NaturalFirmwareTrajectory, OriginalFineHzCorrection};
use crate::owner_tables::{OriginalOwnerCommandTables, OwnerTable};
use crate::terminal_output::{OriginalAmpGetter, OriginalTerminalAmpParameters};

pub const VEL_TRACK: [f32; 128] = [
    0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0,
    20.0, 22.0, 24.0, 27.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 70.0, 80.0, 90.0, 100.0, 120.0,
    150.0, 200.0, 250.0, 300.0, 350.0, 400.0, 450.0, 500.0, 600.0, 700.0, 800.0, 900.0, 1000.0, 1100.0,
    1200.0, 1300.0, 1400.0, 1500.0, 1600.0, 1700.0, 1800.0, 1900.0, 2000.0, 2100.0, 2200.0, 2300.0,
    2400.0, 2500.0, 2600.0, 2700.0, 2800.0, 2900.0, 3000.0, 3100.0, 3200.0, 3300.0, 3400.0, 3500.0,
    3600.0, 3700.0, 3800.0, 3900.0, 4000.0, 4100.0, 4200.0, 4300.0, 4400.0, 4500.0, 4600.0, 4700.0,
    4800.0, 4900.0, 5000.0, 5100.0, 5200.0, 5300.0, 5400.0, 5500.0, 5600.0, 5700.0, 5800.0, 5900.0,
    6000.0, 6100.0, 6200.0, 6300.0, 6400.0, 6500.0, 6600.0, 6700.0, 6800.0, 6900.0, 7000.0, 7100.0,
    7200.0, 7300.0, 7400.0, 7500.0, 7600.0, 7700.0, 7800.0, 7900.0, 8000.0, 8100.0, 8200.0, 8300.0,
    8400.0, 8500.0, 8600.0, 8700.0, 8800.0, 8900.0, 9000.0, 9100.0, 9200.0, 9300.0, 9400.0, 9500.0,
    9600.0, 10000.0, 10400.0, 10800.0,
];

pub const CENT_VALUES: [f32; 124] = [
    0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0,
    11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0, 19.0, 20.0, 22.0, 24.0, 26.0, 28.0, 30.0, 32.0, 34.0,
    36.0, 38.0, 40.0, 42.0, 44.0, 46.0, 48.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 85.0, 90.0, 95.0,
    100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0, 170.0, 180.0, 190.0, 200.0, 220.0, 240.0, 260.0,
    280.0, 300.0, 320.0, 340.0, 360.0, 380.0, 400.0, 450.0, 500.0, 550.0, 600.0, 650.0, 700.0, 750.0,
    800.0, 850.0, 900.0, 950.0, 1000.0, 1100.0, 1200.0, 1300.0, 1400.0, 1500.0, 1600.0, 1700.0, 1800.0,
    1900.0, 2000.0, 2100.0, 2200.0, 2300.0, 2400.0, 2500.0, 2600.0, 2700.0, 2800.0, 2900.0, 3000.0,
    3100.0, 3200.0, 3300.0, 3400.0, 3500.0, 3600.0, 3700.0, 3800.0, 3900.0, 4000.0, 4100.0, 4200.0,
    4300.0, 4400.0, 4500.0, 4600.0, 4700.0, 4800.0, 4900.0, 5000.0, 5300.0, 5500.0, 6000.0, 6500.0,
    6700.0, 7200.0,
];

pub const PITCH_KEY_TRACK: [f32; 121] = [
    0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 35.0, 40.0, 42.0,
    44.0, 46.0, 48.0, 50.0, 52.0, 54.0, 56.0, 58.0, 60.0, 62.0, 64.0, 66.0, 68.0, 70.0, 72.0, 74.0, 76.0,
    78.0, 80.0, 82.0, 84.0, 86.0, 88.0, 90.0, 91.0, 92.0, 93.0, 94.0, 95.0, 96.0, 97.0, 98.0, 99.0,
    100.0, 101.0, 102.0, 103.0, 104.0, 105.0, 106.0, 107.0, 108.0, 109.0, 110.0, 112.0, 114.0, 116.0,
    118.0, 120.0, 122.0, 124.0, 126.0, 128.0, 130.0, 132.0, 134.0, 136.0, 138.0, 140.0, 142.0, 144.0,
    146.0, 148.0, 150.0, 152.0, 154.0, 156.0, 158.0, 160.0, 165.0, 170.0, 175.0, 180.0, 185.0, 190.0,
    195.0, 200.0, 220.0, 240.0, 260.0, 280.0, 300.0, 320.0, 340.0, 360.0, 380.0, 400.0, 450.0, 500.0,
    550.0, 600.0, 650.0, 700.0, 750.0, 800.0, 850.0, 900.0, 950.0, 1000.0, 1050.0, 1100.0, 1150.0,
    1200.0, 1300.0, 1400.0, 1500.0, 1600.0, 1800.0, 2000.0, 2200.0, 2400.0,
];

pub const WIDTH_VEL: [f32; 106] = [
    0.00, 0.01, 0.02, 0.03, 0.04, 0.05, 0.06,
    0.07, 0.08, 0.09, 0.10, 0.12, 0.14, 0.16, 0.18, 0.20, 0.22, 0.24, 0.26,
    0.28, 0.30, 0.32, 0.34, 0.36, 0.38, 0.40, 0.42, 0.44, 0.46, 0.48, 0.50,
    0.52, 0.54, 0.56, 0.58, 0.60, 0.62, 0.64, 0.66, 0.68, 0.70, 0.72, 0.74,
    0.76, 0.78, 0.80, 0.82, 0.84, 0.86, 0.88, 0.90, 0.92, 0.94, 0.96, 0.98,
    1.00, 1.05, 1.10, 1.15, 1.20, 1.25, 1.30, 1.35, 1.40, 1.45, 1.50, 1.55,
    1.60, 1.65, 1.70, 1.75, 1.80, 1.85, 1.90, 1.95, 2.00, 2.10, 2.20, 2.30,
    2.40, 2.50, 2.60, 2.70, 2.80, 2.90, 3.00, 3.10, 3.20, 3.30, 3.40, 3.50,
    3.60, 3.70, 3.80, 3.90, 4.00, 4.10, 4.20, 4.30, 4.40, 4.50, 4.60, 4.70,
    4.80, 4.90, 5.00,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginalOnePoleCommand {
    pub raw: [u8; 14],
    pub base: i16,
    pub key_scale: i16,
    pub velocity_scale: i16,
    pub source1_scale: i16,
    pub depth_delta: i16,
    pub minimum_depth: i16,
}

impl OriginalOnePoleCommand {
    pub const LOWER_LIMIT: i32 = -4177;
    pub const UPPER_LIMIT: i32 = 7660;

    pub fn new(raw: [u8; 14]) -> Self {
        let base = (((raw[0] as i8) as i32) * 100 + ((raw[1] as i8) as i32)) as i16;
        let key_scale = ((raw[2] as i8) as i16).wrapping_mul(2);
        let velocity_scale = Self::scale(raw[3]);
        let source1_scale = Self::scale(raw[5]);
        let minimum_depth = Self::scale(raw[7]);
        let depth_delta = Self::scale(raw[8]).wrapping_sub(minimum_depth);
        Self {
            raw,
            base,
            key_scale,
            velocity_scale,
            source1_scale,
            depth_delta,
            minimum_depth,
        }
    }

    #[inline] pub fn source1(&self) -> usize { self.raw[4] as usize }
    #[inline] pub fn depth_source(&self) -> usize { self.raw[6] as usize }
    #[inline] pub fn source2(&self) -> usize { self.raw[9] as usize }

    pub fn compiled_words(&self, function: i32) -> [u16; 14] {
        let mode: u16 = match function {
            15 => 0x0400,
            16 => 0x0800,
            17 => 0x0C00,
            70 => 0x5800,
            _ => panic!("not an original one-pole function: {function}"),
        };
        let command = ((self.raw[10] as u16) << 8) | (self.raw[11] as u16);
        let final_mode = (command & 0x03FF) | mode;
        [
            0x001A,
            0x4986,
            self.base as u16,
            self.key_scale as u16,
            self.velocity_scale as u16,
            (self.raw[4] as u16) * 8,
            self.source1_scale as u16,
            (self.raw[6] as u16) * 8,
            self.depth_delta as u16,
            self.minimum_depth as u16,
            (self.raw[9] as u16) * 8,
            0x0008,
            0x007E,
            final_mode,
        ]
    }

    pub fn initial(&self, key: i32, velocity_word: i16) -> i32 {
        let key_cache = ((key - 60) * 256) as i16;
        (self.base as i32)
            .wrapping_add(((key_cache as i32) * (self.key_scale as i32)) >> 8)
            .wrapping_add(FirmwareControl::modulation(velocity_word, self.velocity_scale) as i32)
    }

    pub fn effective(
        &self,
        initial: i32,
        source1_word: i16,
        depth_word: i16,
        source2_word: i16,
    ) -> i32 {
        let first_source = if self.source1() == 0 { 0 } else { source1_word };
        let controlling_source = if self.depth_source() == 0 { 0 } else { depth_word };
        let second_source = if self.source2() == 0 { 0 } else { source2_word };
        let depth = FirmwareControl::modulation(controlling_source, self.depth_delta)
            .wrapping_add(self.minimum_depth);
        initial
            .wrapping_add(FirmwareControl::modulation(first_source, self.source1_scale) as i32)
            .wrapping_add(FirmwareControl::modulation(second_source, depth) as i32)
    }

    #[inline]
    pub const fn clamp(value: i32) -> i32 {
        if value < Self::LOWER_LIMIT {
            Self::LOWER_LIMIT
        } else if value > Self::UPPER_LIMIT {
            Self::UPPER_LIMIT
        } else {
            value
        }
    }

    #[inline]
    pub fn cutoff_hz(clamped_parameter: i32) -> f32 {
        262.0 * ((clamped_parameter as f32) / 1200.0).exp2()
    }

    #[inline]
    pub fn scale(raw: u8) -> i16 {
        let signed = (raw as i8) as i32;
        let magnitude = VEL_TRACK[(signed.unsigned_abs() as usize).min(VEL_TRACK.len() - 1)] as i32;
        if signed < 0 { -magnitude as i16 } else { magnitude as i16 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OwnerFamily {
    Lowpass2,
    ParaMid51,
    Shaper19,
    Dist20,
    Wrap31,
    Pwm22,
    ParametricEq13,
    Balance39,
    Panner40,
    FourPole50,
    FourPole54,
    TwinPeaks55,
    TwinPeaks56,
    LpGate57,
    Oscillator66,
    Oscillator67,
    Oscillator68,
    AmpMod72,
    Lp2Res73,
    Shape2_74,
    WaveOscillator,
    LfOscillator,
    GainMix,
    Xfade43,
    TwoParam64,
    LowpassShapeMod69,
    SteepBass14,
    EqShelf,
    OnePole,
    Band2Pair,
    Band345,
    Stim12,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginalOwnerCommandParameters {
    pub function_id: i32,
    pub family: OwnerFamily,
    pub start_page: usize,
    pub blocks: Vec<[u8; 14]>,
}

impl OriginalOwnerCommandParameters {
    pub fn new(function_id: i32, start_page: usize, blocks: &[[u8; 14]]) -> Option<Self> {
        let expected: (OwnerFamily, usize, usize) = match function_id {
            2 => (OwnerFamily::Lowpass2, 0, 2),
            15 | 16 | 17 | 70 if start_page <= 2 => (OwnerFamily::OnePole, start_page, 1),
            19 if start_page <= 2 => (OwnerFamily::Shaper19, start_page, 1),
            20 if start_page <= 2 => (OwnerFamily::Dist20, start_page, 1),
            31 if start_page <= 2 => (OwnerFamily::Wrap31, start_page, 1),
            22 if start_page <= 2 => (OwnerFamily::Pwm22, start_page, 1),
            23 | 25 | 26 | 27 | 29 | 33 | 34 | 53 | 71 if start_page <= 3 => {
                (OwnerFamily::WaveOscillator, start_page, 1)
            }
            24 | 28 | 30 if start_page <= 3 => (OwnerFamily::LfOscillator, start_page, 1),
            18 | 41 | 42 | 44 | 76 if start_page <= 2 => (OwnerFamily::GainMix, start_page, 1),
            43 if start_page <= 2 => (OwnerFamily::Xfade43, start_page, 1),
            64 => (OwnerFamily::TwoParam64, 0, 2),
            13 => (OwnerFamily::ParametricEq13, 0, 4),
            39 => (OwnerFamily::Balance39, 2, 2),
            40 => (OwnerFamily::Panner40, 2, 2),
            50 => (OwnerFamily::FourPole50, 0, 4),
            51 => (OwnerFamily::ParaMid51, 0, 2),
            8 | 9 | 10 | 11 if start_page <= 1 => (OwnerFamily::EqShelf, start_page, 2),
            14 => (OwnerFamily::SteepBass14, 0, 4),
            3 | 4 | 5 => (OwnerFamily::Band345, 0, 2),
            12 => (OwnerFamily::Stim12, 0, 4),
            54 => (OwnerFamily::FourPole54, 0, 4),
            55 => (OwnerFamily::TwinPeaks55, 0, 4),
            56 => (OwnerFamily::TwinPeaks56, 0, 4),
            35 | 36 | 37 | 52 => (OwnerFamily::Band2Pair, 2, 2),
            57 => (OwnerFamily::LpGate57, 2, 2),
            66 => (OwnerFamily::Oscillator66, 1, 3),
            67 => (OwnerFamily::Oscillator67, 1, 3),
            68 => (OwnerFamily::Oscillator68, 1, 3),
            69 => (OwnerFamily::LowpassShapeMod69, 0, 3),
            72 => (OwnerFamily::AmpMod72, 1, 3),
            73 => (OwnerFamily::Lp2Res73, 2, 2),
            74 => (OwnerFamily::Shape2_74, 2, 2),
            _ => return None,
        };
        if start_page != expected.1 || blocks.len() != expected.2 {
            return None;
        }
        let non_f4_allowed = matches!(
            expected.0,
            OwnerFamily::Lowpass2
                | OwnerFamily::Band345
                | OwnerFamily::ParaMid51
                | OwnerFamily::EqShelf
                | OwnerFamily::OnePole
                | OwnerFamily::Shaper19
                | OwnerFamily::Dist20
                | OwnerFamily::Wrap31
                | OwnerFamily::Pwm22
                | OwnerFamily::WaveOscillator
                | OwnerFamily::LfOscillator
                | OwnerFamily::GainMix
                | OwnerFamily::Xfade43
                | OwnerFamily::TwoParam64
                | OwnerFamily::LowpassShapeMod69
        );
        if start_page + blocks.len() != 4 && !non_f4_allowed {
            return None;
        }
        Some(Self {
            function_id,
            family: expected.0,
            start_page,
            blocks: blocks.to_vec(),
        })
    }

    pub fn record_count(&self) -> usize {
        self.blocks.len()
    }

    pub fn owns_f4(&self) -> bool {
        self.start_page + self.blocks.len() == 4
    }

    pub fn terminal_block(&self) -> &[u8; 14] {
        self.blocks.last().unwrap()
    }

    pub fn source_indices(&self) -> Vec<usize> {
        self.blocks
            .iter()
            .flat_map(|b| [b[4] as usize, b[6] as usize, b[9] as usize])
            .collect()
    }

    pub fn local_callback_cadence(&self) -> Vec<usize> {
        match self.family {
            OwnerFamily::Oscillator66
            | OwnerFamily::Oscillator67
            | OwnerFamily::Oscillator68
            | OwnerFamily::AmpMod72 => vec![1, 2, 2],
            _ => (1..=self.record_count()).collect(),
        }
    }

    pub fn final_words(&self, balance_route_addends: Option<[u16; 2]>) -> Vec<u16> {
        let (modes, addends): (Vec<u16>, Vec<u16>) = match self.family {
            OwnerFamily::Balance39 | OwnerFamily::Panner40 => {
                let Some(add) = balance_route_addends else {
                    return Vec::new();
                };
                (vec![0, 0], vec![add[0], add[1]])
            }
            OwnerFamily::Lowpass2 => (vec![0x2400, 0x2800], vec![0, 2]),
            OwnerFamily::ParaMid51 => (vec![0x0c00, 0x1400], vec![0, 2]),
            OwnerFamily::EqShelf => (
                vec![
                    if matches!(self.function_id, 8 | 10) { 0x0400 } else { 0x0800 },
                    if self.function_id < 10 { 0x4000 } else { 0x6400 },
                ],
                if self.start_page == 0 { vec![0, 2] } else { vec![2, 0x90] },
            ),
            OwnerFamily::SteepBass14 => (vec![0x2400, 0x2800, 0x6400, 0x2000], vec![0, 2, 0x90, 2]),
            OwnerFamily::Band345 => (
                vec![
                    0x3000,
                    match self.function_id {
                        3 => 0x3400,
                        4 => 0x3c00,
                        _ => 0x3800,
                    },
                ],
                vec![0, 2],
            ),
            OwnerFamily::Stim12 => (vec![0x7800, 0x7c00, 0x7c00, 0x2000], vec![0, 2, 0x90, 2]),
            OwnerFamily::OnePole => {
                let m = match self.function_id {
                    15 => 0x0400,
                    16 => 0x0800,
                    17 => 0x0c00,
                    70 => 0x5800,
                    _ => unreachable!(),
                };
                (vec![m], vec![[0, 2, 0x90][self.start_page]])
            }
            OwnerFamily::Shaper19 => (vec![0x1800], vec![[0, 2, 0x90][self.start_page]]),
            OwnerFamily::Dist20 => (vec![0x1000], vec![[0, 2, 0x90][self.start_page]]),
            OwnerFamily::Wrap31 => (vec![0x6400], vec![[0, 2, 0x90][self.start_page]]),
            OwnerFamily::Pwm22 => (vec![0x6000], vec![[0, 2, 0x90][self.start_page]]),
            OwnerFamily::WaveOscillator => (
                vec![OriginalOwnerCommandLaw::wave_oscillator_mode(self.function_id)],
                vec![[0, 2, 0x90, 2][self.start_page]],
            ),
            OwnerFamily::LfOscillator => (
                vec![OriginalOwnerCommandLaw::lf_oscillator_mode(self.function_id)],
                vec![[0, 2, 0x90, 2][self.start_page]],
            ),
            OwnerFamily::GainMix => (
                vec![OriginalOwnerCommandLaw::gain_mix_mode(self.function_id)],
                vec![[0, 2, 0x90][self.start_page]],
            ),
            OwnerFamily::Xfade43 => (vec![0x2c00], vec![[0, 2, 0x90][self.start_page]]),
            OwnerFamily::TwoParam64 => (vec![0x5800, 0x5c00], vec![0, 2]),
            OwnerFamily::ParametricEq13 => (vec![0x3000, 0x3400, 0x6400, 0x2000], vec![0, 2, 0x90, 2]),
            OwnerFamily::FourPole50 => (vec![0x2400, 0x2800, 0x4400, 0x4800], vec![0, 2, 0x90, 2]),
            OwnerFamily::FourPole54 => (vec![0x2400, 0x2800, 0x4400, 0x6800], vec![0, 2, 0x90, 2]),
            OwnerFamily::TwinPeaks55 => (vec![0x3000, 0x3800, 0x0c00, 0x7000], vec![0, 2, 0x90, 2]),
            OwnerFamily::TwinPeaks56 => (vec![0x3000, 0x3800, 0x0c00, 0x6c00], vec![0, 2, 0x90, 2]),
            OwnerFamily::Band2Pair => {
                let m = match self.function_id {
                    35 => vec![0x0c00, 0x7000],
                    36 => vec![0x0c00, 0x6c00],
                    37 => vec![0x4400, 0x4800],
                    52 => vec![0x4400, 0x6800],
                    _ => unreachable!(),
                };
                (m, vec![0x90, 2])
            }
            OwnerFamily::LpGate57 => (vec![0x4400, 0x4800], vec![0x90, 2]),
            OwnerFamily::Lp2Res73 => (vec![0x2400, 0x2800], vec![0x90, 2]),
            OwnerFamily::Shape2_74 => (vec![0x3000, 0x3400], vec![0x90, 2]),
            OwnerFamily::Oscillator66 => (vec![0x7400, 0x1c00, 0x7800], vec![2, 0x90, 2]),
            OwnerFamily::Oscillator67 => (vec![0x7400, 0x2000, 0x7800], vec![2, 0x90, 2]),
            OwnerFamily::LowpassShapeMod69 => (vec![0x4400, 0x7400, 0x4800], vec![0, 0x10, 2]),
            OwnerFamily::Oscillator68 => (vec![0x7400, 0x0000, 0x7800], vec![2, 0x90, 2]),
            OwnerFamily::AmpMod72 => (vec![0x3800, 0x0000, 0x3c00], vec![2, 0x90, 2]),
        };
        self.blocks
            .iter()
            .zip(modes.iter())
            .zip(addends.iter())
            .map(|((block, &mode), &add)| {
                let authored = ((block[10] as u16) << 8) | (block[11] as u16);
                ((authored & 0x03ff) | mode).wrapping_add(add)
            })
            .collect()
    }
}

/// Zero-alloc owner command context (fixed arrays for 256 control sources and -11..=11 remainders).
#[derive(Debug, Clone)]
pub struct OriginalOwnerCommandContext {
    pub centered_key_cache: i16,
    pub absolute_key_word: i16,
    pub physical_voice_note: u8,
    pub positive_velocity: i16,
    pub inverse_velocity: i16,
    pub sources: [i16; 256],
    pub selected_volume: i16,
    pub initial_envelope: i16,
    pub envelope_before: i16,
    pub envelope_after: i16,
    pub live_envelope: i16,
    pub voice82: i16,
    pub getter_flags: u8,
    pub getter_sample: i8,
    pub compiler_e2: u16,
    pub compiler_e4: u16,
    pub channel_d2: i16,
    pub channel_d4: i16,
    pub mid_chain_gain: i16,
    pub position_route_high: i16,
    pub gain_route_high: i16,
    pub startup_addition_a: i16,
    pub startup_addition_b: i16,
    pub pitch_base: i16,
    pub global_pitch: i16,
    pub sample_root_and_remainder_minus_one: i16,
    /// Indexed by `(signed_remainder + 12) as usize` for `signed_remainder in -11..=11`.
    pub remainder_words: [i16; 24],
    pub record1_live: i16,
    pub record3_initial: i16,
    pub record3_live: i16,
}

impl Default for OriginalOwnerCommandContext {
    fn default() -> Self {
        Self {
            centered_key_cache: 0,
            absolute_key_word: 15360,
            physical_voice_note: 60,
            positive_velocity: 0,
            inverse_velocity: 0,
            sources: [0; 256],
            selected_volume: 0,
            initial_envelope: 0,
            envelope_before: 0,
            envelope_after: 0,
            live_envelope: 0,
            voice82: 0,
            getter_flags: 0,
            getter_sample: 0,
            compiler_e2: 0,
            compiler_e4: 0,
            channel_d2: 0,
            channel_d4: 0,
            mid_chain_gain: 0,
            position_route_high: 0,
            gain_route_high: 0,
            startup_addition_a: 0,
            startup_addition_b: 0,
            pitch_base: 0,
            global_pitch: 0,
            sample_root_and_remainder_minus_one: 0,
            remainder_words: [0; 24],
            record1_live: 0,
            record3_initial: 0,
            record3_live: 0,
        }
    }
}

impl OriginalOwnerCommandContext {
    #[inline]
    pub fn sample_root_byte(&self) -> u8 {
        ((self.sample_root_and_remainder_minus_one as u16) >> 8) as u8
    }

    #[inline]
    pub fn set_remainder_word(&mut self, signed_remainder: i32, word: i16) {
        if (-11..=11).contains(&signed_remainder) {
            self.remainder_words[(signed_remainder + 12) as usize] = word;
        }
    }

    #[inline]
    pub fn clear_remainder_words(&mut self) {
        self.remainder_words = [0; 24];
    }

    #[inline]
    pub fn remainder_word(&self, signed_remainder: i32) -> i16 {
        if signed_remainder == -1 {
            self.sample_root_and_remainder_minus_one
        } else if (-11..=11).contains(&signed_remainder) {
            self.remainder_words[(signed_remainder + 12) as usize]
        } else {
            0
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginalOwnerCommandEvaluation {
    pub constructor_commands: Vec<i16>,
    pub initial_retained: Vec<i16>,
    pub live_commands: Vec<i16>,
    pub effective_values: Vec<i32>,
    pub side_write: Option<i16>,
    pub getter_low_word: Option<i16>,
}

#[derive(Debug, Clone)]
pub struct OriginalOwnerCommandState {
    pub retained: Vec<i16>,
    pub family: OwnerFamily,
}

impl OriginalOwnerCommandState {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        evaluation: &OriginalOwnerCommandEvaluation,
    ) -> Self {
        Self {
            family: parameters.family,
            retained: evaluation.initial_retained.clone(),
        }
    }

    pub fn publish(&mut self, evaluation: &OriginalOwnerCommandEvaluation) -> Vec<i16> {
        assert_eq!(evaluation.live_commands.len(), self.retained.len());
        let mut result = Vec::with_capacity(self.retained.len());
        let uses_unsigned_mean_r0 = matches!(
            self.family,
            OwnerFamily::Oscillator66
                | OwnerFamily::Oscillator67
                | OwnerFamily::Oscillator68
                | OwnerFamily::AmpMod72
                | OwnerFamily::WaveOscillator
                | OwnerFamily::LfOscillator
        );
        for i in 0..self.retained.len() {
            let old = self.retained[i];
            let new = evaluation.live_commands[i];
            let published = if uses_unsigned_mean_r0 && i == 0 {
                HobbesCommandPublication::unsigned_mean(old, new)
            } else {
                HobbesCommandPublication::half_sum(old, new)
            };
            self.retained[i] = new;
            result.push(published);
        }
        result
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct StandardBlock {
    base: i16,
    key_scale: i16,
    velocity: i16,
    source: i16,
    delta: i16,
    minimum: i16,
}

#[derive(Clone)]
pub struct OriginalOwnerCommandLaw;

impl OriginalOwnerCommandLaw {
    #[inline(always)] fn s8(byte: u8) -> i32 { (byte as i8) as i32 }
    #[inline(always)] fn s16(value: i32) -> i16 { value as i16 }
    #[inline(always)]
    fn q(left: i16, right: i16) -> i16 {
        let product = (left as i32).wrapping_mul(right as i32);
        (product.wrapping_mul(2) >> 16) as i16
    }
    #[inline(always)]
    fn key_product(left: i16, right: i16) -> i32 {
        ((left as i32) * (right as i32)) >> 8
    }
    #[inline(always)]
    fn clamp_i32(value: i32, lower: i32, upper: i32) -> i32 {
        value.clamp(lower, upper)
    }
    #[inline(always)]
    fn source(selector: u8, context: &OriginalOwnerCommandContext) -> i16 {
        if selector == 0 { 0 } else { context.sources[selector as usize] }
    }

    fn frequency(block: &[u8; 14]) -> StandardBlock {
        let minimum = OriginalOnePoleCommand::scale(block[7]);
        StandardBlock {
            base: Self::s16(100 * Self::s8(block[0]) + Self::s8(block[1])),
            key_scale: Self::s16(2 * Self::s8(block[2])),
            velocity: OriginalOnePoleCommand::scale(block[3]),
            source: OriginalOnePoleCommand::scale(block[5]),
            delta: OriginalOnePoleCommand::scale(block[8]).wrapping_sub(minimum),
            minimum,
        }
    }

    fn amplitude(block: &[u8; 14]) -> StandardBlock {
        let minimum = Self::s16(200 * Self::s8(block[7]));
        StandardBlock {
            base: Self::s16(200 * Self::s8(block[0])),
            key_scale: Self::s16(4 * Self::s8(block[2])),
            velocity: Self::s16(200 * Self::s8(block[3])),
            source: Self::s16(200 * Self::s8(block[5])),
            delta: Self::s16(200 * Self::s8(block[8])).wrapping_sub(minimum),
            minimum,
        }
    }

    fn depth_and_effective(
        block: &[u8; 14],
        compiled: StandardBlock,
        initial: i32,
        context: &OriginalOwnerCommandContext,
    ) -> i32 {
        let depth = Self::q(Self::source(block[6], context), compiled.delta)
            .wrapping_add(compiled.minimum);
        initial
            .wrapping_add(Self::q(Self::source(block[4], context), compiled.source) as i32)
            .wrapping_add(Self::q(Self::source(block[9], context), depth) as i32)
    }

    fn positive_initial(compiled: StandardBlock, context: &OriginalOwnerCommandContext) -> i32 {
        (compiled.base as i32)
            .wrapping_add(Self::key_product(context.centered_key_cache, compiled.key_scale))
            .wrapping_add(Self::q(context.positive_velocity, compiled.velocity) as i32)
    }

    fn inverse_initial(
        compiled: StandardBlock,
        context: &OriginalOwnerCommandContext,
        selected_volume: bool,
    ) -> i32 {
        let mut value = (compiled.base as i32)
            .wrapping_add(Self::key_product(context.centered_key_cache, compiled.key_scale))
            .wrapping_sub(Self::q(context.inverse_velocity, compiled.velocity) as i32);
        if selected_volume {
            value = value.wrapping_add(context.selected_volume as i32);
        }
        value
    }

    #[inline]
    fn amp_code(index: i32) -> i16 {
        NaturalFirmwareTrajectory::amplitude_code(0, index) as i16
    }

    #[inline]
    fn signed_table(table: OwnerTable, index: i32) -> i16 {
        OriginalOwnerCommandTables::shared().signed16(table, index)
    }

    fn signed_scale(values: &[f32], raw: u8, multiplier: f64) -> i16 {
        let index = Self::s8(raw);
        let magnitude = (index.unsigned_abs() as usize).min(values.len() - 1);
        let value = ((values[magnitude] as f64) * multiplier).round() as i32;
        Self::s16(if index < 0 { -value } else { value })
    }

    fn getter(block: &[u8; 14], context: &OriginalOwnerCommandContext) -> (i16, i16) {
        let packed = ((block[12] as u16) << 8) | (block[13] as u16);
        let getter_key = ((context.physical_voice_note as i32) - 60) as i8;
        let result = OriginalAmpGetter::value(
            ((packed & 12) >> 2) as i32,
            OriginalAmpGetter::seed(block),
            context.getter_flags,
            context.getter_sample,
            getter_key,
        );
        let route = (packed >> 4) & 0x01f0;
        let band_i = (((route >> 4) & 7) as i32) + (((context.compiler_e4 >> 4) & 7) as i32) - 5;
        let band = (band_i.clamp(0, 7) as u16) << 4;
        let program = (((route & context.compiler_e2) | context.compiler_e4) & 0xff8f) | band;
        let low = (result as u16) | program;
        ((result >> 16) as u16 as i16, low as i16)
    }

    pub fn breakpoint_key(
        scale: i16,
        breakpoint: i16,
        context: &OriginalOwnerCommandContext,
    ) -> i32 {
        let distance = if breakpoint < 0 {
            let threshold = breakpoint.wrapping_add(15360);
            if threshold < 0 {
                context.centered_key_cache.max(threshold)
            } else {
                context.centered_key_cache.min(threshold)
            }
        } else {
            let candidate = context.absolute_key_word.wrapping_sub(breakpoint);
            if candidate < 0 {
                return 0;
            }
            candidate
        };
        Self::key_product(distance, scale)
    }

    pub fn gain_mix_mode(function_id: i32) -> u16 {
        match function_id {
            18 => 0x0000,
            41 => 0x1c00,
            42 => 0x2000,
            44 => 0x7400,
            76 => 0x4000,
            _ => panic!("not a wave4-h gain/mix entry: {function_id}"),
        }
    }

    pub fn wave_oscillator_mode(function_id: i32) -> u16 {
        match function_id {
            23 => 0x4c00,
            25 => 0x5400,
            26 => 0x5000,
            27 | 33 => 0x6800,
            29 => 0x7000,
            34 => 0x6c00,
            53 => 0x6000,
            71 => 0x5c00,
            _ => panic!("not a wave3-e oscillator entry: {function_id}"),
        }
    }

    pub fn lf_oscillator_mode(function_id: i32) -> u16 {
        match function_id {
            24 => 0x4c00,
            28 => 0x6800,
            30 => 0x7000,
            _ => panic!("not an lfosc entry: {function_id}"),
        }
    }

    fn xfade_compiled(b: &[u8; 14]) -> StandardBlock {
        let minimum = Self::s16(40 * Self::s8(b[7]));
        StandardBlock {
            base: Self::s16(10 * Self::s8(b[0])),
            key_scale: Self::s16(4 * Self::s8(b[2])),
            velocity: Self::s16(40 * Self::s8(b[3])),
            source: Self::s16(40 * Self::s8(b[5])),
            delta: Self::s16(40 * Self::s8(b[8])).wrapping_sub(minimum),
            minimum,
        }
    }

    fn xfade_command(effective: i32) -> i16 {
        Self::signed_table(OwnerTable::Xfade, Self::clamp_i32(effective, -1000, 994))
    }

    fn width_scale(raw: u8) -> i16 {
        Self::signed_scale(&WIDTH_VEL, raw, 1200.0)
    }

    fn shape_key(block: &[u8; 14], context: &OriginalOwnerCommandContext) -> i32 {
        let scale = Self::s16(2 * Self::s8(block[2]));
        let breakpoint = Self::s16((block[13] as i32) << 8);
        Self::breakpoint_key(scale, breakpoint, context)
    }

    fn shape_compiled(b: &[u8; 14]) -> StandardBlock {
        let minimum = Self::s16(50 * Self::s8(b[7]));
        StandardBlock {
            base: Self::s16(25 * (b[0] as i32)),
            key_scale: 0,
            velocity: Self::s16(50 * Self::s8(b[3])),
            source: Self::s16(50 * Self::s8(b[5])),
            delta: Self::s16(50 * Self::s8(b[8])).wrapping_sub(minimum),
            minimum,
        }
    }

    fn shaper_command(effective: i32) -> i16 {
        Self::signed_table(OwnerTable::Shape2, Self::clamp_i32(effective, 100, 4000))
    }

    fn dist_wrap_compiled(b: &[u8; 14], wrap: bool) -> StandardBlock {
        let base = if wrap { 50 } else { 200 };
        let scale = if wrap { 100 } else { 200 };
        let minimum = Self::s16(scale * Self::s8(b[7]));
        StandardBlock {
            base: Self::s16(base * Self::s8(b[0])),
            key_scale: Self::s16(4 * Self::s8(b[2])),
            velocity: Self::s16(scale * Self::s8(b[3])),
            source: Self::s16(scale * Self::s8(b[5])),
            delta: Self::s16(scale * Self::s8(b[8])).wrapping_sub(minimum),
            minimum,
        }
    }

    fn dist_wrap_key(block: &[u8; 14], context: &OriginalOwnerCommandContext) -> i32 {
        let scale = Self::s16(4 * Self::s8(block[2]));
        let breakpoint = Self::s16((block[13] as i32) << 8);
        Self::breakpoint_key(scale, breakpoint, context)
    }

    fn pwm_compiled(b: &[u8; 14]) -> StandardBlock {
        let minimum = Self::s16(10 * Self::s8(b[7]));
        StandardBlock {
            base: Self::s16(10 * Self::s8(b[0])),
            key_scale: Self::s16(Self::s8(b[2])),
            velocity: Self::s16(10 * Self::s8(b[3])),
            source: Self::s16(10 * Self::s8(b[5])),
            delta: Self::s16(10 * Self::s8(b[8])).wrapping_sub(minimum),
            minimum,
        }
    }

    fn pwm_command(effective: i32) -> i16 {
        Self::signed_table(OwnerTable::Shape2, Self::clamp_i32(effective, 1, 4000))
    }

    fn oscillator_pitch_compiled(b: &[u8; 14]) -> StandardBlock {
        let minimum = Self::signed_scale(&CENT_VALUES, b[7], 1.0);
        StandardBlock {
            base: Self::s16(100 * Self::s8(b[0]) + Self::s8(b[1])),
            key_scale: Self::signed_scale(&PITCH_KEY_TRACK, b[2], 1.0),
            velocity: Self::signed_scale(&CENT_VALUES, b[3], 1.0),
            source: Self::signed_scale(&CENT_VALUES, b[5], 1.0),
            delta: Self::signed_scale(&CENT_VALUES, b[8], 1.0).wrapping_sub(minimum),
            minimum,
        }
    }

    fn oscillator_pitch_initial(
        b: &[u8; 14],
        f: StandardBlock,
        c: &OriginalOwnerCommandContext,
    ) -> i32 {
        let mut initial = (f.base as i32)
            .wrapping_add(4800)
            .wrapping_add(Self::key_product(c.centered_key_cache, f.key_scale))
            .wrapping_add(Self::q(c.positive_velocity, f.velocity) as i32);
        let shape = Self::signed_table(OwnerTable::OscillatorSpecial, Self::s8(b[13]));
        initial = initial.wrapping_add(OriginalFineHzCorrection::cents(shape, initial));
        let difference = (c.physical_voice_note.wrapping_sub(c.sample_root_byte()) as i8) as i32;
        let remainder = difference % 12;
        initial = initial
            .wrapping_add(c.pitch_base as i32)
            .wrapping_add(c.global_pitch as i32)
            .wrapping_add(c.remainder_word(remainder) as i32);
        initial
    }

    pub fn wave_command(effective: i32) -> i16 {
        Self::signed_table(OwnerTable::Oscillator, Self::clamp_i32(effective, -10177, 12307))
    }

    fn lf_compiled(b: &[u8; 14]) -> StandardBlock {
        let coarse = if b[0] < 4 {
            [-21447i16, -17461, -13475, -9488][b[0] as usize]
        } else {
            -5502i16
        };
        let minimum = OriginalLowFrequencyOscillator::DEPTH[b[7] as usize];
        StandardBlock {
            base: coarse.wrapping_add(OriginalLowFrequencyOscillator::FINE[b[1] as usize]),
            key_scale: OriginalLowFrequencyOscillator::KEY[b[2] as usize],
            velocity: OriginalLowFrequencyOscillator::DEPTH[b[3] as usize],
            source: OriginalLowFrequencyOscillator::DEPTH[b[5] as usize],
            delta: OriginalLowFrequencyOscillator::DEPTH[b[8] as usize].wrapping_sub(minimum),
            minimum,
        }
    }

    pub fn lf_command(effective: i32) -> i16 {
        Self::signed_table(
            OwnerTable::Oscillator,
            Self::clamp_i32(effective, -22800, -316) + 12623,
        )
    }

    pub fn gain_mix_compiler_words(function_id: i32, b: &[u8; 14]) -> [u16; 9] {
        let c = if function_id == 43 {
            Self::xfade_compiled(b)
        } else {
            Self::amplitude(b)
        };
        [
            c.base as u16,
            c.key_scale as u16,
            c.velocity as u16,
            (8 * (b[4] as i16)) as u16,
            c.source as u16,
            (8 * (b[6] as i16)) as u16,
            c.delta as u16,
            c.minimum as u16,
            (8 * (b[9] as i16)) as u16,
        ]
    }

    pub fn dist_wrap_compiler_words(b: &[u8; 14], wrap: bool) -> [u16; 10] {
        let c = Self::dist_wrap_compiled(b, wrap);
        [
            c.base as u16,
            c.key_scale as u16,
            Self::s16((b[13] as i32) << 8) as u16,
            c.velocity as u16,
            (8 * (b[4] as i16)) as u16,
            c.source as u16,
            (8 * (b[6] as i16)) as u16,
            c.delta as u16,
            c.minimum as u16,
            (8 * (b[9] as i16)) as u16,
        ]
    }

    pub fn pwm_compiler_words(b: &[u8; 14]) -> [u16; 9] {
        let c = Self::pwm_compiled(b);
        [
            c.base as u16,
            c.key_scale as u16,
            c.velocity as u16,
            (8 * (b[4] as i16)) as u16,
            c.source as u16,
            (8 * (b[6] as i16)) as u16,
            c.delta as u16,
            c.minimum as u16,
            (8 * (b[9] as i16)) as u16,
        ]
    }

    pub fn wave_oscillator_compiler_words(b: &[u8; 14]) -> [u16; 10] {
        let c = Self::oscillator_pitch_compiled(b);
        [
            c.base as u16,
            c.key_scale as u16,
            c.velocity as u16,
            Self::signed_table(OwnerTable::OscillatorSpecial, Self::s8(b[13])) as u16,
            (8 * (b[4] as i16)) as u16,
            c.source as u16,
            (8 * (b[6] as i16)) as u16,
            c.delta as u16,
            c.minimum as u16,
            (8 * (b[9] as i16)) as u16,
        ]
    }

    pub fn lf_oscillator_compiler_words(b: &[u8; 14]) -> [u16; 9] {
        let c = Self::lf_compiled(b);
        [
            c.base as u16,
            c.key_scale as u16,
            c.velocity as u16,
            (8 * (b[4] as i16)) as u16,
            c.source as u16,
            (8 * (b[6] as i16)) as u16,
            c.delta as u16,
            c.minimum as u16,
            (8 * (b[9] as i16)) as u16,
        ]
    }

    pub fn evaluate(
        parameters: &OriginalOwnerCommandParameters,
        context: &OriginalOwnerCommandContext,
    ) -> OriginalOwnerCommandEvaluation {
        match parameters.family {
            OwnerFamily::Balance39 | OwnerFamily::Panner40 => {
                let mut control = BalanceControl::new(parameters, context);
                control.update_position(context);
                let live = vec![control.command(1, context), control.command(2, context)];
                OriginalOwnerCommandEvaluation {
                    constructor_commands: control.constructor_commands.to_vec(),
                    initial_retained: vec![
                        control.constructor_commands[0],
                        control.constructor_commands[2],
                    ],
                    live_commands: live,
                    effective_values: vec![control.position, control.gain_base],
                    side_write: None,
                    getter_low_word: None,
                }
            }
            OwnerFamily::Lowpass2
            | OwnerFamily::ParaMid51
            | OwnerFamily::EqShelf
            | OwnerFamily::OnePole
            | OwnerFamily::ParametricEq13
            | OwnerFamily::SteepBass14
            | OwnerFamily::FourPole50
            | OwnerFamily::FourPole54
            | OwnerFamily::TwinPeaks55
            | OwnerFamily::TwinPeaks56
            | OwnerFamily::Lp2Res73
            | OwnerFamily::Band345
            | OwnerFamily::Stim12
            | OwnerFamily::LpGate57
            | OwnerFamily::Band2Pair => {
                let mut control = FourPoleControl::new(parameters, context);
                let live: Vec<i16> = (1..=parameters.record_count())
                    .map(|r| control.command(r, context))
                    .collect();
                let ctor = control.constructor_commands.clone();
                let initial_retained: Vec<i16> = ctor.iter().step_by(2).copied().collect();
                let effective_values = match parameters.family {
                    OwnerFamily::OnePole => vec![control.e1],
                    OwnerFamily::Lp2Res73 | OwnerFamily::LpGate57 | OwnerFamily::Band2Pair => {
                        vec![control.e1, control.e4]
                    }
                    OwnerFamily::Lowpass2
                    | OwnerFamily::ParaMid51
                    | OwnerFamily::EqShelf
                    | OwnerFamily::Band345 => vec![control.e1, control.e2],
                    _ => vec![control.e1, control.e2, control.e3, control.e4],
                };
                let side_write = match parameters.family {
                    OwnerFamily::OnePole => None,
                    OwnerFamily::LpGate57 => Some(control.constructor_side_write),
                    _ => Some(control.e4 as i16),
                };
                let getter_low_word = if parameters.family == OwnerFamily::OnePole {
                    None
                } else {
                    Some(control.getter_low)
                };
                OriginalOwnerCommandEvaluation {
                    constructor_commands: ctor,
                    initial_retained,
                    live_commands: live,
                    effective_values,
                    side_write,
                    getter_low_word,
                }
            }
            OwnerFamily::Shape2_74 => {
                let mut control = Shape2Control::new(parameters, context);
                let c1 = control.command(1, context);
                let c2 = control.command(2, context);
                let ctor = control.constructor_commands;
                OriginalOwnerCommandEvaluation {
                    constructor_commands: ctor.to_vec(),
                    initial_retained: vec![ctor[0], ctor[2]],
                    live_commands: vec![c1, c2],
                    effective_values: vec![control.e1, control.e2],
                    side_write: Some(control.e2 as i16),
                    getter_low_word: Some(control.getter_low),
                }
            }
            OwnerFamily::Shaper19 => {
                let mut control = ShaperControl::new(parameters, context);
                let live = control.command(context);
                OriginalOwnerCommandEvaluation {
                    constructor_commands: vec![
                        control.constructor_command,
                        control.constructor_command,
                    ],
                    initial_retained: vec![control.constructor_command],
                    live_commands: vec![live],
                    effective_values: vec![control.effective],
                    side_write: None,
                    getter_low_word: None,
                }
            }
            OwnerFamily::Dist20 | OwnerFamily::Wrap31 => {
                let mut control = DistWrapControl::new(parameters, context);
                let live = control.command(context);
                OriginalOwnerCommandEvaluation {
                    constructor_commands: vec![
                        control.constructor_command,
                        control.constructor_command,
                    ],
                    initial_retained: vec![control.constructor_command],
                    live_commands: vec![live],
                    effective_values: vec![control.effective],
                    side_write: None,
                    getter_low_word: None,
                }
            }
            OwnerFamily::Pwm22 => {
                let mut control = PwmControl::new(parameters, context);
                let live = control.command(context);
                OriginalOwnerCommandEvaluation {
                    constructor_commands: vec![
                        control.constructor_command,
                        control.constructor_command,
                    ],
                    initial_retained: vec![control.constructor_command],
                    live_commands: vec![live],
                    effective_values: vec![control.effective],
                    side_write: None,
                    getter_low_word: None,
                }
            }
            OwnerFamily::Oscillator66
            | OwnerFamily::Oscillator67
            | OwnerFamily::Oscillator68
            | OwnerFamily::AmpMod72 => {
                let mut control = ShapeModControl::new(parameters, context);
                let live = vec![
                    control.command(1, context),
                    control.command(2, context),
                    control.command(3, context),
                ];
                let ctor = control.constructor_commands;
                OriginalOwnerCommandEvaluation {
                    constructor_commands: ctor.to_vec(),
                    initial_retained: vec![ctor[0], ctor[2], ctor[4]],
                    live_commands: live,
                    effective_values: vec![control.e1, control.e2, control.e3],
                    side_write: Some(control.e3 as i16),
                    getter_low_word: Some(control.getter_low),
                }
            }
            OwnerFamily::WaveOscillator | OwnerFamily::LfOscillator => {
                let mut control = WaveOscillatorControl::new(parameters, context);
                let live = control.command(context);
                OriginalOwnerCommandEvaluation {
                    constructor_commands: vec![
                        control.constructor_command,
                        control.constructor_command,
                    ],
                    initial_retained: vec![control.constructor_command],
                    live_commands: vec![live],
                    effective_values: vec![control.effective],
                    side_write: None,
                    getter_low_word: None,
                }
            }
            OwnerFamily::LowpassShapeMod69 => {
                let mut control =
                    LowpassShapeModControl::new(parameters, context, context.positive_velocity);
                let ctor = control.constructor_commands;
                let live = vec![
                    control.command(1, context),
                    control.command(2, context),
                    control.command(3, context),
                ];
                OriginalOwnerCommandEvaluation {
                    constructor_commands: ctor.to_vec(),
                    initial_retained: vec![ctor[0], ctor[2], ctor[4]],
                    live_commands: live,
                    effective_values: control.effective().to_vec(),
                    side_write: None,
                    getter_low_word: None,
                }
            }
            OwnerFamily::TwoParam64 => {
                let mut control = TwoParamControl::new(parameters, context);
                let live = vec![control.command(1, context), control.command(2, context)];
                let ctor = control.constructor_commands;
                OriginalOwnerCommandEvaluation {
                    constructor_commands: ctor.to_vec(),
                    initial_retained: vec![ctor[0], ctor[2]],
                    live_commands: live,
                    effective_values: control.effective.to_vec(),
                    side_write: None,
                    getter_low_word: None,
                }
            }
            OwnerFamily::GainMix | OwnerFamily::Xfade43 => {
                let mut control = GainMixControl::new(parameters, context);
                let live = control.command(context);
                OriginalOwnerCommandEvaluation {
                    constructor_commands: vec![
                        control.constructor_command,
                        control.constructor_command,
                    ],
                    initial_retained: vec![control.constructor_command],
                    live_commands: vec![live],
                    effective_values: vec![control.effective],
                    side_write: None,
                    getter_low_word: None,
                }
            }
        }
    }
}

type Law = OriginalOwnerCommandLaw;

#[derive(Debug, Clone)]
pub struct GainMixControl {
    block: [u8; 14],
    compiled: StandardBlock,
    xfade: bool,
    pub initial: i32,
    pub constructor_command: i16,
    pub effective: i32,
}

impl GainMixControl {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        assert!(matches!(p.family, OwnerFamily::GainMix | OwnerFamily::Xfade43) && p.blocks.len() == 1);
        let block = p.blocks[0];
        let xfade = p.family == OwnerFamily::Xfade43;
        let compiled = if xfade { Law::xfade_compiled(&block) } else { Law::amplitude(&block) };
        let initial = if xfade {
            Law::positive_initial(compiled, c)
        } else {
            Law::inverse_initial(compiled, c, false)
        };
        let e = Law::depth_and_effective(&block, compiled, initial, c);
        let constructor_command = if xfade {
            Law::xfade_command(e)
        } else {
            Law::amp_code(Law::clamp_i32(e, -19200, 4800))
        };
        Self { block, compiled, xfade, initial, constructor_command, effective: e }
    }

    pub fn command(&mut self, c: &OriginalOwnerCommandContext) -> i16 {
        self.effective = Law::depth_and_effective(&self.block, self.compiled, self.initial, c);
        if self.xfade {
            Law::xfade_command(self.effective)
        } else {
            Law::amp_code(Law::clamp_i32(self.effective, -19200, 4800))
        }
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        self.initial = if self.xfade {
            Law::positive_initial(self.compiled, c)
        } else {
            Law::inverse_initial(self.compiled, c, false)
        };
    }
}

#[derive(Debug, Clone)]
pub struct TwoParamControl {
    blocks: [[u8; 14]; 2],
    compiled: [StandardBlock; 2],
    pivot: i16,
    pub initials: [i32; 2],
    pub effective: [i32; 2],
    pub constructor_commands: [i16; 4],
}

impl TwoParamControl {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        assert!(p.family == OwnerFamily::TwoParam64 && p.blocks.len() == 2);
        let blocks = [p.blocks[0], p.blocks[1]];
        let compiled = [Law::amplitude(&blocks[0]), Law::amplitude(&blocks[1])];
        let pivot = Law::s16((blocks[0][13] as i32) << 8);
        let mut s = Self {
            blocks,
            compiled,
            pivot,
            initials: [0, 0],
            effective: [0, 0],
            constructor_commands: [0; 4],
        };
        s.refresh_initial(c);
        let even = s.command(1, c);
        let odd = s.command(2, c);
        s.constructor_commands = [even, even, odd, odd];
        s
    }

    pub fn command(&mut self, record: usize, c: &OriginalOwnerCommandContext) -> i16 {
        let i = record - 1;
        self.effective[i] = Law::depth_and_effective(&self.blocks[i], self.compiled[i], self.initials[i], c);
        Law::amp_code(Law::clamp_i32(self.effective[i], -19200, 4800))
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        for i in 0..2 {
            self.initials[i] = (self.compiled[i].base as i32)
                .wrapping_add(Law::breakpoint_key(self.compiled[i].key_scale, self.pivot, c))
                .wrapping_sub(Law::q(c.inverse_velocity, self.compiled[i].velocity) as i32);
        }
    }
}

#[derive(Debug, Clone)]
pub struct LowpassShapeModControl {
    blocks: [[u8; 14]; 3],
    f1: StandardBlock,
    f2: StandardBlock,
    f3: StandardBlock,
    x3: i16,
    pub i1: i32,
    pub i2: i32,
    pub i3: i32,
    pub e1: i32,
    pub e2: i32,
    pub e3: i32,
    pub constructor_commands: [i16; 6],
}

impl LowpassShapeModControl {
    pub fn new(
        p: &OriginalOwnerCommandParameters,
        c: &OriginalOwnerCommandContext,
        attack_velocity: i16,
    ) -> Self {
        assert!(p.family == OwnerFamily::LowpassShapeMod69 && p.blocks.len() == 3);
        let blocks = [p.blocks[0], p.blocks[1], p.blocks[2]];
        let f1 = Law::frequency(&blocks[0]);
        let f2 = Law::oscillator_pitch_compiled(&blocks[1]);
        let f3 = Law::amplitude(&blocks[2]);
        let x3 = Law::s16((blocks[2][13] as i32) << 8);
        let mut s = Self {
            blocks,
            f1,
            f2,
            f3,
            x3,
            i1: 0,
            i2: 0,
            i3: 0,
            e1: 0,
            e2: 0,
            e3: 0,
            constructor_commands: [0; 6],
        };
        s.refresh_initial(c, attack_velocity);
        let c1 = s.command(1, c);
        let c2 = s.command(2, c);
        let c3 = s.command(3, c);
        s.constructor_commands = [c1, c1, c2, c2, c3, c3];
        s
    }

    pub fn effective(&self) -> [i32; 3] {
        [self.e1, self.e2, self.e3]
    }

    pub fn command(&mut self, record: usize, c: &OriginalOwnerCommandContext) -> i16 {
        match record {
            1 => {
                self.e1 = Law::depth_and_effective(&self.blocks[0], self.f1, self.i1, c);
                Law::signed_table(OwnerTable::SharedFilter, Law::clamp_i32(self.e1, -4177, 7660))
            }
            2 => {
                self.e2 = Law::depth_and_effective(&self.blocks[1], self.f2, self.i2, c)
                    .wrapping_add(c.record1_live as i32);
                Law::wave_command(self.e2)
            }
            _ => {
                self.e3 = Law::depth_and_effective(&self.blocks[2], self.f3, self.i3, c);
                Law::amp_code(Law::clamp_i32(self.e3, -19200, 4800))
            }
        }
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext, attack_velocity: i16) {
        let mut a = c.clone();
        a.positive_velocity = attack_velocity;
        self.i1 = Law::positive_initial(self.f1, &a);
        self.i2 = Law::oscillator_pitch_initial(&self.blocks[1], self.f2, c);
        self.i3 = (self.f3.base as i32)
            .wrapping_add(Law::breakpoint_key(self.f3.key_scale, self.x3, c))
            .wrapping_sub(Law::q(c.inverse_velocity, self.f3.velocity) as i32);
    }
}

#[derive(Debug, Clone)]
pub struct ShapeModControl {
    blocks: [[u8; 14]; 3],
    f1: StandardBlock,
    f2: StandardBlock,
    f3: StandardBlock,
    x2: i16,
    getter_high: i16,
    pub getter_low: i16,
    pub i1: i32,
    pub i2: i32,
    pub i3: i32,
    pub e1: i32,
    pub e2: i32,
    pub e3: i32,
    pub constructor_commands: [i16; 6],
}

impl ShapeModControl {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        assert!(matches!(
            p.family,
            OwnerFamily::Oscillator66
                | OwnerFamily::Oscillator67
                | OwnerFamily::Oscillator68
                | OwnerFamily::AmpMod72
        ));
        let blocks = [p.blocks[0], p.blocks[1], p.blocks[2]];
        let f1 = Law::oscillator_pitch_compiled(&blocks[0]);
        let f2 = Law::amplitude(&blocks[1]);
        let f3 = Law::amplitude(&blocks[2]);
        let x2 = Law::s16((blocks[1][13] as i32) << 8);
        let (getter_high, getter_low) = Law::getter(&blocks[2], c);
        let mut s = Self {
            blocks,
            f1,
            f2,
            f3,
            x2,
            getter_high,
            getter_low,
            i1: 0,
            i2: 0,
            i3: 0,
            e1: 0,
            e2: 0,
            e3: 0,
            constructor_commands: [0; 6],
        };
        s.refresh_initial(c);
        let c1 = s.command(1, c);
        let c2 = s.command(2, c);
        let _ = s.command(3, c);
        let after = Law::amp_code(Law::clamp_i32(s.e3.wrapping_add(c.envelope_after as i32), -19200, 4800));
        let before = Law::amp_code(Law::clamp_i32(s.e3.wrapping_add(c.envelope_before as i32), -19200, 4800));
        s.constructor_commands = [c1, c1, c2, c2, after, before];
        s
    }

    pub fn command(&mut self, record: usize, c: &OriginalOwnerCommandContext) -> i16 {
        match record {
            1 => {
                self.e1 = Law::depth_and_effective(&self.blocks[0], self.f1, self.i1, c)
                    .wrapping_add(c.record1_live as i32);
                Law::wave_command(self.e1)
            }
            2 => {
                self.e2 = Law::depth_and_effective(&self.blocks[1], self.f2, self.i2, c);
                Law::amp_code(Law::clamp_i32(self.e2, -19200, 4800))
            }
            _ => {
                self.e3 = Law::depth_and_effective(&self.blocks[2], self.f3, self.i3, c)
                    .wrapping_add(c.record3_initial as i32)
                    .wrapping_add(self.getter_high as i32);
                Law::amp_code(Law::clamp_i32(self.e3.wrapping_add(c.record3_live as i32), -19200, 4800))
            }
        }
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        self.i1 = Law::oscillator_pitch_initial(&self.blocks[0], self.f1, c);
        self.i2 = (self.f2.base as i32)
            .wrapping_add(Law::breakpoint_key(self.f2.key_scale, self.x2, c))
            .wrapping_sub(Law::q(c.inverse_velocity, self.f2.velocity) as i32);
        self.i3 = Law::inverse_initial(self.f3, c, true);
    }
}

#[derive(Debug, Clone)]
pub struct Shape2Control {
    blocks: [[u8; 14]; 2],
    f1: StandardBlock,
    f2: StandardBlock,
    getter_high: i16,
    pub getter_low: i16,
    pub i1: i32,
    pub i2: i32,
    pub e1: i32,
    pub e2: i32,
    pub constructor_commands: [i16; 4],
}

impl Shape2Control {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        assert!(p.family == OwnerFamily::Shape2_74 && p.blocks.len() == 2);
        let blocks = [p.blocks[0], p.blocks[1]];
        let f1 = Law::shape_compiled(&blocks[0]);
        let f2 = Law::amplitude(&blocks[1]);
        let (getter_high, getter_low) = Law::getter(&blocks[1], c);
        let mut s = Self {
            blocks,
            f1,
            f2,
            getter_high,
            getter_low,
            i1: 0,
            i2: 0,
            e1: 0,
            e2: 0,
            constructor_commands: [0; 4],
        };
        s.refresh_initial(c);
        let c1 = s.command(1, c);
        let _ = s.command(2, c);
        let after = Law::amp_code(Law::clamp_i32(s.e2.wrapping_add(c.envelope_after as i32), -19200, 4800));
        let before = Law::amp_code(Law::clamp_i32(s.e2.wrapping_add(c.envelope_before as i32), -19200, 4800));
        s.constructor_commands = [c1, c1, after, before];
        s
    }

    pub fn command(&mut self, record: usize, c: &OriginalOwnerCommandContext) -> i16 {
        if record == 1 {
            self.e1 = Law::depth_and_effective(&self.blocks[0], self.f1, self.i1, c);
            return Law::shaper_command(self.e1);
        }
        self.e2 = Law::depth_and_effective(&self.blocks[1], self.f2, self.i2, c)
            .wrapping_add(c.initial_envelope as i32)
            .wrapping_add(self.getter_high as i32);
        Law::amp_code(Law::clamp_i32(self.e2.wrapping_add(c.live_envelope as i32), -19200, 4800))
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        self.i1 = (self.f1.base as i32)
            .wrapping_add(Law::shape_key(&self.blocks[0], c))
            .wrapping_add(Law::q(c.positive_velocity, self.f1.velocity) as i32);
        self.i2 = Law::inverse_initial(self.f2, c, true);
    }
}

#[derive(Debug, Clone)]
pub struct FourPoleControl {
    blocks: Vec<[u8; 14]>,
    f1: StandardBlock,
    f2: StandardBlock,
    f3: StandardBlock,
    f4: StandardBlock,
    pub i1: i32,
    pub i2: i32,
    pub i3: i32,
    pub i4: i32,
    getter_high: i16,
    uses_width: bool,
    single_section: bool,
    gain_record3: bool,
    filter_only: bool,
    eq_pair: bool,
    stim: bool,
    lp_gate: bool,
    one_pole: bool,
    band2_pair: bool,
    breakpoint2: i16,
    pub getter_low: i16,
    pub constructor_side_write: i16,
    pub constructor_commands: Vec<i16>,
    pub e1: i32,
    pub e2: i32,
    pub e3: i32,
    pub e4: i32,
    pub primary: i16,
}

impl FourPoleControl {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        let band2_pair = p.family == OwnerFamily::Band2Pair;
        let single_section = p.family == OwnerFamily::Lp2Res73 || band2_pair;
        let lp_gate = p.family == OwnerFamily::LpGate57;
        let stim = p.family == OwnerFamily::Stim12;
        let eq_pair = matches!(p.family, OwnerFamily::ParaMid51 | OwnerFamily::EqShelf);
        let one_pole = p.family == OwnerFamily::OnePole;
        let filter_only = one_pole
            || matches!(p.family, OwnerFamily::Lowpass2 | OwnerFamily::Band345)
            || eq_pair;
        let gain_record3 = matches!(
            p.family,
            OwnerFamily::ParametricEq13 | OwnerFamily::SteepBass14
        ) || stim;
        let uses_width = matches!(
            p.family,
            OwnerFamily::TwinPeaks55
                | OwnerFamily::TwinPeaks56
                | OwnerFamily::ParametricEq13
                | OwnerFamily::Band345
        );
        let blocks = p.blocks.clone();
        let breakpoint2 = if stim { Law::s16((blocks[1][13] as i32) << 8) } else { 0 };
        let f1 = Law::frequency(&blocks[0]);
        let f4 = if filter_only { f1 } else { Law::amplitude(p.terminal_block()) };
        let f3 = if single_section || filter_only || lp_gate {
            f1
        } else if gain_record3 {
            Law::amplitude(&blocks[2])
        } else {
            Law::frequency(&blocks[2])
        };
        let f2 = if one_pole || single_section || lp_gate {
            f4
        } else if eq_pair || stim {
            Law::amplitude(&blocks[1])
        } else if uses_width {
            let b = &blocks[1];
            let minimum = Law::width_scale(b[7]);
            StandardBlock {
                base: Law::signed_table(OwnerTable::WidthBase, b[0] as i32),
                key_scale: Law::s16(Law::s8(b[2]) * 12 / 5),
                velocity: Law::width_scale(b[3]),
                source: Law::width_scale(b[5]),
                delta: Law::width_scale(b[8]).wrapping_sub(minimum),
                minimum,
            }
        } else {
            let b = &blocks[1];
            let minimum = Law::s16(100 * Law::s8(b[7]));
            StandardBlock {
                base: Law::s16(100 * Law::s8(b[0])),
                key_scale: Law::s16(4 * Law::s8(b[2])),
                velocity: Law::s16(100 * Law::s8(b[3])),
                source: Law::s16(100 * Law::s8(b[5])),
                delta: Law::s16(100 * Law::s8(b[8])).wrapping_sub(minimum),
                minimum,
            }
        };
        let (getter_high, getter_low) = if filter_only {
            (0, 0)
        } else {
            Law::getter(p.terminal_block(), c)
        };
        let mut s = Self {
            blocks,
            f1,
            f2,
            f3,
            f4,
            i1: 0,
            i2: 0,
            i3: 0,
            i4: 0,
            getter_high,
            uses_width,
            single_section,
            gain_record3,
            filter_only,
            eq_pair,
            stim,
            lp_gate,
            one_pole,
            band2_pair,
            breakpoint2,
            getter_low,
            constructor_side_write: 0,
            constructor_commands: Vec::new(),
            e1: 0,
            e2: 0,
            e3: 0,
            e4: 0,
            primary: 0,
        };
        s.refresh_initial(c);
        if lp_gate {
            let _ = s.command(1, c);
            let after = Law::signed_table(
                OwnerTable::SharedFilter,
                Law::clamp_i32(s.e1.wrapping_add(c.envelope_after as i32), -4177, 7660),
            );
            let before = Law::signed_table(
                OwnerTable::SharedFilter,
                Law::clamp_i32(s.e1.wrapping_add(c.envelope_before as i32), -4177, 7660),
            );
            let gain = s.command(2, c);
            s.constructor_commands = vec![after, before, gain, gain];
            s.constructor_side_write = s.e1 as i16;
            return s;
        }
        let a = s.command(1, c);
        let mut filter_commands = vec![a, a];
        if one_pole {
            s.constructor_commands = filter_commands;
            return s;
        }
        let b2 = s.command(2, c);
        if filter_only {
            filter_commands.extend_from_slice(&[b2, b2]);
            s.constructor_commands = filter_commands;
            return s;
        }
        if !single_section {
            let d = s.command(3, c);
            filter_commands.extend_from_slice(&[b2, b2, d, d]);
            let _ = s.command(4, c);
        }
        let before = Law::amp_code(Law::clamp_i32(s.e4.wrapping_add(c.envelope_before as i32), -19200, 4800));
        let after = Law::amp_code(Law::clamp_i32(s.e4.wrapping_add(c.envelope_after as i32), -19200, 4800));
        filter_commands.extend_from_slice(&[after, before]);
        s.constructor_commands = filter_commands;
        s.constructor_side_write = s.e4 as i16;
        s
    }

    pub fn command(&mut self, record: usize, c: &OriginalOwnerCommandContext) -> i16 {
        match record {
            1 => {
                self.e1 = Law::depth_and_effective(&self.blocks[0], self.f1, self.i1, c);
                if self.band2_pair || self.one_pole || self.eq_pair || self.stim {
                    return Law::signed_table(OwnerTable::SharedFilter, Law::clamp_i32(self.e1, -4177, 7660));
                }
                if self.single_section {
                    return Law::signed_table(OwnerTable::Lp2Res, Law::clamp_i32(self.e1, -4177, 7093));
                }
                if self.lp_gate {
                    return Law::signed_table(
                        OwnerTable::SharedFilter,
                        Law::clamp_i32(self.e1.wrapping_add(c.live_envelope as i32), -4177, 7660),
                    );
                }
                let p = Law::clamp_i32(self.e1, -3137, 7370);
                self.primary = Law::signed_table(OwnerTable::PrimaryState, p);
                Law::signed_table(OwnerTable::PrimaryCommand, p)
            }
            2 => {
                if self.single_section {
                    return self.terminal_command(c);
                }
                if self.lp_gate {
                    self.e4 = Law::depth_and_effective(&self.blocks[1], self.f4, self.i4, c)
                        .wrapping_add(c.voice82 as i32)
                        .wrapping_add(self.getter_high as i32);
                    return Law::amp_code(Law::clamp_i32(self.e4, -19200, 4800));
                }
                self.e2 = Law::depth_and_effective(&self.blocks[1], self.f2, self.i2, c);
                if self.eq_pair || self.stim {
                    return Law::amp_code(Law::clamp_i32(self.e2, -19200, 4800));
                }
                if self.uses_width {
                    let offset = Law::signed_table(OwnerTable::WidthOffset, Law::clamp_i32(self.e2, 0, 6000));
                    return Law::signed_table(
                        OwnerTable::SharedFilter,
                        Law::clamp_i32(self.e1.wrapping_add(offset as i32), -4177, 7368),
                    );
                }
                let correction = Law::signed_table(
                    OwnerTable::ResonanceCorrection,
                    Law::clamp_i32(self.e2, -2400, 4800),
                );
                Law::signed_table(
                    OwnerTable::ResonanceCommand,
                    Law::clamp_i32((correction as i32).wrapping_add(self.primary as i32), -3600, 15600),
                )
            }
            3 => {
                self.e3 = Law::depth_and_effective(&self.blocks[2], self.f3, self.i3, c);
                if self.gain_record3 {
                    return Law::amp_code(Law::clamp_i32(self.e3, -19200, 4800));
                }
                Law::signed_table(
                    OwnerTable::SharedFilter,
                    Law::clamp_i32(self.e1.wrapping_add(self.e3), -4177, 7660),
                )
            }
            4 => self.terminal_command(c),
            _ => panic!("four-pole record must be 1..=4"),
        }
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        self.i1 = if self.lp_gate {
            Law::inverse_initial(self.f1, c, false)
        } else {
            Law::positive_initial(self.f1, c)
        };
        if self.one_pole {
            return;
        }
        self.i2 = if self.eq_pair {
            Law::inverse_initial(self.f2, c, false)
        } else if self.stim {
            (self.f2.base as i32)
                .wrapping_add(Law::breakpoint_key(self.f2.key_scale, self.breakpoint2, c))
                .wrapping_add(Law::q(c.positive_velocity, self.f2.velocity) as i32)
        } else {
            Law::positive_initial(self.f2, c)
        };
        self.i3 = Law::positive_initial(self.f3, c);
        self.i4 = if self.filter_only {
            0
        } else {
            Law::inverse_initial(self.f4, c, true)
        };
    }

    fn terminal_command(&mut self, c: &OriginalOwnerCommandContext) -> i16 {
        let last = self.blocks.last().unwrap();
        self.e4 = Law::depth_and_effective(last, self.f4, self.i4, c)
            .wrapping_add(c.initial_envelope as i32)
            .wrapping_add(self.getter_high as i32);
        Law::amp_code(Law::clamp_i32(self.e4.wrapping_add(c.live_envelope as i32), -19200, 4800))
    }
}

#[derive(Debug, Clone)]
pub struct ShaperControl {
    block: [u8; 14],
    compiled: StandardBlock,
    pub initial: i32,
    pub constructor_command: i16,
    pub effective: i32,
}

impl ShaperControl {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        assert!(p.family == OwnerFamily::Shaper19 && p.blocks.len() == 1);
        let block = p.blocks[0];
        let compiled = Law::shape_compiled(&block);
        let initial = (compiled.base as i32)
            .wrapping_add(Law::shape_key(&block, c))
            .wrapping_add(Law::q(c.positive_velocity, compiled.velocity) as i32);
        let e = Law::depth_and_effective(&block, compiled, initial, c);
        let constructor_command = Law::shaper_command(e);
        Self { block, compiled, initial, constructor_command, effective: e }
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        self.initial = (self.compiled.base as i32)
            .wrapping_add(Law::shape_key(&self.block, c))
            .wrapping_add(Law::q(c.positive_velocity, self.compiled.velocity) as i32);
    }

    pub fn command(&mut self, c: &OriginalOwnerCommandContext) -> i16 {
        self.effective = Law::depth_and_effective(&self.block, self.compiled, self.initial, c);
        Law::shaper_command(self.effective)
    }
}

#[derive(Debug, Clone)]
pub struct DistWrapControl {
    block: [u8; 14],
    compiled: StandardBlock,
    pub initial: i32,
    pub constructor_command: i16,
    pub effective: i32,
}

impl DistWrapControl {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        assert!(matches!(p.family, OwnerFamily::Dist20 | OwnerFamily::Wrap31) && p.blocks.len() == 1);
        let block = p.blocks[0];
        let compiled = Law::dist_wrap_compiled(&block, p.family == OwnerFamily::Wrap31);
        let initial = (compiled.base as i32)
            .wrapping_add(Law::dist_wrap_key(&block, c))
            .wrapping_sub(Law::q(c.inverse_velocity, compiled.velocity) as i32);
        let e = Law::depth_and_effective(&block, compiled, initial, c);
        let constructor_command = Law::amp_code(Law::clamp_i32(e, -19200, 4800));
        Self { block, compiled, initial, constructor_command, effective: e }
    }

    pub fn command(&mut self, c: &OriginalOwnerCommandContext) -> i16 {
        self.effective = Law::depth_and_effective(&self.block, self.compiled, self.initial, c);
        Law::amp_code(Law::clamp_i32(self.effective, -19200, 4800))
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        self.initial = (self.compiled.base as i32)
            .wrapping_add(Law::dist_wrap_key(&self.block, c))
            .wrapping_sub(Law::q(c.inverse_velocity, self.compiled.velocity) as i32);
    }
}

#[derive(Debug, Clone)]
pub struct PwmControl {
    block: [u8; 14],
    compiled: StandardBlock,
    pub initial: i32,
    pub constructor_command: i16,
    pub effective: i32,
}

impl PwmControl {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        assert!(p.family == OwnerFamily::Pwm22 && p.blocks.len() == 1);
        let block = p.blocks[0];
        let compiled = Law::pwm_compiled(&block);
        let initial = Law::positive_initial(compiled, c);
        let e = Law::depth_and_effective(&block, compiled, initial, c);
        let constructor_command = Law::pwm_command(e);
        Self { block, compiled, initial, constructor_command, effective: e }
    }

    pub fn command(&mut self, c: &OriginalOwnerCommandContext) -> i16 {
        self.effective = Law::depth_and_effective(&self.block, self.compiled, self.initial, c);
        Law::pwm_command(self.effective)
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        self.initial = Law::positive_initial(self.compiled, c);
    }
}

#[derive(Debug, Clone)]
pub struct WaveOscillatorControl {
    block: [u8; 14],
    compiled: StandardBlock,
    pub low_frequency: bool,
    pub initial: i32,
    pub constructor_command: i16,
    pub effective: i32,
}

impl WaveOscillatorControl {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        assert!(matches!(p.family, OwnerFamily::WaveOscillator | OwnerFamily::LfOscillator) && p.blocks.len() == 1);
        let block = p.blocks[0];
        let low_frequency = p.family == OwnerFamily::LfOscillator;
        let compiled = if low_frequency {
            Law::lf_compiled(&block)
        } else {
            Law::oscillator_pitch_compiled(&block)
        };
        let initial = if low_frequency {
            Law::positive_initial(compiled, c)
        } else {
            Law::oscillator_pitch_initial(&block, compiled, c)
        };
        let e = Law::depth_and_effective(&block, compiled, initial, c)
            .wrapping_add(if low_frequency { 0 } else { c.record1_live as i32 });
        let constructor_command = if low_frequency {
            Law::lf_command(e)
        } else {
            Law::wave_command(e)
        };
        Self { block, compiled, low_frequency, initial, constructor_command, effective: e }
    }

    pub fn command(&mut self, c: &OriginalOwnerCommandContext) -> i16 {
        self.effective = Law::depth_and_effective(&self.block, self.compiled, self.initial, c)
            .wrapping_add(if self.low_frequency { 0 } else { c.record1_live as i32 });
        if self.low_frequency {
            Law::lf_command(self.effective)
        } else {
            Law::wave_command(self.effective)
        }
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        self.initial = if self.low_frequency {
            Law::positive_initial(self.compiled, c)
        } else {
            Law::oscillator_pitch_initial(&self.block, self.compiled, c)
        };
    }
}

#[derive(Debug, Clone)]
pub struct BalanceControl {
    position_block: [u8; 14],
    gain_block: [u8; 14],
    pos: StandardBlock,
    amp: StandardBlock,
    pub position_initial: i32,
    pub gain_initial: i32,
    reads_d4: bool,
    position_route_high: i16,
    gain_route_high: i16,
    pub constructor_commands: [i16; 4],
    pub position: i32,
    pub gain_base: i32,
    pub lower_attenuation: i16,
    pub upper_attenuation: i16,
}

impl BalanceControl {
    pub fn new(p: &OriginalOwnerCommandParameters, c: &OriginalOwnerCommandContext) -> Self {
        assert!(matches!(p.family, OwnerFamily::Balance39 | OwnerFamily::Panner40));
        let position_block = p.blocks[0];
        let gain_block = p.blocks[1];
        let reads_d4 = p.family == OwnerFamily::Balance39;
        let pos_min = Law::s16(20 * Law::s8(position_block[7]));
        let pos = StandardBlock {
            base: Law::s16(10 * Law::s8(position_block[0])),
            key_scale: Law::s16(2 * Law::s8(position_block[2])),
            velocity: Law::s16(20 * Law::s8(position_block[3])),
            source: Law::s16(20 * Law::s8(position_block[5])),
            delta: Law::s16(20 * Law::s8(position_block[8])).wrapping_sub(pos_min),
            minimum: pos_min,
        };
        let amp = Law::amplitude(&gain_block);
        let position_initial = Law::positive_initial(pos, c);
        let gain_initial = Law::inverse_initial(amp, c, true);
        let mut s = Self {
            position_block,
            gain_block,
            pos,
            amp,
            position_initial,
            gain_initial,
            reads_d4,
            position_route_high: c.position_route_high,
            gain_route_high: c.gain_route_high,
            constructor_commands: [0; 4],
            position: 0,
            gain_base: 0,
            lower_attenuation: 0,
            upper_attenuation: 0,
        };
        s.update_position(c);
        let c0 = s.command_wire(s.lower_attenuation, s.position_route_high, c.startup_addition_b, 0, c);
        let c1 = s.command_wire(s.lower_attenuation, s.position_route_high, c.startup_addition_a, 0, c);
        let c2 = s.command_wire(s.upper_attenuation, s.gain_route_high, c.startup_addition_b, 0, c);
        let c3 = s.command_wire(s.upper_attenuation, s.gain_route_high, c.startup_addition_a, 0, c);
        s.constructor_commands = [c0, c1, c2, c3];
        s
    }

    pub fn refresh_initial(&mut self, c: &OriginalOwnerCommandContext) {
        self.position_initial = Law::positive_initial(self.pos, c);
        self.gain_initial = Law::inverse_initial(self.amp, c, true);
    }

    pub fn update_position(&mut self, c: &OriginalOwnerCommandContext) {
        let mut effective = Law::depth_and_effective(&self.position_block, self.pos, self.position_initial, c);
        let ch = if self.reads_d4 { c.channel_d4 } else { c.channel_d2 };
        effective = effective.wrapping_add((ch >> 4) as i32);
        self.position = effective;
        let index = Law::clamp_i32(effective, -1000, 1000);
        self.lower_attenuation = OriginalTerminalAmpParameters::attenuation(index);
        self.upper_attenuation = OriginalTerminalAmpParameters::attenuation(-index);
    }

    pub fn command(&mut self, record: usize, c: &OriginalOwnerCommandContext) -> i16 {
        assert!(record == 1 || record == 2);
        if record == 1 {
            self.command_wire(self.lower_attenuation, self.position_route_high, 0, c.live_envelope, c)
        } else {
            self.command_wire(self.upper_attenuation, self.gain_route_high, 0, c.live_envelope, c)
        }
    }

    fn command_wire(
        &mut self,
        attenuation: i16,
        route: i16,
        addition: i16,
        envelope: i16,
        c: &OriginalOwnerCommandContext,
    ) -> i16 {
        self.gain_base = Law::depth_and_effective(&self.gain_block, self.amp, self.gain_initial, c)
            .wrapping_add(c.mid_chain_gain as i32);
        let sum = self
            .gain_base
            .wrapping_add(envelope as i32)
            .wrapping_sub(attenuation as i32)
            .wrapping_add(route as i32)
            .wrapping_add(addition as i32);
        Law::amp_code(Law::clamp_i32(sum, -19200, 4800))
    }
}
