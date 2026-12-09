//! Functions 39 BAL and 40 PANNER (`HobbesBalanceVoice.swift`).

use crate::control_schedule::OriginalLocalControlGroup;
use crate::fixed_point::{HobbesFixedPoint, VastSample};
use crate::fun::FunFunctions;
use crate::hobbes_frame::{HobbesCommandEvent, HobbesCommandRecord, HobbesControlStep, HobbesFrame};
use crate::owner_command::{
    BalanceControl, OriginalOwnerCommandContext, OriginalOwnerCommandParameters,
};

#[derive(Debug, Clone)]
pub struct HobbesBalanceBlock {
    pub terminal_pad_q23: i32,
    pub lower_gain_q23: i32,
    pub upper_gain_q23: i32,
}

impl HobbesBalanceBlock {
    pub fn new(terminal_pad_q23: i32) -> Self {
        assert!((0..=(1 << 23)).contains(&terminal_pad_q23));
        Self {
            terminal_pad_q23,
            lower_gain_q23: 1 << 23,
            upper_gain_q23: 1 << 23,
        }
    }

    pub fn reset(&mut self) {
        self.lower_gain_q23 = 1 << 23;
        self.upper_gain_q23 = 1 << 23;
    }

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        if event.record == 1 {
            self.lower_gain_q23 = event.amplitude_gain_q23();
        } else {
            self.upper_gain_q23 = event.amplitude_gain_q23();
        }
    }

    #[inline]
    pub fn process_wires(&self, lower: VastSample, upper: VastSample) -> (VastSample, VastSample) {
        (
            HobbesFixedPoint::terminal(
                HobbesFixedPoint::pad(lower.raw, self.terminal_pad_q23),
                self.lower_gain_q23,
            ),
            HobbesFixedPoint::terminal(
                HobbesFixedPoint::pad(upper.raw, self.terminal_pad_q23),
                self.upper_gain_q23,
            ),
        )
    }

    #[inline]
    pub fn process(&mut self, input: VastSample) -> VastSample {
        let (l, u) = self.process_wires(input, input);
        l + u
    }
}

#[derive(Debug, Clone)]
pub struct HobbesBalanceVoice {
    pub frame: HobbesFrame<BalanceControl>,
    pub context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub block: HobbesBalanceBlock,
    pub visible_lower: i16,
    pub visible_upper: i16,
    pub sample_index: usize,
}

impl HobbesBalanceVoice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
        terminal_pad_q23: i32,
    ) -> Self {
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = BalanceControl::new(parameters, &context);
        let modes = parameters.final_words(Some([0, 0]));
        let visible_lower = owner.constructor_commands[0];
        let visible_upper = owner.constructor_commands[2];
        let records = [
            HobbesCommandRecord::new(
                modes[0],
                false,
                OriginalLocalControlGroup::Dsp4,
                Some(OriginalLocalControlGroup::Envelope),
                owner.constructor_commands[0],
            ),
            HobbesCommandRecord::new(
                modes[1],
                false,
                OriginalLocalControlGroup::Dsp4,
                Some(OriginalLocalControlGroup::Envelope),
                owner.constructor_commands[2],
            ),
        ];
        let frame = HobbesFrame::new(&records, owner);
        let mut block = HobbesBalanceBlock::new(terminal_pad_q23);
        frame.publish_construction(0, |ev| block.write_command(ev));
        Self {
            frame,
            context,
            sources,
            block,
            visible_lower,
            visible_upper,
            sample_index: 0,
        }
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

    pub fn process_wires(&mut self, lower: VastSample, upper: VastSample) -> (VastSample, VastSample) {
        let out = self.block.process_wires(lower, upper);
        self.sample_index += 1;
        out
    }

    pub fn before_providers(&mut self, step: HobbesControlStep) {
        let block = &mut self.block;
        let vl = &mut self.visible_lower;
        let vu = &mut self.visible_upper;
        self.frame.before_providers(step, self.sample_index, |ev| {
            block.write_command(ev);
            if ev.record == 1 {
                *vl = ev.word;
            } else {
                *vu = ev.word;
            }
        });
    }

    pub fn after_providers(
        &mut self,
        step: HobbesControlStep,
        controls: &[f32],
        envelope: i16,
        channel_d2: i16,
        channel_d4: i16,
        voice82: i16,
    ) {
        match step {
            HobbesControlStep::Phased(g) => {
                if g != Some(OriginalLocalControlGroup::Dsp3)
                    && g != Some(OriginalLocalControlGroup::Dsp4)
                {
                    return;
                }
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
        self.context.live_envelope = envelope;
        self.context.channel_d2 = channel_d2;
        self.context.channel_d4 = channel_d4;
        self.context.mid_chain_gain = voice82;
        self.context.voice82 = voice82;
        let ctx = &self.context;
        if matches!(
            step,
            HobbesControlStep::Phased(Some(OriginalLocalControlGroup::Dsp3))
                | HobbesControlStep::Fallback(true)
        ) {
            self.frame.update_owner(|o| o.update_position(ctx));
        }
        let block = &mut self.block;
        let vl = &mut self.visible_lower;
        let vu = &mut self.visible_upper;
        self.frame.after_providers(
            step,
            self.sample_index,
            |rec, owner| owner.command(rec, ctx),
            |ev| {
                block.write_command(ev);
                if ev.record == 1 {
                    *vl = ev.word;
                } else {
                    *vu = ev.word;
                }
            },
        );
    }
}
