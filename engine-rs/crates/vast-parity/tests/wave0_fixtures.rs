use krz_format::bundle::KrzBundleManifest;
use std::fs;
use std::path::PathBuf;
use vast_core::plan::VastPlan;
use vast_parity::{bytes_sha256, check_audio_gate, read_wav_f32, ParityGate};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn validates_krz_bundle_v1_manifest_and_pcm_rom_sha256() {
    let bundle_dir = repo_root().join("assets/bundle");
    let manifest_text = fs::read_to_string(bundle_dir.join("manifest.json")).unwrap();
    let manifest: KrzBundleManifest = serde_json::from_str(&manifest_text).unwrap();
    assert_eq!(manifest.format, "krz-bundle-v1");
    assert_eq!(manifest.summary.total_patches, 2377);
    assert_eq!(manifest.summary.bank_count, 260);
    assert_eq!(manifest.pcm_rom.bytes, krz_format::K2000_PCM_ROM_BYTES);

    let rom_bytes = fs::read(bundle_dir.join(&manifest.pcm_rom.file)).unwrap();
    assert_eq!(rom_bytes.len(), manifest.pcm_rom.bytes);
    assert_eq!(bytes_sha256(&rom_bytes), manifest.pcm_rom.sha256);
}

#[test]
fn validates_all_tier_b_golden_plans_and_reference_wavs() {
    let plans_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/plans");
    let index_text = fs::read_to_string(plans_dir.join("index.json")).unwrap();
    let index: serde_json::Value = serde_json::from_str(&index_text).unwrap();
    let fixtures = index["fixtures"].as_array().unwrap();
    assert!(fixtures.len() >= 40, "expected >= 40 Tier B fixtures, got {}", fixtures.len());

    for entry in fixtures {
        let id = entry["id"].as_str().unwrap();
        let case_dir = plans_dir.join(id);

        // 1. VastPlan parses & validates 100% cleanly in vast-core
        let plan_text = fs::read_to_string(case_dir.join("plan.json")).unwrap();
        let plan: VastPlan = serde_json::from_str(&plan_text)
            .unwrap_or_else(|e| panic!("failed parsing plan.json for {id}: {e}"));
        plan.validate()
            .unwrap_or_else(|e| panic!("failed validating plan.json for {id}: {e}"));

        // 2. Reference WAV decodes cleanly with zero NaNs/Infs and self-checks against gate
        let wav_bytes = fs::read(case_dir.join("expected.wav")).unwrap();
        let (sr, ch, samples) = read_wav_f32(&wav_bytes)
            .unwrap_or_else(|e| panic!("failed decoding WAV for {id}: {e}"));
        assert_eq!(sr, 44_100, "sample rate mismatch on {id}");
        assert_eq!(ch, 2, "stereo channel mismatch on {id}");
        assert!(!samples.is_empty(), "empty WAV on {id}");

        let gate = if entry["gate"].as_str() == Some("wet") {
            ParityGate::WetDigiTech
        } else {
            ParityGate::DryVoice
        };
        check_audio_gate(&samples, &samples, gate)
            .unwrap_or_else(|e| panic!("self-check failed on {id}: {e}"));
    }
}
