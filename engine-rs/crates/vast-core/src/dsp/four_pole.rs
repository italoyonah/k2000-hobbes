//! Shared one/two-section fixed-point filter for 23 K2000 filter/EQ/stimulator functions
//! (`HobbesFourPole50.swift`, `HobbesFourPoleControl.swift`, `HobbesFourPoleVoice.swift`).

use crate::control_schedule::OriginalLocalControlGroup;
use crate::dsp::dist_wrap::HobbesDistWrap;
use crate::fixed_point::{HobbesFixedPoint, VastSample};
use crate::fun::FunFunctions;
use crate::hobbes_frame::{HobbesCommandEvent, HobbesCommandRecord, HobbesControlStep, HobbesFrame};
use crate::owner_command::{
    FourPoleControl, OriginalOwnerCommandContext, OriginalOwnerCommandParameters, OwnerFamily,
};
use crate::owner_tables::HobbesFourPoleProjection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FourPoleResponse {
    Lowpass,
    Highpass,
    TwinPeaks,
    DoubleNotch,
    Lp2Res,
    ParametricEq,
    Lowpass2,
    ParaMid,
    SteepBass,
    LowShelf,
    HighShelf,
    Bandpass,
    Notch,
    Allpass,
    Stimulator,
    LpGate,
    Band2,
    Notch2,
    Hipas2,
    OnePoleLowpass,
    OnePoleHighpass,
    OnePoleAllpass,
    LpClip,
}

#[derive(Debug, Clone, Copy, Default)]
struct HobbesFourPoleSection {
    b0: i32,
    b1: i32,
    b2: i32,
    a1: i32,
    a2: i32,
    x1: i32,
    x2: i32,
    y1: i32,
    y2: i32,
}

impl HobbesFourPoleSection {
    fn configure(&mut self, frequency: f64, q: f64, sample_rate: f64, response: FourPoleResponse) {
        let g = (std::f64::consts::PI * frequency.min(0.49 * sample_rate) / sample_rate).tan();
        let d = 1.0 + g / q + g * g;
        let lowpass = matches!(
            response,
            FourPoleResponse::LowShelf | FourPoleResponse::OnePoleLowpass | FourPoleResponse::LpClip
        );
        if lowpass || response == FourPoleResponse::HighShelf {
            let k = g;
            self.b0 = HobbesFixedPoint::coefficient_q30((if lowpass { k } else { 1.0 }) / (1.0 + k));
            self.b1 = if lowpass { self.b0 } else { -self.b0 };
            self.b2 = 0;
            self.a1 = HobbesFixedPoint::coefficient_q30((k - 1.0) / (k + 1.0));
            self.a2 = 0;
            return;
        }
        if matches!(response, FourPoleResponse::Stimulator | FourPoleResponse::OnePoleHighpass) {
            let k = g;
            self.b0 = HobbesFixedPoint::coefficient_q30(1.0 / (1.0 + k));
            self.b1 = -self.b0;
            self.b2 = 0;
            self.a1 = HobbesFixedPoint::coefficient_q30((k - 1.0) / (k + 1.0));
            self.a2 = 0;
            return;
        }
        if response == FourPoleResponse::OnePoleAllpass {
            self.a1 = HobbesFixedPoint::coefficient_q30((g - 1.0) / (g + 1.0));
            self.b0 = self.a1;
            self.b1 = 1 << 30;
            self.b2 = 0;
            self.a2 = 0;
            return;
        }
        if matches!(response, FourPoleResponse::Notch | FourPoleResponse::Notch2) {
            self.b0 = HobbesFixedPoint::coefficient_q30((1.0 + g * g) / d);
            self.b1 = HobbesFixedPoint::coefficient_q30(2.0 * (g * g - 1.0) / d);
            self.b2 = self.b0;
            self.a1 = self.b1;
            self.a2 = HobbesFixedPoint::coefficient_q30((1.0 - g / q + g * g) / d);
            return;
        }
        if matches!(
            response,
            FourPoleResponse::Allpass | FourPoleResponse::DoubleNotch | FourPoleResponse::TwinPeaks
        ) {
            self.a1 = HobbesFixedPoint::coefficient_q30(2.0 * (g * g - 1.0) / d);
            self.a2 = HobbesFixedPoint::coefficient_q30((1.0 - g / q + g * g) / d);
            self.b0 = self.a2;
            self.b1 = self.a1;
            self.b2 = 1 << 30;
            return;
        }
        if matches!(
            response,
            FourPoleResponse::ParametricEq
                | FourPoleResponse::ParaMid
                | FourPoleResponse::Bandpass
                | FourPoleResponse::Band2
        ) {
            self.b0 = HobbesFixedPoint::coefficient_q30((g / q) / d);
            self.b1 = 0;
            self.b2 = -self.b0;
            self.a1 = HobbesFixedPoint::coefficient_q30(2.0 * (g * g - 1.0) / d);
            self.a2 = HobbesFixedPoint::coefficient_q30((1.0 - g / q + g * g) / d);
            return;
        }
        self.b0 = HobbesFixedPoint::coefficient_q30((g * g) / d);
        self.b1 = HobbesFixedPoint::coefficient_q30((2.0 * g * g) / d);
        self.b2 = self.b0;
        self.a1 = HobbesFixedPoint::coefficient_q30(2.0 * (g * g - 1.0) / d);
        self.a2 = HobbesFixedPoint::coefficient_q30((1.0 - g / q + g * g) / d);
    }

    fn reset(&mut self) {
        self.x1 = 0;
        self.x2 = 0;
        self.y1 = 0;
        self.y2 = 0;
    }

    #[inline(always)]
    fn process(&mut self, x: i32) -> i32 {
        let sum = (self.b0 as i64) * (x as i64)
            + (self.b1 as i64) * (self.x1 as i64)
            + (self.b2 as i64) * (self.x2 as i64)
            - (self.a1 as i64) * (self.y1 as i64)
            - (self.a2 as i64) * (self.y2 as i64);
        let y = HobbesFixedPoint::section_output(sum);
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    fn state_magnitude(&self) -> i64 {
        (self.x1 as i64)
            .abs()
            .max((self.x2 as i64).abs())
            .max((self.y1 as i64).abs().max((self.y2 as i64).abs()))
    }
}

#[derive(Debug, Clone)]
pub struct HobbesFourPole {
    pub response: FourPoleResponse,
    pub sample_rate: f64,
    pub terminal_pad_q23: i32,
    first: HobbesFourPoleSection,
    second: HobbesFourPoleSection,
    pub primary_index: i32,
    pub secondary_index: i32,
    pub resonance_index: i32,
    pub width_index: i32,
    pub gain_q23: i32,
    pub peak_gain_q23: i32,
    pub drive_q23: i32,
}

impl HobbesFourPole {
    pub const PARA_MID_WIDTH_OCTAVES: f64 = 2.2;

    pub fn new(response: FourPoleResponse, sample_rate: f64, terminal_pad_q23: i32) -> Self {
        assert!(sample_rate.is_finite() && sample_rate > 0.0);
        assert!((0..=(1 << 23)).contains(&terminal_pad_q23));
        let mut s = Self {
            response,
            sample_rate,
            terminal_pad_q23,
            first: HobbesFourPoleSection::default(),
            second: HobbesFourPoleSection::default(),
            primary_index: 0,
            secondary_index: 0,
            resonance_index: 0,
            width_index: 12,
            gain_q23: 1 << 23,
            peak_gain_q23: 1 << 23,
            drive_q23: 1 << 23,
        };
        s.update_first();
        s.update_second();
        s
    }

    #[inline]
    fn is_one_pole(&self) -> bool {
        matches!(
            self.response,
            FourPoleResponse::OnePoleLowpass
                | FourPoleResponse::OnePoleHighpass
                | FourPoleResponse::OnePoleAllpass
                | FourPoleResponse::LpClip
        )
    }

    #[inline]
    pub fn is_eq_pair(&self) -> bool {
        matches!(
            self.response,
            FourPoleResponse::ParaMid | FourPoleResponse::LowShelf | FourPoleResponse::HighShelf
        )
    }

    #[inline]
    pub fn is_band(&self) -> bool {
        matches!(
            self.response,
            FourPoleResponse::Bandpass | FourPoleResponse::Notch | FourPoleResponse::Allpass
        )
    }

    #[inline]
    fn has_band2_frequency_and_gain(&self) -> bool {
        matches!(
            self.response,
            FourPoleResponse::Band2
                | FourPoleResponse::Notch2
                | FourPoleResponse::LpGate
                | FourPoleResponse::Hipas2
        )
    }

    #[inline]
    fn shared_frequency_record1(&self) -> bool {
        self.is_one_pole()
            || self.is_eq_pair()
            || self.response == FourPoleResponse::Stimulator
            || self.has_band2_frequency_and_gain()
    }

    pub fn primary_hz(&self) -> f64 {
        262.0 * ((self.primary_index as f64) / 1200.0).exp2()
    }

    pub fn secondary_hz(&self) -> f64 {
        262.0 * ((self.secondary_index as f64) / 1200.0).exp2()
    }

    pub fn resonance_db(&self) -> f64 {
        if self.response == FourPoleResponse::Lp2Res {
            12.0
        } else {
            (self.resonance_index as f64) / 200.0
        }
    }

    pub fn width_octaves(&self) -> f64 {
        if self.response == FourPoleResponse::ParaMid {
            Self::PARA_MID_WIDTH_OCTAVES
        } else {
            ((self.width_index as f64) / 1200.0).max(0.010)
        }
    }

    pub fn state_magnitude(&self) -> i64 {
        self.first.state_magnitude().max(self.second.state_magnitude())
    }

    pub fn reset(&mut self) {
        self.first.reset();
        self.second.reset();
        self.primary_index = 0;
        self.secondary_index = 0;
        self.resonance_index = 0;
        self.gain_q23 = 1 << 23;
        self.peak_gain_q23 = 1 << 23;
        self.drive_q23 = 1 << 23;
        self.width_index = 12;
        self.update_first();
        self.update_second();
    }

    pub fn write_command(&mut self, event: HobbesCommandEvent) {
        let gain_rec = if self.response == FourPoleResponse::Lp2Res
            || self.has_band2_frequency_and_gain()
        {
            2
        } else {
            4
        };
        if event.record == gain_rec && !self.is_eq_pair() {
            self.gain_q23 = event.amplitude_gain_q23();
            return;
        }
        let proj = HobbesFourPoleProjection::shared();
        match event.record {
            1 if self.shared_frequency_record1() => {
                self.primary_index = proj.secondary_index(event.word);
                self.update_first();
            }
            2 if self.is_eq_pair() => {
                self.peak_gain_q23 = event.amplitude_gain_q23();
            }
            2 if self.response == FourPoleResponse::Stimulator => {
                self.drive_q23 = event.amplitude_gain_q23();
            }
            1 => {
                self.primary_index = if self.response == FourPoleResponse::Lp2Res {
                    proj.lp2res_index(event.word)
                } else {
                    proj.primary_index(event.word)
                };
                self.update_first();
            }
            2 => {
                if self.response == FourPoleResponse::ParametricEq
                    || self.is_band()
                    || self.response == FourPoleResponse::DoubleNotch
                    || self.response == FourPoleResponse::TwinPeaks
                {
                    self.width_index = proj.width_index(event.word, self.primary_index);
                } else {
                    self.resonance_index = proj.resonance_index(event.word, self.primary_index);
                }
                self.update_first();
            }
            3 if matches!(
                self.response,
                FourPoleResponse::ParametricEq
                    | FourPoleResponse::SteepBass
                    | FourPoleResponse::Stimulator
            ) =>
            {
                self.peak_gain_q23 = event.amplitude_gain_q23();
            }
            3 => {
                self.secondary_index = proj.secondary_index(event.word);
                self.update_second();
            }
            4 => {
                self.gain_q23 = event.amplitude_gain_q23();
            }
            _ => panic!("four-pole record must be 1..=4"),
        }
    }

    fn update_first(&mut self) {
        let q = match self.response {
            FourPoleResponse::ParametricEq
            | FourPoleResponse::ParaMid
            | FourPoleResponse::Bandpass
            | FourPoleResponse::Notch
            | FourPoleResponse::Allpass
            | FourPoleResponse::DoubleNotch
            | FourPoleResponse::TwinPeaks => {
                1.0 / (2.0 * (2.0f64.ln() * self.width_octaves() / 2.0).sinh())
            }
            FourPoleResponse::Band2 | FourPoleResponse::Notch2 => 0.5,
            FourPoleResponse::LpGate | FourPoleResponse::Hipas2 => 10.0f64.powf(-6.0 / 20.0),
            _ => 10.0f64.powf(self.resonance_db() / 20.0),
        };
        let hz = self.primary_hz();
        self.first.configure(hz, q, self.sample_rate, self.response);
        if self.response == FourPoleResponse::Stimulator {
            self.second.configure(hz, q, self.sample_rate, self.response);
        }
    }

    fn update_second(&mut self) {
        if matches!(
            self.response,
            FourPoleResponse::Lp2Res
                | FourPoleResponse::ParametricEq
                | FourPoleResponse::Lowpass2
                | FourPoleResponse::SteepBass
                | FourPoleResponse::Stimulator
        ) || self.is_one_pole()
            || self.is_eq_pair()
            || self.is_band()
            || self.has_band2_frequency_and_gain()
        {
            return;
        }
        let q = if matches!(
            self.response,
            FourPoleResponse::DoubleNotch | FourPoleResponse::TwinPeaks
        ) {
            0.5
        } else {
            10.0f64.powf(-6.0 / 20.0)
        };
        let hz = self.secondary_hz();
        self.second.configure(hz, q, self.sample_rate, self.response);
    }

    #[inline]
    pub fn process(&mut self, input: VastSample) -> VastSample {
        let x = VastSample::clamp(input.raw);
        let section_input = if self.response == FourPoleResponse::LpClip {
            ((x as i64) << 2).clamp(VastSample::MIN_RAW as i64, VastSample::MAX_RAW as i64) as i32
        } else {
            x
        };
        let a = self.first.process(section_input);
        let b = match self.response {
            FourPoleResponse::Hipas2 => HobbesFixedPoint::saturate_state((x as i64) - (a as i64)),
            FourPoleResponse::Lp2Res
            | FourPoleResponse::Lowpass2
            | FourPoleResponse::Bandpass
            | FourPoleResponse::Notch
            | FourPoleResponse::Allpass
            | FourPoleResponse::LpGate
            | FourPoleResponse::Band2
            | FourPoleResponse::Notch2
            | FourPoleResponse::OnePoleLowpass
            | FourPoleResponse::OnePoleHighpass
            | FourPoleResponse::OnePoleAllpass
            | FourPoleResponse::LpClip => a,
            FourPoleResponse::Stimulator => {
                let driven = HobbesDistWrap::distort(a, self.drive_q23);
                let stimulated = self.second.process(driven);
                HobbesFixedPoint::saturate_state(
                    (x as i64) + (((self.peak_gain_q23 as i64) * (stimulated as i64)) >> 23),
                )
            }
            FourPoleResponse::ParametricEq
            | FourPoleResponse::ParaMid
            | FourPoleResponse::SteepBass
            | FourPoleResponse::LowShelf
            | FourPoleResponse::HighShelf => HobbesFixedPoint::saturate_state(
                (x as i64) + ((((self.peak_gain_q23 - (1 << 23)) as i64) * (a as i64)) >> 23),
            ),
            FourPoleResponse::Highpass => {
                let s = self.second.process(a);
                HobbesFixedPoint::saturate_state((x as i64) - (s as i64))
            }
            FourPoleResponse::TwinPeaks => {
                let s = self.second.process(a);
                HobbesFixedPoint::saturate_state(((x as i64) - (s as i64)) >> 1)
            }
            FourPoleResponse::DoubleNotch => {
                let s = self.second.process(a);
                HobbesFixedPoint::saturate_state(((x as i64) + (s as i64)) >> 1)
            }
            FourPoleResponse::Lowpass => self.second.process(a),
        };
        let padded = HobbesFixedPoint::pad(b, self.terminal_pad_q23);
        HobbesFixedPoint::terminal(padded, self.gain_q23)
    }
}

#[derive(Debug, Clone)]
pub struct HobbesFourPoleVoice {
    pub start_page: usize,
    pub frame: HobbesFrame<FourPoleControl>,
    pub block: HobbesFourPole,
    context: OriginalOwnerCommandContext,
    sources: Vec<usize>,
    pub sample_index: usize,
}

impl HobbesFourPoleVoice {
    pub fn response_for(parameters: &OriginalOwnerCommandParameters) -> FourPoleResponse {
        match parameters.family {
            OwnerFamily::OnePole => match parameters.function_id {
                15 => FourPoleResponse::OnePoleLowpass,
                16 => FourPoleResponse::OnePoleHighpass,
                17 => FourPoleResponse::OnePoleAllpass,
                70 => FourPoleResponse::LpClip,
                _ => panic!("unknown one-pole response"),
            },
            OwnerFamily::Band2Pair => match parameters.function_id {
                35 => FourPoleResponse::Band2,
                36 => FourPoleResponse::Notch2,
                37 => FourPoleResponse::LpGate,
                52 => FourPoleResponse::Hipas2,
                _ => panic!("unknown BAND2 response"),
            },
            OwnerFamily::Lp2Res73 => FourPoleResponse::Lp2Res,
            OwnerFamily::Lowpass2 => FourPoleResponse::Lowpass2,
            OwnerFamily::ParaMid51 => FourPoleResponse::ParaMid,
            OwnerFamily::SteepBass14 => FourPoleResponse::SteepBass,
            OwnerFamily::EqShelf => {
                if matches!(parameters.function_id, 8 | 10) {
                    FourPoleResponse::LowShelf
                } else {
                    FourPoleResponse::HighShelf
                }
            }
            OwnerFamily::Band345 => match parameters.function_id {
                3 => FourPoleResponse::Bandpass,
                4 => FourPoleResponse::Notch,
                _ => FourPoleResponse::Allpass,
            },
            OwnerFamily::Stim12 => FourPoleResponse::Stimulator,
            OwnerFamily::LpGate57 => FourPoleResponse::LpGate,
            OwnerFamily::ParametricEq13 => FourPoleResponse::ParametricEq,
            OwnerFamily::TwinPeaks55 => FourPoleResponse::TwinPeaks,
            OwnerFamily::TwinPeaks56 => FourPoleResponse::DoubleNotch,
            OwnerFamily::FourPole54 => FourPoleResponse::Highpass,
            _ => FourPoleResponse::Lowpass,
        }
    }

    pub fn new(
        parameters: &OriginalOwnerCommandParameters,
        context: OriginalOwnerCommandContext,
        terminal_pad_q23: i32,
        sample_rate: f64,
    ) -> Self {
        let start_page = parameters.start_page + 1;
        let mut sources = parameters.source_indices();
        sources.sort_unstable();
        sources.dedup();
        let owner = FourPoleControl::new(parameters, &context);
        let modes = parameters.final_words(None);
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
        let records: Vec<HobbesCommandRecord> = (0..parameters.record_count())
            .map(|i| {
                HobbesCommandRecord::new(
                    modes[i],
                    false,
                    callbacks[i + parameters.start_page],
                    Some(copies[i + parameters.start_page]),
                    owner.constructor_commands[i * 2],
                )
            })
            .collect();
        let frame = HobbesFrame::new(&records, owner);
        let response = Self::response_for(parameters);
        let mut block = HobbesFourPole::new(response, sample_rate, terminal_pad_q23);
        frame.publish_construction(0, |ev| block.write_command(ev));
        Self { start_page, frame, block, context, sources, sample_index: 0 }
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
