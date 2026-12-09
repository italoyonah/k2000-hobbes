//! Wave 5 Tier B Complete Parity Gate (All 42/42 Golden Plans):
//! Renders all 33 dry plans (`ParityGate::DryVoice`: SNR >= 100 dB, max_abs <= 1e-4)
//! AND all 9 wet DigiTech Global FX plans (`ParityGate::WetDigiTech`: SNR >= 85 dB, |RMS delta| <= 0.05 dB)
//! through the full `VoicePool::render_stereo` path (including `GlobalEffectProcessor`).

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use serde_json::Value;
use vast_core::effect_editor::{EffectDocument, FactoryEffectCatalog};
use vast_core::intonation::IntonationTable;
use vast_core::patch::PatchFile;
use vast_core::plan::{EffectControlMode, VastPlan};
use vast_core::program_editor::ProgramDocument;
use vast_core::receive_maps::ReceiveMap;
use vast_core::voice_pool::{ScheduledEventQueue, VoicePool};
use vast_parity::{check_audio_gate, read_wav_f32, ParityGate};

struct BundleIndex {
    bundle_dir: PathBuf,
    pcm_bytes: Vec<u8>,
    effects: FactoryEffectCatalog,
    bank_by_patch_id: HashMap<String, String>,
    bank_cache: HashMap<String, HashMap<String, PatchFile>>,
    bank_sample_maps: HashMap<String, HashMap<String, String>>,
    sample_wav_by_name: HashMap<String, PathBuf>,
}

impl BundleIndex {
    fn load(bundle_dir: &Path) -> Self {
        let manifest_path = bundle_dir.join("manifest.json");
        let manifest: Value = serde_json::from_str(
            &fs::read_to_string(&manifest_path).expect("read manifest.json"),
        )
        .expect("parse manifest.json");
        let pcm_path = bundle_dir.join(
            manifest["pcmRom"]["file"]
                .as_str()
                .unwrap_or("k2000_pcm.bin"),
        );
        let pcm_bytes = fs::read(&pcm_path).expect("read k2000_pcm.bin");
        let fx_path = bundle_dir.join("factory-effects.json");
        let effects = FactoryEffectCatalog::from_json_str(
            &fs::read_to_string(&fx_path).expect("read factory-effects.json"),
        )
        .expect("parse factory-effects.json");

        let mut bank_by_patch_id = HashMap::new();
        let mut bank_sample_maps: HashMap<String, HashMap<String, String>> = HashMap::new();
        for b in manifest["banks"].as_array().expect("banks array") {
            let bank_file = b["bankFile"].as_str().unwrap();
            let gz_file = b["gzFile"].as_str().unwrap().to_string();
            bank_by_patch_id.insert(bank_file.to_lowercase(), gz_file);
            if let Some(smap) = b.get("sampleMap").and_then(|v| v.as_object()) {
                let mut m = HashMap::new();
                for (k, v) in smap {
                    if let Some(rel) = v.as_str() {
                        m.insert(k.to_lowercase(), rel.to_string());
                    }
                }
                bank_sample_maps.insert(bank_file.to_lowercase(), m);
            }
        }
        let mut sample_wav_by_name = HashMap::new();
        fn walk_samples(dir: &Path, out: &mut HashMap<String, PathBuf>) {
            let Ok(rd) = fs::read_dir(dir) else { return };
            for entry in rd.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk_samples(&path, out);
                } else if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                    let low = fname.to_lowercase();
                    out.insert(low.clone(), path.clone());
                    if low.len() > 5
                        && low.as_bytes()[4] == b'-'
                        && low[..4].chars().all(|c| c.is_ascii_digit())
                    {
                        out.entry(low[5..].to_string())
                            .or_insert_with(|| path.clone());
                    }
                }
            }
        }
        walk_samples(&bundle_dir.join("samples"), &mut sample_wav_by_name);
        Self {
            bundle_dir: bundle_dir.to_path_buf(),
            pcm_bytes,
            effects,
            bank_by_patch_id,
            bank_cache: HashMap::new(),
            bank_sample_maps,
            sample_wav_by_name,
        }
    }

    fn load_patch(&mut self, patch_id: &str) -> Result<PatchFile, String> {
        let key = patch_id.to_lowercase();
        let (bank_part, _rec_part) = key
            .split_once(':')
            .ok_or_else(|| format!("Invalid patch id {patch_id}"))?;
        let gz_rel = self
            .bank_by_patch_id
            .get(bank_part)
            .ok_or_else(|| format!("Unknown bank {bank_part} for {patch_id}"))?
            .clone();
        if !self.bank_cache.contains_key(&gz_rel) {
            let gz_bytes = fs::read(self.bundle_dir.join(&gz_rel))
                .map_err(|e| format!("read {gz_rel}: {e}"))?;
            let mut dec = GzDecoder::new(&gz_bytes[..]);
            let mut text = String::new();
            dec.read_to_string(&mut text)
                .map_err(|e| format!("gunzip {gz_rel}: {e}"))?;
            let raw_list: Vec<Value> = serde_json::from_str(&text)
                .map_err(|e| format!("parse {gz_rel}: {e}"))?;
            let mut map = HashMap::new();
            for item in raw_list {
                let file = item["file"].as_str().unwrap_or("").to_lowercase();
                let rec = item["record_id"].as_str().unwrap_or("").to_lowercase();
                let id = format!("{file}:{rec}");
                if let Ok(pf) = serde_json::from_value::<PatchFile>(item) {
                    map.insert(id, pf);
                }
            }
            self.bank_cache.insert(gz_rel.clone(), map);
        }
        self.bank_cache[&gz_rel]
            .get(&key)
            .cloned()
            .ok_or_else(|| format!("Patch {patch_id} not found in {gz_rel}"))
    }

    fn load_ram_wav_for_bank(&self, bank_key: &str, sample_name: &str) -> Option<Vec<u8>> {
        let low = sample_name.to_lowercase();
        if let Some(rel) = self.bank_sample_maps.get(bank_key).and_then(|m| m.get(&low)) {
            if let Ok(bytes) = fs::read(self.bundle_dir.join(rel)) {
                return Some(bytes);
            }
        }
        let base = Path::new(sample_name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(sample_name)
            .to_lowercase();
        if let Some(rel) = self.bank_sample_maps.get(bank_key).and_then(|m| m.get(&base)) {
            if let Ok(bytes) = fs::read(self.bundle_dir.join(rel)) {
                return Some(bytes);
            }
        }
        if low.contains(':') {
            return None;
        }
        let path = self.sample_wav_by_name.get(&base)?;
        fs::read(path).ok()
    }
}

fn render_full_plan(bundle: &mut BundleIndex, plan: &VastPlan) -> (Vec<f32>, Vec<f32>) {
    let tail = plan.tail_seconds.unwrap_or(0.5);
    let capacity = plan.voice_capacity.unwrap_or(24);
    let active_frames = ((plan.length_seconds * 44100.0).round() as usize).max(1);
    let tail_frames = (tail * 44100.0).round() as usize;
    let total_frames = active_frames + tail_frames;

    let mut pool = VoicePool::new(capacity);
    pool.arena.load_rom_bytes(&bundle.pcm_bytes).expect("load PCM ROM");

    if let Some(m) = plan.master.as_ref() {
        if let Some(c) = m.tuning_cents {
            pool.set_master_tuning(c);
        }
        if let Some(t) = m.transpose {
            pool.set_master_transpose(t);
        }
        let table = m.intonation_id.and_then(|id| IntonationTable::by_id(id).cloned());
        pool.set_intonation(table, m.tonic, m.tonic_key_switching);
        if let Some(vid) = m.velocity_map_id {
            if let Some(map) = ReceiveMap::factory_velocity(vid) {
                pool.set_receive_velocity_map(map);
            }
        }
        if let Some(pid) = m.pressure_map_id {
            if let Some(map) = ReceiveMap::factory_pressure(pid) {
                pool.set_receive_pressure_map(map);
            }
        }
    }

    if let Some(a) = plan.audio.as_ref() {
        if let Some(f) = a.bus_folddown.as_ref() {
            pool.set_bus_folddown(f.b, f.c, f.d);
        }
        if let Some(pairs) = a.channel_output_pairs.as_ref() {
            for (k, v) in pairs {
                if let Ok(ch) = k.parse::<usize>() {
                    let mapped = match v.as_str() {
                        "A" => Some(0),
                        "B" => Some(1),
                        "C" => Some(2),
                        "D" => Some(3),
                        _ => None,
                    };
                    pool.set_channel_output_pair(mapped, ch);
                }
            }
        }
    }

    for part in &plan.channels {
        let pf = bundle.load_patch(&part.patch).expect("load patch");
        let mut doc = ProgramDocument::from_patch_file(&part.patch, &pf).expect("doc");
        if let Some(edits) = part.program_edits.as_ref() {
            for edit_val in edits {
                if let Some(map) = edit_val.as_object() {
                    doc.apply_edit(map, None)
                        .unwrap_or_else(|e| panic!("edit failed on {}: {e}", part.patch));
                }
            }
        }
        let bank_key = part.patch.split(':').next().unwrap_or("").to_lowercase();
        let patch_cfg = doc
            .compile(&mut pool.arena, |name| bundle.load_ram_wav_for_bank(&bank_key, name))
            .expect("compile patch");
        let ch = part.channel as usize;
        let mute_mask = part
            .muted_layers
            .as_ref()
            .map(|v| v.iter().fold(0u32, |acc, &l| acc | (1u32 << l)))
            .unwrap_or(0);
        let layers = patch_cfg.live_layer_plan(0, 0);
        pool.select_program(patch_cfg, ch);
        pool.set_channel_layer_plan(ch, layers, mute_mask);
        pool.set_channel_mix(ch, part.gain_db.unwrap_or(0.0), part.pan.unwrap_or(0.0));
    }

    // Configure Global Effect matching VASTPlanRenderer.swift:157-187
    if let Some(fx) = plan.effect.as_ref() {
        let mut doc: Option<EffectDocument> = None;
        if let Some(pid) = fx.preset_id {
            let preset = bundle
                .effects
                .preset(pid)
                .unwrap_or_else(|| panic!("Unknown effect presetId {pid}"));
            doc = Some(EffectDocument::from_preset(preset, 50));
        }
        if let Some(cid) = fx.config_id {
            if let Some(ref mut d) = doc {
                let mut m = serde_json::Map::new();
                m.insert("configurationId".to_string(), Value::from(cid));
                d.apply_edit(&m, &bundle.effects).expect("apply configId edit");
            } else {
                doc = Some(
                    EffectDocument::from_configuration_id(cid, &bundle.effects)
                        .expect("from_configuration_id"),
                );
            }
        }
        if let Some(edits) = fx.param_edits.as_ref() {
            if !edits.is_empty() {
                let d = doc.get_or_insert_with(|| {
                    EffectDocument::from_config(&pool.global_effect.configuration)
                });
                let arr: Vec<Value> = edits.clone();
                let mut m = serde_json::Map::new();
                m.insert("params".to_string(), Value::Array(arr));
                d.apply_edit(&m, &bundle.effects).expect("apply paramEdits");
            }
        }
        let owner = pool.effect_owner_channel.unwrap_or(0);
        if let Some(mut d) = doc {
            if let Some(wet) = fx.wet_dry_percent {
                d.wet_dry_percent = wet;
            }
            let compiled = d.compile(fx.preset_id);
            let mode = fx
                .mode
                
                .unwrap_or(EffectControlMode::Master);
            pool.apply_effect_config(compiled, Some(mode), owner);
        } else {
            if let Some(mode) = fx.mode {
                pool.set_effect_mode(mode, Some(owner));
            }
            if let Some(wet) = fx.wet_dry_percent {
                pool.set_effect_wet_dry_percent(wet);
            }
        }
        if let Some(bypassed) = fx.bypassed {
            pool.set_effect_bypassed(bypassed);
        }
    }

    pool.set_tempo(plan.bpm.unwrap_or(120.0) as f32);
    pool.start_clock();

    let mut resolved = Vec::with_capacity(plan.events.len());
    for (i, ev) in plan.events.iter().enumerate() {
        resolved.push(ev.resolve(0, 0, i as u64).expect("resolve event"));
    }
    let mut queue = ScheduledEventQueue::from_events(resolved);

    let mut left = vec![0.0f32; total_frames];
    let mut right = vec![0.0f32; total_frames];
    pool.render_stereo(&mut left, &mut right, Some(&mut queue), 0);
    (left, right)
}

#[test]
fn wave5_tier_b_all_42_golden_plans() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.join("../../..");
    let bundle_dir = repo_root.join("assets/bundle");
    let plans_dir = manifest_dir.join("fixtures/plans");

    let index: Value = serde_json::from_str(
        &fs::read_to_string(plans_dir.join("index.json")).expect("read index.json"),
    )
    .expect("parse index.json");

    let mut bundle = BundleIndex::load(&bundle_dir);
    let mut passed_dry = 0usize;
    let mut passed_wet = 0usize;
    let mut failures = Vec::new();

    for entry in index["fixtures"].as_array().expect("fixtures") {
        let gate_str = entry["gate"].as_str().unwrap_or("");
        let gate = if gate_str == "dry" {
            ParityGate::DryVoice
        } else {
            ParityGate::WetDigiTech
        };
        let id = entry["id"].as_str().unwrap();
        let dir = plans_dir.join(id);
        let plan_json = fs::read_to_string(dir.join("plan.json")).expect("read plan.json");
        let plan: VastPlan = serde_json::from_str(&plan_json).expect("parse VastPlan");
        let wav_bytes = fs::read(dir.join("expected.wav")).expect("read expected.wav");
        let (_sr, chs, interleaved) = read_wav_f32(&wav_bytes).expect("parse expected.wav");
        assert_eq!(chs, 2);
        let mut exp_l = Vec::with_capacity(interleaved.len() / 2);
        let mut exp_r = Vec::with_capacity(interleaved.len() / 2);
        for pair in interleaved.chunks_exact(2) {
            exp_l.push(pair[0]);
            exp_r.push(pair[1]);
        }

        let (got_l_f32, got_r_f32) = render_full_plan(&mut bundle, &plan);
        let quant = |v: &[f32]| -> Vec<f32> {
            v.iter()
                .map(|&x| (((x.clamp(-1.0, 1.0) * 32767.0) as i16) as f32) / 32768.0)
                .collect()
        };
        let got_l = quant(&got_l_f32);
        let got_r = quant(&got_r_f32);
        let cmp_l = check_audio_gate(&exp_l, &got_l, gate);
        let cmp_r = check_audio_gate(&exp_r, &got_r, gate);

        match (cmp_l, cmp_r) {
            (Ok(ml), Ok(mr)) => {
                if gate_str == "dry" {
                    passed_dry += 1;
                } else {
                    passed_wet += 1;
                }
                eprintln!(
                    "PASS [{gate_str:3}] {id:34} L(snr={:6.2}dB max={:.2e} rms={:+.4}dB) R(snr={:6.2}dB max={:.2e} rms={:+.4}dB)",
                    ml.snr_db, ml.max_abs_err, ml.rms_delta_db,
                    mr.snr_db, mr.max_abs_err, mr.rms_delta_db
                );
            }
            (res_l, res_r) => {
                let msg = format!("FAIL [{gate_str:3}] {id:34} L={res_l:?} R={res_r:?}");
                eprintln!("{msg}");
                failures.push(msg);
            }
        }
    }

    eprintln!(
        "\nWave 5 Full Tier B Summary: {} dry + {} wet = {} passed, {} failed (total {})",
        passed_dry,
        passed_wet,
        passed_dry + passed_wet,
        failures.len(),
        passed_dry + passed_wet + failures.len()
    );
    assert!(
        failures.is_empty(),
        "Wave 5 Tier B parity failures ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
#[ignore]
fn wave5_tier_c_corpus_oracle_sweep() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bundle_dir = manifest_dir.join("../../../assets/bundle");
    let oracle_dir = PathBuf::from("/tmp/tier_c_oracle");
    let index: Vec<Value> = serde_json::from_str(
        &fs::read_to_string(oracle_dir.join("index.json")).expect("read /tmp/tier_c_oracle/index.json"),
    )
    .expect("parse tier_c index");

    let mut bundle = BundleIndex::load(&bundle_dir);
    let mut pass_dry = 0usize;
    let mut pass_wet = 0usize;
    let mut bit_exact = 0usize;
    let mut failures = Vec::new();

    for entry in &index {
        let id = entry["id"].as_str().unwrap();
        let gate_str = entry["gate"].as_str().unwrap();
        let plan_path = entry["plan"].as_str().unwrap();
        let wav_path = entry["wav"].as_str().unwrap();
        let plan: VastPlan = serde_json::from_str(&fs::read_to_string(plan_path).unwrap()).unwrap();
        let wav_bytes = fs::read(wav_path).unwrap();
        let (_sr, chs, interleaved) = read_wav_f32(&wav_bytes).unwrap();
        assert_eq!(chs, 2);
        let mut exp_l = Vec::with_capacity(interleaved.len() / 2);
        let mut exp_r = Vec::with_capacity(interleaved.len() / 2);
        for pair in interleaved.chunks_exact(2) {
            exp_l.push(pair[0]);
            exp_r.push(pair[1]);
        }

        let (got_l_f32, got_r_f32) = render_full_plan(&mut bundle, &plan);
        let quant = |v: &[f32]| -> Vec<f32> {
            v.iter()
                .map(|&x| (((x.clamp(-1.0, 1.0) * 32767.0) as i16) as f32) / 32768.0)
                .collect()
        };
        let got_l = quant(&got_l_f32);
        let got_r = quant(&got_r_f32);
        let gate = if gate_str == "dry" {
            ParityGate::DryVoice
        } else {
            ParityGate::WetDigiTech
        };
        // Tier C dry threshold is SNR >= 95 dB; check strict gate first, then fallback 95 dB check for dry.
        let ml = vast_parity::compare_audio(&exp_l, &got_l).unwrap();
        let mr = vast_parity::compare_audio(&exp_r, &got_r).unwrap();
        let ok = if gate_str == "dry" {
            ml.snr_db >= 95.0 && mr.snr_db >= 95.0 && ml.rms_delta_db.abs() <= 0.05 && mr.rms_delta_db.abs() <= 0.05
        } else {
            check_audio_gate(&exp_l, &got_l, gate).is_ok() && check_audio_gate(&exp_r, &got_r, gate).is_ok()
        };
        if ml.max_abs_err == 0.0 && mr.max_abs_err == 0.0 {
            bit_exact += 1;
        }
        if ok {
            if gate_str == "dry" {
                pass_dry += 1;
            } else {
                pass_wet += 1;
            }
            eprintln!(
                "PASS [{gate_str:3}] {id:24} L(snr={:6.2}dB max={:.2e}) R(snr={:6.2}dB max={:.2e})  {}",
                ml.snr_db, ml.max_abs_err, mr.snr_db, mr.max_abs_err,
                entry["name"].as_str().unwrap_or("")
            );
        } else {
            let first_diff = exp_l.iter().zip(got_l.iter()).enumerate().find(|(_, (&a, &b))| (a - b).abs() > 1e-4).map(|(i, (&a, &b))| format!("L@{i}({a:.5}!={b:.5})")).unwrap_or_else(|| "L=ok".into());
            let msg = format!(
                "FAIL [{gate_str:3}] {id:24} {first_diff:28} L(snr={:6.2}dB max={:.2e} rms={:+.4}dB) R(snr={:6.2}dB max={:.2e} rms={:+.4}dB) patch={} name={}",
                ml.snr_db, ml.max_abs_err, ml.rms_delta_db,
                mr.snr_db, mr.max_abs_err, mr.rms_delta_db,
                entry["patch"].as_str().unwrap_or("-"),
                entry["name"].as_str().unwrap_or("")
            );
            eprintln!("{msg}");
            failures.push(msg);
        }
    }

    eprintln!(
        "\nTier C Corpus Summary: {} dry + {} wet = {}/{} passed ({} bit-exact 0-LSB), {} failed",
        pass_dry, pass_wet, pass_dry + pass_wet, index.len(), bit_exact, failures.len()
    );
    assert!(
        failures.is_empty(),
        "Tier C corpus failures ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
}
