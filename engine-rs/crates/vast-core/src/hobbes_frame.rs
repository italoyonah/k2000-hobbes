//! 2-tick Hobbes command publication & zero-alloc 4-record frame (`HobbesFrame.swift`).
//! Keeps the UNSMOOTHED word as retained history; never feeds the published word back.

use crate::control_schedule::OriginalLocalControlGroup;
use crate::natural_envelope::NaturalAmplitudeProjection;

#[derive(Clone)]
pub struct HobbesCommandPublication;

impl HobbesCommandPublication {
    /// Two `ASR.W` operations: `(previous >> 1).wrapping_add(new >> 1)`.
    #[inline(always)]
    pub const fn half_sum(previous: i16, new: i16) -> i16 {
        (previous >> 1).wrapping_add(new >> 1)
    }

    /// Wave3-e oscillator callback `ADD.W; ROXR.W #1`: 17-bit unsigned sum shifted right by 1.
    #[inline(always)]
    pub const fn unsigned_mean(previous: i16, new: i16) -> i16 {
        let total = (previous as u16 as u32) + (new as u16 as u32);
        (total >> 1) as u16 as i16
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HobbesCommandEventKind {
    Construction,
    Callback,
    Continuation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HobbesCommandEvent {
    pub record: usize, // 1-based owner-local record number
    pub mode: u16,
    pub word: i16,
    pub retained_word: i16,
    pub sample_index: usize,
    pub kind: HobbesCommandEventKind,
}

impl HobbesCommandEvent {
    #[inline(always)]
    pub fn amplitude_gain_q23(&self) -> i32 {
        NaturalAmplitudeProjection::binary_coefficient_q23(self.word as u16)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HobbesControlStep {
    Phased(Option<OriginalLocalControlGroup>),
    Fallback(bool),
}

#[derive(Debug, Clone, Copy)]
pub struct HobbesCommandRecord {
    pub mode: u16,
    pub unsigned_mean_publication: bool,
    pub callback_group: OriginalLocalControlGroup,
    pub continuation_group: Option<OriginalLocalControlGroup>,
    pub initial_word: i16,
    pub retained: i16,
    pub visible: i16,
}

impl HobbesCommandRecord {
    pub const fn new(
        mode: u16,
        unsigned_mean_publication: bool,
        callback_group: OriginalLocalControlGroup,
        continuation_group: Option<OriginalLocalControlGroup>,
        initial_word: i16,
    ) -> Self {
        Self {
            mode,
            unsigned_mean_publication,
            callback_group,
            continuation_group,
            initial_word,
            retained: initial_word,
            visible: initial_word,
        }
    }
}

/// Zero-alloc fixed 4-record publication frame.
#[derive(Debug, Clone)]
pub struct HobbesFrame<OwnerState> {
    pub owner_state: OwnerState,
    record_count: usize,
    records: [Option<HobbesCommandRecord>; 4],
}

impl<OwnerState> HobbesFrame<OwnerState> {
    pub fn new(records: &[HobbesCommandRecord], owner_state: OwnerState) -> Self {
        assert!((1..=4).contains(&records.len()));
        let mut slots = [None; 4];
        for (i, r) in records.iter().enumerate() {
            slots[i] = Some(*r);
        }
        Self {
            owner_state,
            record_count: records.len(),
            records: slots,
        }
    }

    pub const fn record_count(&self) -> usize {
        self.record_count
    }

    pub fn record(&self, one_based_index: usize) -> &HobbesCommandRecord {
        self.records[one_based_index - 1].as_ref().unwrap()
    }

    pub fn update_owner(&mut self, body: impl FnOnce(&mut OwnerState)) {
        body(&mut self.owner_state);
    }

    pub fn publish_construction(
        &self,
        sample_index: usize,
        mut emit: impl FnMut(HobbesCommandEvent),
    ) {
        for idx in 1..=self.record_count {
            let r = self.records[idx - 1].as_ref().unwrap();
            emit(HobbesCommandEvent {
                record: idx,
                mode: r.mode,
                word: r.initial_word,
                retained_word: r.initial_word,
                sample_index,
                kind: HobbesCommandEventKind::Construction,
            });
        }
    }

    pub fn before_providers(
        &mut self,
        step: HobbesControlStep,
        sample_index: usize,
        mut emit: impl FnMut(HobbesCommandEvent),
    ) {
        let HobbesControlStep::Phased(Some(group)) = step else {
            return;
        };
        for idx in 1..=self.record_count {
            let r = self.records[idx - 1].as_mut().unwrap();
            if r.continuation_group != Some(group) {
                continue;
            }
            r.visible = r.retained;
            emit(HobbesCommandEvent {
                record: idx,
                mode: r.mode,
                word: r.visible,
                retained_word: r.retained,
                sample_index,
                kind: HobbesCommandEventKind::Continuation,
            });
        }
    }

    pub fn after_providers(
        &mut self,
        step: HobbesControlStep,
        sample_index: usize,
        mut evaluate: impl FnMut(usize, &mut OwnerState) -> i16,
        mut emit: impl FnMut(HobbesCommandEvent),
    ) {
        for idx in 1..=self.record_count {
            let r = self.records[idx - 1].as_mut().unwrap();
            match step {
                HobbesControlStep::Phased(group) => {
                    if group != Some(r.callback_group) {
                        continue;
                    }
                }
                HobbesControlStep::Fallback(tick) => {
                    if !tick {
                        return;
                    }
                }
            }
            let new_word = evaluate(idx, &mut self.owner_state);
            r.visible = if r.unsigned_mean_publication {
                HobbesCommandPublication::unsigned_mean(r.retained, new_word)
            } else {
                HobbesCommandPublication::half_sum(r.retained, new_word)
            };
            r.retained = new_word;
            emit(HobbesCommandEvent {
                record: idx,
                mode: r.mode,
                word: r.visible,
                retained_word: new_word,
                sample_index,
                kind: HobbesCommandEventKind::Callback,
            });
        }
    }
}
