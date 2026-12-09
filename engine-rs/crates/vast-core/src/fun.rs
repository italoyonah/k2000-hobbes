//! Kurzweil K2000 FUN math engine (all 52 ops), `FUNConstants`, `FUNSourceScope`,
//! `FUNSourceMemory`, `FUNCallbackScratch` (68000 `d0..d3`), and `GlobalCallbackRegisters`.

pub struct FunConstants;

impl FunConstants {
    pub const WORDS: [i16; 123] = [
        -32439, -32111, -31783, -31456, -31128, -30800, -30473, -30145, -29817, -29490, -28834, -28179,
        -27524, -26868, -26213, -25558, -24902, -24247, -23592, -22936, -22281, -21626, -20970, -20315,
        -19660, -19004, -18349, -17694, -17038, -16383, -15728, -15072, -14417, -13762, -13106, -12451,
        -11796, -11140, -10485, -9830, -9174, -8519, -7864, -7208, -6553, -5898, -5242, -4587,
        -3932, -3276, -2949, -2621, -2293, -1966, -1638, -1310, -983, -655, -327, 0,
        327, 655, 983, 1310, 1638, 1966, 2293, 2621, 2949, 3276, 3932, 4587,
        5242, 5898, 6553, 7208, 7864, 8519, 9174, 9830, 10485, 11140, 11796, 12451,
        13106, 13762, 14417, 15072, 15728, 16383, 17038, 17694, 18349, 19004, 19660, 20315,
        20970, 21626, 22281, 22936, 23592, 24247, 24902, 25558, 26213, 26868, 27524, 28179,
        28834, 29490, 29817, 30145, 30473, 30800, 31128, 31456, 31783, 32111, 32439, 32767,
        32767, 32767, 32767,
    ];

    #[inline(always)]
    pub const fn word(source: i32) -> Option<i32> {
        match source {
            0 => Some(0),
            127 => Some(32767),
            128 => Some(-32767),
            133..=255 => Some(Self::WORDS[(source - 133) as usize] as i32),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn value(source: i32) -> Option<f32> {
        Self::word(source).map(|w| (w as f32) / 32_768.0)
    }
}

pub struct FunSourceScope;

impl FunSourceScope {
    #[inline(always)]
    pub const fn global_index(source: i32) -> i32 {
        match source {
            96..=101 | 104..=109 | 120..=126 => 0,
            102 => 33,
            103 => 34,
            38 | 110 => 111,
            39 | 112 => 113,
            40 | 114 => 116,
            41 | 115 => 117,
            42 | 118 => 119,
            _ => source,
        }
    }
}

pub struct FunSourceMemory;

impl FunSourceMemory {
    #[inline(always)]
    pub const fn packed(high: i32, low: i32) -> i32 {
        (((high as u16 as u32) << 16) | (low as u16 as u32)) as i32
    }

    #[inline(always)]
    pub const fn literal_long(source: i32, global_scope: bool) -> Option<i32> {
        if global_scope && FunSourceScope::global_index(source) == 0 && source != 0 {
            return Some(0x0000_41FA);
        }
        let Some(word) = FunConstants::word(source) else {
            return None;
        };
        let following = match source {
            0 | 128 => if global_scope { 0x204C } else { 0x206E },
            255 => if global_scope { 0x41FA } else { 0x3F3C },
            _ => 0x41FA,
        };
        Some(Self::packed(word, following))
    }

    #[inline(always)]
    pub const fn local_adjacent_source(source: i32) -> Option<i32> {
        match source {
            96 => Some(97),
            97 => Some(125),
            98 => Some(99),
            99 => Some(100),
            100 => Some(105),
            105 => Some(101),
            101 => Some(104),
            104 => Some(102),
            102 => Some(103),
            106 => Some(107),
            125 => Some(123),
            123 => Some(126),
            126 => Some(106),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FunWordState {
    pub raw: i32,
    pub gate_high: bool,
    pub inverted: bool,
    pub initialized: bool,
}

pub struct FunFunctions;

impl FunFunctions {
    #[inline(always)]
    pub const fn word(x: i64) -> i32 {
        (x as i16) as i32
    }

    #[inline(always)]
    pub fn encode(x: f32) -> i32 {
        let rounded = (x.clamp(-1.0, 1.0) * 32_768.0).round() as i32;
        rounded.clamp(-32_768, 32_767)
    }

    #[inline(always)]
    pub const fn saturated(value: i64) -> i32 {
        if value < -32768 {
            -32767
        } else if value > 32767 {
            32767
        } else {
            value as i32
        }
    }

    #[inline(always)]
    pub const fn shifted(value: i32) -> i32 {
        (value as u32).wrapping_shl(16) as i32
    }

    #[inline(always)]
    pub const fn product(a: i32, b: i32) -> i32 {
        ((a as i64) * (b as i64) * 2) as i32
    }

    pub fn evaluate_stateless_word(op: i32, a: i32, b: i32) -> Option<i32> {
        let a = Self::word(a as i64) as i64;
        let b = Self::word(b as i64) as i64;
        match op {
            31 | 32 => {
                let phase = Self::word(a + b + if op == 32 { 16384 } else { 0 }) as i64;
                let magnitude = if phase < 0 { Self::word(!phase) as i64 } else { phase };
                let product = (phase * (magnitude ^ 32767) * 8) as i32;
                Some(product >> 16)
            }
            33 => {
                let sum = Self::word(a + b) as i64;
                let doubled = Self::word(sum * 2);
                Some(if sum * 2 < -32768 || sum * 2 > 32767 {
                    Self::word(!(doubled as i64))
                } else {
                    doubled
                })
            }
            35 => {
                let mut threshold = a;
                let mut value = b;
                if threshold == 0 {
                    return Some(Self::word(!value));
                }
                if threshold < 0 {
                    threshold = Self::word(!threshold) as i64;
                    if threshold == 0 {
                        return Some(Self::word(!value));
                    }
                }
                if threshold == 32767 {
                    return Some(value as i32);
                }
                if value >= 0 {
                    if value >= threshold {
                        threshold ^= 32767;
                        value ^= 32767;
                    }
                } else {
                    value = Self::word(!value) as i64;
                    if value >= threshold {
                        threshold ^= 32767;
                        value ^= 32767;
                    }
                    value = Self::word(!value) as i64;
                }
                let quotient = (value * 32768) / threshold;
                Some(if quotient < -32768 || quotient > 32767 {
                    if b < 0 { -32768 } else { 32767 }
                } else {
                    quotient as i32
                })
            }
            36 => {
                let mut threshold = a ^ 32767;
                let mut value = b;
                if threshold < 0 {
                    value = Self::word(!value) as i64;
                    threshold = Self::word(!threshold) as i64;
                }
                let numerator: i64;
                let outside: bool;
                if value >= threshold {
                    outside = true;
                    numerator = (Self::word(value - threshold) as i64) * threshold;
                } else {
                    threshold = Self::word(!threshold) as i64;
                    if value <= threshold {
                        outside = true;
                        numerator = (Self::word(value - threshold) as i64) * threshold;
                    } else {
                        outside = false;
                        threshold = Self::word(threshold ^ 32767) as i64;
                        numerator = threshold * value;
                        threshold = Self::word(threshold ^ 32767) as i64;
                    }
                }
                let denominator = if outside {
                    Self::word(threshold ^ 32767) as i64
                } else {
                    threshold
                };
                if denominator == 0 {
                    return Some(if numerator < 0 { -32768 } else { 32767 });
                }
                let quotient = numerator / denominator;
                if !(-32768..=32767).contains(&quotient) {
                    return Some(if numerator < 0 { -32768 } else { 32767 });
                }
                Some(if outside {
                    Self::word(quotient + denominator)
                } else {
                    quotient as i32
                })
            }
            37 => Some(Self::word(a ^ b)),
            39 => Some(((a * b * 16) as i32) >> 16),
            _ => None,
        }
    }

    pub fn arithmetic_long(op: i32, a: i32, b: i32) -> Option<i32> {
        let a64 = a as i64;
        let b64 = b as i64;
        match op {
            6 => {
                let numerator = a64 + 2 * b64;
                Some(Self::shifted((numerator / 3) as i32) | ((numerator % 3) as u16 as i32))
            }
            31 | 32 => {
                let phase = Self::word(a64 + b64 + if op == 32 { 16384 } else { 0 }) as i64;
                let magnitude = if phase < 0 { Self::word(!phase) as i64 } else { phase };
                Some((phase * (magnitude ^ 32767) * 8) as i32)
            }
            39 => Some((a64 * b64 * 16) as i32),
            35 => {
                let mut threshold = a64;
                let mut value = b64;
                if threshold < 0 {
                    threshold = Self::word(!threshold) as i64;
                }
                if threshold == 0 || threshold == 32767 {
                    return None;
                }
                if value >= 0 {
                    if value >= threshold {
                        threshold ^= 32767;
                        value ^= 32767;
                    }
                } else {
                    value = Self::word(!value) as i64;
                    if value >= threshold {
                        threshold ^= 32767;
                        value ^= 32767;
                    }
                    value = Self::word(!value) as i64;
                }
                let numerator = value * 32768;
                let quotient = numerator / threshold;
                let low = if !(-32768..=32767).contains(&quotient) {
                    numerator >> 16
                } else {
                    numerator % threshold
                };
                let hi = Self::evaluate_stateless_word(op, a, b).unwrap();
                Some(Self::shifted(hi) | (low as u16 as i32))
            }
            36 => {
                let mut threshold = a64 ^ 32767;
                let mut value = b64;
                if threshold < 0 {
                    value = Self::word(!value) as i64;
                    threshold = Self::word(!threshold) as i64;
                }
                let numerator: i64;
                let outside: bool;
                if value >= threshold {
                    outside = true;
                    numerator = (Self::word(value - threshold) as i64) * threshold;
                } else {
                    threshold = Self::word(!threshold) as i64;
                    if value <= threshold {
                        outside = true;
                        numerator = (Self::word(value - threshold) as i64) * threshold;
                    } else {
                        outside = false;
                        threshold = Self::word(threshold ^ 32767) as i64;
                        numerator = threshold * value;
                        threshold = Self::word(threshold ^ 32767) as i64;
                    }
                }
                let denominator = if outside {
                    Self::word(threshold ^ 32767) as i64
                } else {
                    threshold
                };
                let quotient = if denominator == 0 { 0 } else { numerator / denominator };
                let low = if denominator == 0 || !(-32768..=32767).contains(&quotient) {
                    numerator >> 16
                } else {
                    numerator % denominator
                };
                let hi = Self::evaluate_stateless_word(op, a, b).unwrap();
                Some(Self::shifted(hi) | (low as u16 as i32))
            }
            _ => None,
        }
    }

    pub fn restart_word(state: &mut FunWordState) -> i32 {
        state.gate_high = false;
        state.inverted = false;
        state.initialized = true;
        state.raw >> 16
    }

    pub fn initialize_word(
        op: i32,
        a: i32,
        b: i32,
        state: &mut FunWordState,
        b_source_long: Option<i32>,
    ) -> i32 {
        *state = FunWordState::default();
        match op {
            22 | 38 | 47..=53 | 57 => {}
            25 | 55 | 56 | 58 => state.raw = b_source_long.unwrap_or_else(|| Self::shifted(b)),
            27 | 54 => state.raw = Self::product(a, b),
            61 | 62 | 63 | 69 => {
                state.gate_high = a >= 16384;
                let sample = if op == 61 || op == 63 { state.gate_high } else { !state.gate_high };
                if sample {
                    state.raw = Self::shifted(b);
                }
            }
            _ => {
                let _ = Self::evaluate_word(op, a, b, state, None);
            }
        }
        state.initialized = true;
        state.raw >> 16
    }

    pub fn evaluate_word(
        op: i32,
        a: i32,
        b: i32,
        state: &mut FunWordState,
        b_source_long: Option<i32>,
    ) -> i32 {
        let a = Self::word(a as i64);
        let b = Self::word(b as i64);
        let a64 = a as i64;
        let b64 = b as i64;
        let y = state.raw >> 16;
        let y64 = y as i64;

        let result: i32 = if let Some(raw) = Self::arithmetic_long(op, a, b) {
            raw
        } else if let Some(value) = Self::evaluate_stateless_word(op, a, b) {
            Self::shifted(value)
        } else {
            match op {
                1 => Self::shifted(Self::saturated(a64 + b64)),
                2 => Self::shifted(Self::saturated(a64 - b64)),
                3 => Self::shifted((a >> 1) + (b >> 1)),
                4 => Self::shifted(Self::saturated((a >> 1) as i64 + b64)),
                5 => Self::shifted((a >> 2) + (b >> 1)),
                6 => Self::shifted(((a64 + 2 * b64) / 3) as i32),
                9 => Self::product(a, b),
                10 => Self::product(Self::word(!a64), b),
                13 => Self::product(a, Self::EXPONENTIAL_WORDS[((b >> 8) + 128) as usize] as i32),
                16 => {
                    let sum = a64 + b64;
                    Self::shifted(if !(-32768..=32767).contains(&sum) {
                        32767
                    } else if sum < 0 {
                        Self::word(!sum)
                    } else {
                        sum as i32
                    })
                }
                17 => {
                    let diff = a64 - b64;
                    Self::shifted(if !(-32768..=32767).contains(&diff) {
                        32767
                    } else if diff < 0 {
                        Self::word(!diff)
                    } else {
                        diff as i32
                    })
                }
                18 => Self::shifted(a.min(b)),
                19 => Self::shifted(a.max(b)),
                20 => {
                    let grid = Self::QUANTIZER_GRIDS[((a >> 11) + 16) as usize];
                    let val = grid.iter().rev().find(|&&(thresh, _)| b >= thresh as i32).unwrap().1 as i32;
                    Self::shifted(val)
                }
                22 => state.raw.wrapping_add(Self::product(a, Self::saturated(b64 - y64))),
                23 => {
                    let memory = (state.raw as i16) as i32;
                    let delta = Self::saturated(b64 - memory as i64);
                    let next = Self::word(memory as i64 + (Self::product(a, delta) >> 16) as i64);
                    Self::shifted(Self::saturated(b64 - next as i64)) | (next as u16 as i32)
                }
                25 => {
                    let raw = Self::product(a, y);
                    Self::shifted(Self::saturated((raw >> 16) as i64 + b64)) | (raw & 0xFFFF)
                }
                55 => {
                    let raw = Self::product(a, y);
                    Self::shifted(Self::word((raw >> 16) as i64 + b64)) | (raw & 0xFFFF)
                }
                27 => Self::product(a, Self::saturated(b64 - y64)),
                29 => {
                    let sum = Self::saturated(a64 + b64);
                    Self::product(sum, sum)
                }
                38 => {
                    let mut value = if state.inverted { Self::word(!b64) as i64 } else { b64 };
                    let mut threshold = a64;
                    if threshold < 0 {
                        value = Self::word(!value) as i64;
                        threshold = Self::word(!threshold) as i64;
                    }
                    let diff = y64 - value;
                    let wrapped = Self::word(diff) as i64;
                    let absolute = if wrapped < 0 { Self::word(!wrapped) as i64 } else { wrapped };
                    if !(-32768..=32767).contains(&diff) || absolute >= threshold {
                        state.inverted = !state.inverted;
                        value = Self::word(!value) as i64;
                    }
                    Self::shifted(value as i32)
                }
                41 => Self::shifted(if a >= 16384 && b >= 16384 { 32767 } else { 0 }),
                42 => Self::shifted(if a >= 16384 || b >= 16384 { 32767 } else { 0 }),
                43 => Self::shifted(if b >= a { 32767 } else { 0 }),
                47 => state.raw.wrapping_add(Self::shifted(Self::saturated(a64 + b64))),
                48 => state.raw.wrapping_add(Self::shifted(Self::saturated(a64 - b64))),
                49 | 53 => state.raw.wrapping_add(Self::shifted((a >> 1) + (b >> 1))),
                50 => state.raw.wrapping_add(Self::product(a, b)),
                51 => state.raw.wrapping_sub(Self::product(a, b)),
                52 => state.raw.wrapping_add(Self::product(
                    a,
                    Self::EXPONENTIAL_WORDS[((b >> 8) + 128) as usize] as i32,
                )),
                54 => Self::product(a, Self::saturated(y64 + b64)),
                56 => state
                    .raw
                    .wrapping_add(Self::shifted(Self::word((Self::product(a, y) >> 16) as i64 + b64))),
                57 => state.raw.wrapping_add(Self::product(a, Self::saturated(y64 + b64))),
                58 => {
                    let original = (a64 * y64) as i32;
                    let absolute = if original < 0 { !original } else { original };
                    let scaled = absolute.wrapping_mul(2);
                    Self::shifted(Self::saturated((scaled >> 16) as i64 + b64)) | (scaled & 0xFFFF)
                }
                61 | 62 | 63 | 69 => {
                    let old_gate = state.gate_high;
                    if !old_gate && a >= 20480 {
                        state.gate_high = true;
                    }
                    if old_gate && a <= 12288 {
                        state.gate_high = false;
                    }
                    let sample = match op {
                        61 => !old_gate && state.gate_high,
                        62 => old_gate && !state.gate_high,
                        63 => old_gate || state.gate_high,
                        _ => !old_gate || !state.gate_high,
                    };
                    if sample {
                        b_source_long.unwrap_or_else(|| Self::shifted(b))
                    } else {
                        state.raw
                    }
                }
                64..=68 => {
                    const OFFSETS: [i64; 5] = [0, 16384, -16384, 8192, -8192];
                    let base = Self::saturated(a64 - b64) as i64;
                    Self::shifted(Self::saturated(base + OFFSETS[(op - 64) as usize]).max(0))
                }
                _ => 0,
            }
        };
        state.raw = result;
        state.initialized = true;
        result >> 16
    }

    pub const EXPONENTIAL_WORDS: [i16; 256] = [
        3, 4, 4, 4, 4, 4, 4, 4, 5, 5, 5, 5, 5, 5, 6, 6, 6, 6, 6, 7, 7, 7, 7, 8, 8, 8, 9, 9, 9, 10, 10, 10,
        11, 11, 12, 12, 12, 13, 13, 14, 14, 15, 15, 16, 17, 17, 18, 18, 19, 20, 21, 21, 22, 23, 24, 25, 25, 26, 27, 28, 29, 30, 32, 33,
        34, 35, 37, 38, 39, 41, 42, 44, 45, 47, 49, 50, 52, 54, 56, 58, 60, 63, 65, 67, 70, 72, 75, 78, 81, 84, 87, 90, 93, 96, 100, 104,
        107, 111, 115, 120, 124, 129, 133, 138, 143, 148, 154, 160, 165, 171, 178, 184, 191, 198, 205, 213, 221, 229, 237, 246, 255, 264, 274, 284, 294, 305, 316, 328,
        340, 352, 365, 378, 392, 407, 422, 437, 453, 470, 487, 505, 523, 542, 562, 583, 604, 626, 649, 673, 698, 723, 750, 777, 806, 835, 866, 897, 930, 964, 1000, 1036,
        1074, 1114, 1154, 1197, 1240, 1286, 1333, 1382, 1432, 1485, 1539, 1596, 1654, 1715, 1778, 1843, 1910, 1980, 2053, 2128, 2206, 2287, 2370, 2457, 2547, 2641, 2737, 2838, 2942, 3049, 3161, 3277,
        3397, 3521, 3650, 3784, 3923, 4066, 4215, 4370, 4530, 4696, 4868, 5046, 5231, 5423, 5621, 5827, 6041, 6262, 6491, 6729, 6975, 7231, 7496, 7771, 8055, 8350, 8656, 8973, 9302, 9643, 9996, 10362,
        10742, 11135, 11543, 11966, 12404, 12859, 13330, 13818, 14324, 14849, 15393, 15957, 16542, 17147, 17776, 18427, 19102, 19802, 20527, 21279, 22058, 22867, 23704, 24573, 25473, 26406, 27373, 28376, 29415, 30493, 31610, 32767,
    ];

    pub const QUANTIZER_GRIDS: [&'static [(i16, i16)]; 32] = [
        &[(-32768, 32767), (-28672, 28399), (-24576, 24030), (-20480, 19661), (-16384, 15292), (-12288, 10923), (-8192, 6554), (-4096, 2185), (0, -2185), (4096, -6554), (8192, -10923), (12288, -15292), (16384, -19661), (20480, -24030), (24576, -28399), (28672, -32768)],
        &[(-32768, 32767), (-28672, 28399), (-24576, 24030), (-20480, 19661), (-16384, 15292), (-12288, 10923), (-8192, 6554), (-4096, 2185), (0, -2185), (4096, -6554), (8192, -10923), (12288, -15292), (16384, -19661), (20480, -24030), (24576, -28399), (28672, -32768)],
        &[(-32768, 32767), (-28399, 28087), (-24030, 23406), (-19661, 18725), (-15292, 14043), (-10923, 9362), (-6554, 4681), (-2185, 0), (2185, -4681), (6554, -9362), (10923, -14043), (15292, -18725), (19661, -23406), (24030, -28087), (28399, -32768)],
        &[(-32768, 32767), (-28087, 27727), (-23406, 22686), (-18725, 17644), (-14043, 12603), (-9362, 7562), (-4681, 2521), (0, -2521), (4681, -7562), (9362, -12603), (14043, -17644), (18725, -22686), (23406, -27727), (28087, -32768)],
        &[(-32768, 32767), (-27727, 27307), (-22686, 21845), (-17644, 16384), (-12603, 10923), (-7562, 5461), (-2521, 0), (2521, -5461), (7562, -10923), (12603, -16384), (17644, -21845), (22686, -27307), (27727, -32768)],
        &[(-32768, 32767), (-27307, 26810), (-21845, 20852), (-16384, 14895), (-10923, 8937), (-5461, 2979), (0, -2979), (5461, -8937), (10923, -14895), (16384, -20852), (21845, -26810), (27307, -32768)],
        &[(-32768, 32767), (-26810, 26214), (-20852, 19661), (-14895, 13107), (-8937, 6554), (-2979, 0), (2979, -6554), (8937, -13107), (14895, -19661), (20852, -26214), (26810, -32768)],
        &[(-32768, 32767), (-26214, 25486), (-19661, 18204), (-13107, 10923), (-6554, 3641), (0, -3641), (6554, -10923), (13107, -18204), (19661, -25486), (26214, -32768)],
        &[(-32768, 32767), (-25486, 24576), (-18204, 16384), (-10923, 8192), (-3641, 0), (3641, -8192), (10923, -16384), (18204, -24576), (25486, -32768)],
        &[(-32768, 32767), (-24576, 23406), (-16384, 14043), (-8192, 4681), (0, -4681), (8192, -14043), (16384, -23406), (24576, -32768)],
        &[(-32768, 32767), (-23406, 21845), (-14043, 10923), (-4681, 0), (4681, -10923), (14043, -21845), (23406, -32768)],
        &[(-32768, 32767), (-21845, 19661), (-10923, 6554), (0, -6554), (10923, -19661), (21845, -32768)],
        &[(-32768, 32767), (-19661, 16384), (-6554, 0), (6554, -16384), (19661, -32768)],
        &[(-32768, 32767), (-16384, 10923), (0, -10923), (16384, -32768)],
        &[(-32768, 32767), (-10923, 0), (10923, -32768)],
        &[(-32768, 32767), (0, -32768)],
        &[(-32768, 0)],
        &[(-32768, -32768), (0, 32767)],
        &[(-32768, -32768), (-10923, 0), (10923, 32767)],
        &[(-32768, -32768), (-16384, -10923), (0, 10923), (16384, 32767)],
        &[(-32768, -32768), (-19661, -16384), (-6554, 0), (6554, 16384), (19661, 32767)],
        &[(-32768, -32768), (-21845, -19661), (-10923, -6554), (0, 6554), (10923, 19661), (21845, 32767)],
        &[(-32768, -32768), (-23406, -21845), (-14043, -10923), (-4681, 0), (4681, 10923), (14043, 21845), (23406, 32767)],
        &[(-32768, -32768), (-24576, -23406), (-16384, -14043), (-8192, -4681), (0, 4681), (8192, 14043), (16384, 23406), (24576, 32767)],
        &[(-32768, -32768), (-25486, -24576), (-18204, -16384), (-10923, -8192), (-3641, 0), (3641, 8192), (10923, 16384), (18204, 24576), (25486, 32767)],
        &[(-32768, -32768), (-26214, -25486), (-19661, -18204), (-13107, -10923), (-6554, -3641), (0, 3641), (6554, 10923), (13107, 18204), (19661, 25486), (26214, 32767)],
        &[(-32768, -32768), (-26810, -26214), (-20852, -19661), (-14895, -13107), (-8937, -6554), (-2979, 0), (2979, 6554), (8937, 13107), (14895, 19661), (20852, 26214), (26810, 32767)],
        &[(-32768, -32768), (-27307, -26810), (-21845, -20852), (-16384, -14895), (-10923, -8937), (-5461, -2979), (0, 2979), (5461, 8937), (10923, 14895), (16384, 20852), (21845, 26810), (27307, 32767)],
        &[(-32768, -32768), (-27727, -27307), (-22686, -21845), (-17644, -16384), (-12603, -10923), (-7562, -5461), (-2521, 0), (2521, 5461), (7562, 10923), (12603, 16384), (17644, 21845), (22686, 27307), (27727, 32767)],
        &[(-32768, -32768), (-28087, -27727), (-23406, -22686), (-18725, -17644), (-14043, -12603), (-9362, -7562), (-4681, -2521), (0, 2521), (4681, 7562), (9362, 12603), (14043, 17644), (18725, 22686), (23406, 27727), (28087, 32767)],
        &[(-32768, -32768), (-28399, -28087), (-24030, -23406), (-19661, -18725), (-15292, -14043), (-10923, -9362), (-6554, -4681), (-2185, 0), (2185, 4681), (6554, 9362), (10923, 14043), (15292, 18725), (19661, 23406), (24030, 28087), (28399, 32767)],
        &[(-32768, -32768), (-28672, -28399), (-24576, -24030), (-20480, -19661), (-16384, -15292), (-12288, -10923), (-8192, -6554), (-4096, -2185), (0, 2185), (4096, 6554), (8192, 10923), (12288, 15292), (16384, 19661), (20480, 24030), (24576, 28399), (28672, 32767)],
    ];
}

/// Shared 68000 callback registers (`FUNCallbackScratch.swift`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FunCallbackScratch {
    pub d0: u32,
    pub d1: u32,
    pub d2: u32,
    pub d3: u32,
}

impl FunCallbackScratch {
    #[inline(always)]
    pub const fn replacing_word(reg: u32, word: i32) -> u32 {
        (reg & 0xffff_0000) | (word as u16 as u32)
    }

    #[inline(always)]
    pub const fn swap(value: u32) -> u32 {
        value.rotate_left(16)
    }

    pub fn evaluate(
        &mut self,
        op: i32,
        a: i32,
        b: i32,
        state: &mut FunWordState,
        b_source_long: Option<i32>,
    ) -> Option<i32> {
        const SUPPORTED: [i32; 51] = [
            1, 2, 3, 4, 5, 6, 9, 10, 13, 16, 17, 18, 19, 20, 22, 23, 25, 27, 29, 31, 32, 33, 35, 36,
            37, 38, 39, 41, 42, 43, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 61, 62, 63, 64,
            65, 66, 67, 68, 69,
        ];
        if !SUPPORTED.contains(&op) {
            return None;
        }
        let a = FunFunctions::word(a as i64);
        let b = FunFunctions::word(b as i64);
        let a64 = a as i64;
        let b64 = b as i64;
        let incoming_d0 = self.d0;
        let incoming_d2 = self.d2;
        let previous_raw = state.raw;
        let previous_y = previous_raw >> 16;
        let previous_inverted = state.inverted;

        let output = FunFunctions::evaluate_word(op, a, b, state, b_source_long);
        match op {
            9 | 10 | 29 | 41 | 42 => {
                self.d0 = state.raw as u32;
            }
            13 => {
                self.d0 = state.raw as u32;
                self.d1 = Self::replacing_word(self.d1, (b >> 8) * 2);
            }
            20 => {
                state.raw = FunFunctions::shifted(output) | ((incoming_d0 >> 16) as i32);
                self.d0 = state.raw as u32;
                self.d1 = Self::replacing_word(self.d1, -0x550 + ((a >> 11) + 16) * 4);
            }
            22 | 27 | 54 | 57 => {
                let delta = if op == 22 || op == 27 {
                    FunFunctions::saturated(b64 - previous_y as i64)
                } else {
                    FunFunctions::saturated(previous_y as i64 + b64)
                };
                self.d1 = FunFunctions::product(a, delta) as u32;
            }
            23 => {
                let memory = (previous_raw as i16) as i32;
                let product = FunFunctions::product(a, FunFunctions::saturated(b64 - memory as i64));
                self.d2 = Self::swap(product as u32);
                self.d2 = Self::replacing_word(self.d2, memory + (product >> 16));
                self.d1 = state.raw as u32;
            }
            25 | 55 | 58 => {
                self.d0 = state.raw as u32;
                self.d1 = Self::replacing_word(self.d1, b);
            }
            31 | 32 => {
                let phase = FunFunctions::word(a64 + b64 + if op == 32 { 16384 } else { 0 });
                let magnitude = if phase < 0 { FunFunctions::word(!(phase as i64)) } else { phase };
                self.d0 = state.raw as u32;
                self.d1 = Self::replacing_word(self.d1, magnitude ^ 32767);
            }
            36 => {
                let mut threshold = a64 ^ 32767;
                let mut value = b64;
                if threshold < 0 {
                    threshold = FunFunctions::word(!threshold) as i64;
                    value = FunFunctions::word(!value) as i64;
                }
                let mut outside = value >= threshold;
                if !outside {
                    threshold = FunFunctions::word(!threshold) as i64;
                    outside = value <= threshold;
                }
                let numerator = if outside {
                    (FunFunctions::word(value - threshold) as i64) * threshold
                } else {
                    (FunFunctions::word(threshold ^ 32767) as i64) * value
                };
                if outside {
                    threshold = FunFunctions::word(threshold ^ 32767) as i64;
                }
                let quotient = if threshold == 0 { 0 } else { numerator / threshold };
                let overflow = threshold == 0 || !(-32768..=32767).contains(&quotient);
                self.d0 = Self::replacing_word(
                    self.d0,
                    if overflow && numerator < 0 { -32768 } else { 32767 },
                );
                self.d1 = Self::replacing_word(self.d1, threshold as i32);
                self.d2 = state.raw as u32;
            }
            38 => {
                let mut value = if previous_inverted { FunFunctions::word(!b64) as i64 } else { b64 };
                let mut threshold = a64;
                if threshold < 0 {
                    threshold = FunFunctions::word(!threshold) as i64;
                    value = FunFunctions::word(!value) as i64;
                }
                let diff = previous_y as i64 - value;
                let wrapped = FunFunctions::word(diff) as i64;
                let compare = if !(-32768..=32767).contains(&diff) {
                    wrapped
                } else if wrapped < 0 {
                    FunFunctions::word(!wrapped) as i64
                } else {
                    wrapped
                };
                state.raw = FunFunctions::shifted(output) | ((incoming_d0 >> 16) as i32);
                self.d0 = state.raw as u32;
                self.d1 = Self::replacing_word(self.d1, threshold as i32);
                self.d2 = Self::replacing_word(self.d2, compare as i32);
            }
            39 | 43 => {
                self.d0 = state.raw as u32;
                self.d1 = Self::replacing_word(self.d1, b);
            }
            47..=53 | 56 => {
                let increment = if op == 51 {
                    previous_raw.wrapping_sub(state.raw)
                } else {
                    state.raw.wrapping_sub(previous_raw)
                };
                self.d0 = increment as u32;
                if op == 49 || op == 53 {
                    self.d1 = Self::replacing_word(self.d1, b >> 1);
                }
                if op == 52 {
                    self.d1 = Self::replacing_word(self.d1, (b >> 8) * 2);
                }
                if op == 56 {
                    self.d1 = Self::replacing_word(self.d1, b);
                }
            }
            61 | 62 | 63 | 69 => {}
            35 => {
                self.d0 = Self::replacing_word(self.d0, 32767);
                let mut threshold = a64;
                if threshold < 0 {
                    threshold = FunFunctions::word(!threshold) as i64;
                }
                if threshold == 0 || threshold == 32767 {
                    state.raw = FunFunctions::shifted(output) | ((incoming_d2 >> 16) as i32);
                } else {
                    let magnitude = if b64 < 0 { FunFunctions::word(!b64) as i64 } else { b64 };
                    if magnitude >= threshold {
                        threshold ^= 32767;
                    }
                }
                self.d1 = Self::replacing_word(self.d1, threshold as i32);
                self.d2 = state.raw as u32;
            }
            _ => {
                if op == 6 {
                    self.d1 = b as u32;
                } else {
                    match op {
                        3 | 5 => self.d1 = Self::replacing_word(self.d1, b >> 1),
                        4 | 18 | 19 | 37 => self.d1 = Self::replacing_word(self.d1, b),
                        _ => {}
                    }
                    const OFFSETS: [i64; 5] = [0, 16384, -16384, 8192, -8192];
                    let clamped = (64..=68).contains(&op)
                        && FunFunctions::saturated(
                            FunFunctions::saturated(a64 - b64) as i64 + OFFSETS[(op - 64) as usize],
                        ) < 0;
                    state.raw = if clamped {
                        0
                    } else {
                        FunFunctions::shifted(output) | ((incoming_d0 >> 16) as i32)
                    };
                }
                self.d0 = state.raw as u32;
            }
        }
        Some(state.raw >> 16)
    }
}

/// Original `0x3DA8` channel controller header (`GlobalCallbackRegisters.swift`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GlobalCallbackHeader {
    pub target_bend: i32,
    pub current_bend: i32,
    pub bend_range_cents: i32,
    pub target_pressure: i32,
    pub current_pressure: i32,
    pub absolute_bend: i32,
    pub bend_cents: i32,
    pub bipolar_pressure: i32,
}

pub struct GlobalCallbackRegisters;

impl GlobalCallbackRegisters {
    #[inline(always)]
    const fn signed_word(v: u32) -> i32 {
        (v as i16) as i32
    }

    fn smooth(target: i32, current: i32, scratch: &mut FunCallbackScratch) -> i32 {
        scratch.d1 = FunCallbackScratch::replacing_word(scratch.d1, target);
        scratch.d0 = FunCallbackScratch::replacing_word(scratch.d0, current);
        let difference =
            FunFunctions::word(target as i64) as i64 - FunFunctions::word(current as i64) as i64;
        scratch.d1 = FunCallbackScratch::replacing_word(scratch.d1, difference as i32);
        if !(-32768..=32767).contains(&difference) {
            let step = if Self::signed_word(scratch.d1) < 0 { 26213 } else { -26213 };
            scratch.d0 = FunCallbackScratch::replacing_word(scratch.d0, current + step);
        } else {
            let prod = ((difference * 26213) as i32 as u32).wrapping_mul(2);
            scratch.d1 = FunCallbackScratch::swap(prod);
            scratch.d0 = FunCallbackScratch::replacing_word(
                scratch.d0,
                current + Self::signed_word(scratch.d1),
            );
        }
        Self::signed_word(scratch.d0)
    }

    pub fn update(header: &mut GlobalCallbackHeader, scratch: &mut FunCallbackScratch) {
        header.current_bend = Self::smooth(header.target_bend, header.current_bend, scratch);
        scratch.d1 = FunCallbackScratch::replacing_word(scratch.d1, header.current_bend);
        if header.current_bend < 0 {
            scratch.d1 = FunCallbackScratch::replacing_word(scratch.d1, !header.current_bend);
        }
        header.absolute_bend = Self::signed_word(scratch.d1);
        let bend_prod = ((header.current_bend as i64
            * FunFunctions::word(header.bend_range_cents as i64) as i64) as i32 as u32)
            .wrapping_mul(2);
        scratch.d0 = FunCallbackScratch::swap(bend_prod);
        header.bend_cents = Self::signed_word(scratch.d0);
        header.current_pressure =
            Self::smooth(header.target_pressure, header.current_pressure, scratch);
        scratch.d0 = FunCallbackScratch::replacing_word(
            scratch.d0,
            (header.current_pressure - 16384) * 2,
        );
        header.bipolar_pressure = Self::signed_word(scratch.d0);
    }
}
