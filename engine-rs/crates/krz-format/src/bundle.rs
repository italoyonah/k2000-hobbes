//! Compiled `krz-bundle-v1` asset manifest matching `PatchLoader.swift` 1:1
//! for both native filesystem hosts and browser IndexedDB / lazy-bank loaders.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KrzBundleManifest {
    pub format: String,
    pub pcm_rom: PcmRomDescriptor,
    pub factory_effects: FactoryEffectsDescriptor,
    pub summary: BundleSummary,
    pub banks: Vec<BankEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PcmRomDescriptor {
    pub file: String,
    pub bytes: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FactoryEffectsDescriptor {
    pub file: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundleSummary {
    pub bank_count: usize,
    pub total_patches: usize,
    pub rom_only_patches: usize,
    pub synth_only_patches: usize,
    pub ram_sample_patches: usize,
    pub total_patch_gz_bytes: usize,
    pub ram_sample_wav_count: usize,
    pub ram_sample_wav_bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankEntry {
    pub bank_file: String,
    pub patch_count: usize,
    pub gz_file: String,
    pub gz_bytes: usize,
    pub ram_sample_count: usize,
}
