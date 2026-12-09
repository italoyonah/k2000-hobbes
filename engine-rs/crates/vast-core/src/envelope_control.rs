//! Recovered K2000 ENVCTL rate arithmetic and stage coefficient table (`EnvelopeControl.swift`).

use crate::firmware_control::FirmwareControl;

#[derive(Debug, Clone, PartialEq)]
pub struct EnvelopeRateControl {
    pub adjust: f32,
    pub key_tracking: f32,
    pub velocity_tracking: f32,
    pub source: usize,
    pub depth: f32,
    pub encoded_adjust: Option<i8>,
    pub encoded_key_tracking: Option<i8>,
    pub encoded_velocity_tracking: Option<i8>,
    pub encoded_depth: Option<i8>,
}

impl Default for EnvelopeRateControl {
    fn default() -> Self {
        Self {
            adjust: 1.0,
            key_tracking: 1.0,
            velocity_tracking: 1.0,
            source: 0,
            depth: 1.0,
            encoded_adjust: None,
            encoded_key_tracking: None,
            encoded_velocity_tracking: None,
            encoded_depth: None,
        }
    }
}

impl EnvelopeRateControl {
    /// Original 128-word MIDI conversion at Calvin 0x57E0/0x57EE.
    /// Default Linear uses `v*258 + (v>>6)`, exactly nearest `32767*v/127`.
    #[inline]
    pub const fn midi_velocity_word(velocity: i32) -> i16 {
        let bounded = if velocity < 0 {
            0
        } else if velocity > 127 {
            127
        } else {
            velocity
        };
        (bounded * 258 + (bounded >> 6)) as i16
    }

    /// Calvin 0x9E4CA..0x9E4E4. Key coefficient uses ASR.W #6 at compilation,
    /// then signed MULS and ASR.L #8; velocity uses Q15.
    #[inline]
    pub const fn initial_cents(
        base: i16,
        key_word: i16,
        velocity_word: i16,
        key_cents: i16,
        velocity_cents: i16,
    ) -> i32 {
        (base as i32)
            + (((key_word as i32) * ((key_cents >> 6) as i32)) >> 8)
            + (FirmwareControl::modulation(velocity_word, velocity_cents) as i32)
    }

    /// Exact constructor or portamento-refresher base, before live source depth.
    pub fn initial_firmware_cents(&self, note_word: i16, velocity_word: i16) -> Option<i32> {
        let encoded_adjust = self.encoded_adjust?;
        let encoded_key_tracking = self.encoded_key_tracking?;
        Some(Self::initial_cents(
            FirmwareControl::envelope_rate_cents(encoded_adjust),
            note_word.wrapping_sub(15360),
            velocity_word,
            FirmwareControl::envelope_rate_cents(encoded_key_tracking),
            self.encoded_velocity_tracking
                .map(FirmwareControl::envelope_rate_cents)
                .unwrap_or(0),
        ))
    }

    /// Compute the software rate multiplier for a given note, normalized velocity [0, 1],
    /// and live control source value (0 if source is Off).
    pub fn rate(
        &self,
        note: i32,
        velocity: f32,
        source_value: f32,
        captured_firmware_cents: Option<i32>,
    ) -> f32 {
        let control = if self.source == 0 { 0.0 } else { source_value };
        if let (Some(encoded_adjust), Some(encoded_key_tracking), Some(encoded_depth)) = (
            self.encoded_adjust,
            self.encoded_key_tracking,
            self.encoded_depth,
        ) {
            let key_word = ((note - 60) * 256) as i16;
            let vel_midi = (velocity.clamp(0.0, 1.0) * 127.0).round() as i32;
            let cents = captured_firmware_cents.unwrap_or_else(|| {
                Self::initial_cents(
                    FirmwareControl::envelope_rate_cents(encoded_adjust),
                    key_word,
                    Self::midi_velocity_word(vel_midi),
                    FirmwareControl::envelope_rate_cents(encoded_key_tracking),
                    self.encoded_velocity_tracking
                        .map(FirmwareControl::envelope_rate_cents)
                        .unwrap_or(0),
                )
            });
            let source_i = ((control.clamp(-1.0, 1.0) as f64) * 32768.0).trunc() as i64;
            let source_word = source_i.clamp(i16::MIN as i64, i16::MAX as i64) as i16;
            let depth_cents = FirmwareControl::modulation(
                source_word,
                FirmwareControl::envelope_rate_cents(encoded_depth),
            );
            (((cents + depth_cents as i32) as f32) / 1200.0).exp2()
        } else {
            let key = (note - 60) as f32 / 12.0;
            let vel = (velocity * 127.0 - 64.0) / 64.0;
            self.adjust
                * self.key_tracking.powf(key)
                * self.velocity_tracking.powf(vel)
                * self.depth.powf(control)
        }
    }

    /// All 14,401 original table words verified against this nearest-integer formula
    /// and six literal exceptions in both OS variants.
    #[inline]
    pub fn stage_coefficient(cents: i32) -> u16 {
        let clamped = cents.clamp(-14400, 0);
        let value = ((65536.0 * (clamped as f64 / 1200.0).exp2()).round() as i32).min(65535);
        let correction = match clamped {
            -1547 | -1052 | -910 | -807 | -759 | -80 => 1,
            _ => 0,
        };
        (value + correction) as u16
    }

    /// Calvin 0x9F3D4..0x9F42A.
    #[inline]
    pub fn relative_stage_rate(time_index: usize, control_cents: i32) -> f64 {
        if time_index >= Self::TIME_RATE_CENTS.len() {
            return 1.0;
        }
        let baseline = -Self::TIME_RATE_CENTS[time_index];
        Self::stage_coefficient(baseline + control_cents) as f64
            / Self::stage_coefficient(baseline) as f64
    }

    /// Original unsigned time byte -> signed logarithmic duration offset.
    pub const TIME_RATE_CENTS: [i32; 256] = [
        0,0,0,0,0,1200,1902,2400,2786,3102,3369,3600,3804,3986,4151,4302,
        4441,4569,4688,4800,4905,5004,5098,5186,5271,5351,5428,5502,5573,5641,5706,5769,
        5830,5888,5945,6000,6053,6105,6155,6204,6251,6298,6342,6386,6429,6471,6512,6551,
        6590,6628,6666,6702,6738,6773,6807,6841,6874,6906,6938,6969,6999,7030,7059,7088,
        7117,7145,7173,7200,7227,7253,7279,7305,7330,7355,7380,7404,7428,7451,7475,7498,
        7520,7542,7565,7586,7608,7629,7650,7671,7691,7712,7732,7751,7771,7790,7809,7828,
        7847,7866,7884,7902,7920,7938,7955,7973,8007,8041,8074,8106,8138,8169,8199,8230,
        8259,8288,8317,8345,8373,8400,8427,8453,8479,8505,8530,8555,8580,8604,8628,8651,
        8675,8698,8720,8742,8765,8786,8808,8829,8850,8871,8891,8912,8932,8951,8971,8990,
        9009,9028,9047,9066,9084,9102,9120,9138,9155,9173,9190,9207,9224,9241,9257,9274,
        9290,9306,9322,9338,9353,9369,9384,9399,9415,9430,9444,9459,9474,9488,9503,9517,
        9531,9545,9559,9593,9627,9660,9692,9724,9755,9786,9816,9845,9875,9903,9931,9959,
        9986,10013,10040,10066,10091,10117,10141,10166,10190,10214,10238,10261,10284,10306,10329,10351,
        10373,10394,10415,10436,10457,10478,10498,10518,10538,10557,10577,10596,10615,10633,10652,10670,
        10688,10706,10724,10742,10759,10843,10924,11001,11075,11145,11213,11278,11341,11402,11461,11573,
        11678,11777,11870,11959,12043,12124,12201,12275,12345,12661,12928,13159,13363,13545,13710,13861,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvelopeFirmwareBases {
    pub attack: i32,
    pub decay: i32,
    pub release: i32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EnvelopeControls {
    pub natural: bool,
    pub attack: EnvelopeRateControl,
    pub decay: EnvelopeRateControl,
    pub release: EnvelopeRateControl,
}

impl EnvelopeControls {
    pub fn apply_raw_bytes(&mut self, raw: &[u8]) {
        if raw.len() == 16 && raw[0] == 0x20 {
            self.attack.encoded_adjust = Some(raw[3] as i8);
            self.attack.encoded_key_tracking = Some(raw[4] as i8);
            self.attack.encoded_velocity_tracking = Some(raw[5] as i8);
            self.attack.encoded_depth = Some(raw[7] as i8);
            self.decay.encoded_adjust = Some(raw[8] as i8);
            self.decay.encoded_key_tracking = Some(raw[9] as i8);
            self.decay.encoded_depth = Some(raw[11] as i8);
            self.release.encoded_adjust = Some(raw[12] as i8);
            self.release.encoded_key_tracking = Some(raw[13] as i8);
            self.release.encoded_depth = Some(raw[15] as i8);
        }
    }

    pub fn firmware_bases(&self, note_word: i16, velocity_word: i16) -> Option<EnvelopeFirmwareBases> {
        Some(EnvelopeFirmwareBases {
            attack: self.attack.initial_firmware_cents(note_word, velocity_word)?,
            decay: self.decay.initial_firmware_cents(note_word, velocity_word)?,
            release: self.release.initial_firmware_cents(note_word, velocity_word)?,
        })
    }

    pub fn apply(
        &self,
        envelope: &mut crate::envelope::Envelope,
        amplitude: bool,
        note: i32,
        velocity: f32,
        sources: &[f32],
        firmware_bases: Option<EnvelopeFirmwareBases>,
    ) {
        envelope.uses_firmware_rate_coefficients = self.attack.encoded_adjust.is_some();
        envelope.attack_rate = if amplitude && self.natural {
            1.0
        } else {
            self.attack.rate(note, velocity, sources.get(self.attack.source).copied().unwrap_or(0.0), firmware_bases.map(|b| b.attack))
        };
        envelope.decay_rate = self.decay.rate(note, velocity, sources.get(self.decay.source).copied().unwrap_or(0.0), firmware_bases.map(|b| b.decay));
        envelope.release_rate = self.release.rate(note, velocity, sources.get(self.release.source).copied().unwrap_or(0.0), firmware_bases.map(|b| b.release));
    }
}
