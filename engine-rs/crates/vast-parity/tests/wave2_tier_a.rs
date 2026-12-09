//! Wave 2 Tier A bit-exact parity tests against unmodified Swift `VASTEngine` oracle vectors.

use serde_json::Value;
use std::path::PathBuf;
use vast_core::envelope::{Envelope, OriginalAuxiliaryEnvelope, OriginalUserAmplitudeTrajectory};
use vast_core::envelope_control::EnvelopeRateControl;
use vast_core::natural_envelope::{
    NaturalAmplitudeProjection, NaturalEnvelope, NaturalEnvelopeSegment,
    NaturalFirmwarePitchParameters, NaturalFirmwarePortamento, NaturalFirmwareTrajectory,
    NaturalTrajectoryMode,
};
use vast_core::sample_player::{
    OriginalSamplePlaybackSelection, PlaybackMode, SampleArena, SamplePlayer, SampleZone,
};
use vast_parity::{assert_exact_i32, compare_audio};

fn load_vectors() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/unit/wave2_vectors.json");
    let text = std::fs::read_to_string(&path).expect("read wave2_vectors.json");
    serde_json::from_str(&text).expect("parse wave2_vectors.json")
}

fn mode_name(m: NaturalTrajectoryMode) -> &'static str {
    match m {
        NaturalTrajectoryMode::Timed => "timed",
        NaturalTrajectoryMode::TimedRelease => "timedRelease",
        NaturalTrajectoryMode::Sustain => "sustain",
        NaturalTrajectoryMode::Idle => "idle",
        NaturalTrajectoryMode::Release => "release",
        NaturalTrajectoryMode::Finished => "finished",
    }
}

#[test]
fn tier_a_envelope_rate_control_bit_exact() {
    let v = load_vectors();
    let section = &v["envelope_rate_control"];

    for row in section["stage_coefficients"].as_array().unwrap() {
        let cents = row[0].as_i64().unwrap() as i32;
        let expected = row[1].as_i64().unwrap() as u16;
        assert_eq!(
            EnvelopeRateControl::stage_coefficient(cents),
            expected,
            "stage_coefficient({cents})"
        );
    }

    for row in section["initial_cents"].as_array().unwrap() {
        let base = row[0].as_i64().unwrap() as i16;
        let kw = row[1].as_i64().unwrap() as i16;
        let vw = row[2].as_i64().unwrap() as i16;
        let kc = row[3].as_i64().unwrap() as i16;
        let vc = row[4].as_i64().unwrap() as i16;
        let expected = row[5].as_i64().unwrap() as i32;
        assert_eq!(
            EnvelopeRateControl::initial_cents(base, kw, vw, kc, vc),
            expected,
            "initial_cents({base},{kw},{vw},{kc},{vc})"
        );
    }

    for row in section["midi_velocity_words"].as_array().unwrap() {
        let vel = row[0].as_i64().unwrap() as i32;
        let expected = row[1].as_i64().unwrap() as i16;
        assert_eq!(EnvelopeRateControl::midi_velocity_word(vel), expected);
    }
}

#[test]
fn tier_a_natural_amplitude_projection_and_slope_bit_exact() {
    let v = load_vectors();
    let section = &v["natural_projection"];

    for row in section["amplitude_cases"].as_array().unwrap() {
        let lvl_hi = row[0].as_i64().unwrap() as i32;
        let authored = row[1].as_i64().unwrap() as i32;
        let exp_code = row[2].as_i64().unwrap() as u16;
        let exp_bin = row[3].as_i64().unwrap() as i32;
        let exp_env = row[4].as_i64().unwrap() as i32;
        let exp_comb = row[5].as_i64().unwrap() as i32;
        let level = lvl_hi << 16;
        let code = NaturalFirmwareTrajectory::amplitude_code((level >> 16) as i16, authored);
        assert_eq!(code, exp_code, "amplitude_code({lvl_hi}, {authored})");
        assert_eq!(NaturalAmplitudeProjection::binary_coefficient_q23(code), exp_bin);
        assert_eq!(NaturalAmplitudeProjection::envelope_gain_q23(level), exp_env);
        assert_eq!(NaturalAmplitudeProjection::combined_gain_q23(level, authored), exp_comb);
    }

    for row in section["scaled_slope_cases"].as_array().unwrap() {
        let raw = row[0].as_i64().unwrap() as i16;
        let cents = row[1].as_i64().unwrap() as i32;
        let expected = row[2].as_i64().unwrap() as i32;
        assert_eq!(
            NaturalEnvelope::scaled_slope_word(raw, cents),
            expected,
            "scaled_slope_word({raw}, {cents})"
        );
    }
}

#[test]
fn tier_a_natural_firmware_trajectory_bit_exact() {
    let v = load_vectors();
    let section = &v["natural_trajectory"];
    let segs = vec![
        NaturalEnvelopeSegment { slope_raw: 600, slope_db_per_second: 150.0, time_ticks: 2400 },
        NaturalEnvelopeSegment { slope_raw: -120, slope_db_per_second: -30.0, time_ticks: 4800 },
        NaturalEnvelopeSegment { slope_raw: -80, slope_db_per_second: -20.0, time_ticks: 0 },
        NaturalEnvelopeSegment { slope_raw: -500, slope_db_per_second: -125.0, time_ticks: 0 },
    ];

    let check = |name: &str, note_off: usize, resume: Option<usize>, rel2: Option<usize>, coeff: u16, dc: i32, rc: i32| {
        let mut t = NaturalFirmwareTrajectory::new(segs.clone(), coeff, dc, rc, Some(0x1234)).unwrap();
        for row in section[name].as_array().unwrap() {
            let tick = row[0].as_u64().unwrap() as usize;
            if tick == note_off {
                t.note_off();
            } else if resume == Some(tick) {
                t.resume();
            } else if rel2 == Some(tick) {
                t.note_off();
            } else if tick > 0 {
                t.step();
            }
            assert_eq!(mode_name(t.mode), row[1].as_str().unwrap(), "{name} tick {tick} mode");
            assert_eq!(t.level, row[2].as_i64().unwrap() as i32, "{name} tick {tick} level");
            assert_eq!(t.output_word, row[3].as_i64().unwrap() as u16, "{name} tick {tick} out");
            assert_eq!(t.duration, row[4].as_u64().unwrap() as u32, "{name} tick {tick} dur");
            assert_eq!(t.active_record(), row[5].as_u64().unwrap() as usize, "{name} tick {tick} rec");
            assert_eq!(t.hold_clear_mask(), row[6].as_u64().unwrap() as u8, "{name} tick {tick} mask");
            assert_eq!(t.loop_state_reached() as i64, row[7].as_i64().unwrap(), "{name} tick {tick} loop");
            assert_eq!(t.source120_low_word().unwrap_or(0), row[8].as_u64().unwrap() as u16, "{name} tick {tick} s120");
        }
    };

    check("timed_sustain_release", 35, None, None, 32768, 600, -400);
    check("timed_release_resume", 5, Some(10), Some(40), 32768, -300, 800);
}

#[test]
fn tier_a_pitch_finehz_and_portamento_bit_exact() {
    let v = load_vectors();
    let section = &v["pitch_and_portamento"];
    let raws: Vec<Vec<u8>> = section["raw_calvins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arr| {
            arr.as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_u64().unwrap() as u8)
                .collect()
        })
        .collect();
    let params: Vec<NaturalFirmwarePitchParameters> = raws
        .iter()
        .map(|r| NaturalFirmwarePitchParameters::from_raw_calvin(r).unwrap())
        .collect();

    for row in section["pitch_cases"].as_array().unwrap() {
        let idx = row[0].as_u64().unwrap() as usize;
        let note_word = row[1].as_i64().unwrap() as i16;
        let vel_word = row[2].as_i64().unwrap() as i16;
        let p = &params[idx];
        assert_eq!(p.selection_cents(note_word, vel_word, 120), row[3].as_i64().unwrap() as i32);
        assert_eq!(p.pretrim_cents(note_word, vel_word, 120, -50, None), row[4].as_i64().unwrap() as i32);
        assert_eq!(p.fine_hz_correction_cents(note_word, vel_word, 120, -50, None), row[5].as_i64().unwrap() as i32);
        let ini = p.initial_cents(note_word, vel_word, 120, 8400, 10, -25, -50, None);
        assert_eq!(ini, row[6].as_i64().unwrap() as i32);
        let coeff = p.coefficient(ini, 200, 12000, 24000, -16384);
        assert_eq!(coeff, row[7].as_u64().unwrap() as u16);
    }

    for row in section["portamento_cases"].as_array().unwrap() {
        let cur = row[0].as_i64().unwrap() as i16;
        let tgt = row[1].as_i64().unwrap() as i16;
        let rate = row[2].as_u64().unwrap() as u8;
        let en = row[3].as_i64().unwrap() as i16;
        let exp = row[4].as_i64().unwrap() as i16;
        assert_eq!(NaturalFirmwarePortamento::step(cur, tgt, rate, en), exp);
    }
}

#[test]
fn tier_a_user_and_auxiliary_envelopes_bit_exact() {
    let v = load_vectors();
    let section = &v["user_and_aux_envelopes"];

    // OriginalUserAmplitudeTrajectory
    let mut ut = OriginalUserAmplitudeTrajectory::new();
    let user_stages: [(i16, usize, i32); 5] = [
        (0, 40, 0),
        (-600, 30, 300),
        (-600, 20, 0),
        (0, 25, -400),
        (-20000, 35, 0),
    ];
    let mut row_iter = section["user_trajectory"].as_array().unwrap().iter();
    for (si, &(tw, ti, cc)) in user_stages.iter().enumerate() {
        ut.enter(tw, ti, cc, None);
        for step in 0..15 {
            ut.tick();
            let row = row_iter.next().unwrap();
            assert_eq!(row[0].as_u64().unwrap() as usize, si);
            assert_eq!(row[1].as_u64().unwrap() as usize, step);
            assert_eq!(ut.level, row[2].as_i64().unwrap() as i32, "ut stage {si} step {step} level");
            assert_eq!(ut.output_word(), row[3].as_i64().unwrap() as i16);
            assert_eq!(ut.source120_low_word(), row[4].as_u64().unwrap() as u16);
            assert_eq!(ut.finished_segment as i64, row[5].as_i64().unwrap());
            if ut.finished_segment {
                break;
            }
        }
    }
    assert!(row_iter.next().is_none());

    // Full Envelope with OriginalUserAmplitudeTrajectory + bidirectional loop
    let mut user_env = Envelope::new();
    let user_lvls = [100usize, 60, 90, 30, 0, 0, 0];
    let user_rates = [12usize, 18, 0, 22, 15, 0, 10];
    let mut targets = [0i16; 7];
    for i in 0..7 {
        targets[i] = OriginalUserAmplitudeTrajectory::TARGETS[user_lvls[i]];
        user_env.set_segment(i, user_lvls[i] as i32, (user_rates[i] as f32) * 0.01, Some(user_rates[i]));
    }
    user_env.original_user_targets = Some(targets);
    user_env.loop_type = 5;
    user_env.num_loops = 2;
    user_env.attack_rate = 1.25;
    user_env.decay_rate = 0.8;
    user_env.release_rate = 1.5;
    user_env.trigger();
    for row in section["user_envelope"].as_array().unwrap() {
        let tick = row[0].as_u64().unwrap() as usize;
        let flags = row[1].as_u64().unwrap() as u8;
        let s = user_env.advance_original_user_provider(flags);
        assert_eq!(s.raw, row[2].as_i64().unwrap() as i32, "user_env tick {tick} sample");
        assert_eq!(user_env.segment_index, row[3].as_u64().unwrap() as usize, "user_env tick {tick} seg");
        assert_eq!(user_env.holding as i64, row[4].as_i64().unwrap(), "user_env tick {tick} hold");
        assert_eq!(user_env.finished as i64, row[5].as_i64().unwrap(), "user_env tick {tick} fin");
        assert_eq!(user_env.loop_state_reached() as i64, row[6].as_i64().unwrap(), "user_env tick {tick} loop");
        assert_eq!(
            user_env.original_user_trajectory.as_ref().map(|t| t.level).unwrap_or(0),
            row[7].as_i64().unwrap() as i32,
            "user_env tick {tick} level"
        );
    }

    // OriginalAuxiliaryEnvelope
    let mut aux = OriginalAuxiliaryEnvelope::new(
        [80, -40, 100, 20, -60, 0, -100],
        [10, 14, 0, 16, 12, 0, 10],
        1,
        2,
    );
    let aux_rows = section["aux_envelope"].as_array().unwrap();
    aux.cold_constructor();
    for row in aux_rows {
        let tick = row[0].as_i64().unwrap();
        if tick == 0 {
            aux.initialize_provider(1, 1.1, 0.9, 1.3);
        } else if tick > 0 {
            let flags: u8 = if tick == 15 {
                8
            } else if (40..50).contains(&tick) {
                0
            } else {
                1
            };
            aux.provider(flags, 1.1, 0.9, 1.3);
        }
        assert_eq!(aux.level, row[1].as_i64().unwrap() as i32, "aux tick {tick} level");
        assert_eq!(aux.output_word(), row[2].as_i64().unwrap() as i16, "aux tick {tick} out");
        assert_eq!(aux.adjacent_word(), row[3].as_u64().unwrap() as u16, "aux tick {tick} adj");
        assert_eq!(aux.segment, row[4].as_u64().unwrap() as usize, "aux tick {tick} seg");
        assert_eq!(aux.holding as i64, row[5].as_i64().unwrap(), "aux tick {tick} hold");
        assert_eq!(aux.finished as i64, row[6].as_i64().unwrap(), "aux tick {tick} fin");
    }
}

#[test]
fn tier_a_sample_playback_selection_and_player_parity() {
    let v = load_vectors();
    let section = &v["sample_player"];
    let modes = [
        PlaybackMode::Normal,
        PlaybackMode::Reverse,
        PlaybackMode::Bidirect,
        PlaybackMode::Noise,
    ];

    for row in section["selection_cases"].as_array().unwrap() {
        let m = modes[row[0].as_u64().unwrap() as usize];
        let flags = row[1].as_u64().unwrap() as u8;
        let use_alt = row[2].as_i64().unwrap() != 0;
        let s = OriginalSamplePlaybackSelection::select(m, flags, 10, 120, 40, 100, use_alt);
        let exp_mode = modes[row[3].as_u64().unwrap() as usize];
        let exp_tail = row[7].as_i64().unwrap();
        assert_eq!(s.mode, exp_mode);
        assert_eq!(s.lower, row[4].as_i64().unwrap() as i32);
        assert_eq!(s.upper, row[5].as_i64().unwrap() as i32);
        assert_eq!(s.initial, row[6].as_i64().unwrap() as i32);
        assert_eq!(s.release_tail, if exp_tail < 0 { None } else { Some(exp_tail as i32) });
    }

    let pcm: Vec<i16> = section["pcm_i16"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_i64().unwrap() as i16)
        .collect();
    let mut arena = SampleArena::new();
    let handle = arena.register_ram_i16(pcm.clone());

    let run = |mode: PlaybackMode,
               flags: Option<i32>,
               loop_start: i32,
               start: i32,
               end: i32,
               alt_end: Option<i32>,
               note: f32,
               fine_hz: i32,
               max_pitch: Option<i32>,
               pitch_mod_at: Option<usize>,
               pitch_mod_cents: f32,
               note_off_at: Option<usize>,
               n: usize|
     -> Vec<i32> {
        let mut z = SampleZone::default();
        z.handle = Some(handle);
        z.sample_count = pcm.len();
        z.root_key = 60;
        z.tuning_cents = 17;
        z.soundfile_flags = flags;
        z.soundfile_max_pitch = max_pitch;
        z.keymap_tuning_cents = Some(-12);
        z.loop_start = loop_start;
        z.sample_start_offset = start;
        z.sample_end_offset = Some(end);
        z.alternate_end_offset = alt_end;
        z.volume_db = -3.0;
        let mut sp = SamplePlayer::new();
        sp.configure(&z, note, fine_hz, mode, None);
        if alt_end.is_some() {
            sp.latch_alternate_start(1.0);
        }
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            if pitch_mod_at == Some(i) {
                sp.set_pitch_modulation(pitch_mod_cents);
            }
            if note_off_at == Some(i) {
                sp.note_off();
            }
            out.push(sp.next_sample_arena(&arena, true).raw);
        }
        out
    };

    let cases: [(&str, Vec<i32>); 5] = [
        ("forward_loop", run(PlaybackMode::Normal, Some(0), 20, 5, 80, None, 67.0, -14, Some(8400), Some(40), 350.0, None, 160)),
        ("oneshot_end", run(PlaybackMode::Normal, Some(128), -1, 10, 40, None, 64.0, 0, None, None, 0.0, None, 60)),
        ("reverse_loop", run(PlaybackMode::Reverse, Some(1), 30, 10, 70, None, 55.0, 22, Some(7200), None, 0.0, None, 140)),
        ("bidirect_tail", run(PlaybackMode::Normal, Some(2), 25, 5, 60, Some(110), 62.0, 0, Some(8400), None, 0.0, Some(95), 200)),
        ("pitch_clamped", run(PlaybackMode::Normal, Some(0), 10, 0, 90, None, 120.0, 50, Some(7200), Some(20), -20000.0, None, 80)),
    ];

    for (name, actual) in cases {
        let expected: Vec<i32> = section[name]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap() as i32)
            .collect();
        // Check exact first; if tiny libm float ULP difference exists, assert >= 130 dB SNR and <= 1 LSB.
        if actual != expected {
            let max_lsb = actual
                .iter()
                .zip(expected.iter())
                .map(|(a, b)| (a - b).abs())
                .max()
                .unwrap_or(0);
            let act_f: Vec<f32> = actual.iter().map(|&x| x as f32 / 8_388_608.0).collect();
            let exp_f: Vec<f32> = expected.iter().map(|&x| x as f32 / 8_388_608.0).collect();
            let metrics = compare_audio(&exp_f, &act_f).unwrap();
            assert!(
                max_lsb <= 1 && metrics.snr_db >= 130.0,
                "{name}: max_lsb={max_lsb}, snr={:.2} dB",
                metrics.snr_db
            );
        } else {
            assert_exact_i32(&expected, &actual).unwrap();
        }
    }
}
