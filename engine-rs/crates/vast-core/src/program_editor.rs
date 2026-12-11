//! Live program document model and validated section editor (`ProgramEditor.swift`).

use serde_json::{Map, Value};

use crate::algorithm::resolved_vast_algorithm;
use crate::control_sources::{
    control_source_name, fun_op_name_to_byte, lfo_shape_to_raw, resolve_source_index, AsrJson,
    CommonJson, FunJson, GlobalModulatorsJson, LayerControlsJson, LfoJson, BLOCK_NAMES, ENV_TIMES,
    FB_INT, FUNCTION_NAMES, PRIMARY_SOURCE_NAMES,
};
use crate::patch::{
    configure_program, AlgorithmJson, DspBlockJson, DspSlotJson, EnvelopeControlJson,
    EnvelopeJson, EnvelopeRateJson, EnvelopesJson, KeymapPitchJson, OutputJson, OutputWireJson,
    PatchConfig, PatchFile, ProgramEffectJson, SegmentJson,
};
use crate::sample_player::SampleArena;

pub const LOOP_TYPES: [i32; 7] = [0, 1, 2, 3, 5, 6, 7];
pub const PLAYBACK_MODES: [&str; 4] = ["normal", "reverse", "bidirect", "noise"];
pub const SLOTS: [&str; 4] = ["F1", "F2", "F3", "F4"];

#[derive(Debug, Clone)]
pub struct SlotSpec {
    pub page: usize,
    pub allowed: Vec<i32>,
}

impl SlotSpec {
    pub fn name(&self) -> String {
        format!("F{}", self.page)
    }
    pub fn span(&self) -> usize {
        let id = self.allowed[0] as usize;
        FB_INT[id].iter().filter(|&&b| b != 0).count().max(1)
    }
    pub fn default_id(&self) -> i32 {
        self.allowed
            .iter()
            .copied()
            .find(|&id| (60..=63).contains(&id))
            .unwrap_or(self.allowed[0])
    }
}

pub fn algorithm_layout(algorithm: i32) -> Vec<SlotSpec> {
    let pan: &[i32] = &[40];
    let amp: &[i32] = &[1];
    let sync_master: &[i32] = &[33];
    let sync_slave: &[i32] = &[34];
    let lowpass: &[i32] = &[69, 60];
    let shape_mod: &[i32] = &[68, 61];
    let triple: &[i32] = &[12, 13, 14, 50, 54, 55, 56, 62];
    let filter_or_eq: &[i32] = &[64, 2, 3, 4, 5, 8, 9, 51, 61];
    let filter_pair: &[i32] = &[64, 2, 3, 4, 5, 61];
    let dual_amp: &[i32] = &[38, 39];
    let process: &[i32] = &[70, 71, 76, 15, 16, 17, 18, 19, 20, 25, 26, 53, 60];
    let resonant: &[i32] = &[73, 74, 35, 36, 37, 52, 57, 60];
    let mix_amp: &[i32] = &[48, 49, 75];
    let process_or_sine: &[i32] = &[70, 71, 76, 15, 16, 17, 18, 19, 20, 23, 24, 25, 26, 53, 60];
    let osc_or_pwm: &[i32] = &[15, 16, 17, 18, 19, 20, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 60];
    let process_or_wrap: &[i32] = &[15, 16, 17, 18, 19, 20, 25, 26, 31, 60];
    let osc: &[i32] = &[15, 16, 17, 18, 19, 20, 23, 24, 25, 26, 27, 28, 29, 30, 31, 60];
    let shelf: &[i32] = &[10, 11, 61];
    let mod_osc: &[i32] = &[68, 72, 61];
    let mix_mod_osc: &[i32] = &[66, 67, 61];
    let mix: &[i32] = &[41, 42, 43, 44, 63];

    let menus: [&[&[i32]]; 31] = [
        &[triple, amp],                                // 1
        &[filter_or_eq, pan, amp],                     // 2
        &[filter_pair, dual_amp],                      // 3
        &[filter_or_eq, process, amp],                 // 4
        &[filter_or_eq, resonant, amp],                // 5
        &[filter_pair, process, mix_amp],              // 6
        &[filter_pair, process_or_sine, mix_amp],      // 7
        &[osc_or_pwm, process_or_wrap, process, amp],  // 8
        &[osc_or_pwm, process_or_wrap, resonant, amp], // 9
        &[osc_or_pwm, osc, process, mix_amp],          // 10
        &[osc_or_pwm, osc, process_or_sine, mix_amp],  // 11
        &[osc_or_pwm, osc_or_pwm, process, mix_amp],   // 12
        &[osc_or_pwm, process_or_wrap, pan, amp],      // 13
        &[osc, osc, dual_amp],                         // 14
        &[osc_or_pwm, osc, dual_amp],                  // 15
        &[osc, shelf, amp],                            // 16
        &[osc_or_pwm, mod_osc, amp],                   // 17
        &[osc, mix_mod_osc, amp],                      // 18
        &[lowpass, shape_mod, amp],                    // 19
        &[osc, mix, process, amp],                     // 20
        &[osc, mix, resonant, amp],                    // 21
        &[osc, mix, process_or_sine, mix_amp],         // 22
        &[osc, mix, process_or_sine, mix_amp],         // 23
        &[osc, mix, pan, amp],                         // 24
        &[osc, mix, dual_amp],                         // 25
        &[sync_master, sync_slave, pan, amp],          // 26
        &[sync_master, sync_slave, process_or_sine, amp], // 27
        &[sync_master, sync_slave, resonant, amp],     // 28
        &[sync_master, sync_slave, process_or_sine, mix_amp], // 29
        &[sync_master, sync_slave, process_or_sine, mix_amp], // 30
        &[sync_master, sync_slave, dual_amp],          // 31
    ];

    let idx = (algorithm.clamp(1, 31) - 1) as usize;
    let mut page = 1usize;
    menus[idx]
        .iter()
        .map(|allowed| {
            let spec = SlotSpec {
                page,
                allowed: allowed.to_vec(),
            };
            page += spec.span();
            spec
        })
        .collect()
}

pub fn encode_dsp_block_raw(block: &mut DspBlockJson, block_type: usize, function_id: i32) {
    let old = block.raw.clone();
    let mut bytes = match old.as_ref() {
        Some(v) if v.len() == 14 => v.clone(),
        _ => vec![0i32; 14],
    };
    let fields: [i32; 10] = [
        block.coarse,
        block.fine,
        block.kscale,
        block.vscale,
        resolve_source_index(block.control.as_deref()) as i32,
        block.range,
        resolve_source_index(block.depth_ctrl.as_deref()) as i32,
        block.min_depth.unwrap_or(0),
        block.max_depth.unwrap_or(0),
        resolve_source_index(block.source2.as_deref()) as i32,
    ];
    for (i, &val) in fields.iter().enumerate() {
        bytes[i] = val & 255;
    }
    bytes[10] = (bytes[10] & 252) | (block.pad.unwrap_or(0) & 3);
    if block_type == 7 {
        let fh = (block.fine_hz.unwrap_or(0.0) * 10.0).round().clamp(-128.0, 127.0) as i8;
        bytes[13] = (fh as u8) as i32;
    } else if old.is_none() && function_id == 64 {
        bytes[13] = 60;
    }
    block.raw = Some(bytes);
}

fn new_block(block_type: usize, function_id: i32) -> DspBlockJson {
    let coarse = match block_type {
        2 => 0,
        6 => 94,
        15 => 50,
        _ => 0,
    };
    let mut block = DspBlockJson {
        r#type: BLOCK_NAMES.get(block_type).copied().unwrap_or("Off").to_string(),
        coarse,
        fine: 0,
        fine_hz: if block_type == 7 { Some(0.0) } else { None },
        kscale: if block_type == 7 { 43 } else { 0 },
        vscale: 0,
        control: Some("Off".to_string()),
        range: 0,
        depth_ctrl: Some("Off".to_string()),
        min_depth: Some(0),
        max_depth: Some(0),
        source2: Some("Off".to_string()),
        pad: Some(0),
        raw: None,
    };
    encode_dsp_block_raw(&mut block, block_type, function_id);
    block
}

pub fn reconcile_dsp_chain(
    current: &[DspSlotJson],
    algorithm: i32,
    slot_override: Option<&str>,
    function_id_override: Option<i32>,
) -> Result<Vec<DspSlotJson>, String> {
    let layout = algorithm_layout(algorithm);
    if let Some(s) = slot_override {
        if !layout.iter().any(|sp| sp.name() == s) {
            return Err(format!("Unknown slot {s} for algorithm {algorithm}"));
        }
    }
    let mut out = Vec::with_capacity(layout.len());
    for spec in &layout {
        let label = spec.name();
        let existing = current.iter().find(|s| s.slot == label);
        let id = if slot_override == Some(label.as_str()) {
            let chosen = function_id_override.ok_or_else(|| "Missing function_id".to_string())?;
            if !spec.allowed.contains(&chosen) {
                return Err(format!("Function {chosen} not allowed in slot {label}"));
            }
            chosen
        } else if let Some(ex) = existing {
            if spec.allowed.contains(&ex.function_id) {
                ex.function_id
            } else {
                spec.default_id()
            }
        } else {
            spec.default_id()
        };
        let types: Vec<usize> = FB_INT[id as usize]
            .iter()
            .copied()
            .filter(|&b| b != 0)
            .collect();
        let mut blocks = Vec::with_capacity(types.len());
        for (bi, &bt) in types.iter().enumerate() {
            if let Some(ex) = existing {
                if ex.function_id == id {
                    if let Some(mut b) = ex.blocks.get(bi).cloned() {
                        b.r#type = BLOCK_NAMES.get(bt).copied().unwrap_or("Off").to_string();
                        if b.raw.as_ref().map(|r| r.len()) != Some(14) {
                            encode_dsp_block_raw(&mut b, bt, id);
                        }
                        blocks.push(b);
                        continue;
                    }
                }
            }
            blocks.push(new_block(bt, id));
        }
        out.push(DspSlotJson {
            slot: label,
            function: FUNCTION_NAMES
                .get(id as usize)
                .copied()
                .unwrap_or("")
                .to_string(),
            function_id: id,
            blocks,
        });
    }
    Ok(out)
}

fn default_lfo(name: &str) -> LfoJson {
    LfoJson {
        name: name.to_string(),
        shape: "None".to_string(),
        rate_ctrl: None,
        min_rate: 0,
        max_rate: 0,
        phase: 0,
        active: false,
    }
}

fn default_asr(name: &str) -> AsrJson {
    AsrJson {
        name: name.to_string(),
        trigger: None,
        mode: "Normal".to_string(),
        delay_rate: 0,
        delay_s: 0.0,
        attack_rate: 0,
        attack_s: 0.0,
        release_rate: 0,
        release_s: 0.0,
        active: false,
    }
}

fn default_fun(name: &str) -> FunJson {
    FunJson {
        name: name.to_string(),
        operation: "None".to_string(),
        arg_a: "Off".to_string(),
        arg_b: "Off".to_string(),
        active: false,
        arg_a_raw: Some(0),
        arg_b_raw: Some(0),
        operation_raw: Some(0),
    }
}

fn normalized_envelope(original: Option<&EnvelopeJson>, target: &str) -> EnvelopeJson {
    let mut env = original.cloned().unwrap_or(EnvelopeJson {
        name: target.to_string(),
        bipolar: target != "ampenv",
        r#loop: 0,
        segments: Vec::new(),
    });
    let names = ["atk1", "atk2", "atk3", "dec", "rel1", "rel2", "rel3"];
    let mut segs = Vec::with_capacity(7);
    for (idx, &name) in names.iter().enumerate() {
        if let Some(seg) = env.segments.get(idx) {
            segs.push(seg.clone());
        } else {
            let level = if target == "ampenv" && idx < 4 { 100 } else { 0 };
            segs.push(SegmentJson {
                name: name.to_string(),
                level,
                level_pct: level,
                rate: 0,
                time_s: 0.0,
            });
        }
    }
    env.segments = segs;
    env
}

struct EditFields {
    fields: Map<String, Value>,
}

impl EditFields {
    fn new(map: Map<String, Value>) -> Self {
        Self { fields: map }
    }
    fn finish(self) -> Result<(), String> {
        if let Some(k) = self.fields.keys().next() {
            return Err(format!("Unexpected edit field {k}"));
        }
        Ok(())
    }
    fn int(&mut self, key: &str, lo: i32, hi: i32) -> Result<Option<i32>, String> {
        let Some(v) = self.fields.remove(key) else {
            return Ok(None);
        };
        let n = v
            .as_i64()
            .or_else(|| {
                v.as_f64()
                    .and_then(|f| if f.fract() == 0.0 { Some(f as i64) } else { None })
            })
            .ok_or_else(|| format!("{key} must be an integer"))?;
        let i = n as i32;
        if i < lo || i > hi {
            return Err(format!("{key} must be in {lo}..={hi}"));
        }
        Ok(Some(i))
    }
    fn index(&mut self, key: &str, lo: i32, hi: i32) -> Result<i32, String> {
        self.int(key, lo, hi)?
            .ok_or_else(|| format!("Missing {key}"))
    }
    fn float(&mut self, key: &str, lo: f32, hi: f32) -> Result<Option<f32>, String> {
        let Some(v) = self.fields.remove(key) else {
            return Ok(None);
        };
        let f = v
            .as_f64()
            .ok_or_else(|| format!("{key} must be a number"))? as f32;
        if !f.is_finite() || f < lo || f > hi {
            return Err(format!("{key} must be in {lo}..={hi}"));
        }
        Ok(Some(f))
    }
    fn bool_val(&mut self, key: &str) -> Result<Option<bool>, String> {
        let Some(v) = self.fields.remove(key) else {
            return Ok(None);
        };
        v.as_bool()
            .map(Some)
            .ok_or_else(|| format!("{key} must be boolean"))
    }
    fn string(&mut self, key: &str, allowed: Option<&[&str]>) -> Result<Option<String>, String> {
        let Some(v) = self.fields.remove(key) else {
            return Ok(None);
        };
        let s = v
            .as_str()
            .ok_or_else(|| format!("{key} must be a string"))?
            .to_string();
        if let Some(list) = allowed {
            if !list.contains(&s.as_str()) {
                return Err(format!("Invalid {key}: {s}"));
            }
        }
        Ok(Some(s))
    }
    fn source(&mut self, key: &str) -> Result<Option<String>, String> {
        let Some(v) = self.fields.remove(key) else {
            return Ok(None);
        };
        if let Some(s) = v.as_str() {
            return Ok(Some(s.to_string()));
        }
        if let Some(i) = v.as_i64() {
            return Ok(Some(control_source_name(i as usize)));
        }
        Err(format!("Invalid source {key}"))
    }
    fn object(&mut self, key: &str) -> Result<Option<EditFields>, String> {
        let Some(v) = self.fields.remove(key) else {
            return Ok(None);
        };
        match v {
            Value::Object(m) => Ok(Some(EditFields::new(m))),
            _ => Err(format!("{key} must be an object")),
        }
    }
    fn rows(&mut self, key: &str) -> Result<Vec<EditFields>, String> {
        let Some(v) = self.fields.remove(key) else {
            return Ok(Vec::new());
        };
        match v {
            Value::Array(arr) => {
                let mut out = Vec::with_capacity(arr.len());
                for item in arr {
                    match item {
                        Value::Object(m) => out.push(EditFields::new(m)),
                        _ => return Err(format!("{key} entries must be objects")),
                    }
                }
                Ok(out)
            }
            _ => Err(format!("{key} must be an array")),
        }
    }
}

fn edited_time(
    f: &mut EditFields,
    seconds_key: &str,
    rate_key: &str,
) -> Result<Option<(f32, i32)>, String> {
    let value = f.float(seconds_key, 0.0, 60.0)?;
    let raw = f.int(rate_key, 0, 255)?;
    if let Some(r) = raw {
        if let Some(v) = value {
            if (v - ENV_TIMES[r as usize]).abs() > 1e-4 {
                return Err(format!("Conflicting {seconds_key} and {rate_key}"));
            }
        }
        return Ok(Some((ENV_TIMES[r as usize], r)));
    }
    if let Some(v) = value {
        let mut best_idx = 0usize;
        let mut best_diff = f32::INFINITY;
        for (idx, &t) in ENV_TIMES.iter().enumerate() {
            let d = (t - v).abs();
            if d < best_diff {
                best_diff = d;
                best_idx = idx;
            }
        }
        return Ok(Some((ENV_TIMES[best_idx], best_idx as i32)));
    }
    Ok(None)
}

fn edit_block(
    b: &mut DspBlockJson,
    f: &mut EditFields,
    block_type: usize,
    function_id: i32,
    pitch: bool,
) -> Result<(), String> {
    let preserve_source = |current: &Option<String>, offset: usize, raw: &Option<Vec<i32>>| -> Option<String> {
        if let Some(r) = raw.as_ref() {
            if r.len() == 14 {
                let raw_idx = r[offset] as usize;
                if raw_idx < PRIMARY_SOURCE_NAMES.len()
                    && resolve_source_index(current.as_deref()) != raw_idx
                {
                    return Some(control_source_name(raw_idx));
                }
            }
        }
        current.clone()
    };
    let c = f.source("control")?;
    b.control = c.or_else(|| preserve_source(&b.control, 4, &b.raw));
    let dc = f.source("depth_ctrl")?;
    b.depth_ctrl = dc.or_else(|| preserve_source(&b.depth_ctrl, 6, &b.raw));
    let s2 = f.source("source2")?;
    b.source2 = s2.or_else(|| preserve_source(&b.source2, 9, &b.raw));
    if let Some(n) = f.int("coarse", -128, 255)? {
        b.coarse = n & 255;
    }
    if let Some(n) = f.int("fine", -128, 255)? {
        b.fine = n & 255;
    }
    if let Some(n) = f.int("range", -128, 255)? {
        b.range = n & 255;
    }
    if let Some(n) = f.int("min_depth", -128, 255)? {
        b.min_depth = Some(n & 255);
    }
    if let Some(n) = f.int("max_depth", -128, 255)? {
        b.max_depth = Some(n & 255);
    }
    if let Some(n) = f.int("kscale", -128, 127)? {
        b.kscale = n;
    }
    if let Some(n) = f.int("vscale", -128, 127)? {
        b.vscale = n;
    }
    if block_type == 7 {
        if let Some(n) = f.float("fine_hz", -12.8, 12.7)? {
            b.fine_hz = Some((n * 10.0).round() / 10.0);
        }
    }
    if !pitch {
        if let Some(n) = f.int("pad", 0, 3)? {
            b.pad = Some(n);
        }
    }
    encode_dsp_block_raw(b, block_type, function_id);
    Ok(())
}

#[derive(Debug, Clone)]
pub struct ProgramDocument {
    pub source_catalog_id: String,
    pub name: String,
    pub common: CommonJson,
    pub global_modulators: GlobalModulatorsJson,
    pub effect: Option<ProgramEffectJson>,
    pub program_header_raw: Option<Vec<i32>>,
    pub layers: Vec<PatchFile>,
    pub is_dirty: bool,
}

impl ProgramDocument {
    pub fn from_patch_file(source_id: &str, source: &PatchFile) -> Result<Self, String> {
        let files: Vec<PatchFile> = if source.multi_layer == Some(true) {
            source.layers.clone().unwrap_or_default()
        } else {
            vec![source.clone()]
        };
        let first = files
            .first()
            .ok_or_else(|| "Invalid layer count".to_string())?;
        if files.len() > 32 {
            return Err("Invalid layer count".to_string());
        }
        let common = source
            .common
            .clone()
            .or_else(|| first.common.clone())
            .unwrap_or_default();
        let mut gm = source
            .global_modulators
            .clone()
            .or_else(|| first.global_modulators.clone())
            .unwrap_or_default();
        if gm.lfos.is_empty() {
            gm.lfos.push(default_lfo("lfo2"));
        }
        if gm.asrs.is_empty() {
            gm.asrs.push(default_asr("asr2"));
        }
        for name in ["fun2", "fun4"] {
            if !gm.fun_generators.iter().any(|f| f.name == name) {
                gm.fun_generators.push(default_fun(name));
            }
        }
        let layers = files
            .into_iter()
            .map(|mut file| {
                if let Some(mut envs) = file.envelopes.take() {
                    if let Some(e) = envs.ampenv.as_ref() {
                        envs.ampenv = Some(normalized_envelope(Some(e), "ampenv"));
                    }
                    if let Some(e) = envs.env2.as_ref() {
                        envs.env2 = Some(normalized_envelope(Some(e), "env2"));
                    }
                    if let Some(e) = envs.env3.as_ref() {
                        envs.env3 = Some(normalized_envelope(Some(e), "env3"));
                    }
                    file.envelopes = Some(envs);
                }
                file.common = None;
                file.global_modulators = None;
                file.effect = None;
                file.program_header_raw = None;
                file
            })
            .collect();

        Ok(Self {
            source_catalog_id: source_id.to_string(),
            name: source.name.clone(),
            common,
            global_modulators: gm,
            effect: source.effect.clone(),
            program_header_raw: source.program_header_raw.clone(),
            layers,
            is_dirty: false,
        })
    }

    pub fn compile<F>(&self, arena: &mut SampleArena, mut load_wav: F) -> Result<PatchConfig, String>
    where
        F: FnMut(&str) -> Option<Vec<u8>>,
    {
        if self.layers.is_empty() {
            return Err("Missing primary layer".to_string());
        }
        let mut root = PatchFile {
            name: self.name.clone(),
            multi_layer: Some(self.layers.len() > 1),
            common: Some(self.common.clone()),
            global_modulators: Some(self.global_modulators.clone()),
            effect: self.effect.clone(),
            program_header_raw: self.program_header_raw.clone(),
            ..Default::default()
        };
        if self.layers.len() == 1 {
            let mut single = self.layers[0].clone();
            single.name = self.name.clone();
            single.common = Some(self.common.clone());
            single.global_modulators = Some(self.global_modulators.clone());
            single.effect = self.effect.clone();
            single.program_header_raw = self.program_header_raw.clone();
            root = single;
        } else {
            root.layers = Some(self.layers.clone());
        }
        let mut cfg = configure_program(&root, arena, &mut load_wav).ok_or_else(|| "Cannot compile program".to_string())?;
        cfg.name = self.name.clone();
        cfg.catalog_id = self.source_catalog_id.clone();
        Ok(cfg)
    }

    pub fn apply_edit(
        &mut self,
        edit: &Map<String, Value>,
        lookup_factory_effect: Option<&dyn Fn(i32) -> Option<(String, i32, Vec<i32>)>>,
    ) -> Result<(), String> {
        let mut candidate = self.clone();
        let mut f = EditFields::new(edit.clone());
        let section = f
            .string("section", None)?
            .ok_or_else(|| "Missing edit section".to_string())?;
        let i = f.int("layerIndex", 0, 31)?.unwrap_or(0) as usize;
        if i >= candidate.layers.len() {
            return Err(format!("Unknown layer index {i}"));
        }

        match section.as_str() {
            "common" => {
                if let Some(name) = f.string("name", None)? {
                    let trimmed = name.trim();
                    if trimmed.is_empty() || trimmed.len() > 32 {
                        return Err("Program name must be 1..=32 characters".to_string());
                    }
                    candidate.name = trimmed.to_string();
                }
                candidate.edit_common(&mut f)?;
            }
            "effect" => candidate.edit_effect(&mut f, lookup_factory_effect)?,
            "layer" => candidate.edit_layer(&mut f, i)?,
            "keymap" => candidate.edit_keymap(&mut f, i)?,
            "algorithm" => {
                let number = f.int("algorithm", 1, 31)?;
                let algorithm = number
                    .or_else(|| candidate.layers[i].algorithm.as_ref().map(|a| a.number))
                    .unwrap_or(1);
                let slot = f.string("slot", Some(&SLOTS))?;
                let id = f.int("function_id", 1, (FB_INT.len() - 1) as i32)?;
                if number.is_none() && slot.is_none() {
                    return Err("Missing algorithm or slot".to_string());
                }
                let chain = candidate.layers[i].dsp_chain.clone().unwrap_or_default();
                candidate.layers[i].dsp_chain =
                    Some(reconcile_dsp_chain(&chain, algorithm, slot.as_deref(), id)?);
                if candidate.layers[i]
                    .algorithm
                    .as_ref()
                    .map(|a| a.number)
                    != Some(algorithm)
                {
                    candidate.layers[i].algorithm = Some(AlgorithmJson {
                        number: algorithm,
                        routing: resolved_vast_algorithm(algorithm).routing.to_string(),
                    });
                }
                candidate.layers[i].calvin_raw = None;
            }
            "pitch" => {
                let mut b = candidate.layers[i]
                    .pitch
                    .clone()
                    .unwrap_or_else(|| new_block(7, 0));
                edit_block(&mut b, &mut f, 7, 0, true)?;
                candidate.layers[i].pitch = Some(b);
                candidate.layers[i].calvin_raw = None;
            }
            "dspBlock" => {
                let slot = f
                    .string("slot", Some(&SLOTS))?
                    .ok_or_else(|| "Missing slot".to_string())?;
                let bi = f.index("blockIndex", 0, 2)? as usize;
                let chain = candidate.layers[i]
                    .dsp_chain
                    .as_mut()
                    .ok_or_else(|| "Unknown DSP block".to_string())?;
                let s = chain
                    .iter_mut()
                    .find(|s| s.slot == slot)
                    .ok_or_else(|| "Unknown DSP block".to_string())?;
                let id = s.function_id;
                if bi >= s.blocks.len() || (id as usize) >= FB_INT.len() {
                    return Err("Unknown DSP block".to_string());
                }
                edit_block(&mut s.blocks[bi], &mut f, FB_INT[id as usize][bi], id, false)?;
            }
            "envelope" => candidate.edit_envelope(&mut f, i)?,
            "envelopeControl" => candidate.edit_envelope_control(&mut f, i)?,
            "lfo" | "asr" | "fun" => candidate.edit_modulator(&section, &mut f, i)?,
            "output" => candidate.edit_output(&mut f, i)?,
            _ => return Err(format!("Unknown edit section {section}")),
        }

        f.finish()?;
        candidate.is_dirty = true;
        *self = candidate;
        Ok(())
    }

    fn edit_common(&mut self, f: &mut EditFields) -> Result<(), String> {
        if let Some(v) = f.bool_val("mono")? {
            self.common.mono = v;
        }
        if let Some(v) = f.bool_val("legato")? {
            self.common.legato = v;
        }
        if let Some(v) = f.bool_val("globals")? {
            self.common.globals = v;
        }
        if let Some(v) = f.bool_val("portamento")? {
            self.common.portamento = v;
        }
        if let Some(v) = f.bool_val("attack_portamento")? {
            self.common.attack_portamento = v;
        }
        if let Some(v) = f.float("bend_range_cents", -7200.0, 7200.0)? {
            self.common.bend_range_cents = v;
        }
        if let Some(v) = f.float("portamento_keys_per_second", 1.0, 3000.0)? {
            self.common.portamento_keys_per_second = v;
        }
        self.common.raw = None;
        Ok(())
    }

    fn edit_effect(
        &mut self,
        f: &mut EditFields,
        lookup_factory_effect: Option<&dyn Fn(i32) -> Option<(String, i32, Vec<i32>)>>,
    ) -> Result<(), String> {
        let mut fx = self.effect.clone().unwrap_or_default();
        if let Some(id) = f.int("preset_id", 0, 999)? {
            if id == 0 {
                fx.preset_id = 0;
                fx.preset_name = Some("Off".to_string());
                fx.configuration_id = Some(0);
                fx.configuration = None;
                fx.parameter_words = Some(Vec::new());
                fx.preset_byte = None;
                fx.wet_dry_percent = 0;
                fx.source = Some("none".to_string());
            } else if let Some(lookup) = lookup_factory_effect {
                let (name, cfg_id, words) = lookup(id)
                    .ok_or_else(|| format!("Unknown factory preset {id}"))?;
                if fx.preset_id != id || self.effect.is_none() {
                    fx.preset_id = id;
                    fx.preset_name = Some(name);
                    fx.configuration_id = Some(cfg_id);
                    fx.configuration = None;
                    fx.parameter_words = Some(words);
                    fx.preset_byte = None;
                    fx.source = Some("factory".to_string());
                }
            } else {
                fx.preset_id = id;
            }
        }
        let mut wet_source = fx
            .controls
            .as_ref()
            .and_then(|c| c.pointer("/wet_dry/source"))
            .and_then(|v| v.as_str())
            .unwrap_or("Off")
            .to_string();
        let mut wet_depth = fx
            .controls
            .as_ref()
            .and_then(|c| c.pointer("/wet_dry/depth"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        let mut rt: [(i32, String, i32, i32); 2] = [
            (0, "Off".to_string(), 0, 0),
            (0, "Off".to_string(), 0, 0),
        ];
        if let Some(arr) = fx.controls.as_ref().and_then(|c| c.get("realtime")).and_then(|v| v.as_array()) {
            for (k, item) in arr.iter().take(2).enumerate() {
                rt[k] = (
                    item.get("adjust").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                    item.get("source").and_then(|v| v.as_str()).unwrap_or("Off").to_string(),
                    item.get("depth").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                    item.get("parameter_raw").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                );
            }
        }
        if let Some(v) = f.int("wet_dry_percent", 0, 100)? {
            fx.wet_dry_percent = v;
        }
        if let Some(v) = f.source("wet_source")? {
            wet_source = v;
        }
        if let Some(v) = f.int("wet_depth", -100, 100)? {
            wet_depth = v;
        }
        for mut row in f.rows("realtime")? {
            let idx = row.index("index", 0, 1)? as usize;
            if let Some(v) = row.int("adjust", -128, 127)? {
                rt[idx].0 = v;
            }
            if let Some(v) = row.source("source")? {
                rt[idx].1 = v;
            }
            if let Some(v) = row.int("depth", -128, 127)? {
                rt[idx].2 = v;
            }
            if let Some(v) = row.int("parameter_raw", 0, 127)? {
                rt[idx].3 = v;
            }
            row.finish()?;
        }
        fx.controls = Some(serde_json::json!({
            "wet_dry": { "source": wet_source, "depth": wet_depth },
            "realtime": [
                { "adjust": rt[0].0, "source": rt[0].1, "depth": rt[0].2, "parameter_raw": rt[0].3 },
                { "adjust": rt[1].0, "source": rt[1].1, "depth": rt[1].2, "parameter_raw": rt[1].3 }
            ],
            "raw": []
        }));
        fx.realtime_raw = None;
        self.effect = Some(fx);
        self.program_header_raw = None;
        Ok(())
    }

    fn edit_keymap(&mut self, f: &mut EditFields, i: usize) -> Result<(), String> {
        let file = &mut self.layers[i];
        let _ = f.string("keymap_id", None)?;
        if let Some(v) = f.int("transpose", -128, 127)? {
            file.transpose = Some(v);
        }
        if let Some(v) = f.int("timbre_shift", -128, 127)? {
            file.timbre_shift = Some(v);
        }
        if let Some(v) = f.string("playback_mode", Some(&PLAYBACK_MODES))? {
            file.playback_mode = Some(v);
        }
        if let Some(v) = f.source("alt_switch")? {
            file.alt_switch = Some(v);
        }
        if let Some(v) = f.string("alternate_method", Some(&["switched", "switch", "continuous"]))? {
            file.alternate_method = Some(v);
        }
        if let Some(v) = f.int("sample_skipping", 0, 3)? {
            file.sample_skipping = Some(v);
        }
        if let Some(mut p) = f.object("keymap_pitch")? {
            let mut k = file.keymap_pitch.clone().unwrap_or(KeymapPitchJson {
                kscale: 43,
                fine: Some(0),
                vscale: 0,
                control: None,
                range: 0,
            });
            if let Some(v) = p.int("kscale", -128, 127)? {
                k.kscale = v;
            }
            if let Some(v) = p.int("fine", -128, 127)? {
                k.fine = Some(v);
            }
            if let Some(v) = p.int("vscale", -128, 127)? {
                k.vscale = v;
            }
            if let Some(v) = p.source("control")? {
                k.control = Some(v);
            }
            if let Some(v) = p.int("range", -128, 255)? {
                k.range = v & 255;
            }
            p.finish()?;
            file.keymap_pitch = Some(k);
        }
        file.calvin_raw = None;
        Ok(())
    }

    fn edit_layer(&mut self, f: &mut EditFields, i: usize) -> Result<(), String> {
        let action = f
            .string("action", Some(&["update", "add", "duplicate", "delete"]))?
            .unwrap_or_else(|| "update".to_string());
        if action == "delete" {
            if self.layers.len() <= 1 {
                return Err("Cannot delete the last layer".to_string());
            }
            self.layers.remove(i);
            return Ok(());
        }
        let mut idx = i;
        if action == "duplicate" || action == "add" {
            if self.layers.len() >= 32 {
                return Err("Program already has 32 layers".to_string());
            }
            let mut layer = self.layers[i].clone();
            if action == "add" {
                let mut file = PatchFile {
                    name: "New Layer".to_string(),
                    algorithm: Some(AlgorithmJson {
                        number: 1,
                        routing: resolved_vast_algorithm(1).routing.to_string(),
                    }),
                    dsp_chain: Some(reconcile_dsp_chain(&[], 1, None, None)?),
                    envelopes: Some(EnvelopesJson {
                        ampenv: Some(normalized_envelope(None, "ampenv")),
                        env2: None,
                        env3: None,
                    }),
                    keymap_name: layer.keymap_name.clone(),
                    sample_zones: layer.sample_zones.clone(),
                    keymap_lookup: layer.keymap_lookup,
                    stereo: layer.stereo,
                    stereo_sample_zones: layer.stereo_sample_zones.clone(),
                    stereo_keymap_lookup: layer.stereo_keymap_lookup,
                    keymap_pitch: layer.keymap_pitch.clone(),
                    ..Default::default()
                };
                file.calvin_raw = None;
                layer = file;
            }
            idx = i + 1;
            self.layers.insert(idx, layer);
        }
        let file = &mut self.layers[idx];
        if let Some(v) = f.int("lo_key", 0, 127)? {
            file.lo_key = Some(v);
        }
        if let Some(v) = f.int("hi_key", 0, 127)? {
            file.hi_key = Some(v);
        }
        if let Some(v) = f.int("lo_vel", 0, 7)? {
            file.lo_vel = Some(v);
        }
        if let Some(v) = f.int("hi_vel", 0, 7)? {
            file.hi_vel = Some(v);
        }
        if file.lo_key.unwrap_or(0) > file.hi_key.unwrap_or(127)
            || file.lo_vel.unwrap_or(0) > file.hi_vel.unwrap_or(7)
        {
            return Err("Invalid layer key/velocity bounds".to_string());
        }
        if let Some(mut c) = f.object("layer_controls")? {
            let mut controls = file
                .layer_controls
                .clone()
                .unwrap_or_else(LayerControlsJson::default);
            if let Some(v) = c.bool_val("ignore_release")? {
                controls.ignore_release = v;
            }
            if let Some(v) = c.bool_val("hold_attack")? {
                controls.hold_attack = v;
            }
            if let Some(v) = c.bool_val("hold_sustain")? {
                controls.hold_sustain = v;
            }
            if let Some(v) = c.bool_val("sostenuto")? {
                controls.sostenuto = v;
            }
            if let Some(v) = c.bool_val("freeze")? {
                controls.freeze = v;
            }
            if let Some(v) = c.bool_val("reverse_trigger")? {
                controls.reverse_trigger = v;
            }
            if let Some(v) = c.int("sustain_mode", 0, 66)? {
                if ![0, 2, 64, 66].contains(&v) {
                    return Err("Invalid sustain mode".to_string());
                }
                controls.sustain_mode = v;
            }
            if let Some(v) = c.int("pitch_bend_mode", 0, 3)? {
                controls.pitch_bend_mode = v;
            }
            if let Some(v) = c.source("enable_control")? {
                controls.enable_control = v;
            }
            if let Some(v) = c.bool_val("enable_reversed")? {
                controls.enable_reversed = v;
            }
            if let Some(v) = c.int("enable_min", -128, 127)? {
                controls.enable_min = v;
            }
            if let Some(v) = c.int("enable_max", -128, 127)? {
                controls.enable_max = v;
            }
            if let Some(v) = c.source("crossfade_control")? {
                controls.crossfade_control = v;
            }
            if let Some(v) = c.bool_val("crossfade_reversed")? {
                controls.crossfade_reversed = v;
            }
            if let Some(v) = c.source("delay_control")? {
                controls.delay_control = v;
            }
            if let Some(v) = c.float("delay_min_seconds", 0.0, 25.0)? {
                controls.delay_min_seconds = v;
            }
            if let Some(v) = c.float("delay_max_seconds", 0.0, 25.0)? {
                controls.delay_max_seconds = v;
            }
            c.finish()?;
            controls.raw = None;
            file.layer_controls = Some(controls);
        }
        Ok(())
    }

    fn edit_envelope(&mut self, f: &mut EditFields, i: usize) -> Result<(), String> {
        let target = f
            .string("target", Some(&["ampenv", "env2", "env3"]))?
            .ok_or_else(|| "Missing envelope target".to_string())?;
        let mut envs = self.layers[i].envelopes.clone().unwrap_or_default();
        let existing = match target.as_str() {
            "ampenv" => envs.ampenv.as_ref(),
            "env2" => envs.env2.as_ref(),
            _ => envs.env3.as_ref(),
        };
        let mut env = normalized_envelope(existing, &target);
        if let Some(v) = f.bool_val("bipolar")? {
            env.bipolar = v;
        }
        if let Some(t) = f.int("loop_type", 0, 7)? {
            if !LOOP_TYPES.contains(&t) {
                return Err("Invalid envelope loop type".to_string());
            }
            env.r#loop = (env.r#loop & 248) | t;
        }
        if let Some(count) = f.int("num_loops", 0, 31)? {
            env.r#loop = (env.r#loop & 7) | (count << 3);
        }
        let lo_lvl = if target == "ampenv" { 0 } else { -100 };
        for mut row in f.rows("segments")? {
            let j = row.index("index", 0, 6)? as usize;
            if let Some(v) = row.int("level", lo_lvl, 100)? {
                env.segments[j].level = v;
                env.segments[j].level_pct = v;
            }
            if let Some((secs, rate)) = edited_time(&mut row, "time_s", "rate")? {
                env.segments[j].time_s = secs;
                env.segments[j].rate = rate;
            }
            row.finish()?;
        }
        match target.as_str() {
            "ampenv" => envs.ampenv = Some(env),
            "env2" => envs.env2 = Some(env),
            _ => envs.env3 = Some(env),
        }
        self.layers[i].envelopes = Some(envs);
        Ok(())
    }

    fn edit_envelope_control(&mut self, f: &mut EditFields, i: usize) -> Result<(), String> {
        let mut ctl = self.layers[i]
            .envelope_control
            .clone()
            .unwrap_or(EnvelopeControlJson {
                mode: "User".to_string(),
                attack: EnvelopeRateJson::default(),
                decay: EnvelopeRateJson::default(),
                release: EnvelopeRateJson::default(),
                raw: None,
            });
        if let Some(v) = f.string("mode", Some(&["Natural", "User"]))? {
            ctl.mode = v;
        }
        let edit_rate = |key: &str, mut r: EnvelopeRateJson, f: &mut EditFields| -> Result<EnvelopeRateJson, String> {
            if let Some(mut row) = f.object(key)? {
                if let Some(v) = row.float("adjust", 0.018, 50.0)? {
                    r.adjust = v;
                }
                if let Some(v) = row.float("key_tracking", 0.018, 50.0)? {
                    r.key_tracking = v;
                }
                if let Some(v) = row.float("velocity_tracking", 0.018, 50.0)? {
                    r.velocity_tracking = v;
                }
                if let Some(v) = row.float("depth", 0.018, 50.0)? {
                    r.depth = v;
                }
                if let Some(v) = row.source("control")? {
                    r.control = v;
                }
                row.finish()?;
            }
            Ok(r)
        };
        ctl.attack = edit_rate("attack", ctl.attack, f)?;
        ctl.decay = edit_rate("decay", ctl.decay, f)?;
        ctl.release = edit_rate("release", ctl.release, f)?;
        ctl.raw = None;
        self.layers[i].envelope_control = Some(ctl);
        Ok(())
    }

    fn edit_modulator(&mut self, section: &str, f: &mut EditFields, layer: usize) -> Result<(), String> {
        let global = f.bool_val("global")?.unwrap_or(false);
        let max_i = if section == "fun" { 3 } else { 1 };
        let idx = f.index("index", 0, max_i)? as usize;
        if global && idx != 1 && idx != 3 {
            return Err(format!("Unavailable global {section} index"));
        }
        if global {
            self.common.globals = true;
            self.common.raw = None;
        }
        let name = format!("{section}{}", idx + 1);
        match section {
            "lfo" => {
                let list = if global {
                    &mut self.global_modulators.lfos
                } else {
                    self.layers[layer].lfos.get_or_insert_with(Vec::new)
                };
                let pos = list.iter().position(|x| x.name == name).unwrap_or_else(|| {
                    list.push(default_lfo(&name));
                    list.len() - 1
                });
                let lfo = &mut list[pos];
                if let Some(v) = f.bool_val("active")? {
                    lfo.active = v;
                }
                if let Some(v) = f.string("shape", None)? {
                    let _ = lfo_shape_to_raw(&v);
                    lfo.shape = v;
                }
                if let Some(v) = f.source("rate_ctrl")? {
                    lfo.rate_ctrl = Some(v);
                }
                if let Some(v) = f.int("min_rate", 0, 255)? {
                    lfo.min_rate = v;
                }
                if let Some(v) = f.int("max_rate", 0, 255)? {
                    lfo.max_rate = v;
                }
                if let Some(v) = f.int("phase", 0, 3)? {
                    lfo.phase = v;
                }
            }
            "asr" => {
                let list = if global {
                    &mut self.global_modulators.asrs
                } else {
                    self.layers[layer].asrs.get_or_insert_with(Vec::new)
                };
                let pos = list.iter().position(|x| x.name == name).unwrap_or_else(|| {
                    list.push(default_asr(&name));
                    list.len() - 1
                });
                let asr = &mut list[pos];
                if let Some(v) = f.bool_val("active")? {
                    asr.active = v;
                }
                if let Some(v) = f.source("trigger")? {
                    asr.trigger = Some(v);
                }
                if let Some(v) = f.string("mode", Some(&["Normal", "Hold", "Repeat"]))? {
                    asr.mode = v;
                }
                if let Some((s, r)) = edited_time(f, "delay_s", "delay_rate")? {
                    asr.delay_s = s;
                    asr.delay_rate = r;
                }
                if let Some((s, r)) = edited_time(f, "attack_s", "attack_rate")? {
                    asr.attack_s = s;
                    asr.attack_rate = r;
                }
                if let Some((s, r)) = edited_time(f, "release_s", "release_rate")? {
                    asr.release_s = s;
                    asr.release_rate = r;
                }
            }
            _ => {
                let list = if global {
                    &mut self.global_modulators.fun_generators
                } else {
                    self.layers[layer]
                        .fun_generators
                        .get_or_insert_with(Vec::new)
                };
                let pos = list.iter().position(|x| x.name == name).unwrap_or_else(|| {
                    list.push(default_fun(&name));
                    list.len() - 1
                });
                let fun = &mut list[pos];
                let op = f.string("operation", None)?;
                if let Some(ref op_name) = op {
                    fun.operation = op_name.clone();
                }
                fun.operation_raw = Some(fun_op_name_to_byte(&fun.operation).unwrap_or(0));
                if let Some(a) = f.source("arg_a")? {
                    fun.arg_a = a;
                }
                if let Some(b) = f.source("arg_b")? {
                    fun.arg_b = b;
                }
                fun.arg_a_raw = Some(resolve_source_index(Some(&fun.arg_a)) as i32);
                fun.arg_b_raw = Some(resolve_source_index(Some(&fun.arg_b)) as i32);
                let active = f.bool_val("active")?.unwrap_or(op.is_some() || fun.active);
                fun.active = active && fun.operation != "None";
            }
        }
        Ok(())
    }

    fn edit_output(&mut self, f: &mut EditFields, i: usize) -> Result<(), String> {
        let mut output = self.layers[i].output.clone().unwrap_or(OutputJson {
            lower: OutputWireJson::default(),
            upper: OutputWireJson::default(),
        });
        let edit_wire = |key: &str, w: &mut OutputWireJson, f: &mut EditFields| -> Result<(), String> {
            if let Some(mut row) = f.object(key)? {
                if let Some(v) = row.int("pair", 0, 3)? {
                    w.pair = v;
                }
                if let Some(v) = row.int("gain_db", -12, 30)? {
                    if v % 6 != 0 {
                        return Err("Output gain requires 6 dB steps".to_string());
                    }
                    w.gain_db = v as f32;
                }
                if let Some(v) = row.int("pan", -7, 7)? {
                    w.pan = v;
                }
                if let Some(v) = row.int("pan2", -7, 7)? {
                    w.pan2 = v;
                }
                if let Some(v) = row.string("mode", Some(&["Fixed", "+MIDI", "Auto", "Reverse"]))? {
                    w.mode = v;
                }
                row.finish()?;
            }
            Ok(())
        };
        edit_wire("lower", &mut output.lower, f)?;
        edit_wire("upper", &mut output.upper, f)?;
        self.layers[i].output = Some(output);
        Ok(())
    }
}

pub fn vast_schema_json() -> Value {
    use std::collections::BTreeSet;
    let algorithms: Vec<Value> = (1..=31)
        .map(|n| {
            let def = resolved_vast_algorithm(n);
            let slots: Vec<Value> = algorithm_layout(n)
                .into_iter()
                .map(|s| {
                    serde_json::json!({
                        "slot": s.name(),
                        "span": s.span(),
                        "allowedFunctions": s.allowed,
                        "defaultFunction": s.default_id(),
                    })
                })
                .collect();
            serde_json::json!({
                "number": n,
                "routing": def.routing,
                "stereo": def.stereo,
                "slots": slots,
            })
        })
        .collect();

    let mut fn_ids: BTreeSet<i32> = BTreeSet::new();
    for alg in 1..=31 {
        for slot in algorithm_layout(alg) {
            for id in slot.allowed {
                fn_ids.insert(id);
            }
        }
    }
    let dsp_functions: Vec<Value> = fn_ids
        .into_iter()
        .map(|id| {
            let bts: Vec<usize> = FB_INT[id as usize]
                .iter()
                .copied()
                .filter(|&b| b != 0)
                .collect();
            let bnames: Vec<&str> = bts.iter().map(|&b| BLOCK_NAMES[b]).collect();
            serde_json::json!({
                "id": id,
                "name": FUNCTION_NAMES[id as usize],
                "span": bts.len().max(1),
                "blockTypes": bts,
                "blockNames": bnames,
            })
        })
        .collect();

    let lfo_shapes: Vec<Value> = [
        (0, "None"), (1, "Sine"), (2, "+Sine"), (3, "Square"), (4, "+Square"),
        (5, "Triangle"), (6, "+Triangle"), (7, "Rise Saw"), (8, "+Rise Saw"),
        (9, "Fall Saw"), (10, "+Fall Saw"), (20, "3 Step"), (21, "+3 Step"),
        (22, "4 Step"), (23, "+4 Step"), (24, "5 Step"), (25, "+5 Step"),
        (26, "6 Step"), (27, "+6 Step"), (28, "7 Step"), (29, "+7 Step"),
        (30, "8 Step"), (31, "+8 Step"), (34, "10 Step"), (35, "+10 Step"),
        (38, "12 Step"), (39, "+12 Step"),
    ]
    .iter()
    .map(|(raw, name)| serde_json::json!({ "raw": raw, "name": name }))
    .collect();

    let fun_ops: Vec<Value> = [
        (0, "None"), (1, "a+b"), (2, "a-b"), (3, "(a+b)/2"), (4, "a/2+b"),
        (5, "a/4+b/2"), (6, "(a+2b)/3"), (9, "a*b"), (10, "-a*b"), (13, "a*10^b"),
        (16, "|a+b|"), (17, "|a-b|"), (18, "min(a,b)"), (19, "max(a,b)"),
        (20, "Quantize B to A"), (22, "lowpass(f=a,b)"), (23, "hipass(f=a,b)"),
        (25, "b/(1-a)"), (27, "a(b-y)"), (29, "(a+b)^2"), (31, "sin(a+b)"),
        (32, "cos(a+b)"), (33, "tri(a+b)"), (35, "warp1(a,b)"), (36, "warp2(a,b)"),
        (37, "warp3(a,b)"), (38, "warp4(a,b)"), (39, "warp8(a,b)"),
        (41, "a AND b"), (42, "a OR b"), (43, "b>a"),
        (47, "ramp(f=a+b)"), (48, "ramp(f=a-b)"), (49, "ramp(f=(a+b)/2)"),
        (50, "ramp(f=a*b)"), (51, "ramp(f=-a*b)"), (52, "ramp(f=a*10^b)"),
        (53, "ramp(f=(a+b)/4)"), (54, "a(y+b)"), (55, "ay+b"),
        (56, "(a+1)y+b"), (57, "y+a(y+b)"), (58, "a|y|+b"),
        (61, "Sample B on A"), (62, "Sample B on ~A"), (63, "Track B while A"),
        (64, "diode(a-b)"), (65, "diode(a-b+.5)"), (66, "diode(a-b-.5)"),
        (67, "diode(a-b+.25)"), (68, "diode(a-b-.25)"), (69, "Track B while ~A"),
    ]
    .iter()
    .map(|(raw, name)| serde_json::json!({ "raw": raw, "name": name }))
    .collect();

    let mut control_sources: Vec<Value> = Vec::new();
    for idx in 0..=255usize {
        let name = control_source_name(idx);
        let writable = (1..=31).contains(&idx)
            || (33..=36).contains(&idx)
            || (64..=95).contains(&idx)
            || idx == 102
            || idx == 103;
        control_sources.push(serde_json::json!({
            "index": idx,
            "name": name,
            "writable": writable,
        }));
    }

    serde_json::json!({
        "algorithms": algorithms,
        "dspFunctions": dsp_functions,
        "funOperations": fun_ops,
        "lfoShapes": lfo_shapes,
        "controlSources": control_sources,
        "keymaps": [],
        "envLoopTypes": LOOP_TYPES,
        "playbackModes": PLAYBACK_MODES,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vast_schema_json_fun_ops_round_trip_and_256_control_sources() {
        let schema = vast_schema_json();
        let fun_ops = schema["funOperations"].as_array().expect("funOperations array");
        assert_eq!(fun_ops.len(), 52);
        for op in fun_ops {
            let name = op["name"].as_str().expect("op name");
            let raw = op["raw"].as_i64().expect("op raw") as i32;
            assert_eq!(
                fun_op_name_to_byte(name),
                Some(raw),
                "FUN op {name} did not round-trip to {raw}"
            );
        }
        let sources = schema["controlSources"].as_array().expect("controlSources array");
        assert_eq!(sources.len(), 256);
        assert_eq!(sources[0]["name"], "Off");
        assert_eq!(sources[127]["name"], "On");
        assert_eq!(sources[128]["name"], "-On");
    }

    #[test]
    fn editing_global_modulator_auto_enables_common_globals_unless_overridden() {
        let pf = PatchFile {
            name: "Test".to_string(),
            ..Default::default()
        };
        let mut doc = ProgramDocument::from_patch_file("test:0x1", &pf).unwrap();
        assert!(!doc.common.globals);

        let fun_edit: Map<String, Value> = serde_json::from_value(serde_json::json!({
            "section": "fun",
            "layerIndex": 0,
            "index": 1,
            "active": true,
            "global": true,
            "operation": "a+b",
            "arg_a": "On",
            "arg_b": "On"
        }))
        .unwrap();
        doc.apply_edit(&fun_edit, None).unwrap();
        assert!(doc.common.globals);

        let disable_globals: Map<String, Value> = serde_json::from_value(serde_json::json!({
            "section": "common",
            "layerIndex": 0,
            "globals": false
        }))
        .unwrap();
        doc.apply_edit(&disable_globals, None).unwrap();
        assert!(!doc.common.globals);
    }

    #[test]
    fn envelope_control_switches_between_natural_and_user_modes() {
        let pf = PatchFile {
            name: "Test".to_string(),
            ..Default::default()
        };
        let mut doc = ProgramDocument::from_patch_file("test:0x1", &pf).unwrap();
        let nat: Map<String, Value> = serde_json::from_value(serde_json::json!({
            "section": "envelopeControl",
            "layerIndex": 0,
            "mode": "Natural"
        }))
        .unwrap();
        doc.apply_edit(&nat, None).unwrap();
        assert_eq!(doc.layers[0].envelope_control.as_ref().unwrap().mode, "Natural");

        let usr: Map<String, Value> = serde_json::from_value(serde_json::json!({
            "section": "envelopeControl",
            "layerIndex": 0,
            "mode": "User"
        }))
        .unwrap();
        doc.apply_edit(&usr, None).unwrap();
        assert_eq!(doc.layers[0].envelope_control.as_ref().unwrap().mode, "User");
    }
}
