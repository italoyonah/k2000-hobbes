use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use vast_core::asr::{AsrMode, OriginalAsrTrajectory};
use vast_core::control_schedule::{OriginalLocalControlClock, OriginalLocalControlCursor};
use vast_core::firmware_control::FirmwareControl;
use vast_core::fixed_point::{HobbesFixedPoint, VastSample};
use vast_core::fun::{
    FunCallbackScratch, FunConstants, FunFunctions, FunSourceMemory, FunSourceScope, FunWordState,
    GlobalCallbackHeader, GlobalCallbackRegisters,
};
use vast_core::global_clock::GlobalClock;
use vast_core::hobbes_frame::HobbesCommandPublication;
use vast_core::intonation::IntonationTable;
use vast_core::lfo::LfoControlWords;
use vast_core::owner_tables::{HobbesFourPoleProjection, OriginalOwnerCommandTables, OwnerTable};
use vast_core::receive_maps::ReceiveMap;

fn load_vectors() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/unit/wave1_vectors.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn tier_a_fixed_point_and_vast_sample_bit_exact() {
    let v = load_vectors();
    for row in v["roundShift"].as_array().unwrap() {
        let val = row["v"].as_i64().unwrap();
        let bits = row["b"].as_u64().unwrap() as u32;
        let expected = row["out"].as_i64().unwrap();
        assert_eq!(HobbesFixedPoint::round_shift(val, bits), expected, "round_shift({val}, {bits})");
    }
    for row in v["coeffQ30"].as_array().unwrap() {
        let val = row["v"].as_f64().unwrap();
        let expected = row["out"].as_i64().unwrap() as i32;
        assert_eq!(HobbesFixedPoint::coefficient_q30(val), expected, "coeffQ30({val})");
    }
    for row in v["vastSampleFromFloat"].as_array().unwrap() {
        let val = row["v"].as_f64().unwrap() as f32;
        let expected = row["raw"].as_i64().unwrap() as i32;
        assert_eq!(VastSample::from_f32(val).raw, expected, "VastSample::from_f32({val})");
    }
    for row in v["vastSampleOps"].as_array().unwrap() {
        let a = row["a"].as_i64().unwrap() as i32;
        let b = row["b"].as_i64().unwrap() as i32;
        let va = VastSample::new(a);
        let vb = VastSample::new(b);
        assert_eq!((va + vb).raw, row["add"].as_i64().unwrap() as i32);
        assert_eq!((va - vb).raw, row["sub"].as_i64().unwrap() as i32);
        assert_eq!((va * vb).raw, row["mul"].as_i64().unwrap() as i32);
        assert_eq!((-va).raw, row["negA"].as_i64().unwrap() as i32);
        assert_eq!(HobbesFixedPoint::pad(a, b), row["pad"].as_i64().unwrap() as i32);
        assert_eq!(HobbesFixedPoint::terminal(a, b).raw, row["term"].as_i64().unwrap() as i32);
    }
}

#[test]
fn tier_a_owner_tables_and_four_pole_projection_bit_exact() {
    let v = load_vectors();
    let tables = OriginalOwnerCommandTables::shared();
    for row in v["ownerTables"].as_array().unwrap() {
        let tid = row["table"].as_u64().unwrap() as u16;
        let table = OwnerTable::ALL.iter().copied().find(|t| *t as u16 == tid).unwrap();
        let idx = row["idx"].as_i64().unwrap() as i32;
        let expected = row["val"].as_i64().unwrap();
        match row["kind"].as_str().unwrap() {
            "s16" => assert_eq!(tables.signed16(table, idx) as i64, expected),
            "s32" => assert_eq!(tables.signed32(table, idx) as i64, expected),
            "u8" => assert_eq!(tables.unsigned8(table, idx) as i64, expected),
            other => panic!("unexpected kind {other}"),
        }
    }
    let proj = HobbesFourPoleProjection::shared();
    for row in v["fourPoleProjection"].as_array().unwrap() {
        let w = row["w"].as_i64().unwrap() as i16;
        let p = proj.primary_index(w);
        assert_eq!(p, row["primary"].as_i64().unwrap() as i32, "primary({w})");
        assert_eq!(proj.lp2res_index(w), row["lp2res"].as_i64().unwrap() as i32, "lp2res({w})");
        assert_eq!(proj.secondary_index(w), row["secondary"].as_i64().unwrap() as i32, "secondary({w})");
        assert_eq!(proj.width_index(w, p), row["width"].as_i64().unwrap() as i32, "width({w})");
        assert_eq!(proj.resonance_index(w, p), row["resonance"].as_i64().unwrap() as i32, "resonance({w})");
    }
}

#[test]
fn tier_a_firmware_control_schedule_and_publication_bit_exact() {
    let v = load_vectors();
    for row in v["firmwareControl"].as_array().unwrap() {
        let b = row["base"].as_i64().unwrap() as i16;
        let s = row["src"].as_i64().unwrap() as i16;
        let sc = row["scale"].as_i64().unwrap() as i16;
        assert_eq!(FirmwareControl::modulation(s, sc), row["mod"].as_i64().unwrap() as i16);
        assert_eq!(FirmwareControl::modulated(b, s, sc), row["modulated"].as_i64().unwrap() as i16);
        assert_eq!(FirmwareControl::parameter(b, s, sc), row["param"].as_u64().unwrap() as u8);
        let (fr, fp, fn_) = FirmwareControl::frequency(b, s, sc);
        assert_eq!(fr, row["freqRaw"].as_i64().unwrap() as i16);
        assert_eq!(fp, row["freqPos"].as_u64().unwrap() as u8);
        assert_eq!(fn_, row["freqNeg"].as_u64().unwrap() as u8);
    }
    let expected_rates = v["envelopeRateCents"].as_array().unwrap();
    for (i, exp) in expected_rates.iter().enumerate() {
        let encoded = (i as i32 - 128) as i8;
        assert_eq!(FirmwareControl::envelope_rate_cents(encoded) as i64, exp.as_i64().unwrap());
    }

    let mut clk = OriginalLocalControlClock::new(44100);
    let mut cur = OriginalLocalControlCursor::new();
    let mut actual_ticks = Vec::new();
    for frame in 0..2000 {
        if clk.advance() {
            actual_ticks.push(vec![frame as i64, cur.advance() as i64]);
        }
    }
    let expected_ticks: Vec<Vec<i64>> = v["controlSchedule"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_array().unwrap().iter().map(|n| n.as_i64().unwrap()).collect())
        .collect();
    assert_eq!(actual_ticks, expected_ticks);

    for row in v["hobbesPublication"].as_array().unwrap() {
        let p = row["prev"].as_i64().unwrap() as i16;
        let n = row["new"].as_i64().unwrap() as i16;
        assert_eq!(HobbesCommandPublication::half_sum(p, n), row["halfSum"].as_i64().unwrap() as i16);
        assert_eq!(HobbesCommandPublication::unsigned_mean(p, n), row["unsignedMean"].as_i64().unwrap() as i16);
    }
}

#[test]
fn tier_a_intonation_receive_maps_and_global_clock_bit_exact() {
    let v = load_vectors();
    for row in v["intonation"].as_array().unwrap() {
        let tbl = IntonationTable::by_id(row["id"].as_i64().unwrap() as i32).unwrap();
        let note = row["note"].as_i64().unwrap() as i32;
        let tonic = row["tonic"].as_i64().unwrap() as i32;
        assert_eq!(tbl.offset(note, tonic) as i64, row["offset"].as_i64().unwrap());
        let orig = tbl.original_offset(note, tonic, tonic == 5, Some(0x1234));
        let exp_orig = row["orig"].as_i64().map(|x| x as i16);
        assert_eq!(orig, exp_orig, "intonation id={} note={} tonic={}", tbl.id, note, tonic);
    }

    for (midi, exp) in v["receiveControlWords"].as_array().unwrap().iter().enumerate() {
        assert_eq!(ReceiveMap::control_word(midi as i32) as i64, exp.as_i64().unwrap());
    }
    for row in v["velocityMaps"].as_array().unwrap() {
        let m = ReceiveMap::factory_velocity(row["id"].as_i64().unwrap() as i32).unwrap();
        for (midi, exp) in row["outputs"].as_array().unwrap().iter().enumerate() {
            assert_eq!(m.mapped(midi as i32) as i64, exp.as_i64().unwrap(), "vel map {} midi {}", m.id, midi);
        }
    }
    for row in v["pressureMaps"].as_array().unwrap() {
        let m = ReceiveMap::factory_pressure(row["id"].as_i64().unwrap() as i32).unwrap();
        for (midi, exp) in row["outputs"].as_array().unwrap().iter().enumerate() {
            assert_eq!(m.mapped(midi as i32) as i64, exp.as_i64().unwrap(), "prs map {} midi {}", m.id, midi);
        }
    }

    for (key, bpm) in [("globalClock120", 120.0f32), ("globalClock137", 137.0f32)] {
        let mut gc = GlobalClock::new();
        gc.set_tempo(bpm);
        gc.start();
        let mut actual = Vec::new();
        for ms in 0..2500 {
            gc.advance_millisecond();
            if ms % 100 == 0 || ms == 499 || ms == 500 || ms == 999 || ms == 1000 || ms == 2499 {
                actual.push(vec![
                    ms as i64, gc.sync_state_word as i64, gc.a_clock_word as i64, gc.neg_a_clock_word as i64,
                    gc.b_clock_word as i64, gc.neg_b_clock_word as i64, gc.a_clk2_word as i64, gc.a_clk4_word as i64,
                    gc.g_phase1_word as i64, gc.g_phase2_word as i64,
                ]);
            }
        }
        let expected: Vec<Vec<i64>> = v[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_array().unwrap().iter().map(|n| n.as_i64().unwrap()).collect())
            .collect();
        assert_eq!(actual, expected, "GlobalClock mismatch at {bpm} BPM");
    }
}

#[test]
fn tier_a_all_51_fun_ops_scratch_registers_and_global_header_bit_exact() {
    let v = load_vectors();
    for (src, exp) in v["funConstants"].as_array().unwrap().iter().enumerate() {
        assert_eq!(FunConstants::word(src as i32).map(|x| x as i64), exp.as_i64());
    }
    for (src, exp) in v["funGlobalScope"].as_array().unwrap().iter().enumerate() {
        assert_eq!(FunSourceScope::global_index(src as i32) as i64, exp.as_i64().unwrap());
    }
    let test_srcs = [0, 100, 127, 128, 133, 192, 255];
    for (i, &src) in test_srcs.iter().enumerate() {
        assert_eq!(
            FunSourceMemory::literal_long(src, false).map(|x| x as i64),
            v["funLiteralLongLocal"][i].as_i64()
        );
        assert_eq!(
            FunSourceMemory::literal_long(src, true).map(|x| x as i64),
            v["funLiteralLongGlobal"][i].as_i64()
        );
    }

    let fun_inputs = [
        (0, 0), (16384, 8192), (24000, -12000), (-32768, 32767),
        (32767, -32768), (10000, 22000), (-15000, -20000), (21000, 5000),
    ];
    for trace in v["funTraces"].as_array().unwrap() {
        let op = trace["op"].as_i64().unwrap() as i32;
        let steps = trace["steps"].as_array().unwrap();
        let mut st = FunWordState::default();
        let mut scratch = FunCallbackScratch {
            d0: 0x1234_5678,
            d1: 0x9abc_def0,
            d2: 0x55aa_33cc,
            d3: 0x0f0f_0f0f,
        };
        let init_out = FunFunctions::initialize_word(op, 12000, -6000, &mut st, Some(0x2222_3333));
        let exp0 = steps[0].as_array().unwrap();
        assert_eq!(
            (init_out, st.raw, i32::from(st.gate_high), i32::from(st.inverted)),
            (
                exp0[0].as_i64().unwrap() as i32,
                exp0[1].as_i64().unwrap() as i32,
                exp0[2].as_i64().unwrap() as i32,
                exp0[3].as_i64().unwrap() as i32,
            ),
            "FUN op {op} initialize mismatch"
        );
        for (idx, &(a, b)) in fun_inputs.iter().enumerate() {
            let out = scratch
                .evaluate(op, a, b, &mut st, Some(FunSourceMemory::packed(b, 0x41FA)))
                .unwrap();
            let exp = steps[idx + 1].as_array().unwrap();
            assert_eq!(
                (
                    out,
                    st.raw,
                    scratch.d0,
                    scratch.d1,
                    scratch.d2,
                    scratch.d3,
                    i32::from(st.gate_high),
                    i32::from(st.inverted),
                ),
                (
                    exp[0].as_i64().unwrap() as i32,
                    exp[1].as_i64().unwrap() as i32,
                    exp[2].as_u64().unwrap() as u32,
                    exp[3].as_u64().unwrap() as u32,
                    exp[4].as_u64().unwrap() as u32,
                    exp[5].as_u64().unwrap() as u32,
                    exp[6].as_i64().unwrap() as i32,
                    exp[7].as_i64().unwrap() as i32,
                ),
                "FUN op {op} step {idx} (a={a}, b={b}) mismatch"
            );
        }
    }

    let mut hdr = GlobalCallbackHeader {
        target_bend: 28000,
        current_bend: -10000,
        bend_range_cents: 200,
        target_pressure: 30000,
        current_pressure: 1000,
        ..Default::default()
    };
    let mut gscratch = FunCallbackScratch {
        d0: 0x1111_2222,
        d1: 0x3333_4444,
        d2: 0,
        d3: 0,
    };
    for (i, exp) in v["globalCallbackHeader"].as_array().unwrap().iter().enumerate() {
        if i == 5 {
            hdr.target_bend = -30000;
            hdr.target_pressure = 500;
        }
        GlobalCallbackRegisters::update(&mut hdr, &mut gscratch);
        let e = exp.as_array().unwrap();
        assert_eq!(
            (
                hdr.current_bend,
                hdr.absolute_bend,
                hdr.bend_cents,
                hdr.current_pressure,
                hdr.bipolar_pressure,
                gscratch.d0,
                gscratch.d1,
            ),
            (
                e[0].as_i64().unwrap() as i32,
                e[1].as_i64().unwrap() as i32,
                e[2].as_i64().unwrap() as i32,
                e[3].as_i64().unwrap() as i32,
                e[4].as_i64().unwrap() as i32,
                e[5].as_u64().unwrap() as u32,
                e[6].as_u64().unwrap() as u32,
            ),
            "GlobalCallbackHeader step {i} mismatch"
        );
    }
}

#[test]
fn tier_a_all_26_lfo_shapes_and_asr_modes_bit_exact() {
    let v = load_vectors();
    for trace in v["lfoTraces"].as_array().unwrap() {
        let shape = trace["shape"].as_i64().unwrap() as i32;
        let steps = trace["steps"].as_array().unwrap();
        let mut lfo = LfoControlWords::new(shape, 20, 160, shape & 3).unwrap();
        let mut scratch = FunCallbackScratch::default();
        let e0 = steps[0].as_array().unwrap();
        assert_eq!(
            (lfo.output_word, lfo.phase_word, lfo.phase_and_output_long()),
            (
                e0[0].as_i64().unwrap() as i32,
                e0[1].as_i64().unwrap() as i32,
                e0[2].as_i64().unwrap() as i32,
            ),
            "LFO shape {shape} init mismatch"
        );
        for t in 0..12 {
            let ctl = (t * 5000) - 25000;
            let out = lfo.tick(ctl, &mut scratch).unwrap();
            let e = steps[t as usize + 1].as_array().unwrap();
            assert_eq!(
                (out, lfo.phase_word, lfo.phase_and_output_long(), scratch.d0, scratch.d1),
                (
                    e[0].as_i64().unwrap() as i32,
                    e[1].as_i64().unwrap() as i32,
                    e[2].as_i64().unwrap() as i32,
                    e[3].as_u64().unwrap() as u32,
                    e[4].as_u64().unwrap() as u32,
                ),
                "LFO shape {shape} tick {t} mismatch"
            );
        }
    }

    let triggers: [i16; 16] = [
        0x4000, 0x5000, 0x6000, 0x6000, 0x6000, 0x6000, 0x6000, 0x6000,
        0x3000, 0x2000, 0x2000, 0x5000, 0x6000, 0x6000, 0x2000, 0x2000,
    ];
    for trace in v["asrTraces"].as_array().unwrap() {
        let mode = match trace["mode"].as_i64().unwrap() {
            0 => AsrMode::Normal,
            1 => AsrMode::Hold,
            2 => AsrMode::Repeat,
            m => panic!("unknown mode {m}"),
        };
        let steps = trace["steps"].as_array().unwrap();
        let mut traj = OriginalAsrTrajectory::new(mode, (5, 7, 8));
        traj.cold(triggers[0]);
        let e0 = steps[0].as_array().unwrap();
        assert_eq!(
            (traj.stage as i64, traj.progress as i64, traj.level as i64),
            (e0[0].as_i64().unwrap(), e0[1].as_i64().unwrap(), e0[2].as_i64().unwrap()),
            "ASR mode {mode:?} cold mismatch"
        );
        for (i, &trig) in triggers[1..].iter().enumerate() {
            traj.tick(trig);
            let e = steps[i + 1].as_array().unwrap();
            assert_eq!(
                (traj.stage as i64, traj.progress as i64, traj.level as i64),
                (e[0].as_i64().unwrap(), e[1].as_i64().unwrap(), e[2].as_i64().unwrap()),
                "ASR mode {mode:?} tick {i} mismatch"
            );
        }
    }
}
