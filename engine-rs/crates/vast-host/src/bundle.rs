//! `krz-bundle-v1` asset loader for native `vast-host` (banks, 8 MiB PCM ROM,
//! factory DigiTech effects, and collision-free bank-scoped RAM sample WAVs).

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use serde_json::{json, Map, Value};
use vast_core::effect_editor::FactoryEffectCatalog;
use vast_core::patch::PatchFile;

pub struct PatchSummary {
    pub id: String,
    pub name: String,
    pub bank_file: String,
    pub algorithm: i32,
    pub layer_count: usize,
    pub layer_meta: Vec<Value>,
}

pub struct BundleStore {
    pub bundle_dir: PathBuf,
    pub pcm_bytes: Vec<u8>,
    pub effects: FactoryEffectCatalog,
    pub bank_gz_by_name: HashMap<String, String>,
    pub bank_sample_maps: HashMap<String, HashMap<String, String>>,
    pub bank_cache: HashMap<String, HashMap<String, PatchFile>>,
    pub sample_wav_fallback: HashMap<String, PathBuf>,
    pub summaries: Vec<PatchSummary>,
    pub id_by_lower_id: HashMap<String, usize>,
    pub ids_by_name: HashMap<String, Vec<usize>>,
}

impl BundleStore {
    pub fn discover_bundle_dir(explicit: Option<&str>) -> Result<PathBuf, String> {
        if let Some(p) = explicit {
            let pb = PathBuf::from(p);
            if pb.join("manifest.json").exists() {
                return Ok(pb);
            }
            return Err(format!("Bundle manifest.json not found under {p}"));
        }
        if let Ok(env_p) = env::var("KRZ_BUNDLE_DIR") {
            let pb = PathBuf::from(&env_p);
            if pb.join("manifest.json").exists() {
                return Ok(pb);
            }
        }
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(cwd) = env::current_dir() {
            candidates.push(cwd.join("assets/bundle"));
            candidates.push(cwd.join("../assets/bundle"));
        }
        if let Ok(exe) = env::current_exe() {
            if let Some(p) = exe.parent() {
                // engine-rs/target/release/vast-host -> ../../../assets/bundle
                candidates.push(p.join("../../../assets/bundle"));
                candidates.push(p.join("../../../../assets/bundle"));
                candidates.push(p.join("assets/bundle"));
            }
        }
        for c in candidates {
            if c.join("manifest.json").exists() {
                return Ok(c.canonicalize().unwrap_or(c));
            }
        }
        Err("Could not locate assets/bundle/manifest.json (pass --bundle-dir or set KRZ_BUNDLE_DIR)".to_string())
    }

    pub fn load(bundle_dir: &Path, index_all_patches: bool) -> Result<Self, String> {
        let manifest_path = bundle_dir.join("manifest.json");
        let manifest: Value = serde_json::from_str(
            &fs::read_to_string(&manifest_path)
                .map_err(|e| format!("read {}: {e}", manifest_path.display()))?,
        )
        .map_err(|e| format!("parse manifest.json: {e}"))?;

        let pcm_file = manifest["pcmRom"]["file"]
            .as_str()
            .unwrap_or("k2000_pcm.bin");
        let pcm_bytes = fs::read(bundle_dir.join(pcm_file))
            .map_err(|e| format!("read {pcm_file}: {e}"))?;

        let fx_file = manifest["factoryEffects"]["file"]
            .as_str()
            .unwrap_or("factory-effects.json");
        let fx_text = fs::read_to_string(bundle_dir.join(fx_file))
            .map_err(|e| format!("read {fx_file}: {e}"))?;
        let effects = FactoryEffectCatalog::from_json_str(&fx_text)
            .map_err(|e| format!("parse {fx_file}: {e}"))?;

        let mut bank_gz_by_name = HashMap::new();
        let mut bank_sample_maps: HashMap<String, HashMap<String, String>> = HashMap::new();
        let mut bank_list: Vec<(String, String)> = Vec::new();
        for b in manifest["banks"]
            .as_array()
            .ok_or("manifest.json missing banks array")?
        {
            let bank_file = b["bankFile"].as_str().unwrap_or("").to_string();
            let gz_file = b["gzFile"].as_str().unwrap_or("").to_string();
            if bank_file.is_empty() || gz_file.is_empty() {
                continue;
            }
            let low = bank_file.to_lowercase();
            bank_gz_by_name.insert(low.clone(), gz_file.clone());
            if let Some(smap) = b.get("sampleMap").and_then(|v| v.as_object()) {
                let mut m = HashMap::new();
                for (k, v) in smap {
                    if let Some(rel) = v.as_str() {
                        m.insert(k.to_lowercase(), rel.to_string());
                    }
                }
                bank_sample_maps.insert(low, m);
            }
            bank_list.push((bank_file, gz_file));
        }

        let mut sample_wav_fallback = HashMap::new();
        fn walk_samples(dir: &Path, out: &mut HashMap<String, PathBuf>) {
            let Ok(rd) = fs::read_dir(dir) else { return };
            for entry in rd.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk_samples(&path, out);
                } else if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                    let low = fname.to_lowercase();
                    out.entry(low.clone()).or_insert_with(|| path.clone());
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
        walk_samples(&bundle_dir.join("samples"), &mut sample_wav_fallback);

        let mut store = Self {
            bundle_dir: bundle_dir.to_path_buf(),
            pcm_bytes,
            effects,
            bank_gz_by_name,
            bank_sample_maps,
            bank_cache: HashMap::new(),
            sample_wav_fallback,
            summaries: Vec::new(),
            id_by_lower_id: HashMap::new(),
            ids_by_name: HashMap::new(),
        };

        if index_all_patches {
            store.build_full_index(&bank_list)?;
        }
        Ok(store)
    }

    fn extract_layer_meta(layer: &Value) -> Value {
        let alg = layer
            .get("algorithm")
            .and_then(|a| a.get("number").or(Some(a)))
            .and_then(|n| n.as_i64())
            .unwrap_or(1) as i32;
        let mut slots = Map::new();
        let mut blocks = Map::new();
        if let Some(chain) = layer.get("dsp_chain").and_then(|v| v.as_array()) {
            for s in chain {
                let slot_name = s.get("slot").and_then(|v| v.as_str()).unwrap_or("");
                if !slot_name.is_empty() {
                    if let Some(fn_id) = s.get("function_id").and_then(|v| v.as_i64()) {
                        slots.insert(slot_name.to_string(), json!(fn_id));
                    }
                    if let Some(blks) = s.get("blocks").and_then(|v| v.as_array()) {
                        for (bi, blk) in blks.iter().enumerate() {
                            let key = if bi == 0 {
                                slot_name.to_string()
                            } else {
                                format!("{slot_name}_{bi}")
                            };
                            blocks.insert(key, blk.clone());
                        }
                    }
                }
            }
        }
        json!({
            "algorithm": alg,
            "slots": slots,
            "blocks": blocks,
            "reservedCCs": [],
        })
    }

    fn build_full_index(&mut self, bank_list: &[(String, String)]) -> Result<(), String> {
        for (bank_file, gz_rel) in bank_list {
            let gz_bytes = fs::read(self.bundle_dir.join(gz_rel))
                .map_err(|e| format!("read {gz_rel}: {e}"))?;
            let mut dec = GzDecoder::new(&gz_bytes[..]);
            let mut text = String::new();
            dec.read_to_string(&mut text)
                .map_err(|e| format!("gunzip {gz_rel}: {e}"))?;
            let raw_list: Vec<Value> =
                serde_json::from_str(&text).map_err(|e| format!("parse {gz_rel}: {e}"))?;
            for item in raw_list {
                let file = item["file"].as_str().unwrap_or(bank_file);
                let rec = item["record_id"].as_str().unwrap_or("");
                if rec.is_empty() {
                    continue;
                }
                let id = format!("{file}:{rec}");
                let name = item["name"].as_str().unwrap_or("").to_string();
                let layers_arr = item.get("layers").and_then(|v| v.as_array());
                let (layer_count, layer_meta, alg) = if let Some(arr) = layers_arr {
                    let meta: Vec<Value> = arr.iter().map(Self::extract_layer_meta).collect();
                    let alg0 = meta
                        .first()
                        .and_then(|m| m["algorithm"].as_i64())
                        .unwrap_or(1) as i32;
                    (arr.len(), meta, alg0)
                } else {
                    let m = Self::extract_layer_meta(&item);
                    let alg0 = m["algorithm"].as_i64().unwrap_or(1) as i32;
                    (1, vec![m], alg0)
                };
                let idx = self.summaries.len();
                self.id_by_lower_id.insert(id.to_lowercase(), idx);
                self.ids_by_name
                    .entry(name.clone())
                    .or_default()
                    .push(idx);
                self.summaries.push(PatchSummary {
                    id,
                    name,
                    bank_file: bank_file.clone(),
                    algorithm: alg,
                    layer_count,
                    layer_meta,
                });
            }
        }
        Ok(())
    }

    pub fn ensure_full_index(&mut self) -> Result<(), String> {
        if !self.summaries.is_empty() {
            return Ok(());
        }
        let manifest: Value = serde_json::from_str(
            &fs::read_to_string(self.bundle_dir.join("manifest.json"))
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let mut bank_list = Vec::new();
        if let Some(arr) = manifest["banks"].as_array() {
            for b in arr {
                if let (Some(bf), Some(gz)) = (b["bankFile"].as_str(), b["gzFile"].as_str()) {
                    bank_list.push((bf.to_string(), gz.to_string()));
                }
            }
        }
        self.build_full_index(&bank_list)
    }

    pub fn resolve_selector(&mut self, selector: &str) -> Result<String, String> {
        let low = selector.to_lowercase();
        if let Some((bank, _rec)) = low.split_once(':') {
            if self.bank_gz_by_name.contains_key(bank) {
                return Ok(selector.to_string());
            }
        }
        self.ensure_full_index()?;
        if let Some(&idx) = self.id_by_lower_id.get(&low) {
            return Ok(self.summaries[idx].id.clone());
        }
        if let Some(matches) = self.ids_by_name.get(selector) {
            if matches.len() == 1 {
                return Ok(self.summaries[matches[0]].id.clone());
            }
            return Err(format!(
                "Ambiguous patch selector '{selector}' ({} matches)",
                matches.len()
            ));
        }
        // Case-insensitive name fallback if unique
        let ci: Vec<usize> = self
            .summaries
            .iter()
            .enumerate()
            .filter(|(_, s)| s.name.eq_ignore_ascii_case(selector))
            .map(|(i, _)| i)
            .collect();
        if ci.len() == 1 {
            return Ok(self.summaries[ci[0]].id.clone());
        }
        Err(format!("Expected a unique patch selector: {selector}"))
    }

    pub fn load_patch(&mut self, selector: &str) -> Result<(String, PatchFile), String> {
        let resolved_id = self.resolve_selector(selector)?;
        let key = resolved_id.to_lowercase();
        let (bank_part, _rec_part) = key
            .split_once(':')
            .ok_or_else(|| format!("Invalid patch id {resolved_id}"))?;
        let gz_rel = self
            .bank_gz_by_name
            .get(bank_part)
            .ok_or_else(|| format!("Unknown bank {bank_part} for {resolved_id}"))?
            .clone();
        if !self.bank_cache.contains_key(&gz_rel) {
            let gz_bytes = fs::read(self.bundle_dir.join(&gz_rel))
                .map_err(|e| format!("read {gz_rel}: {e}"))?;
            let mut dec = GzDecoder::new(&gz_bytes[..]);
            let mut text = String::new();
            dec.read_to_string(&mut text)
                .map_err(|e| format!("gunzip {gz_rel}: {e}"))?;
            let raw_list: Vec<Value> =
                serde_json::from_str(&text).map_err(|e| format!("parse {gz_rel}: {e}"))?;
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
        let pf = self.bank_cache[&gz_rel]
            .get(&key)
            .cloned()
            .ok_or_else(|| format!("Patch {resolved_id} not found in {gz_rel}"))?;
        Ok((resolved_id, pf))
    }

    pub fn load_ram_wav_for_bank(&self, bank_key: &str, sample_name: &str) -> Option<Vec<u8>> {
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
        let path = self.sample_wav_fallback.get(&base)?;
        fs::read(path).ok()
    }

    pub fn patches_catalog_json(&self) -> Vec<Value> {
        self.summaries
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "bank": s.bank_file,
                    "algorithm": s.algorithm,
                    "layers": s.layer_count,
                    "layerMeta": s.layer_meta,
                })
            })
            .collect()
    }

    pub fn factory_effects_catalog_json(&self) -> Vec<Value> {
        self.effects
            .presets
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "configurationId": p.configuration_id,
                    "parameterWords": p.parameter_words,
                })
            })
            .collect()
    }
}
