//! Wave 3 Tier A bit-exact parity tests against unmodified Swift `VASTEngine`:
//! - All 57 non-AMP / non-NONE DSP functions (`OriginalOwnerCommandParameters` + `evaluate` + `publish`)
//! - `OriginalOnePoleCommand` + all terminal output / pan / channel volume / voice selection / DAC laws
//! - Sample-by-sample Q1.23 traces for ALL 11 Hobbes DSP blocks & ALL 23 `HobbesFourPole` responses
//! - All 31 VAST algorithm wire graphs (`AlgorithmDef`)

use serde_json::Value;
use std::path::PathBuf;
use vast_core::algorithm::{resolved_vast_algorithm, SlotInput};
use vast_core::dsp::{
    prepare_all_tables, DistWrapKind, FourPoleResponse, GainMixKind, HobbesBalanceBlock,
    HobbesDistWrap, HobbesFourPole, HobbesGainMix, HobbesLowpassShapeMod69, HobbesOscillatorBlock,
    HobbesPwm22, HobbesShape2, HobbesShapeModOsc, HobbesShaper19, HobbesTwoParam64, HobbesWaveKind,
    ShapeModKind,
};
use vast_core::fixed_point::VastSample;
use vast_core::hobbes_frame::{HobbesCommandEvent, HobbesCommandEventKind};
use vast_core::owner_command::{
    OriginalOnePoleCommand, OriginalOwnerCommandContext, OriginalOwnerCommandLaw,
    OriginalOwnerCommandParameters, OriginalOwnerCommandState,
};
use vast_core::owner_tables::{OriginalOwnerCommandTables, OwnerTable};
use vast_core::terminal_output::{
    NaturalFirmwareAmpParameters, OriginalAmpGetter, OriginalChannelVolume,
    OriginalDacOutputCoupling, OriginalOutputPan, OriginalTerminalAmpParameters,
    OriginalVoiceSelectionWord, StereoFrame, VoiceSelectionInputs,
};
use vast_parity::assert_exact_i32;

fn load_vectors() -> Value {
    prepare_all_tables();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/unit/wave3_vectors.json");
    let text = std::fs::read_to_string(&path).expect("read wave3_vectors.json");
    serde_json::from_str(&text).expect("parse wave3_vectors.json")
}

fn load_blocks(v: &Value) -> [[u8; 14]; 4] {
    let mut out = [[0u8; 14]; 4];
    for (bi, arr) in v["blocks"].as_array().unwrap().iter().enumerate() {
        for (i, x) in arr.as_array().unwrap().iter().enumerate() {
            out[bi][i] = x.as_u64().unwrap() as u8;
        }
    }
    out
}

fn make_context() -> OriginalOwnerCommandContext {
    let mut c = OriginalOwnerCommandContext::default();
    for i in 1..=16usize {
        c.sources[i] = ((i as i32) * 4321 - 20000) as i16;
    }
    c.centered_key_cache = 1792;
    c.absolute_key_word = 17152;
    c.physical_voice_note = 67;
    c.positive_velocity = 24000;
    c.inverse_velocity = 8767;
    c.selected_volume = -400;
    c.initial_envelope = -300;
    c.envelope_before = -1200;
    c.envelope_after = -600;
    c.live_envelope = -900;
    c.voice82 = -250;
    c.getter_flags = 0x00;
    c.getter_sample = 16;
    c.compiler_e2 = 0x01f0;
    c.compiler_e4 = 0x0050;
    c.channel_d2 = 8192;
    c.channel_d4 = -6144;
    c.mid_chain_gain = -150;
    c.position_route_high = -58;
    c.gain_route_high = -15;
    c.startup_addition_a = -200;
    c.startup_addition_b = -100;
    c.pitch_base = 120;
    c.global_pitch = -35;
    c.sample_root_and_remainder_minus_one = 0x3C00u16 as i16;
    c.set_remainder_word(7, 14);
    c.set_remainder_word(-5, -11);
    c.set_remainder_word(0, 0);
    c.record1_live = 320;
    c.record3_initial = -250;
    c.record3_live = -900;
    c
}

#[test]
fn tier_a_all_57_owner_commands_bit_exact() {
    let v = load_vectors();
    let blocks = load_blocks(&v);
    let ctx = make_context();
    let mut ctx2 = ctx.clone();
    ctx2.live_envelope = -2400;
    ctx2.record1_live = -500;
    ctx2.record3_live = -2400;
    ctx2.sources[1] = 15000;
    ctx2.sources[4] = -12000;

    let rows = v["owner_commands"].as_array().unwrap();
    assert_eq!(rows.len(), 57, "must cover all 57 non-AMP / non-NONE DSP functions");

    for row in rows {
        let fid = row["fid"].as_i64().unwrap() as i32;
        let sp = row["start_page"].as_u64().unwrap() as usize;
        let cnt = row["count"].as_u64().unwrap() as usize;
        let params = OriginalOwnerCommandParameters::new(fid, sp, &blocks[0..cnt])
            .unwrap_or_else(|| panic!("failed params for fid={fid} sp={sp} cnt={cnt}"));

        let fw: Vec<i64> = params.final_words(Some([0x10, 0x20])).into_iter().map(i64::from).collect();
        let exp_fw: Vec<i64> = row["final_words"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
        assert_eq!(fw, exp_fw, "fid={fid} final_words");

        let eval1 = OriginalOwnerCommandLaw::evaluate(&params, &ctx);
        let eval2 = OriginalOwnerCommandLaw::evaluate(&params, &ctx2);
        let mut state = OriginalOwnerCommandState::new(&params, &eval1);
        let pub1 = state.publish(&eval1);
        let pub2 = state.publish(&eval2);

        let as_i64 = |xs: &[i16]| xs.iter().map(|&x| x as i64).collect::<Vec<_>>();
        let exp_vec = |k: &str| row[k].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect::<Vec<_>>();

        assert_eq!(as_i64(&eval1.constructor_commands), exp_vec("ctor"), "fid={fid} ctor");
        assert_eq!(as_i64(&eval1.initial_retained), exp_vec("retained"), "fid={fid} retained");
        assert_eq!(as_i64(&eval1.live_commands), exp_vec("live"), "fid={fid} live");
        assert_eq!(
            eval1.effective_values.iter().map(|&x| x as i64).collect::<Vec<_>>(),
            exp_vec("effective"),
            "fid={fid} effective"
        );
        assert_eq!(
            eval1.side_write.map(i64::from),
            row["side_write"].as_i64(),
            "fid={fid} side_write"
        );
        assert_eq!(
            eval1.getter_low_word.map(i64::from),
            row["getter_low"].as_i64(),
            "fid={fid} getter_low"
        );
        assert_eq!(as_i64(&pub1), exp_vec("pub1"), "fid={fid} pub1");
        assert_eq!(as_i64(&pub2), exp_vec("pub2"), "fid={fid} pub2");
    }
}

#[test]
fn tier_a_terminal_output_one_pole_pan_volume_and_dac_bit_exact() {
    let v = load_vectors();
    let blocks = load_blocks(&v);
    let ctx = make_context();
    let term = &v["terminal_output"];

    let op = OriginalOnePoleCommand::new(blocks[0]);
    let exp_u16 = |k: &str| term[k].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u16).collect::<Vec<_>>();
    assert_eq!(op.compiled_words(15).to_vec(), exp_u16("one_pole_compiled_15"));
    assert_eq!(op.compiled_words(70).to_vec(), exp_u16("one_pole_compiled_70"));
    let op_init = op.initial(67, 24000);
    assert_eq!(op_init, term["one_pole_initial"].as_i64().unwrap() as i32);
    assert_eq!(
        op.effective(op_init, 10000, -8000, 16384),
        term["one_pole_effective"].as_i64().unwrap() as i32
    );
    let exp_scale: Vec<i16> = term["one_pole_scale"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i16).collect();
    for i in 0..256 {
        assert_eq!(OriginalOnePoleCommand::scale(i as u8), exp_scale[i], "scale({i})");
    }

    for row in term["getter_cases"].as_array().unwrap() {
        let mode = row[0].as_i64().unwrap() as i32;
        let flags = row[1].as_u64().unwrap() as u8;
        let seed = row[2].as_i64().unwrap() as i16;
        let sample = row[3].as_i64().unwrap() as i8;
        let key = row[4].as_i64().unwrap() as i8;
        let exp = row[5].as_u64().unwrap() as u32;
        assert_eq!(OriginalAmpGetter::value(mode, seed, flags, sample, key), exp);
    }

    let nfa = NaturalFirmwareAmpParameters::from_raw(&blocks[3]).unwrap();
    let exp_nfa_c: Vec<i16> = term["nfa_compiled"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i16).collect();
    assert_eq!(nfa.compiled_words().to_vec(), exp_nfa_c);
    let nfa_init = nfa.initial_gain(17152, 24000, -400);
    assert_eq!(nfa_init, term["nfa_init_gain"].as_i64().unwrap() as i32);
    let nfa_route = nfa.route(0, 16, 7);
    assert_eq!(nfa_route, term["nfa_route"].as_u64().unwrap() as u32);
    assert_eq!(
        nfa.effective_gain(nfa_init, -250, 5000, 12000, -9000, nfa_route),
        term["nfa_eff_gain"].as_i64().unwrap() as i32
    );

    let t38 = OriginalTerminalAmpParameters::new(38, &blocks[0], &blocks[3]).unwrap();
    let t38_init = t38.initial_gains(17152, 24000, -400);
    let t38_g = t38.gains_q23(-1200 << 16, t38_init, 17152, 24000, -250, [0, 0xFDA8_0008], |i| ctx.sources[i]);
    let exp_t38: Vec<i32> = term["t38_gains"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i32).collect();
    assert_eq!(t38_g.to_vec(), exp_t38);

    let t39 = OriginalTerminalAmpParameters::new(39, &blocks[0], &blocks[3]).unwrap();
    let t39_init = t39.initial_gains(17152, 24000, -400);
    let t39_g = t39.gains_q23(-1200 << 16, t39_init, 17152, 24000, -250, [0, 0], |i| ctx.sources[i]);
    let exp_t39: Vec<i32> = term["t39_gains"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i32).collect();
    assert_eq!(t39_g.to_vec(), exp_t39);

    for row in term["pan_nibbles"].as_array().unwrap() {
        let n = row[0].as_f64().unwrap() as i32;
        let (l, r) = OriginalOutputPan::gains_nibble(n);
        assert!((l as f64 - row[1].as_f64().unwrap()).abs() <= 1e-6);
        assert!((r as f64 - row[2].as_f64().unwrap()).abs() <= 1e-6);
    }

    let vol_pairs: [(f32, f32); 4] = [(0.0, 1.0), (0.5, 0.5), (0.8, 0.9), (1.0, 1.0)];
    let exp_vol: Vec<i16> = term["chan_vol_words"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i16).collect();
    for (i, (vol, expr)) in vol_pairs.iter().enumerate() {
        assert_eq!(OriginalChannelVolume::word(*vol, *expr), exp_vol[i]);
    }
    let exp_v82: Vec<i16> = term["chan_vol_v82"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i16).collect();
    assert_eq!(
        vec![
            OriginalChannelVolume::voice82(-20000, -20000),
            OriginalChannelVolume::voice82(20000, 20000),
            OriginalChannelVolume::voice82(-1000, 2500),
        ],
        exp_v82
    );

    let mut sel_word = OriginalVoiceSelectionWord::new(0x1234_5678);
    let exp_sel: Vec<u32> = term["sel_word_updates"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u32).collect();
    for i in 0..4i32 {
        sel_word.update(VoiceSelectionInputs {
            amplitude_level: (-4000 * (i + 1)) << 16,
            terminal_gain: (-500 * i) as i16,
            flags18: (0x11 + i * 3) as u8,
            release_velocity_word: if i % 2 == 0 { 0 } else { 0x4000 },
            key: (50 + i * 5) as u8,
            channel_key_boundary: 58,
        });
        assert_eq!(sel_word.raw_value(), exp_sel[i as usize]);
    }
    let exp_d2: Vec<i16> = term["sel_word_d2"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i16).collect();
    assert_eq!(
        vec![
            OriginalVoiceSelectionWord::channel_d2(0),
            OriginalVoiceSelectionWord::channel_d2(16384),
            OriginalVoiceSelectionWord::channel_d2(32767),
            OriginalVoiceSelectionWord::channel_d2(-16384),
        ],
        exp_d2
    );

    let mut dac = OriginalDacOutputCoupling::new();
    for (i, row) in term["dac_out"].as_array().unwrap().iter().enumerate() {
        let inp = StereoFrame::new(
            if i < 16 { 0.75 } else { -0.25 },
            ((i as f64) * 0.3).sin() as f32,
        );
        let out = dac.process(inp);
        assert!((out.left as f64 - row[0].as_f64().unwrap()).abs() <= 1e-6, "dac L {i}");
        assert!((out.right as f64 - row[1].as_f64().unwrap()).abs() <= 1e-6, "dac R {i}");
    }
}

fn ev(record: usize, word: i16) -> HobbesCommandEvent {
    HobbesCommandEvent {
        record,
        mode: 0,
        word,
        retained_word: word,
        sample_index: 0,
        kind: HobbesCommandEventKind::Construction,
    }
}

#[test]
fn tier_a_all_hobbes_dsp_blocks_and_23_filter_responses_bit_exact() {
    let v = load_vectors();
    let input_a: Vec<i32> = v["dsp_inputs"]["a"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i32).collect();
    let input_b: Vec<i32> = v["dsp_inputs"]["b"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i32).collect();
    let traces = &v["dsp_traces"];

    let check = |name: &str, actual: &[i32]| {
        let expected: Vec<i32> = traces[name].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as i32).collect();
        assert_exact_i32(&expected, actual).unwrap_or_else(|e| panic!("DSP block {name} mismatch: {e}"));
    };

    // Shaper19
    let mut shaper = HobbesShaper19::new();
    shaper.write_command(ev(1, 0x0400u16 as i16));
    let out: Vec<i32> = input_a.iter().map(|&x| shaper.process(VastSample::new(x)).raw).collect();
    check("shaper19", &out);

    // Dist20 & Wrap31
    let mut dist = HobbesDistWrap::new(DistWrapKind::Dist);
    dist.write_command(ev(1, 0xE800u16 as i16));
    check("dist20", &input_a.iter().map(|&x| dist.process(VastSample::new(x)).raw).collect::<Vec<_>>());
    let mut wrap = HobbesDistWrap::new(DistWrapKind::Wrap);
    wrap.write_command(ev(1, 0xF000u16 as i16));
    check("wrap31", &input_a.iter().map(|&x| wrap.process(VastSample::new(x)).raw).collect::<Vec<_>>());

    // PWM22
    let mut pwm = HobbesPwm22::new();
    pwm.write_command(ev(1, 0xFD00u16 as i16));
    check("pwm22", &input_a.iter().map(|&x| pwm.process(VastSample::new(x)).raw).collect::<Vec<_>>());

    // Oscillators (all wave kinds + hard sync)
    let osc_word = OriginalOwnerCommandLaw::wave_command(4800);
    let osc_slave_word = OriginalOwnerCommandLaw::wave_command(5500);
    for (name, kind) in [
        ("osc_sine", HobbesWaveKind::Sine),
        ("osc_saw", HobbesWaveKind::Saw),
        ("osc_square", HobbesWaveKind::Square),
        ("osc_sawAdd", HobbesWaveKind::SawAdd),
        ("osc_sineAdd", HobbesWaveKind::SineAdd),
        ("osc_sawShaper", HobbesWaveKind::SawShaper),
        ("osc_sawDist", HobbesWaveKind::SawDist),
    ] {
        let mut osc = HobbesOscillatorBlock::new(kind, 44_100.0);
        osc.write_command(ev(1, osc_word));
        check(name, &input_a.iter().map(|&x| osc.process(VastSample::new(x)).raw).collect::<Vec<_>>());
    }
    let mut master = HobbesOscillatorBlock::new(HobbesWaveKind::SyncMaster, 44_100.0);
    let mut slave = HobbesOscillatorBlock::new(HobbesWaveKind::SyncSlave, 44_100.0);
    master.write_command(ev(1, OriginalOwnerCommandLaw::wave_command(8400)));
    slave.write_command(ev(1, OriginalOwnerCommandLaw::wave_command(9600)));
    let mut sync_out = Vec::with_capacity(64);
    for _ in 0..64 {
        let _ = master.process(VastSample::ZERO);
        sync_out.push(slave.process_slave(Some(&master)).raw);
    }
    check("osc_sync_slave", &sync_out);

    // GainMix (all 6 kinds)
    for (name, kind) in [
        ("gm_gain", GainMixKind::Gain),
        ("gm_multiply", GainMixKind::Multiply),
        ("gm_add", GainMixKind::Add),
        ("gm_xfade", GainMixKind::Xfade),
        ("gm_ampMod", GainMixKind::AmpMod),
        ("gm_noise", GainMixKind::Noise),
    ] {
        let mut gm = HobbesGainMix::new(kind, 2, 67);
        gm.write_command(ev(1, 0xFA00u16 as i16));
        let out: Vec<i32> = input_a.iter().zip(input_b.iter()).map(|(&a, &b)| gm.process(a, b)).collect();
        check(name, &out);
    }

    // BalanceBlock
    let mut bal = HobbesBalanceBlock::new(1 << 22);
    bal.write_command(ev(1, 0xFE00u16 as i16));
    bal.write_command(ev(2, 0xFA00u16 as i16));
    let mut bal_out = Vec::with_capacity(128);
    for (&a, &b) in input_a.iter().zip(input_b.iter()) {
        let (l, u) = bal.process_wires(VastSample::new(a), VastSample::new(b));
        bal_out.push(l.raw);
        bal_out.push(u.raw);
    }
    check("balance", &bal_out);

    // TwoParam64
    let mut tp64 = HobbesTwoParam64::new();
    tp64.write_command(ev(1, 0xF800u16 as i16));
    tp64.write_command(ev(2, 0xFC00u16 as i16));
    check("twoParam64", &input_a.iter().map(|&x| tp64.process(VastSample::new(x)).raw).collect::<Vec<_>>());

    // Shape2
    let mut sh2 = HobbesShape2::new(1 << 22);
    sh2.write_command(ev(1, 0x0400u16 as i16));
    sh2.write_command(ev(2, 0x0000));
    check("shape2", &input_a.iter().map(|&x| sh2.process(VastSample::new(x)).raw).collect::<Vec<_>>());

    // ShapeModOsc (all 5 kinds)
    for (name, kind) in [
        ("sm_66", ShapeModKind::Multiply66),
        ("sm_67", ShapeModKind::Add67),
        ("sm_68", ShapeModKind::Single68),
        ("sm_69", ShapeModKind::Lowpass69),
        ("sm_72", ShapeModKind::AmpMod72),
    ] {
        let mut sm = HobbesShapeModOsc::new(kind, 1 << 22, 44_100.0);
        sm.write_command(ev(1, osc_slave_word));
        sm.write_command(ev(2, 0xFC00u16 as i16));
        sm.write_command(ev(3, 0x0000));
        let out: Vec<i32> = input_a.iter().zip(input_b.iter()).map(|(&a, &b)| sm.process(a, b)).collect();
        check(name, &out);
    }

    // LowpassShapeMod69
    let tbl = OriginalOwnerCommandTables::shared();
    let mut lpsm = HobbesLowpassShapeMod69::new(44_100.0);
    lpsm.write_command(ev(1, tbl.signed16(OwnerTable::SharedFilter, 1200)));
    lpsm.write_command(ev(2, osc_word));
    lpsm.write_command(ev(3, 0xFC00u16 as i16));
    check("lpsm69", &input_a.iter().map(|&x| lpsm.process(VastSample::new(x)).raw).collect::<Vec<_>>());

    // HobbesFourPole across ALL 23 responses!
    let w_prim = tbl.signed16(OwnerTable::PrimaryCommand, 1500);
    let w_res = tbl.signed16(OwnerTable::ResonanceCommand, 4000);
    let w_wid = tbl.signed16(OwnerTable::SharedFilter, 2400);
    let w_sec = tbl.signed16(OwnerTable::SharedFilter, 1800);
    let w_lp2 = tbl.signed16(OwnerTable::Lp2Res, 1200);
    let w_gain = 0xFE00u16 as i16;
    let w_peak = 0x0600u16 as i16;
    let w_drive = 0xF400u16 as i16;

    let responses = [
        ("lowpass", FourPoleResponse::Lowpass),
        ("highpass", FourPoleResponse::Highpass),
        ("twinPeaks", FourPoleResponse::TwinPeaks),
        ("doubleNotch", FourPoleResponse::DoubleNotch),
        ("lp2res", FourPoleResponse::Lp2Res),
        ("parametricEQ", FourPoleResponse::ParametricEq),
        ("lowpass2", FourPoleResponse::Lowpass2),
        ("paraMid", FourPoleResponse::ParaMid),
        ("steepBass", FourPoleResponse::SteepBass),
        ("lowShelf", FourPoleResponse::LowShelf),
        ("highShelf", FourPoleResponse::HighShelf),
        ("bandpass", FourPoleResponse::Bandpass),
        ("notch", FourPoleResponse::Notch),
        ("allpass", FourPoleResponse::Allpass),
        ("stimulator", FourPoleResponse::Stimulator),
        ("lpGate", FourPoleResponse::LpGate),
        ("band2", FourPoleResponse::Band2),
        ("notch2", FourPoleResponse::Notch2),
        ("hipas2", FourPoleResponse::Hipas2),
        ("onePoleLowpass", FourPoleResponse::OnePoleLowpass),
        ("onePoleHighpass", FourPoleResponse::OnePoleHighpass),
        ("onePoleAllpass", FourPoleResponse::OnePoleAllpass),
        ("lpClip", FourPoleResponse::LpClip),
    ];

    for (name, resp) in responses {
        let mut fp = HobbesFourPole::new(resp, 44_100.0, 1 << 22);
        match resp {
            FourPoleResponse::OnePoleLowpass
            | FourPoleResponse::OnePoleHighpass
            | FourPoleResponse::OnePoleAllpass
            | FourPoleResponse::LpClip => {
                fp.write_command(ev(1, w_sec));
            }
            FourPoleResponse::Lp2Res => {
                fp.write_command(ev(1, w_lp2));
                fp.write_command(ev(2, w_gain));
            }
            FourPoleResponse::Band2
            | FourPoleResponse::Notch2
            | FourPoleResponse::LpGate
            | FourPoleResponse::Hipas2 => {
                fp.write_command(ev(1, w_sec));
                fp.write_command(ev(2, w_gain));
            }
            FourPoleResponse::ParaMid
            | FourPoleResponse::LowShelf
            | FourPoleResponse::HighShelf => {
                fp.write_command(ev(1, w_sec));
                fp.write_command(ev(2, w_peak));
            }
            FourPoleResponse::Lowpass2 => {
                fp.write_command(ev(1, w_prim));
                fp.write_command(ev(2, w_res));
            }
            FourPoleResponse::Bandpass | FourPoleResponse::Notch | FourPoleResponse::Allpass => {
                fp.write_command(ev(1, w_prim));
                fp.write_command(ev(2, w_wid));
            }
            FourPoleResponse::ParametricEq => {
                fp.write_command(ev(1, w_prim));
                fp.write_command(ev(2, w_wid));
                fp.write_command(ev(3, w_peak));
                fp.write_command(ev(4, w_gain));
            }
            FourPoleResponse::SteepBass => {
                fp.write_command(ev(1, w_prim));
                fp.write_command(ev(2, w_res));
                fp.write_command(ev(3, w_peak));
                fp.write_command(ev(4, w_gain));
            }
            FourPoleResponse::Stimulator => {
                fp.write_command(ev(1, w_sec));
                fp.write_command(ev(2, w_drive));
                fp.write_command(ev(3, w_peak));
                fp.write_command(ev(4, w_gain));
            }
            FourPoleResponse::TwinPeaks | FourPoleResponse::DoubleNotch => {
                fp.write_command(ev(1, w_prim));
                fp.write_command(ev(2, w_wid));
                fp.write_command(ev(3, w_sec));
                fp.write_command(ev(4, w_gain));
            }
            FourPoleResponse::Lowpass | FourPoleResponse::Highpass => {
                fp.write_command(ev(1, w_prim));
                fp.write_command(ev(2, w_res));
                fp.write_command(ev(3, w_sec));
                fp.write_command(ev(4, w_gain));
            }
        }
        let out: Vec<i32> = input_a.iter().map(|&x| fp.process(VastSample::new(x)).raw).collect();
        check(&format!("fp_{name}"), &out);
    }
}

#[test]
fn tier_a_all_31_algorithms_exact() {
    let v = load_vectors();
    let slot_str = |s: SlotInput| -> String {
        match s {
            SlotInput::Source => "source".to_string(),
            SlotInput::Page(p) => format!("page:{p}"),
            SlotInput::Mix(a, b) => format!("mix:{a},{b}"),
        }
    };
    let rows = v["algorithms"].as_array().unwrap();
    assert_eq!(rows.len(), 31);
    for row in rows {
        let num = row["number"].as_i64().unwrap() as i32;
        let alg = resolved_vast_algorithm(num);
        assert_eq!(alg.number, num as usize);
        assert_eq!(alg.stereo, row["stereo"].as_bool().unwrap(), "alg {num} stereo");
        let nodes = row["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 4);
        for (i, n) in nodes.iter().enumerate() {
            assert_eq!(alg.nodes[i].page, n["page"].as_u64().unwrap() as usize);
            assert_eq!(slot_str(alg.nodes[i].input), n["input"].as_str().unwrap(), "alg {num} node {i} input");
            let bp = alg.nodes[i].bypass.map(slot_str).unwrap_or_else(|| "none".to_string());
            assert_eq!(bp, n["bypass"].as_str().unwrap(), "alg {num} node {i} bypass");
        }
    }
}
