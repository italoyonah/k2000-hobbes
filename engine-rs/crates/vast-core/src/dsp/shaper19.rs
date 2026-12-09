//! Function 19 SHAPER (`HobbesShaper19.swift`).

use std::sync::OnceLock;

use crate::control_schedule::OriginalLocalControlGroup;
use crate::fixed_point::VastSample;
use crate::fun::FunFunctions;
use crate::hobbes_frame::{HobbesCommandEvent, HobbesCommandRecord, HobbesControlStep, HobbesFrame};
use crate::owner_command::{
    OriginalOwnerCommandContext, OriginalOwnerCommandParameters, OwnerFamily, ShaperControl,
};

#[derive(Debug, Clone)]
pub struct HobbesShaper19 {
    pub word: i16,
    pub amount_q23: i32,
}

impl Default for HobbesShaper19 {
    fn default() -> Self {
        Self::new()
    }
}

impl HobbesShaper19 {
    pub const TABLE_BITS: usize = 12;

    fn sine_table() -> &'static [i32] {
        static SINE: OnceLock<Box<[i32]>> = OnceLock::new();
        SINE.get_or_init(|| {
            let n = 1usize << Self::TABLE_BITS;
            let mut v = Vec::with_capacity(n + 1);
            for index in 0..=n {
                let value = (2.0 * std::f64::consts::PI * (index as f64) / (n as f64)).sin()
                    * 8_388_608.0;
                let r = value.round().clamp(VastSample::MIN_RAW as f64, VastSample::MAX_RAW as f64);
                v.push(r as i32);
            }
            v.into_boxed_slice()
        })
    }

    pub fn prepare() {
        let _ = Self::sine_table().len();
    }

    pub const fn new() -> Self {
        Self {
            word: 0,
            amount_q23: 1 << 23,
        }
    }

    pub fn adjust(&self) -> f64 {
        (self.amount_q23 as f64) / 8_388_608.0
    }

    pub fn reset(&mut self) {}

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        assert_eq!(event.record, 1);
        self.word = event.word;
        self.amount_q23 = event.amplitude_gain_q23();
    }

    #[inline(always)]
    pub fn transfer(x: i32, amount_q23: i32) -> i32 {
        let sine = Self::sine_table();
        let product = ((x as i64) * (amount_q23 as i64)) >> 23;
        let p = product.clamp(VastSample::MIN_RAW as i64, VastSample::MAX_RAW as i64) as i32;
        let turns = p.wrapping_mul(2) & 0x7f_ffff;
        let index = (turns >> 11) as usize;
        let fraction = (turns & 0x7ff) as i64;
        let a = sine[index] as i64;
        let b = sine[index + 1] as i64;
        (a + (((b - a) * fraction) >> 11)) as i32
    }

    #[inline(always)]
    pub fn process(&mut self, input: VastSample) -> VastSample {
        VastSample::new(Self::transfer(input.raw, self.amount_q23))
    }
}

#[derive(Debug, Clone)]
pub struct HobbesShaperVoice {
    pub page: usize,
    pub frame: HobbesFrame<ShaperControl>,
    pub block: HobbesShaper19,
    context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesShaperVoice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
    ) -> Self {
        assert_eq!(parameters.family, OwnerFamily::Shaper19);
        let page = parameters.start_page + 1;
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = ShaperControl::new(parameters, &context);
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
        let mut block = HobbesShaper19::new();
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
