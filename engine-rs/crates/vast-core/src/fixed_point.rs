//! Bit-exact fixed-point primitives matching `HobbesFixedPoint.swift`,
//! `VASTSample.swift`, and `VoiceOutputArithmetic.swift`.

use std::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};

/// Q1.23 24-bit fixed-point sample stored in an `i32` (`-8_388_608..=8_388_607`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct VastSample {
    pub raw: i32,
}

impl VastSample {
    pub const FRACTIONAL_BITS: u32 = 23;
    pub const MAX_RAW: i32 = (1 << 23) - 1; // +8_388_607
    pub const MIN_RAW: i32 = -(1 << 23);    // -8_388_608
    pub const ZERO: Self = Self { raw: 0 };
    pub const ONE: Self = Self { raw: Self::MAX_RAW };
    pub const NEG_ONE: Self = Self { raw: Self::MIN_RAW };

    #[inline(always)]
    pub const fn new(raw: i32) -> Self {
        Self { raw }
    }

    #[inline(always)]
    pub const fn clamp(value: i32) -> i32 {
        if value > Self::MAX_RAW {
            Self::MAX_RAW
        } else if value < Self::MIN_RAW {
            Self::MIN_RAW
        } else {
            value
        }
    }

    /// Matches Swift `VASTSample(float:)` (`rounded(.toNearestOrEven)`).
    #[inline]
    pub fn from_f32(float: f32) -> Self {
        let scaled = float * ((1u32 << Self::FRACTIONAL_BITS) as f32);
        if !scaled.is_finite() {
            return Self::ZERO;
        }
        let clamped = scaled.clamp(Self::MIN_RAW as f32, Self::MAX_RAW as f32);
        Self {
            raw: clamped.round_ties_even() as i32,
        }
    }

    #[inline(always)]
    pub fn to_f32(self) -> f32 {
        (self.raw as f32) / ((1u32 << Self::FRACTIONAL_BITS) as f32)
    }

    #[inline(always)]
    pub const fn shifted_right(self, bits: u32) -> Self {
        Self {
            raw: self.raw >> bits,
        }
    }

    #[inline(always)]
    pub fn lerp(self, other: Self, t: Self) -> Self {
        let a = self * (Self::ONE - t);
        let b = other * t;
        a + b
    }
}

impl Add for VastSample {
    type Output = Self;
    #[inline(always)]
    fn add(self, rhs: Self) -> Self {
        let sum = (self.raw as i64) + (rhs.raw as i64);
        let clamped_i32 = sum.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        Self {
            raw: Self::clamp(clamped_i32),
        }
    }
}

impl Sub for VastSample {
    type Output = Self;
    #[inline(always)]
    fn sub(self, rhs: Self) -> Self {
        let diff = (self.raw as i64) - (rhs.raw as i64);
        let clamped_i32 = diff.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        Self {
            raw: Self::clamp(clamped_i32),
        }
    }
}

impl Mul for VastSample {
    type Output = Self;
    #[inline(always)]
    fn mul(self, rhs: Self) -> Self {
        let product = (self.raw as i64) * (rhs.raw as i64);
        let shifted = product >> Self::FRACTIONAL_BITS;
        let clamped_i32 = shifted.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        Self {
            raw: Self::clamp(clamped_i32),
        }
    }
}

impl Neg for VastSample {
    type Output = Self;
    #[inline(always)]
    fn neg(self) -> Self {
        if self.raw == Self::MIN_RAW {
            Self::ONE
        } else {
            Self { raw: -self.raw }
        }
    }
}

impl AddAssign for VastSample {
    #[inline(always)]
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}
impl SubAssign for VastSample {
    #[inline(always)]
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}
impl MulAssign for VastSample {
    #[inline(always)]
    fn mul_assign(&mut self, rhs: Self) {
        *self = *self * rhs;
    }
}

/// Exact Hobbes Q5.23 / Q2.30 renderer arithmetic (`HobbesFixedPoint.swift`).
pub struct HobbesFixedPoint;

impl HobbesFixedPoint {
    pub const STATE_MIN: i32 = -(1 << 27);       // Q5.23: -16
    pub const STATE_MAX: i32 = (1 << 27) - 1;

    /// Nearest shift with ties toward +infinity, without overflowing `i64::MAX`.
    #[inline(always)]
    pub const fn round_shift(value: i64, bits: u32) -> i64 {
        debug_assert!(bits >= 1 && bits <= 62);
        let mask = (1i64 << bits) - 1;
        let half = 1i64 << (bits - 1);
        (value >> bits) + if (value & mask) >= half { 1 } else { 0 }
    }

    #[inline(always)]
    pub const fn saturate_state(value: i64) -> i32 {
        if value < Self::STATE_MIN as i64 {
            Self::STATE_MIN
        } else if value > Self::STATE_MAX as i64 {
            Self::STATE_MAX
        } else {
            value as i32
        }
    }

    #[inline(always)]
    pub const fn section_output(accumulator: i64) -> i32 {
        Self::saturate_state(Self::round_shift(accumulator, 30))
    }

    #[inline]
    pub fn coefficient_q30(value: f64) -> i32 {
        debug_assert!(value.is_finite());
        let rounded = (value * 1_073_741_824.0).round_ties_even();
        rounded.clamp(i32::MIN as f64, i32::MAX as f64) as i32
    }

    #[inline(always)]
    pub const fn pad(sample: i32, coefficient_q23: i32) -> i32 {
        Self::saturate_state(((sample as i64) * (coefficient_q23 as i64)) >> 23)
    }

    #[inline(always)]
    pub const fn terminal(sample: i32, gain_q23: i32) -> VastSample {
        let value = ((sample as i64) * (gain_q23 as i64)) >> 23;
        let clamped = if value < VastSample::MIN_RAW as i64 {
            VastSample::MIN_RAW
        } else if value > VastSample::MAX_RAW as i64 {
            VastSample::MAX_RAW
        } else {
            value as i32
        };
        VastSample { raw: clamped }
    }
}

/// Neumaier compensated host layer-bus accumulator (`VoiceOutputArithmetic.swift`).
#[derive(Debug, Clone, Copy, Default)]
pub struct VoiceOutputAccumulator {
    sum: f64,
    correction: f64,
}

impl VoiceOutputAccumulator {
    #[inline(always)]
    pub fn add(&mut self, value: f32) {
        let term = value as f64;
        let next = self.sum + term;
        if self.sum.abs() >= term.abs() {
            self.correction += (self.sum - next) + term;
        } else {
            self.correction += (term - next) + self.sum;
        }
        self.sum = next;
    }

    #[inline(always)]
    pub fn as_f32(&self) -> f32 {
        (self.sum + self.correction) as f32
    }
}

#[inline(always)]
pub const fn decode_signed_byte(raw: i32) -> i32 {
    let byte = raw & 0xFF;
    if byte < 0x80 { byte } else { byte - 0x100 }
}

#[inline(always)]
pub fn decode_fine_cents(raw: i32) -> f32 {
    decode_signed_byte(raw) as f32
}

#[inline(always)]
pub fn decode_separation_octaves(coarse: i32, fine: i32) -> f32 {
    let cents = (decode_signed_byte(coarse) * 100 + decode_signed_byte(fine)) as f32;
    cents / 1200.0
}
