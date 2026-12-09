//! Function 69 LOPAS2 + SHAPE MOD OSC (`HobbesLowpassShapeMod69.swift`).

use crate::control_schedule::OriginalLocalControlGroup;
use crate::dsp::four_pole::{FourPoleResponse, HobbesFourPole};
use crate::dsp::owner64_74::{HobbesShapeModOsc, ShapeModKind};
use crate::fixed_point::VastSample;
use crate::fun::FunFunctions;
use crate::hobbes_frame::{HobbesCommandEvent, HobbesCommandRecord, HobbesControlStep, HobbesFrame};
use crate::owner_command::{
    LowpassShapeModControl, OriginalOwnerCommandContext, OriginalOwnerCommandParameters,
    OwnerFamily,
};

#[derive(Debug, Clone)]
pub struct HobbesLowpassShapeMod69 {
    pub sample_rate: f64,
    pub lowpass: HobbesFourPole,
    pub shape_mod: HobbesShapeModOsc,
}

impl HobbesLowpassShapeMod69 {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            lowpass: HobbesFourPole::new(FourPoleResponse::LpGate, sample_rate, 1 << 23),
            shape_mod: HobbesShapeModOsc::new(ShapeModKind::Lowpass69, 1 << 23, sample_rate),
        }
    }

    pub fn reset(&mut self) {
        self.lowpass.reset();
        self.shape_mod = HobbesShapeModOsc::new(ShapeModKind::Lowpass69, 1 << 23, self.sample_rate);
    }

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        let renumbered = |record: usize| HobbesCommandEvent { record, ..event };
        match event.record {
            1 => self.lowpass.write_command(event),
            2 => self.shape_mod.write_command(renumbered(1)),
            3 => self.shape_mod.write_command(renumbered(2)),
            _ => panic!("69 has records 1..=3"),
        }
    }

    #[inline]
    pub fn lowpass_stage(&mut self, x: i32) -> i32 {
        self.lowpass.process(VastSample::new(x)).raw
    }

    #[inline]
    pub fn process(&mut self, input: VastSample) -> VastSample {
        let lp = self.lowpass_stage(input.raw);
        VastSample::new(self.shape_mod.process(lp, 0))
    }
}

#[derive(Debug, Clone)]
pub struct HobbesLowpassShapeModVoice {
    pub frame: HobbesFrame<LowpassShapeModControl>,
    pub block: HobbesLowpassShapeMod69,
    context: OriginalOwnerCommandContext,
    attack_velocity: i16,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesLowpassShapeModVoice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
        attack_velocity: i16,
        sample_rate: f64,
    ) -> Self {
        assert_eq!(parameters.family, OwnerFamily::LowpassShapeMod69);
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = LowpassShapeModControl::new(parameters, &context, attack_velocity);
        let modes = parameters.final_words(None);
        let records = [
            HobbesCommandRecord::new(
                modes[0],
                false,
                OriginalLocalControlGroup::Dsp1,
                Some(OriginalLocalControlGroup::Fun12),
                owner.constructor_commands[0],
            ),
            HobbesCommandRecord::new(
                modes[1],
                true,
                OriginalLocalControlGroup::Dsp2,
                Some(OriginalLocalControlGroup::Lfo),
                owner.constructor_commands[2],
            ),
            HobbesCommandRecord::new(
                modes[2],
                false,
                OriginalLocalControlGroup::Dsp3,
                Some(OriginalLocalControlGroup::Fun34),
                owner.constructor_commands[4],
            ),
        ];
        let frame = HobbesFrame::new(&records, owner);
        let mut block = HobbesLowpassShapeMod69::new(sample_rate);
        frame.publish_construction(0, |ev| block.write_command(ev));
        Self { frame, block, context, attack_velocity, sources, sample_index: 0 }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn refresh_pitch(
        &mut self,
        centered_key: i16,
        absolute_key: i16,
        physical_note: u8,
        remainder_word: i16,
        attack_velocity: i16,
        bipolar_velocity: i16,
        inverse_velocity: i16,
        pitch_base: i16,
        global_pitch: i16,
    ) {
        self.context.centered_key_cache = centered_key;
        self.context.absolute_key_word = absolute_key;
        self.context.physical_voice_note = physical_note;
        self.context.clear_remainder_words();
        self.context.set_remainder_word((physical_note as i32) % 12, remainder_word);
        self.context.positive_velocity = bipolar_velocity;
        self.context.inverse_velocity = inverse_velocity;
        self.context.pitch_base = pitch_base;
        self.context.global_pitch = global_pitch;
        self.attack_velocity = attack_velocity;
        let ctx = &self.context;
        let atk = self.attack_velocity;
        self.frame.update_owner(|o| o.refresh_initial(ctx, atk));
    }

    pub fn before_providers(&mut self, step: HobbesControlStep) {
        let block = &mut self.block;
        self.frame.before_providers(step, self.sample_index, |ev| block.write_command(ev));
    }

    pub fn after_providers(&mut self, step: HobbesControlStep, controls: &[f32], bend_word: i16) {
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
        self.context.record1_live = bend_word;
        let ctx = &self.context;
        let block = &mut self.block;
        self.frame.after_providers(
            step,
            self.sample_index,
            |rec, owner| owner.command(rec, ctx),
            |ev| block.write_command(ev),
        );
    }

    pub fn process(&mut self, input: VastSample) -> VastSample {
        let out = self.block.process(input);
        self.sample_index += 1;
        out
    }
}
