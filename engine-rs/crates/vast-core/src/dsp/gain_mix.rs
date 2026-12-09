//! Functions 18 GAIN, 41 xGAIN, 42 +GAIN, 43 XFADE, 44 AMPMOD, 76 NOISE+ (`HobbesGainMix.swift`).

use crate::control_schedule::OriginalLocalControlGroup;
use crate::fixed_point::VastSample;
use crate::fun::FunFunctions;
use crate::hobbes_frame::{HobbesCommandEvent, HobbesCommandRecord, HobbesControlStep, HobbesFrame};
use crate::owner_command::{
    GainMixControl, OriginalOwnerCommandContext, OriginalOwnerCommandParameters, OwnerFamily,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GainMixKind {
    Gain,
    Multiply,
    Add,
    Xfade,
    AmpMod,
    Noise,
}

impl GainMixKind {
    pub const fn from_function_id(function_id: i32) -> Option<Self> {
        match function_id {
            18 => Some(Self::Gain),
            41 => Some(Self::Multiply),
            42 => Some(Self::Add),
            43 => Some(Self::Xfade),
            44 => Some(Self::AmpMod),
            76 => Some(Self::Noise),
            _ => None,
        }
    }

    pub const fn two_wire(self) -> bool {
        !matches!(self, Self::Gain | Self::Noise)
    }
}

#[derive(Debug, Clone)]
pub struct HobbesGainMix {
    pub kind: GainMixKind,
    pub coefficient_q23: i32,
    pub noise_state: u32,
}

impl HobbesGainMix {
    pub const NOISE_SEED: u32 = 0x9E37_79B9;

    pub const fn new(kind: GainMixKind, page: usize, note: i32) -> Self {
        let seed = Self::NOISE_SEED ^ ((page as u32) << 24) ^ ((note & 0x7f) as u32);
        Self {
            kind,
            coefficient_q23: 1 << 23,
            noise_state: if seed == 0 { Self::NOISE_SEED } else { seed },
        }
    }

    pub fn coefficient(&self) -> f64 {
        (self.coefficient_q23 as f64) / 8_388_608.0
    }

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        self.coefficient_q23 = event.amplitude_gain_q23();
    }

    #[inline(always)]
    pub const fn saturate(value: i64) -> i32 {
        if value < VastSample::MIN_RAW as i64 {
            VastSample::MIN_RAW
        } else if value > VastSample::MAX_RAW as i64 {
            VastSample::MAX_RAW
        } else {
            value as i32
        }
    }

    #[inline(always)]
    pub fn step_noise(state: &mut u32) -> i32 {
        *state ^= *state << 13;
        *state ^= *state >> 17;
        *state ^= *state << 5;
        (*state as i32) >> 8
    }

    #[inline]
    pub fn process(&mut self, upper: i32, lower: i32) -> i32 {
        let g = self.coefficient_q23 as i64;
        match self.kind {
            GainMixKind::Gain => Self::saturate(((upper as i64) * g) >> 23),
            GainMixKind::Multiply | GainMixKind::AmpMod => {
                let product = ((upper as i64) * (lower as i64)) >> 23;
                Self::saturate((product * g) >> 23)
            }
            GainMixKind::Add => {
                let sum = ((upper >> 1) as i64) + ((lower >> 1) as i64);
                Self::saturate((sum * g) >> 22)
            }
            GainMixKind::Xfade => {
                Self::saturate((upper as i64) + ((g * ((lower as i64) - (upper as i64))) >> 23))
            }
            GainMixKind::Noise => {
                let r = Self::step_noise(&mut self.noise_state);
                let noise = ((upper as i64) * (r as i64)) >> 23;
                Self::saturate((upper as i64) + ((noise * g) >> 23))
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct HobbesGainMixVoice {
    pub page: usize,
    pub function_id: i32,
    pub frame: HobbesFrame<GainMixControl>,
    pub block: HobbesGainMix,
    context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesGainMixVoice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
        note: i32,
    ) -> Self {
        assert!(matches!(parameters.family, OwnerFamily::GainMix | OwnerFamily::Xfade43));
        let page = parameters.start_page + 1;
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = GainMixControl::new(parameters, &context);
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
        let kind = GainMixKind::from_function_id(parameters.function_id).unwrap();
        let mut block = HobbesGainMix::new(kind, page, note);
        frame.publish_construction(0, |ev| block.write_command(ev));
        Self {
            page,
            function_id: parameters.function_id,
            frame,
            block,
            context,
            sources,
            sample_index: 0,
        }
    }

    pub fn two_wire(&self) -> bool {
        self.block.kind.two_wire()
    }

    pub fn refresh_pitch(
        &mut self,
        centered_key: i16,
        positive_velocity: i16,
        inverse_velocity: i16,
    ) {
        self.context.centered_key_cache = centered_key;
        self.context.positive_velocity = positive_velocity;
        self.context.inverse_velocity = inverse_velocity;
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

    pub fn process(&mut self, upper: VastSample, lower: VastSample) -> VastSample {
        let out = VastSample::new(self.block.process(upper.raw, lower.raw));
        self.sample_index += 1;
        out
    }
}
