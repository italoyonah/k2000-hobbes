//! Functions 64 2PARAM SHAPER, 66/67/68/72 SHAPE MOD / AMP MOD OSC, and 74 SHAPE2 (`HobbesOwner64_74.swift`).

use crate::control_schedule::OriginalLocalControlGroup;
use crate::dsp::oscillators::HobbesOscillatorBlock;
use crate::dsp::shaper19::HobbesShaper19;
use crate::fixed_point::VastSample;
use crate::fun::FunFunctions;
use crate::hobbes_frame::{HobbesCommandEvent, HobbesCommandRecord, HobbesControlStep, HobbesFrame};
use crate::owner_command::{
    OriginalOwnerCommandContext, OriginalOwnerCommandParameters, OwnerFamily, Shape2Control,
    ShapeModControl, TwoParamControl,
};

#[derive(Debug, Clone)]
pub struct HobbesTwoParam64 {
    pub even_q23: i32,
    pub odd_q23: i32,
}

impl Default for HobbesTwoParam64 {
    fn default() -> Self {
        Self::new()
    }
}

impl HobbesTwoParam64 {
    pub const fn new() -> Self {
        Self {
            even_q23: 1 << 23,
            odd_q23: 1 << 23,
        }
    }

    pub fn reset(&mut self) {}

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        if event.record == 1 {
            self.even_q23 = event.amplitude_gain_q23();
        } else {
            self.odd_q23 = event.amplitude_gain_q23();
        }
    }

    #[inline(always)]
    pub const fn phase(x: i32, gain_q23: i32) -> u32 {
        let product = ((x as i64) * (gain_q23 as i64)) >> 23;
        (product.wrapping_mul(12) << 9) as u32
    }

    #[inline(always)]
    pub fn transfer(x: i32, even_q23: i32, odd_q23: i32) -> i32 {
        let cosine = HobbesOscillatorBlock::sine_raw(Self::phase(x, even_q23).wrapping_add(1 << 30)) as i64;
        let sine = HobbesOscillatorBlock::sine_raw(Self::phase(x, odd_q23)) as i64;
        HobbesOscillatorBlock::wrap(((cosine - (1 << 23)) >> 1) + (sine >> 1))
    }

    #[inline]
    pub fn process(&mut self, input: VastSample) -> VastSample {
        VastSample::new(Self::transfer(input.raw, self.even_q23, self.odd_q23))
    }
}

#[derive(Debug, Clone)]
pub struct HobbesShape2 {
    pub terminal_pad_q23: i32,
    pub amount_q23: i32,
    pub gain_q23: i32,
}

impl HobbesShape2 {
    pub const fn new(terminal_pad_q23: i32) -> Self {
        Self {
            terminal_pad_q23,
            amount_q23: 1 << 23,
            gain_q23: 0,
        }
    }

    pub fn reset(&mut self) {}

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        if event.record == 1 {
            self.amount_q23 = event.amplitude_gain_q23();
        } else {
            self.gain_q23 = event.amplitude_gain_q23();
        }
    }

    #[inline(always)]
    pub fn shape(x: i32, amount_q23: i32) -> i32 {
        let first = HobbesShaper19::transfer(x, amount_q23);
        HobbesShaper19::transfer(first, (((amount_q23 as i64) * 3) >> 2) as i32)
    }

    #[inline]
    pub fn process(&mut self, input: VastSample) -> VastSample {
        let padded = ((Self::shape(input.raw, self.amount_q23) as i64) * (self.terminal_pad_q23 as i64)) >> 23;
        VastSample::new(HobbesOscillatorBlock::saturate((padded * (self.gain_q23 as i64)) >> 23))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeModKind {
    Multiply66,
    Add67,
    Single68,
    Lowpass69,
    AmpMod72,
}

impl ShapeModKind {
    pub const fn from_function_id(function_id: i32) -> Option<Self> {
        match function_id {
            66 => Some(Self::Multiply66),
            67 => Some(Self::Add67),
            68 => Some(Self::Single68),
            69 => Some(Self::Lowpass69),
            72 => Some(Self::AmpMod72),
            _ => None,
        }
    }

    pub const fn two_wire(self) -> bool {
        matches!(self, Self::Multiply66 | Self::Add67)
    }
}

#[derive(Debug, Clone)]
pub struct HobbesShapeModOsc {
    pub kind: ShapeModKind,
    pub terminal_pad_q23: i32,
    pub sample_rate: f64,
    pub word: i16,
    pub increment: u32,
    pub phase: u32,
    pub depth_q23: i32,
    pub gain_q23: i32,
}

impl HobbesShapeModOsc {
    pub const fn new(kind: ShapeModKind, terminal_pad_q23: i32, sample_rate: f64) -> Self {
        Self {
            kind,
            terminal_pad_q23,
            sample_rate,
            word: 0,
            increment: 0,
            phase: 0,
            depth_q23: 0,
            gain_q23: 0,
        }
    }

    pub fn frequency_hz(&self) -> f64 {
        HobbesOscillatorBlock::frequency_hz_for_word(self.word)
    }

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        match event.record {
            1 => {
                self.word = event.word;
                self.increment = HobbesOscillatorBlock::increment_for_word(self.word, self.sample_rate);
            }
            2 => self.depth_q23 = event.amplitude_gain_q23(),
            _ => self.gain_q23 = event.amplitude_gain_q23(),
        }
    }

    #[inline(always)]
    pub fn shape_mod(x: i32, sine: i32, depth_q23: i32) -> i32 {
        let u = HobbesOscillatorBlock::saturate(((x as i64) * (depth_q23 as i64)) >> 23);
        let carrier = (sine >> 2) as i64;
        let product = HobbesOscillatorBlock::wrap((carrier * (u as i64)) >> 23) as i64;
        let combined = HobbesOscillatorBlock::wrap(product + carrier);
        let amount = ((1i64 << 21) + ((3 * (u.unsigned_abs() as i64)) >> 2)) as i32;
        HobbesShaper19::transfer(combined, amount)
    }

    #[inline]
    pub fn process(&mut self, upper: i32, lower: i32) -> i32 {
        let sine = HobbesOscillatorBlock::sine_raw(self.phase);
        self.phase = self.phase.wrapping_add(self.increment);
        let y = match self.kind {
            ShapeModKind::AmpMod72 => {
                // Match Swift BitwiseShiftPrecedence > MultiplicationPrecedence in HobbesOwner64_74.swift:237
                let modulated = (((upper as i64) * (sine as i64)) >> 23) * ((self.depth_q23 as i64) >> 23);
                HobbesOscillatorBlock::saturate((upper as i64) + modulated)
            }
            ShapeModKind::Multiply66 => Self::shape_mod(
                HobbesOscillatorBlock::saturate(((upper as i64) * (lower as i64)) >> 23),
                sine,
                self.depth_q23,
            ),
            ShapeModKind::Add67 => Self::shape_mod(
                HobbesOscillatorBlock::saturate((upper as i64) + (lower as i64)),
                sine,
                self.depth_q23,
            ),
            ShapeModKind::Lowpass69 => return Self::shape_mod(upper, sine, self.depth_q23),
            ShapeModKind::Single68 => Self::shape_mod(upper, sine, self.depth_q23),
        };
        let padded = ((y as i64) * (self.terminal_pad_q23 as i64)) >> 23;
        HobbesOscillatorBlock::saturate((padded * (self.gain_q23 as i64)) >> 23)
    }
}

#[derive(Debug, Clone)]
pub struct HobbesTwoParamVoice {
    pub frame: HobbesFrame<TwoParamControl>,
    pub block: HobbesTwoParam64,
    context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesTwoParamVoice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
    ) -> Self {
        assert_eq!(parameters.family, OwnerFamily::TwoParam64);
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = TwoParamControl::new(parameters, &context);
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
                false,
                OriginalLocalControlGroup::Dsp2,
                Some(OriginalLocalControlGroup::Lfo),
                owner.constructor_commands[2],
            ),
        ];
        let frame = HobbesFrame::new(&records, owner);
        let mut block = HobbesTwoParam64::new();
        frame.publish_construction(0, |ev| block.write_command(ev));
        Self { frame, block, context, sources, sample_index: 0 }
    }

    pub fn refresh_pitch(&mut self, centered_key: i16, absolute_key: i16, inverse_velocity: i16) {
        self.context.centered_key_cache = centered_key;
        self.context.absolute_key_word = absolute_key;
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

#[derive(Debug, Clone)]
pub struct HobbesShapeModVoice {
    pub function_id: i32,
    pub frame: HobbesFrame<ShapeModControl>,
    pub block: HobbesShapeModOsc,
    context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesShapeModVoice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
        terminal_pad_q23: i32,
        sample_rate: f64,
    ) -> Self {
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = ShapeModControl::new(parameters, &context);
        let modes = parameters.final_words(None);
        let records = [
            HobbesCommandRecord::new(
                modes[0],
                true,
                OriginalLocalControlGroup::Dsp2,
                Some(OriginalLocalControlGroup::Lfo),
                owner.constructor_commands[0],
            ),
            HobbesCommandRecord::new(
                modes[1],
                false,
                OriginalLocalControlGroup::Dsp3,
                Some(OriginalLocalControlGroup::Fun34),
                owner.constructor_commands[2],
            ),
            HobbesCommandRecord::new(
                modes[2],
                false,
                OriginalLocalControlGroup::Dsp3,
                Some(OriginalLocalControlGroup::Envelope),
                owner.constructor_commands[4],
            ),
        ];
        let frame = HobbesFrame::new(&records, owner);
        let kind = ShapeModKind::from_function_id(parameters.function_id).unwrap();
        let mut block = HobbesShapeModOsc::new(kind, terminal_pad_q23, sample_rate);
        frame.publish_construction(0, |ev| block.write_command(ev));
        Self {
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

    #[allow(clippy::too_many_arguments)]
    pub fn refresh_pitch(
        &mut self,
        centered_key: i16,
        absolute_key: i16,
        physical_note: u8,
        remainder_word: i16,
        bipolar_velocity: i16,
        inverse_velocity: i16,
        selected_volume: i16,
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
        self.context.selected_volume = selected_volume;
        self.context.pitch_base = pitch_base;
        self.context.global_pitch = global_pitch;
        let ctx = &self.context;
        self.frame.update_owner(|o| o.refresh_initial(ctx));
    }

    pub fn before_providers(&mut self, step: HobbesControlStep) {
        let block = &mut self.block;
        self.frame.before_providers(step, self.sample_index, |ev| block.write_command(ev));
    }

    pub fn after_providers(
        &mut self,
        step: HobbesControlStep,
        controls: &[f32],
        envelope: i16,
        bend_word: i16,
        voice82: i16,
    ) {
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
        self.context.record3_live = envelope;
        self.context.record3_initial = voice82;
        let ctx = &self.context;
        let block = &mut self.block;
        self.frame.after_providers(
            step,
            self.sample_index,
            |rec, owner| owner.command(rec, ctx),
            |ev| block.write_command(ev),
        );
    }

    pub fn process(&mut self, upper: VastSample, lower: VastSample) -> VastSample {
        let out = VastSample::new(self.block.process(upper.raw, lower.raw));
        self.sample_index += 1;
        out
    }
}

#[derive(Debug, Clone)]
pub struct HobbesShape2Voice {
    pub frame: HobbesFrame<Shape2Control>,
    pub block: HobbesShape2,
    context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesShape2Voice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
        terminal_pad_q23: i32,
    ) -> Self {
        assert_eq!(parameters.family, OwnerFamily::Shape2_74);
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = Shape2Control::new(parameters, &context);
        let modes = parameters.final_words(None);
        let records = [
            HobbesCommandRecord::new(
                modes[0],
                false,
                OriginalLocalControlGroup::Dsp3,
                Some(OriginalLocalControlGroup::Fun34),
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
        let mut block = HobbesShape2::new(terminal_pad_q23);
        frame.publish_construction(0, |ev| block.write_command(ev));
        Self { frame, block, context, sources, sample_index: 0 }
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

    pub fn after_providers(
        &mut self,
        step: HobbesControlStep,
        controls: &[f32],
        envelope: i16,
        voice82: Option<i16>,
    ) {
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
        self.context.live_envelope = envelope;
        if let Some(v82) = voice82 {
            self.context.initial_envelope = v82;
            self.context.voice82 = v82;
        }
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
