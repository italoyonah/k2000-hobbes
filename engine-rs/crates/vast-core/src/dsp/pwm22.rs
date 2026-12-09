//! Function 22 PWM (`HobbesPWM22.swift`).

use crate::control_schedule::OriginalLocalControlGroup;
use crate::fixed_point::VastSample;
use crate::fun::FunFunctions;
use crate::hobbes_frame::{HobbesCommandEvent, HobbesCommandRecord, HobbesControlStep, HobbesFrame};
use crate::owner_command::{
    OriginalOwnerCommandContext, OriginalOwnerCommandParameters, OwnerFamily, PwmControl,
};

#[derive(Debug, Clone)]
pub struct HobbesPwm22 {
    pub word: i16,
    pub width_q23: i32,
}

impl Default for HobbesPwm22 {
    fn default() -> Self {
        Self::new()
    }
}

impl HobbesPwm22 {
    pub const fn new() -> Self {
        Self {
            word: 0,
            width_q23: 1 << 22,
        }
    }

    pub fn width(&self) -> f64 {
        (self.width_q23 as f64) / 8_388_608.0
    }

    pub fn offset(&self) -> f64 {
        (Self::offset_q23(self.width_q23) as f64) / 8_388_608.0
    }

    pub fn reset(&mut self) {}

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        assert_eq!(event.record, 1);
        self.word = event.word;
        self.width_q23 = event.amplitude_gain_q23();
    }

    #[inline(always)]
    pub const fn offset_q23(width_q23: i32) -> i64 {
        2 * (width_q23 as i64) - (1i64 << 23)
    }

    #[inline(always)]
    pub const fn shift(x: i32, width_q23: i32) -> i32 {
        let sum = (x as i64) + Self::offset_q23(width_q23);
        if sum < VastSample::MIN_RAW as i64 {
            VastSample::MIN_RAW
        } else if sum > VastSample::MAX_RAW as i64 {
            VastSample::MAX_RAW
        } else {
            sum as i32
        }
    }

    #[inline(always)]
    pub fn process(&mut self, input: VastSample) -> VastSample {
        VastSample::new(Self::shift(input.raw, self.width_q23))
    }
}

#[derive(Debug, Clone)]
pub struct HobbesPwmVoice {
    pub page: usize,
    pub frame: HobbesFrame<PwmControl>,
    pub block: HobbesPwm22,
    context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesPwmVoice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
    ) -> Self {
        assert_eq!(parameters.family, OwnerFamily::Pwm22);
        let page = parameters.start_page + 1;
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = PwmControl::new(parameters, &context);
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
        let mut block = HobbesPwm22::new();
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
