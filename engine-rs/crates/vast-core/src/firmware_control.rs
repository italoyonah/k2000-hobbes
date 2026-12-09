//! Recovered K2000 OS 3.54 host-to-serial effects/control arithmetic (`FirmwareControl.swift`).

pub struct FirmwareControl;

impl FirmwareControl {
    /// `MULS.W; ADD.L D0,D0; SWAP D0`. Negative fractions round down,
    /// including the doubled-product overflow at `-32768 * -32768`.
    #[inline(always)]
    pub const fn modulation(source: i16, scale: i16) -> i16 {
        let doubled = ((source as i64) * (scale as i64) * 2) as i32;
        (doubled >> 16) as i16
    }

    #[inline(always)]
    pub const fn modulated(base: i16, source: i16, scale: i16) -> i16 {
        base.wrapping_add(Self::modulation(source, scale))
    }

    #[inline(always)]
    pub const fn parameter(base: i16, source: i16, scale: i16) -> u8 {
        let v = Self::modulated(base, source, scale) as i32;
        if v < 0 { 0 } else if v > 127 { 127 } else { v as u8 }
    }

    #[inline(always)]
    pub const fn frequency(base: i16, source: i16, scale: i16) -> (i16, u8, u8) {
        let raw = Self::modulated(base, source, scale);
        let diff = raw.wrapping_sub(50) as i32;
        let offset = if diff < -50 { -50 } else if diff > 50 { 50 } else { diff };
        (raw, Self::SHAPING[(50 + offset) as usize], Self::SHAPING[(50 - offset) as usize])
    }

    #[inline(always)]
    pub const fn envelope_rate_cents(encoded: i8) -> i16 {
        let v = encoded as i32;
        let idx = if v < -43 { -43 } else if v > 43 { 43 } else { v } + 43;
        Self::ENVELOPE_RATE_TABLE[idx as usize]
    }

    pub const SHAPING: [u8; 101] = [
        127,127,127,127,127,127,127,127,127,127,
        127,127,127,127,127,127,127,127,127,127,
        127,127,127,127,127,127,127,127,127,127,
        127,127,127,127,127,127,127,127,127,127,
        127,127,127,127,127,126,125,124,123,122,
        121,120,119,118,117,116,115,113,111,109,
        107,103,99,95,91,87,83,79,75,71,
        67,63,61,59,57,55,53,51,49,47,
        45,43,41,39,37,35,33,31,29,27,
        25,23,21,19,17,15,12,9,5,1,0,
    ];

    pub const ENVELOPE_RATE_TABLE: [i16; 87] = [
        -6955,-6773,-6608,-6386,-6253,-6071,-5906,-5755,-5573,-5447,
        -5293,-5186,-5021,-4842,-4680,-4531,-4373,-4169,-3986,-3821,
        -3671,-3532,-3404,-3284,-3173,-2969,-2786,-2621,-2400,-2267,
        -2084,-1919,-1769,-1586,-1461,-1307,-1200,-1035,-856,-693,
        -545,-386,-182,0,165,316,454,583,702,814,
        1018,1200,1365,1586,1720,1902,2067,2218,2400,2525,
        2679,2786,2951,3131,3293,3441,3600,3804,3986,4151,
        4302,4441,4569,4688,4800,5004,5186,5351,5573,5706,
        5888,6053,6204,6386,6512,6666,6773,
    ];
}
