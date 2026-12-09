//! Functions 20 DIST and 31 WRAP (`HobbesDistWrap20_31.swift`).

use std::sync::OnceLock;

use crate::control_schedule::OriginalLocalControlGroup;
use crate::fixed_point::VastSample;
use crate::fun::FunFunctions;
use crate::hobbes_frame::{HobbesCommandEvent, HobbesCommandRecord, HobbesControlStep, HobbesFrame};
use crate::owner_command::{
    DistWrapControl, OriginalOwnerCommandContext, OriginalOwnerCommandParameters, OwnerFamily,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistWrapKind {
    Dist,
    Wrap,
}

#[derive(Debug, Clone)]
pub struct HobbesDistWrap {
    pub kind: DistWrapKind,
    pub word: i16,
    pub gain_q23: i32,
}

impl HobbesDistWrap {
    pub const DIST_GAIN: i64 = 17;
    pub const WRAP_GAIN: i64 = 30;
    pub const TANH_SEGMENTS_BITS: usize = 12;
    pub const TANH_FRACTION_BITS: usize = 23 + 3 - Self::TANH_SEGMENTS_BITS; // 14

    fn tanh_table() -> &'static [i32] {
        static TABLE: OnceLock<Box<[i32]>> = OnceLock::new();
        TABLE.get_or_init(|| {
            let n = 1usize << Self::TANH_SEGMENTS_BITS;
            let mut v = Vec::with_capacity(n + 1);
            for index in 0..=n {
                let x = (index as f64) * 8.0 / (n as f64);
                let val = (x.tanh() * 8_388_608.0).round().min(VastSample::MAX_RAW as f64);
                v.push(val as i32);
            }
            v.into_boxed_slice()
        })
    }

    pub fn prepare() {
        let _ = Self::tanh_table().len();
    }

    pub const fn new(kind: DistWrapKind) -> Self {
        Self {
            kind,
            word: 0,
            gain_q23: 1 << 23,
        }
    }

    pub fn gain(&self) -> f64 {
        (self.gain_q23 as f64) / 8_388_608.0
    }

    pub fn reset(&mut self) {}

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        assert_eq!(event.record, 1);
        self.word = event.word;
        self.gain_q23 = event.amplitude_gain_q23();
    }

    #[inline(always)]
    pub fn distort(x: i32, gain_q23: i32) -> i32 {
        let table = Self::tanh_table();
        let v = ((x as i64) * (gain_q23 as i64) * Self::DIST_GAIN) >> 23;
        let magnitude = if v < 0 { -v } else { v };
        let y = if magnitude >= (8i64 << 23) {
            table[1 << Self::TANH_SEGMENTS_BITS]
        } else {
            let index = (magnitude >> Self::TANH_FRACTION_BITS) as usize;
            let fraction = magnitude & ((1i64 << Self::TANH_FRACTION_BITS) - 1);
            let a = table[index] as i64;
            let b = table[index + 1] as i64;
            (a + (((b - a) * fraction) >> Self::TANH_FRACTION_BITS)) as i32
        };
        if v < 0 { -y } else { y }
    }

    #[inline(always)]
    pub fn wrap(x: i32, gain_q23: i32) -> i32 {
        let v = ((x as i64) * (gain_q23 as i64) * Self::WRAP_GAIN) >> 23;
        ((v << 40) >> 40) as i32
    }

    #[inline(always)]
    pub fn process(&mut self, input: VastSample) -> VastSample {
        let raw = match self.kind {
            DistWrapKind::Dist => Self::distort(input.raw, self.gain_q23),
            DistWrapKind::Wrap => Self::wrap(input.raw, self.gain_q23),
        };
        VastSample::new(raw)
    }
}

#[derive(Debug, Clone)]
pub struct HobbesDistWrapVoice {
    pub page: usize,
    pub frame: HobbesFrame<DistWrapControl>,
    pub block: HobbesDistWrap,
    context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesDistWrapVoice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
    ) -> Self {
        assert!(matches!(parameters.family, OwnerFamily::Dist20 | OwnerFamily::Wrap31));
        let page = parameters.start_page + 1;
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = DistWrapControl::new(parameters, &context);
        let callbacks = [
            OriginalLocalControlGroup::Dsp1,
            OriginalLocalControlGroup::Dsp2,
            OriginalLocalControlGroup::Dsp3,
            OriginalLocalControlGroup::Dsp4,
        ];
        let copies = [
            OriginalLocalControlGroup::Fun12,
            OriginalLocalControlGroup::Lfo,
            OriginalLocalControlGroup::Fun34,
            OriginalLocalControlGroup::Envelope,
        ];
        let record = HobbesCommandRecord::new(
            parameters.final_words(None)[0],
            false,
            callbacks[parameters.start_page],
            Some(copies[parameters.start_page]),
            owner.constructor_command,
        );
        let frame = HobbesFrame::new(&[record], owner);
        let kind = if parameters.family == OwnerFamily::Dist20 {
            DistWrapKind::Dist
        } else {
            DistWrapKind::Wrap
        };
        let mut block = HobbesDistWrap::new(kind);
        frame.publish_construction(0, |ev| block.write_command(ev));
        Self { page, frame, block, context, sources, sample_index: 0 }
    }

    pub fn refresh_pitch(
        &mut self,
        centered_key: i16,
        absolute_key: i16,
        positive_velocity: i16,
        inverse_velocity: i16,
        selected_volume: i16,
    ) {
        self.context.centered_key_cache = centered_key;
        self.context.absolute_key_word = absolute_key;
        self.context.positive_velocity = positive_velocity;
        self.context.inverse_velocity = inverse_velocity;
        self.context.selected_volume = selected_volume;
        let ctx = &self.context;
        self.frame.update_owner(|o| o.refresh_initial(ctx));
    }

    pub fn before_providers(&mut self, step: HobbesControlStep) {
        let block = &mut self.block;
        self.frame.before_providers(step, self.sample_index, |ev| block.write_command(ev));
    }

    pub fn after_providers(&mut self, step: HobbesControlStep, controls: &[f32]) {
        match step {
            HobbesControlStep::Phased(g) => {
                if g.and_then(|x| x.page()).is_none() { return; }
            }
            HobbesControlStep::Fallback(tick) => {
                if !tick { return; }
            }
        }
        for &src in &self.sources {
            if src < controls.len() {
                self.context.sources[src] = FunFunctions::encode(controls[src]) as i16;
            }
        }
        let ctx = &self.context;
        let block = &mut self.block;
        self.frame.after_providers(
            step,
            self.sample_index,
            |_, owner| owner.command(ctx),
            |ev| block.write_command(ev),
        );
    }

    pub fn process(&mut self, input: VastSample) -> VastSample {
        let out = self.block.process(input);
        self.sample_index += 1;
        out
    }
}
