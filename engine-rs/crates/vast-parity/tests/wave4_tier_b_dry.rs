//! Wave 4 Tier B Dry Parity Gate:
//! Renders all 33 dry golden plans from `fixtures/plans/index.json` using the pure Rust
//! `VoicePool` + `ProgramDocument` + `krz-bundle-v1` and compares sample-for-sample against
//! the Swift golden `expected.wav` renders under `AudioGate::DryVoice` (SNR >= 100 dB, max_abs <= 1e-4).

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use serde_json::Value;
use vast_core::intonation::IntonationTable;
use vast_core::patch::PatchFile;
use vast_core::plan::VastPlan;
use vast_core::program_editor::ProgramDocument;
use vast_core::receive_maps::ReceiveMap;
use vast_core::voice_pool::{ScheduledEventQueue, VoicePool};
use vast_parity::{check_audio_gate, read_wav_f32, ParityGate};

struct BundleIndex {
    bundle_dir: PathBuf,
    pcm_bytes: Vec<u8>,
    bank_by_patch_id: HashMap<String, String>,
    bank_cache: HashMap<String, HashMap<String, PatchFile>>,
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
        let mut bank_by_patch_id = HashMap::new();
        for b in manifest["banks"].as_array().expect("banks array") {
            let bank_file = b["bankFile"].as_str().unwrap();
            let gz_file = b["gzFile"].as_str().unwrap().to_string();
            bank_by_patch_id.insert(bank_file.to_lowercase(), gz_file);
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
                    // Strip leading "NNNN-" prefix if present (e.g. 0201-bass_tinier_ep_52.wav)
                    if low.len() > 5 && low.as_bytes()[4] == b'-' && low[..4].chars().all(|c| c.is_ascii_digit()) {
                        out.entry(low[5..].to_string()).or_insert_with(|| path.clone());
                    }
                }
            }
        }
        walk_samples(&bundle_dir.join("samples"), &mut sample_wav_by_name);
        Self {
            bundle_dir: bundle_dir.to_path_buf(),
            pcm_bytes,
            bank_by_patch_id,
            bank_cache: HashMap::new(),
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
        self.bank_cache
            .get(&gz_rel)
            .and_then(|m| m.get(&key))
            .cloned()
            .ok_or_else(|| format!("Patch {patch_id} not found in {gz_rel}"))
    }

    fn load_ram_wav(&self, filename: &str) -> Option<Vec<u8>> {
        let base = Path::new(filename)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(filename)
            .to_lowercase();
        let path = self.sample_wav_by_name.get(&base)?;
        fs::read(path).ok()
    }
}

fn render_dry_plan(bundle: &mut BundleIndex, plan: &VastPlan) -> (Vec<f32>, Vec<f32>) {
    let sr = plan.sample_rate.unwrap_or(44_100) as f64;
    let active_frames = (plan.length_seconds * sr).round() as usize;
    let tail_frames = (plan.tail_seconds.unwrap_or(0.0) * sr).round() as usize;
    let total_frames = active_frames + tail_frames;

    let mut pool = VoicePool::new(plan.voice_capacity.unwrap_or(32));
    pool.arena
        .load_rom_bytes(&bundle.pcm_bytes)
        .expect("load PCM ROM");

    if let Some(m) = plan.master.as_ref() {
        if let Some(c) = m.tuning_cents {
            pool.set_master_tuning(c);
        }
        if let Some(t) = m.transpose {
            pool.set_master_transpose(t);
        }
        let table = m
            .intonation_id
            .and_then(|id| IntonationTable::by_id(id).cloned());
        pool.set_intonation(table, m.tonic, m.tonic_key_switching);
        if let Some(vid) = m.velocity_map_id {
            if let Some(vm) = ReceiveMap::factory_velocity(vid) {
                pool.set_receive_velocity_map(vm);
            }
        }
        if let Some(pid) = m.pressure_map_id {
            if let Some(pm) = ReceiveMap::factory_pressure(pid) {
                pool.set_receive_pressure_map(pm);
            }
        }
    }

    if let Some(a) = plan.audio.as_ref() {
        if let Some(f) = a.bus_folddown.as_ref() {
            pool.set_bus_folddown(f.b, f.c, f.d);
        }
        if let Some(pairs) = a.channel_output_pairs.as_ref() {
            for (k, pair) in pairs {
                if let Ok(ch) = k.parse::<usize>() {
                    let mapped = match pair.as_str() {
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
        let patch_cfg = doc
            .compile(&mut pool.arena, |name| bundle.load_ram_wav(name))
            .expect("compile patch");
        let ch = part.channel as usize;
        let mute_mask = part
            .muted_layers
            .as_ref()
            .map(|v| v.iter().fold(0u32, |acc, &l| acc | (1u32 << l)))
            .unwrap_or(0);
        let layers = patch_cfg.live_layer_plan(0, mute_mask);
        pool.select_program(patch_cfg, ch);
        pool.set_channel_layer_plan(ch, layers, mute_mask);
        pool.set_channel_mix(ch, part.gain_db.unwrap_or(0.0), part.pan.unwrap_or(0.0));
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
    pool.render_stereo_dry(&mut left, &mut right, Some(&mut queue), 0);
    (left, right)
}

#[test]
fn wave4_tier_b_all_33_dry_golden_plans() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.join("../../..");
    let bundle_dir = repo_root.join("assets/bundle");
    let plans_dir = manifest_dir.join("fixtures/plans");

    let index: Value = serde_json::from_str(
        &fs::read_to_string(plans_dir.join("index.json")).expect("read index.json"),
    )
    .expect("parse index.json");

    let mut bundle = BundleIndex::load(&bundle_dir);
    let mut passed = 0usize;
    let mut failures = Vec::new();

    for entry in index["fixtures"].as_array().expect("fixtures") {
        let gate = entry["gate"].as_str().unwrap_or("");
        if gate != "dry" {
            continue;
        }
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

        let (got_l_f32, got_r_f32) = render_dry_plan(&mut bundle, &plan);
        // Match Swift StreamingStereoWAVWriter 16-bit PCM quantization before comparing against 16-bit expected.wav
        let quant = |v: &[f32]| -> Vec<f32> {
            v.iter().map(|&x| (((x.clamp(-1.0, 1.0) * 32767.0) as i16) as f32) / 32768.0).collect()
        };
        let got_l = quant(&got_l_f32);
        let got_r = quant(&got_r_f32);
        let cmp_l = check_audio_gate(&exp_l, &got_l, ParityGate::DryVoice);
        let cmp_r = check_audio_gate(&exp_r, &got_r, ParityGate::DryVoice);

        match (cmp_l, cmp_r) {
            (Ok(ml), Ok(mr)) => {
                passed += 1;
                eprintln!(
                    "PASS {id:36} L(snr={:6.2}dB max={:.2e}) R(snr={:6.2}dB max={:.2e})",
                    ml.snr_db, ml.max_abs_err, mr.snr_db, mr.max_abs_err
                );
            }
            (res_l, res_r) => {
                let msg = format!("FAIL {id:36} L={res_l:?} R={res_r:?}");
                eprintln!("{msg}");
                failures.push(msg);
            }
        }
    }

    eprintln!(
        "\nWave 4 Dry Parity Summary: {passed} passed, {} failed (total {})",
        failures.len(),
        passed + failures.len()
    );
    assert!(
        failures.is_empty(),
        "Wave 4 Dry Tier B parity failures ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
}
