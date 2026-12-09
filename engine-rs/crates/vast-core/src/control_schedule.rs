//! Phased 20 ms / 500 Hz local control schedule (`OriginalLocalControlSchedule.swift`).
//! Rational nominal 500 Hz admission: exactly 10 interrupts per 882 audio frames at 44.1 kHz.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum OriginalLocalControlGroup {
    Header = 0,
    Asr = 1,
    Fun12 = 2,
    Lfo = 3,
    Fun34 = 4,
    Envelope = 5,
    Sample = 6,
    Dsp1 = 7,
    Dsp2 = 8,
    Dsp3 = 9,
    Dsp4 = 10,
}

impl OriginalLocalControlGroup {
    #[inline(always)]
    pub const fn page(self) -> Option<usize> {
        let raw = self as usize;
        if raw >= 7 { Some(raw - 6) } else { None }
    }

    #[inline(always)]
    pub const fn next_phased(self) -> Self {
        match self {
            Self::Header => Self::Asr,
            Self::Asr => Self::Fun12,
            Self::Fun12 => Self::Lfo,
            Self::Lfo => Self::Fun34,
            Self::Fun34 => Self::Envelope,
            Self::Envelope => Self::Sample,
            Self::Sample => Self::Dsp1,
            Self::Dsp1 => Self::Dsp2,
            Self::Dsp2 => Self::Dsp3,
            Self::Dsp3 => Self::Dsp4,
            Self::Dsp4 => Self::Asr,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OriginalLocalControlClock {
    remainder: i32,
    pub sample_rate: i32,
}

impl OriginalLocalControlClock {
    pub fn new(sample_rate: i32) -> Self {
        assert!(sample_rate >= 500);
        Self {
            remainder: 0,
            sample_rate,
        }
    }

    #[inline(always)]
    pub fn advance(&mut self) -> bool {
        self.remainder += 500;
        if self.remainder >= self.sample_rate {
            self.remainder -= self.sample_rate;
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OriginalLocalControlCursor {
    next: OriginalLocalControlGroup,
    last: Option<OriginalLocalControlGroup>,
}

impl OriginalLocalControlCursor {
    pub const fn new() -> Self {
        Self {
            next: OriginalLocalControlGroup::Header,
            last: None,
        }
    }

    #[inline(always)]
    pub const fn last(&self) -> Option<OriginalLocalControlGroup> {
        self.last
    }

    #[inline(always)]
    pub fn advance(&mut self) -> OriginalLocalControlGroup {
        let group = self.next;
        self.last = Some(group);
        self.next = group.next_phased();
        group
    }
}

impl Default for OriginalLocalControlCursor {
    fn default() -> Self {
        Self::new()
    }
}
