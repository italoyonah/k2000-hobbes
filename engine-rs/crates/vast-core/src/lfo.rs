//! Control-word K2000 LFO (`LFOControlWords.swift`) and LF oscillator page tables
//! (`OriginalLowFrequencyOscillator.swift`).

use crate::firmware_control::FirmwareControl;
use crate::fun::{FunCallbackScratch, FunFunctions, FunSourceMemory};


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LfoConfig {
    pub shape_raw: i32,
    pub min_rate: i32,
    pub max_rate: i32,
    pub phase: i32,
    pub rate_control: usize,
    pub active: bool,
}

impl Default for LfoConfig {
    fn default() -> Self {
        Self {
            shape_raw: 0,
            min_rate: 0,
            max_rate: 0,
            phase: 0,
            rate_control: 0,
            active: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LfoControlWords {
    pub shape: i32,
    pub minimum: i32,
    pub span: i32,
    pub phase_word: i32,
    pub output_word: i32,
}

impl LfoControlWords {
    pub const MINIMUM_INCREMENT_INDEX: i32 = -14401;
    pub const MAXIMUM_INCREMENT_INDEX: i32 = -1200;

    pub const SHAPES: [i32; 26] = [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 34, 35, 38,
        39,
    ];

    pub fn new(shape_raw: i32, min_rate: i32, max_rate: i32, start_phase: i32) -> Option<Self> {
        let mut lfo = Self {
            shape: 1,
            minimum: -14401,
            span: 0,
            phase_word: 0,
            output_word: 0,
        };
        if lfo.configure(shape_raw, min_rate, max_rate, start_phase, true) {
            Some(lfo)
        } else {
            None
        }
    }

    #[inline(always)]
    pub fn value(&self) -> f32 {
        (self.output_word as f32) / 32_768.0
    }

    #[inline(always)]
    pub fn phase_value(&self) -> f32 {
        (self.phase_word as f32) / 32_768.0
    }

    #[inline(always)]
    pub const fn phase_and_output_long(&self) -> i32 {
        FunSourceMemory::packed(self.phase_word, self.output_word)
    }

    pub fn configure(
        &mut self,
        shape_raw: i32,
        min_rate: i32,
        max_rate: i32,
        start_phase: i32,
        reset: bool,
    ) -> bool {
        if !(0..=255).contains(&min_rate) || !(0..=255).contains(&max_rate) {
            return false;
        }
        self.shape = if Self::SHAPES.contains(&shape_raw) { shape_raw } else { 1 };
        self.minimum = Self::RATE_WORDS[min_rate as usize] as i32;
        let difference = (Self::RATE_WORDS[max_rate as usize] as i32) - self.minimum;
        self.span = if difference > 0 { difference + 1 } else { difference };
        if reset {
            self.phase_word = FunFunctions::word(((start_phase & 3) * 16384) as i64);
            let mut scratch = FunCallbackScratch::default();
            self.publish_waveform(&mut scratch, 0);
        }
        true
    }

    #[inline(always)]
    fn increment_at(index: i32) -> u16 {
        let off = ((index - Self::MINIMUM_INCREMENT_INDEX) as usize) * 2;
        let b = krz_format::LFO_INCREMENTS_BIN;
        u16::from_be_bytes([b[off], b[off + 1]])
    }

    pub fn tick(&mut self, control_word: i32, scratch: &mut FunCallbackScratch) -> Option<i32> {
        let control = FunFunctions::word(control_word as i64) as i64;
        let magnitude = if control < 0 { FunFunctions::word(!control) as i64 } else { control };
        let rate_product = (magnitude * (self.span as i64) * 2) as i32;
        let index = FunFunctions::word((rate_product >> 16) as i64 + self.minimum as i64);
        if !(Self::MINIMUM_INCREMENT_INDEX..=Self::MAXIMUM_INCREMENT_INDEX).contains(&index) {
            return None;
        }
        let increment = Self::increment_at(index) as i32;
        scratch.d0 = FunCallbackScratch::replacing_word(
            FunCallbackScratch::swap(rate_product as u32),
            increment,
        );
        self.phase_word = FunFunctions::word(self.phase_word as i64 + increment as i64);
        self.publish_waveform(scratch, increment);
        Some(self.output_word)
    }

    fn publish_waveform(&mut self, scratch: &mut FunCallbackScratch, increment: i32) {
        let pw = self.phase_word as i64;
        match self.shape {
            1 | 2 => {
                let magnitude = if pw < 0 { FunFunctions::word(!pw) as i64 } else { pw };
                let product = (pw * (magnitude ^ 32767) * if self.shape == 1 { 8 } else { 4 }) as i32;
                scratch.d0 = FunCallbackScratch::swap(product as u32);
                scratch.d1 = FunCallbackScratch::replacing_word(scratch.d1, self.phase_word);
                self.output_word =
                    FunFunctions::word((product >> 16) as i64 + if self.shape == 2 { 16384 } else { 0 });
                scratch.d0 = FunCallbackScratch::replacing_word(scratch.d0, self.output_word);
            }
            3 | 4 => {
                self.output_word = if pw < 0 {
                    if self.shape == 3 { -32767 } else { 0 }
                } else {
                    32767
                };
                scratch.d0 = FunCallbackScratch::replacing_word(scratch.d0, increment);
            }
            5 | 6 => {
                let doubled = pw * 2;
                let folded = if !(-32768..=32767).contains(&doubled) {
                    FunFunctions::word(!doubled)
                } else {
                    FunFunctions::word(doubled)
                };
                self.output_word = if self.shape == 5 { folded } else { (folded >> 1) + 16384 };
                scratch.d0 = FunCallbackScratch::replacing_word(scratch.d0, self.output_word);
            }
            7 | 8 | 9 | 10 => {
                let saw = if self.shape == 9 || self.shape == 10 {
                    FunFunctions::word(!pw)
                } else {
                    self.phase_word
                };
                self.output_word = if self.shape == 8 || self.shape == 10 {
                    (saw >> 1) + 16384
                } else {
                    saw
                };
                scratch.d0 = FunCallbackScratch::replacing_word(scratch.d0, self.output_word);
            }
            _ => {
                let count = match self.shape {
                    20 | 21 => 3,
                    22 | 23 => 4,
                    24 | 25 => 5,
                    26 | 27 => 6,
                    28 | 29 => 7,
                    30 | 31 => 8,
                    34 | 35 => 10,
                    38 | 39 => 12,
                    _ => unreachable!(),
                };
                let grid = FunFunctions::QUANTIZER_GRIDS[(count + 15) as usize];
                let quantized = grid
                    .iter()
                    .rev()
                    .find(|&&(thresh, _)| self.phase_word >= thresh as i32)
                    .unwrap()
                    .1 as i32;
                self.output_word = if (self.shape & 1) == 1 {
                    (quantized >> 1) + 16384
                } else {
                    quantized
                };
                scratch.d0 = FunCallbackScratch::replacing_word(scratch.d0, self.output_word);
            }
        }
    }

    pub const RATE_WORDS: [i16; 256] = [
        -14401,-14400,-13541,-12840,-12343,-11957,-11642,-11375,-11144,-10940,-10758,-10593,-10443,-10304,-10176,-10056,
        -9945,-9840,-9741,-9647,-9559,-9172,-8857,-8590,-8359,-8155,-7972,-7807,-7657,-7518,-7390,-7271,
        -7159,-7054,-6955,-6861,-6773,-6608,-6457,-6318,-6190,-6071,-5959,-5854,-5755,-5661,-5573,-5488,
        -5408,-5331,-5257,-5186,-5118,-5053,-4990,-4929,-4871,-4814,-4759,-4706,-4654,-4604,-4555,-4508,
        -4461,-4416,-4373,-4330,-4288,-4247,-4208,-4169,-4131,-4093,-4057,-4021,-3986,-3952,-3918,-3885,
        -3853,-3821,-3790,-3759,-3729,-3700,-3671,-3642,-3614,-3586,-3559,-3532,-3506,-3480,-3454,-3429,
        -3404,-3379,-3355,-3331,-3308,-3284,-3261,-3239,-3216,-3194,-3173,-3151,-3130,-3109,-3088,-3068,
        -3047,-3027,-3008,-2988,-2969,-2950,-2931,-2912,-2893,-2875,-2857,-2839,-2821,-2804,-2786,-2752,
        -2718,-2685,-2653,-2621,-2590,-2559,-2529,-2500,-2471,-2442,-2414,-2386,-2359,-2332,-2306,-2280,
        -2254,-2229,-2204,-2179,-2155,-2131,-2108,-2084,-2061,-2039,-2016,-1994,-1973,-1951,-1930,-1909,
        -1888,-1868,-1847,-1827,-1808,-1788,-1769,-1750,-1731,-1712,-1693,-1675,-1657,-1639,-1621,-1604,
        -1586,-1544,-1502,-1461,-1421,-1382,-1344,-1307,-1271,-1235,-1200,-1200,-1200,-1200,-1200,-1200,
        -1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,
        -1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,
        -1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,
        -1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,-1200,
    ];
}

/// Original `lfosc` compiler/constructor/live command arithmetic (`OriginalLowFrequencyOscillator.swift`).
#[derive(Debug, Clone, Copy)]
pub struct OriginalLowFrequencyOscillator {
    pub raw: [u8; 14],
}

impl OriginalLowFrequencyOscillator {
    pub fn from_slice(slice: &[u8]) -> Option<Self> {
        let raw: [u8; 14] = slice.try_into().ok()?;
        Some(Self { raw })
    }

    #[inline(always)]
    pub fn initial_base(&self) -> i16 {
        let coarse = if self.raw[0] < 4 {
            [-21447i16, -17461, -13475, -9488][self.raw[0] as usize]
        } else {
            -5502i16
        };
        coarse.wrapping_add(Self::FINE[self.raw[1] as usize])
    }

    pub fn initial_command(&self, key_cache_word: i16, velocity_cache_word: i16) -> i32 {
        (self.initial_base() as i32)
            + (((key_cache_word as i32) * (Self::KEY[self.raw[2] as usize] as i32)) >> 8)
            + (FirmwareControl::modulation(velocity_cache_word, Self::DEPTH[self.raw[3] as usize]) as i32)
    }

    pub fn command(&self, initial: i32, source1: i16, depth_source: i16, source2: i16) -> i32 {
        let minimum = Self::DEPTH[self.raw[7] as usize];
        let delta = Self::DEPTH[self.raw[8] as usize].wrapping_sub(minimum);
        let depth = FirmwareControl::modulation(depth_source, delta).wrapping_add(minimum);
        let sum = initial
            + (FirmwareControl::modulation(source1, Self::DEPTH[self.raw[5] as usize]) as i32)
            + (FirmwareControl::modulation(source2, depth) as i32);
        sum.clamp(-22800, -316)
    }

    pub const KEY: [i16; 256] = [
        0, 1, 3, 4, 6, 7, 8, 10, 11, 12, 14, 15, 16, 18, 19, 20,
        21, 23, 24, 25, 26, 38, 49, 58, 68, 77, 85, 93, 100, 107, 114, 120,
        126, 132, 138, 143, 149, 154, 158, 163, 168, 172, 177, 181, 185, 189, 193, 196,
        200, 204, 207, 210, 214, 217, 220, 223, 226, 229, 232, 235, 238, 241, 243, 246,
        249, 251, 254, 256, 258, 261, 263, 266, 268, 272, 277, 281, 285, 289, 293, 296,
        300, 304, 307, 310, 314, 317, 320, 323, 326, 329, 332, 332, 332, 332, 332, 332,
        332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332,
        332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332, 332,
        -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332,
        -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332, -332,
        -332, -332, -332, -332, -332, -332, -332, -318, -306, -294, -284, -274, -264, -256, -247, -240,
        -232, -225, -218, -212, -206, -200, -194, -189, -184, -179, -174, -169, -164, -160, -156, -151,
        -147, -143, -140, -136, -132, -129, -125, -122, -118, -115, -112, -109, -106, -103, -100, -97,
        -94, -92, -89, -86, -84, -81, -79, -76, -74, -71, -69, -67, -64, -62, -60, -58,
        -56, -54, -51, -49, -47, -45, -43, -42, -40, -38, -36, -34, -32, -30, -29, -27,
        -25, -23, -22, -20, -18, -17, -15, -14, -12, -10, -9, -7, -6, -4, -3, -1,
    ];

    pub const DEPTH: [i16; 256] = [
        0, 34, 68, 101, 133, 165, 196, 227, 257, 287, 316, 454, 583, 702, 814, 919,
        1018, 1111, 1200, 1284, 1365, 1442, 1516, 1586, 1654, 1720, 1783, 1843, 1902, 1959, 2014, 2067,
        2119, 2169, 2218, 2311, 2400, 2484, 2565, 2642, 2716, 2786, 2854, 2920, 2983, 3043, 3102, 3159,
        3214, 3267, 3319, 3369, 3418, 3465, 3511, 3556, 3600, 3643, 3684, 3725, 3765, 3804, 3842, 3879,
        3916, 3951, 3986, 4071, 4151, 4228, 4302, 4373, 4441, 4506, 4569, 4630, 4688, 4745, 4800, 4853,
        4905, 4955, 5004, 5051, 5098, 5142, 5186, 5229, 5271, 5312, 5351, 5390, 5428, 5466, 5502, 5538,
        5573, 5607, 5641, 5674, 5706, 5738, 5769, 5799, 5830, 5859, 5888, 5917, 5945, 5973, 6000, 6000,
        6000, 6000, 6000, 6000, 6000, 6000, 6000, 6000, 6000, 6000, 6000, 6000, 6000, 6000, 6000, 6000,
        -7972, -7972, -7972, -7972, -7972, -7972, -7972, -7972, -7972, -7972, -7972, -7972, -7972, -7972, -7972, -7972,
        -7972, -7972, -7972, -7807, -7657, -7518, -7390, -7271, -7159, -7054, -6955, -6861, -6773, -6688, -6608, -6531,
        -6457, -6386, -6318, -6253, -6190, -6129, -6071, -5959, -5854, -5755, -5661, -5573, -5488, -5408, -5331, -5257,
        -5186, -5118, -5053, -4990, -4929, -4871, -4814, -4759, -4706, -4654, -4604, -4555, -4508, -4461, -4416, -4373,
        -4330, -4288, -4247, -4208, -4169, -4131, -4093, -4057, -4021, -3986, -3821, -3671, -3532, -3404, -3284, -3173,
        -3068, -2969, -2875, -2786, -2702, -2621, -2544, -2471, -2400, -2332, -2267, -2204, -2143, -2084, -1973, -1868,
        -1769, -1675, -1586, -1502, -1421, -1344, -1271, -1200, -1132, -1067, -1004, -943, -884, -828, -773, -719,
        -668, -617, -569, -521, -475, -430, -386, -344, -302, -261, -221, -182, -144, -107, -71, -35,
    ];

    pub const FINE: [i16; 256] = [
        0, 17, 34, 51, 68, 84, 101, 117, 133, 149, 165, 181, 196, 212, 227, 242,
        257, 272, 287, 301, 316, 330, 344, 358, 372, 386, 400, 414, 427, 441, 454, 467,
        481, 494, 507, 520, 532, 545, 558, 570, 583, 595, 607, 619, 631, 643, 655, 667,
        679, 690, 702, 725, 748, 770, 792, 814, 835, 856, 877, 898, 919, 939, 959, 979,
        998, 1018, 1037, 1056, 1074, 1093, 1111, 1129, 1147, 1165, 1183, 1200, 1217, 1234, 1251, 1268,
        1284, 1301, 1317, 1333, 1349, 1365, 1381, 1396, 1412, 1427, 1442, 1457, 1472, 1487, 1501, 1516,
        1530, 1544, 1558, 1572, 1586, 1600, 1614, 1627, 1641, 1654, 1667, 1681, 1694, 1707, 1720, 1732,
        1745, 1758, 1770, 1783, 1795, 1807, 1819, 1831, 1843, 1855, 1867, 1879, 1890, 1902, 1931, 1959,
        1986, 2014, 2041, 2067, 2093, 2119, 2144, 2169, 2193, 2218, 2241, 2265, 2288, 2311, 2334, 2356,
        2378, 2400, 2422, 2443, 2464, 2484, 2505, 2525, 2545, 2565, 2585, 2604, 2623, 2642, 2661, 2679,
        2698, 2716, 2734, 2751, 2769, 2786, 2804, 2821, 2837, 2854, 2871, 2887, 2903, 2920, 2936, 2951,
        2967, 2983, 2998, 3013, 3028, 3043, 3058, 3073, 3087, 3102, 3131, 3159, 3186, 3214, 3241, 3267,
        3293, 3319, 3344, 3369, 3393, 3418, 3441, 3465, 3488, 3511, 3534, 3556, 3578, 3600, 3622, 3643,
        3664, 3684, 3705, 3725, 3745, 3765, 3785, 3804, 3823, 3842, 3861, 3879, 3898, 3916, 3934, 3951,
        3969, 3986, 4029, 4071, 4112, 4151, 4190, 4228, 4266, 4302, 4338, 4373, 4407, 4441, 4474, 4506,
        4538, 4569, 4599, 4630, 4659, 4688, 4745, 4800, 4853, 4905, 4955, 5004, 5051, 5098, 5142, 5186,
    ];
}
