//! Wave and LF oscillator sample blocks (functions 23-30, 33, 34, 53, 71) (`HobbesOscillators.swift`).

use std::sync::OnceLock;

use crate::control_schedule::OriginalLocalControlGroup;
use crate::dsp::shaper19::HobbesShaper19;
use crate::fixed_point::VastSample;
use crate::fun::FunFunctions;
use crate::hobbes_frame::{HobbesCommandEvent, HobbesCommandRecord, HobbesControlStep, HobbesFrame};
use crate::owner_command::{
    OriginalOwnerCommandContext, OriginalOwnerCommandParameters, OwnerFamily, WaveOscillatorControl,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HobbesWaveKind {
    Sine,
    SawShaper,
    SawAdd,
    Saw,
    Square,
    SyncMaster,
    SyncSlave,
    SawDist,
    SineAdd,
}

impl HobbesWaveKind {
    pub const fn from_function_id(function_id: i32) -> Option<Self> {
        match function_id {
            23 | 24 => Some(Self::Sine),
            25 => Some(Self::SawShaper),
            26 => Some(Self::SawAdd),
            27 | 28 => Some(Self::Saw),
            29 | 30 => Some(Self::Square),
            33 => Some(Self::SyncMaster),
            34 => Some(Self::SyncSlave),
            53 => Some(Self::SawDist),
            71 => Some(Self::SineAdd),
            _ => None,
        }
    }

    pub const fn replaces_input(self) -> bool {
        matches!(
            self,
            Self::Sine | Self::Saw | Self::Square | Self::SyncMaster | Self::SyncSlave
        )
    }
}

#[derive(Debug, Clone)]
pub struct HobbesOscillatorBlock {
    pub kind: HobbesWaveKind,
    pub sample_rate: f64,
    pub word: i16,
    pub increment: u32,
    pub phase: u32,
    pub wrapped: bool,
}

impl HobbesOscillatorBlock {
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

    pub const fn new(kind: HobbesWaveKind, sample_rate: f64) -> Self {
        Self {
            kind,
            sample_rate,
            word: 0,
            increment: 0,
            phase: 0,
            wrapped: false,
        }
    }

    #[inline]
    pub fn frequency_hz_for_word(word: i16) -> f64 {
        let raw = word as u16;
        let exponent = (raw >> 11) as i32;
        let mantissa = (raw & 0x7ff) as f64;
        24_000.0 * (2048.0 + mantissa) / 2048.0 * 2.0f64.powi(exponent - 32)
    }

    #[inline]
    pub fn increment_for_word(word: i16, sample_rate: f64) -> u32 {
        let turns = Self::frequency_hz_for_word(word) / sample_rate;
        (turns * 4_294_967_296.0).round().min(u32::MAX as f64) as u32
    }

    pub fn frequency_hz(&self) -> f64 {
        Self::frequency_hz_for_word(self.word)
    }

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        assert_eq!(event.record, 1);
        self.word = event.word;
        self.increment = Self::increment_for_word(self.word, self.sample_rate);
    }

    #[inline(always)]
    pub const fn saw_raw(phase: u32) -> i32 {
        let unsigned = phase >> 9;
        let signed = (unsigned as i32) - (1 << 22);
        VastSample::clamp(signed << 1)
    }

    #[inline(always)]
    pub fn sine_raw(phase: u32) -> i32 {
        let sine = Self::sine_table();
        let index = (phase >> 20) as usize;
        let fraction = ((phase >> 4) & 0xffff) as i64;
        let a = sine[index] as i64;
        let b = sine[index + 1] as i64;
        (a + (((b - a) * fraction) >> 16)) as i32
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
    pub const fn wrap(value: i64) -> i32 {
        ((value << 40) >> 40) as i32
    }

    #[inline(always)]
    pub fn saw_shaper(x: i32, saw: i32) -> i32 {
        let scaled = Self::saturate(2 * (x as i64));
        HobbesShaper19::transfer(Self::wrap((scaled as i64) + (saw as i64)), 1 << 21)
    }

    #[inline(always)]
    pub const fn saw_dist(x: i32, saw: i32) -> i32 {
        let v = Self::wrap((x as i64) + (saw as i64)) as i64;
        (((v * v) >> 23) as i32) - (3 << 20)
    }

    #[inline]
    pub fn process(&mut self, input: VastSample) -> VastSample {
        let p = self.phase;
        self.phase = self.phase.wrapping_add(self.increment);
        self.wrapped = self.phase < p;
        let x = input.raw;
        let raw = match self.kind {
            HobbesWaveKind::Saw | HobbesWaveKind::SyncMaster | HobbesWaveKind::SyncSlave => {
                Self::saw_raw(p)
            }
            HobbesWaveKind::Sine => Self::sine_raw(p),
            HobbesWaveKind::Square => {
                if p < 0x8000_0000 { VastSample::MAX_RAW } else { VastSample::MIN_RAW }
            }
            HobbesWaveKind::SawAdd => Self::saturate((x as i64) + (Self::saw_raw(p) as i64)),
            HobbesWaveKind::SineAdd => Self::saturate((x as i64) + (Self::sine_raw(p) as i64)),
            HobbesWaveKind::SawShaper => Self::saw_shaper(x, Self::saw_raw(p)),
            HobbesWaveKind::SawDist => Self::saw_dist(x, Self::saw_raw(p)),
        };
        VastSample::new(raw)
    }

    #[inline]
    pub fn process_slave(&mut self, master: Option<&HobbesOscillatorBlock>) -> VastSample {
        let output = VastSample::new(Self::saw_raw(self.phase));
        let p = self.phase;
        self.phase = self.phase.wrapping_add(self.increment);
        self.wrapped = self.phase < p;
        if let Some(m) = master {
            if m.wrapped && m.increment > 0 {
                self.phase = (((m.phase as u64) * (self.increment as u64)) / (m.increment as u64)) as u32;
            }
        }
        output
    }
}

#[derive(Debug, Clone)]
pub struct HobbesOscillatorVoice {
    pub page: usize,
    pub function_id: i32,
    pub frame: HobbesFrame<WaveOscillatorControl>,
    pub block: HobbesOscillatorBlock,
    context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesOscillatorVoice {
    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
        sample_rate: f64,
    ) -> Self {
        assert!(matches!(
            parameters.family,
            OwnerFamily::WaveOscillator | OwnerFamily::LfOscillator
        ));
        let page = parameters.start_page + 1;
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = WaveOscillatorControl::new(parameters, &context);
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
            true,
            callbacks[parameters.start_page],
            Some(copies[parameters.start_page]),
            owner.constructor_command,
        );
        let frame = HobbesFrame::new(&[record], owner);
        let kind = HobbesWaveKind::from_function_id(parameters.function_id).unwrap();
        let mut block = HobbesOscillatorBlock::new(kind, sample_rate);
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
            |_, owner| owner.command(ctx),
            |ev| block.write_command(ev),
        );
    }

    pub fn refresh_pitch(
        &mut self,
        centered_key: i16,
        physical_note: u8,
        remainder_word: i16,
        velocity: i16,
        pitch_base: i16,
        global_pitch: i16,
    ) {
        self.context.centered_key_cache = centered_key;
        self.context.positive_velocity = velocity;
        self.context.pitch_base = pitch_base;
        self.context.global_pitch = global_pitch;
        self.context.physical_voice_note = physical_note;
        self.context.sample_root_and_remainder_minus_one = 0;
        self.context.clear_remainder_words();
        self.context.set_remainder_word((physical_note as i32) % 12, remainder_word);
        let ctx = &self.context;
        self.frame.update_owner(|o| o.refresh_initial(ctx));
    }

    pub fn process(&mut self, input: VastSample) -> VastSample {
        let out = self.block.process(input);
        self.sample_index += 1;
        out
    }

    pub fn process_slave(&mut self, master: Option<&HobbesOscillatorBlock>) -> VastSample {
        let out = self.block.process_slave(master);
        self.sample_index += 1;
        out
    }
}
