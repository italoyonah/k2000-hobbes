//! Zero-copy linear-memory WASM FFI for BOTH:
//! 1. Browser `AudioWorkletGlobalScope` real-time 128-frame playback (`vast_render_128`).
//! 2. Node.js / CLI sample-accurate deterministic offline `vast-plan-v1` rendering
//!    (`vast_offline_begin` -> `vast_offline_step` -> `vast_offline_metrics_json_*`)
//!    with 0-LSB parity against native `vast-host`.

use std::alloc::{alloc, dealloc, Layout};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::slice;

use serde::Serialize;
use serde_json::{Map, Value};
use vast_core::control_sources::CtlSrc;
use vast_core::effect_editor::{EffectDocument, FactoryEffectCatalog};
use vast_core::intonation::IntonationTable;
use vast_core::patch::PatchFile;
use vast_core::plan::{EffectControlMode, ScheduledEventKind, VastPlan, VastPlanEffect};
use vast_core::program_editor::ProgramDocument;
use vast_core::receive_maps::ReceiveMap;
use vast_core::voice_pool::{ScheduledEventQueue, VoicePool};

pub const QUANTUM_FRAMES: usize = 128;
pub const OFFLINE_MAX_CHUNK: usize = 4096;
const ENGINE_RATE: f64 = 44_100.0;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BusRms {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct WaveformMetrics {
    sample_rate: u32,
    total_frames: usize,
    duration_sec: f64,
    peak_left: f32,
    peak_right: f32,
    #[serde(rename = "rmsLeftDB")]
    rms_left_db: f32,
    #[serde(rename = "rmsRightDB")]
    rms_right_db: f32,
    clip_count: usize,
    nan_count: usize,
    dc_offset_left: f32,
    dc_offset_right: f32,
    first_non_zero_frame: Option<usize>,
    #[serde(rename = "perBusRMS")]
    per_bus_rms: BusRms,
    #[serde(rename = "tailRMSDB")]
    tail_rms_db: f32,
    spectral_centroid_curve: Vec<f32>,
    fundamental_hz: Option<f32>,
}

fn rms_db(sum_sq: f64, count: usize) -> f32 {
    if count == 0 || sum_sq <= 0.0 {
        return -120.0;
    }
    let rms = (sum_sq / (count as f64)).sqrt();
    if rms <= 1e-6 {
        -120.0
    } else {
        (20.0 * rms.log10()) as f32
    }
}

struct OfflineRenderState {
    queue: ScheduledEventQueue,
    active_frames: usize,
    tail_frames: usize,
    total_frames: usize,
    cursor: usize,
    capture_bus_stems: bool,
    // 5 buses: 0=mix, 1=dry_a, 2=dry_b, 3=dry_c, 4=dry_d
    left: [Vec<f32>; 5],
    right: [Vec<f32>; 5],
    // Accumulators matching vast-host/src/render.rs identically
    peak_l: f32,
    peak_r: f32,
    sum_sq_l: f64,
    sum_sq_r: f64,
    sum_l: f64,
    sum_r: f64,
    clip_count: usize,
    nan_count: usize,
    first_nz: Option<usize>,
    bus_sq: [f64; 4],
    tail_sq: f64,
}

impl OfflineRenderState {
    fn new(
        queue: ScheduledEventQueue,
        active_frames: usize,
        tail_frames: usize,
        capture_bus_stems: bool,
    ) -> Self {
        let bus_cap = if capture_bus_stems { OFFLINE_MAX_CHUNK } else { 0 };
        Self {
            queue,
            active_frames,
            tail_frames,
            total_frames: active_frames + tail_frames,
            cursor: 0,
            capture_bus_stems,
            left: [
                vec![0.0; OFFLINE_MAX_CHUNK],
                vec![0.0; bus_cap],
                vec![0.0; bus_cap],
                vec![0.0; bus_cap],
                vec![0.0; bus_cap],
            ],
            right: [
                vec![0.0; OFFLINE_MAX_CHUNK],
                vec![0.0; bus_cap],
                vec![0.0; bus_cap],
                vec![0.0; bus_cap],
                vec![0.0; bus_cap],
            ],
            peak_l: 0.0,
            peak_r: 0.0,
            sum_sq_l: 0.0,
            sum_sq_r: 0.0,
            sum_l: 0.0,
            sum_r: 0.0,
            clip_count: 0,
            nan_count: 0,
            first_nz: None,
            bus_sq: [0.0; 4],
            tail_sq: 0.0,
        }
    }

    fn finish_metrics(&self) -> WaveformMetrics {
        let total = self.total_frames.max(1);
        WaveformMetrics {
            sample_rate: 44_100,
            total_frames: self.total_frames,
            duration_sec: (self.total_frames as f64) / 44_100.0,
            peak_left: self.peak_l,
            peak_right: self.peak_r,
            rms_left_db: rms_db(self.sum_sq_l, self.total_frames),
            rms_right_db: rms_db(self.sum_sq_r, self.total_frames),
            clip_count: self.clip_count,
            nan_count: self.nan_count,
            dc_offset_left: (self.sum_l / (total as f64)) as f32,
            dc_offset_right: (self.sum_r / (total as f64)) as f32,
            first_non_zero_frame: self.first_nz,
            per_bus_rms: BusRms {
                a: rms_db(self.bus_sq[0], self.total_frames),
                b: rms_db(self.bus_sq[1], self.total_frames),
                c: rms_db(self.bus_sq[2], self.total_frames),
                d: rms_db(self.bus_sq[3], self.total_frames),
            },
            tail_rms_db: rms_db(self.tail_sq, self.tail_frames),
            spectral_centroid_curve: Vec::new(),
            fundamental_hz: None,
        }
    }
}

pub struct WasmVastEngine {
    pool: VoicePool,
    effects: FactoryEffectCatalog,
    ram_wavs: HashMap<String, Vec<u8>>,
    bank_ram_wavs: HashMap<String, Vec<u8>>,
    channel_docs: Vec<Option<(String, ProgramDocument)>>,
    pcm_loaded: bool,
    host_sample_rate: f64,
    // Resampler state (only active when host_sample_rate != 44100 in real-time AudioWorklet)
    resample_phase: f64,
    prev_l: f32,
    prev_r: f32,
    curr_l: f32,
    curr_r: f32,
    resampler_primed: bool,
    // Optional diagnostic test tone (0 = off)
    test_tone_hz: f32,
    test_tone_gain: f32,
    test_phase: f32,
    rendered_frames: u64,
    left_buf: [f32; QUANTUM_FRAMES],
    right_buf: [f32; QUANTUM_FRAMES],
    // Offline deterministic vast-plan-v1 runner state + error/metrics buffers
    offline: Option<OfflineRenderState>,
    offline_metrics_json: Vec<u8>,
    last_error: Vec<u8>,
}

impl WasmVastEngine {
    pub fn new() -> Self {
        Self {
            pool: VoicePool::new(24),
            effects: FactoryEffectCatalog::default(),
            ram_wavs: HashMap::new(),
            bank_ram_wavs: HashMap::new(),
            channel_docs: (0..16).map(|_| None).collect(),
            pcm_loaded: false,
            host_sample_rate: ENGINE_RATE,
            resample_phase: 0.0,
            prev_l: 0.0,
            prev_r: 0.0,
            curr_l: 0.0,
            curr_r: 0.0,
            resampler_primed: false,
            test_tone_hz: 0.0,
            test_tone_gain: 0.0,
            test_phase: 0.0,
            rendered_frames: 0,
            left_buf: [0.0; QUANTUM_FRAMES],
            right_buf: [0.0; QUANTUM_FRAMES],
            offline: None,
            offline_metrics_json: Vec::new(),
            last_error: Vec::new(),
        }
    }

    fn set_err(&mut self, msg: impl Into<String>) {
        self.last_error = msg.into().into_bytes();
    }

    fn clear_err(&mut self) {
        self.last_error.clear();
    }

    pub fn reset_session(&mut self, voice_capacity: u32) -> Result<(), String> {
        let cap = if voice_capacity == 0 {
            24usize
        } else if (1..=64).contains(&voice_capacity) {
            voice_capacity as usize
        } else {
            return Err(format!("Invalid voiceCapacity {voice_capacity} (expected 1..=64)"));
        };
        let mut preserved_arena = core::mem::take(&mut self.pool.arena);
        preserved_arena.clear_ram_and_entries();
        self.pool = VoicePool::new(cap);
        self.pool.arena = preserved_arena;
        for slot in &mut self.channel_docs {
            *slot = None;
        }
        self.offline = None;
        self.offline_metrics_json.clear();
        self.resampler_primed = false;
        self.resample_phase = 0.0;
        self.clear_err();
        Ok(())
    }

    fn next_engine_frame(&mut self) -> (f32, f32) {
        let f = self.pool.render_multi_bus_frame();
        let l = if f.mix.left.is_finite() { f.mix.left } else { 0.0 };
        let r = if f.mix.right.is_finite() { f.mix.right } else { 0.0 };
        (l, r)
    }

    pub fn render_128(&mut self) -> u64 {
        let same_rate = (self.host_sample_rate - ENGINE_RATE).abs() < 1.0;
        if same_rate {
            for i in 0..QUANTUM_FRAMES {
                let (l, r) = self.next_engine_frame();
                self.left_buf[i] = l;
                self.right_buf[i] = r;
            }
        } else {
            let ratio = ENGINE_RATE / self.host_sample_rate.max(8_000.0);
            if !self.resampler_primed {
                let (l0, r0) = self.next_engine_frame();
                let (l1, r1) = self.next_engine_frame();
                self.prev_l = l0;
                self.prev_r = r0;
                self.curr_l = l1;
                self.curr_r = r1;
                self.resample_phase = 0.0;
                self.resampler_primed = true;
            }
            for i in 0..QUANTUM_FRAMES {
                let t = self.resample_phase as f32;
                self.left_buf[i] = self.prev_l + (self.curr_l - self.prev_l) * t;
                self.right_buf[i] = self.prev_r + (self.curr_r - self.prev_r) * t;
                self.resample_phase += ratio;
                while self.resample_phase >= 1.0 {
                    self.resample_phase -= 1.0;
                    self.prev_l = self.curr_l;
                    self.prev_r = self.curr_r;
                    let (nl, nr) = self.next_engine_frame();
                    self.curr_l = nl;
                    self.curr_r = nr;
                }
            }
        }

        if self.test_tone_hz > 0.0 && self.test_tone_gain > 0.0 {
            let inc = TAU * self.test_tone_hz / (self.host_sample_rate as f32).max(8000.0);
            for i in 0..QUANTUM_FRAMES {
                let s = self.test_phase.sin() * self.test_tone_gain;
                self.left_buf[i] += s;
                self.right_buf[i] += s;
                self.test_phase += inc;
                if self.test_phase >= TAU {
                    self.test_phase -= TAU;
                }
            }
        }

        self.rendered_frames = self.rendered_frames.wrapping_add(QUANTUM_FRAMES as u64);
        self.rendered_frames
    }

    fn compile_channel(&mut self, ch: usize) -> Result<(), String> {
        let Some((id, doc)) = self.channel_docs[ch].as_ref() else {
            return Err("No patch selected".to_string());
        };
        let bank_key = id.split(':').next().unwrap_or("").to_lowercase();
        let bank_wavs = &self.bank_ram_wavs;
        let global_wavs = &self.ram_wavs;
        let patch_cfg = doc.compile(&mut self.pool.arena, |name| {
            let low = name.to_lowercase();
            // 1. Bank-scoped exact "<bank>|<id>:<file>" or "<bank>|<file>"
            if !bank_key.is_empty() {
                if let Some(b) = bank_wavs.get(&format!("{bank_key}|{low}")) {
                    return Some(b.clone());
                }
                if let Some((_, tail)) = low.split_once(':') {
                    let base = tail.rsplit('/').next().unwrap_or(tail);
                    if let Some(b) = bank_wavs.get(&format!("{bank_key}|{base}")) {
                        return Some(b.clone());
                    }
                } else {
                    let base = low.rsplit('/').next().unwrap_or(&low);
                    if let Some(b) = bank_wavs.get(&format!("{bank_key}|{base}")) {
                        return Some(b.clone());
                    }
                }
            }
            // 2. Global fallback (used by browser AudioWorklet)
            if let Some(b) = global_wavs.get(&low) {
                return Some(b.clone());
            }
            if let Some((_, tail)) = low.split_once(':') {
                let base = tail.rsplit('/').next().unwrap_or(tail);
                if let Some(b) = global_wavs.get(base) {
                    return Some(b.clone());
                }
            }
            let base = low.rsplit('/').next().unwrap_or(&low);
            global_wavs.get(base).cloned()
        })?;
        let mute_mask = self.pool.channel_layer_mute_masks[ch];
        let layers = patch_cfg.live_layer_plan(0, 0);
        self.pool.select_program(patch_cfg, ch);
        self.pool.set_channel_layer_plan(ch, layers, mute_mask);
        Ok(())
    }

    fn normalize_edit(edit_val: &Value) -> Result<Map<String, Value>, String> {
        let mut map = edit_val
            .as_object()
            .ok_or("Program edit must be a JSON object")?
            .clone();
        if let Some(values) = map.remove("values") {
            let fields = values
                .as_object()
                .ok_or("Expected program edit values object")?;
            for (k, v) in fields {
                map.insert(k.clone(), v.clone());
            }
        }
        let alias = map
            .get("action")
            .or_else(|| map.get("section"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        if let Some(name) = alias {
            let mapped = match name.as_str() {
                "addLayer" => Some("add"),
                "duplicateLayer" => Some("duplicate"),
                "deleteLayer" => Some("delete"),
                _ => None,
            };
            if let Some(act) = mapped {
                map.insert("section".to_string(), Value::String("layer".to_string()));
                map.insert("action".to_string(), Value::String(act.to_string()));
            }
        }
        Ok(map)
    }

    pub fn select_patch_json(&mut self, ch: usize, id: &str, json_str: &str) -> Result<(), String> {
        if ch >= 16 {
            return Err(format!("Invalid channel {ch}"));
        }
        let pf: PatchFile = serde_json::from_str(json_str).map_err(|e| e.to_string())?;
        let doc = ProgramDocument::from_patch_file(id, &pf)?;
        self.channel_docs[ch] = Some((id.to_string(), doc));
        self.compile_channel(ch)
    }

    pub fn edit_program_json(&mut self, ch: usize, json_str: &str) -> Result<(), String> {
        if ch >= 16 {
            return Err(format!("Invalid channel {ch}"));
        }
        let val: Value = serde_json::from_str(json_str).map_err(|e| e.to_string())?;
        let list: Vec<Value> = match val {
            Value::Array(arr) => arr,
            other => vec![other],
        };
        if let Some((_, doc)) = self.channel_docs[ch].as_mut() {
            for item in &list {
                let norm = Self::normalize_edit(item)?;
                doc.apply_edit(&norm, None)?;
            }
        } else {
            return Err(format!("No patch loaded on channel {ch}"));
        }
        self.compile_channel(ch)
    }

    fn apply_plan_effect(&mut self, fx: &VastPlanEffect) -> Result<(), String> {
        if let Some(w) = fx.wet_dry_percent {
            if !(0..=100).contains(&w) {
                return Err(format!("Invalid wetDryPercent {w}"));
            }
        }
        if let Some(eid) = fx.effect_id.as_deref() {
            return Err(format!(
                "User effectId {eid} is not supported by the offline renderer (use presetId or configId)"
            ));
        }
        let mut doc: Option<EffectDocument> = None;
        if let Some(pid) = fx.preset_id {
            let preset = self
                .effects
                .preset(pid)
                .ok_or_else(|| format!("Unknown presetId {pid}"))?;
            doc = Some(EffectDocument::from_preset(preset, 50));
        }
        if let Some(cid) = fx.config_id {
            if let Some(ref mut d) = doc {
                let mut m = Map::new();
                m.insert("configurationId".to_string(), Value::from(cid));
                d.apply_edit(&m, &self.effects)?;
            } else {
                doc = Some(EffectDocument::from_configuration_id(cid, &self.effects)?);
            }
        }
        if let Some(edits) = fx.param_edits.as_ref() {
            if !edits.is_empty() {
                let d = doc.get_or_insert_with(|| {
                    EffectDocument::from_config(&self.pool.global_effect.configuration)
                });
                let mut m = Map::new();
                m.insert("params".to_string(), Value::Array(edits.clone()));
                d.apply_edit(&m, &self.effects)?;
            }
        }
        let owner = self.pool.effect_owner_channel.unwrap_or(0);
        if let Some(mut d) = doc {
            if let Some(wet) = fx.wet_dry_percent {
                d.wet_dry_percent = wet;
            }
            let compiled = d.compile(fx.preset_id);
            let mode = fx.mode.unwrap_or(EffectControlMode::Master);
            self.pool.apply_effect_config(compiled, Some(mode), owner);
        } else {
            if let Some(mode) = fx.mode {
                self.pool.set_effect_mode(mode, Some(owner));
            }
            if let Some(wet) = fx.wet_dry_percent {
                self.pool.set_effect_wet_dry_percent(wet);
            }
        }
        if let Some(bypassed) = fx.bypassed {
            self.pool.set_effect_bypassed(bypassed);
        }
        Ok(())
    }

    pub fn apply_effect_json(&mut self, json_str: &str) -> Result<(), String> {
        let fx: VastPlanEffect = serde_json::from_str(json_str).map_err(|e| e.to_string())?;
        self.apply_plan_effect(&fx)
    }

    pub fn apply_master_json(&mut self, json_str: &str) -> Result<(), String> {
        let v: Value = serde_json::from_str(json_str).map_err(|e| e.to_string())?;
        if let Some(c) = v.get("tuningCents").and_then(|x| x.as_f64()) {
            self.pool.set_master_tuning(c as f32);
        }
        if let Some(t) = v
            .get("transpose")
            .or_else(|| v.get("transposeSemitones"))
            .and_then(|x| x.as_i64())
        {
            self.pool.set_master_transpose(t as i32);
        }
        let table = v
            .get("intonationId")
            .and_then(|x| x.as_i64())
            .and_then(|id| IntonationTable::by_id(id as i32).cloned());
        let tonic = v.get("tonic").and_then(|x| x.as_i64()).map(|x| x as i32);
        let ks = v.get("tonicKeySwitching").and_then(|x| x.as_bool());
        if table.is_some() || tonic.is_some() || ks.is_some() {
            self.pool.set_intonation(table, tonic, ks);
        }
        if let Some(vid) = v.get("velocityMapId").and_then(|x| x.as_i64()) {
            if let Some(m) = ReceiveMap::factory_velocity(vid as i32) {
                self.pool.set_receive_velocity_map(m);
            }
        }
        if let Some(pid) = v.get("pressureMapId").and_then(|x| x.as_i64()) {
            if let Some(m) = ReceiveMap::factory_pressure(pid as i32) {
                self.pool.set_receive_pressure_map(m);
            }
        }
        Ok(())
    }

    pub fn offline_begin(
        &mut self,
        plan_json: &str,
        solo_mask: u32,
        capture_bus_stems: bool,
    ) -> Result<(), String> {
        let plan: VastPlan =
            serde_json::from_str(plan_json).map_err(|e| format!("parse vast-plan-v1: {e}"))?;
        if plan.format != "vast-plan-v1" {
            return Err(format!("Unsupported plan format: {}", plan.format));
        }
        let sr = plan.sample_rate.unwrap_or(44_100);
        if sr != 44_100 {
            return Err(format!("Unsupported sampleRate {sr} (expected 44100)"));
        }
        let tail = plan.tail_seconds.unwrap_or(0.5);
        let bpm = plan.bpm.unwrap_or(120.0);
        if !(plan.length_seconds > 0.0 && plan.length_seconds <= 120.0)
            || !(0.0..=30.0).contains(&tail)
            || !(20.0..=300.0).contains(&bpm)
        {
            return Err("Invalid plan header or render limits".to_string());
        }

        if let Some(m) = plan.master.as_ref() {
            if let Some(c) = m.tuning_cents {
                self.pool.set_master_tuning(c);
            }
            if let Some(t) = m.transpose {
                self.pool.set_master_transpose(t);
            }
            let table = match m.intonation_id {
                Some(id) => Some(
                    IntonationTable::by_id(id)
                        .cloned()
                        .ok_or_else(|| format!("Invalid intonationId {id}"))?,
                ),
                None => None,
            };
            self.pool.set_intonation(table, m.tonic, m.tonic_key_switching);
            if let Some(vid) = m.velocity_map_id {
                let map = ReceiveMap::factory_velocity(vid)
                    .ok_or_else(|| format!("Invalid velocityMapId {vid}"))?;
                self.pool.set_receive_velocity_map(map);
            }
            if let Some(pid) = m.pressure_map_id {
                let map = ReceiveMap::factory_pressure(pid)
                    .ok_or_else(|| format!("Invalid pressureMapId {pid}"))?;
                self.pool.set_receive_pressure_map(map);
            }
        }

        if let Some(a) = plan.audio.as_ref() {
            if let Some(f) = a.bus_folddown.as_ref() {
                self.pool.set_bus_folddown(f.b, f.c, f.d);
            }
            if let Some(pairs) = a.channel_output_pairs.as_ref() {
                for (k, v) in pairs {
                    let ch: usize = k
                        .parse()
                        .map_err(|_| format!("Invalid channelOutputPairs key '{k}'"))?;
                    if ch >= 16 {
                        return Err(format!("Invalid channel {ch}"));
                    }
                    let mapped = match v.as_str() {
                        "program" => None,
                        "A" => Some(0),
                        "B" => Some(1),
                        "C" => Some(2),
                        "D" => Some(3),
                        other => return Err(format!("Invalid channel output pair '{other}'")),
                    };
                    self.pool.set_channel_output_pair(mapped, ch);
                }
            }
        }

        if let Some(fx) = plan.effect.as_ref() {
            self.apply_plan_effect(fx)?;
        }

        self.pool.set_tempo(bpm as f32);
        self.pool.start_clock();

        let mut resolved = Vec::with_capacity(plan.events.len());
        for (i, ev) in plan.events.iter().enumerate() {
            let r = ev
                .resolve(0, 0, i as u64)
                .map_err(|e| format!("Invalid event #{i}: {e}"))?;
            if solo_mask != 0 {
                let is_global = matches!(
                    r.kind,
                    ScheduledEventKind::FxWetDry
                        | ScheduledEventKind::FxController
                        | ScheduledEventKind::IntonationTonic
                );
                if !is_global && ((solo_mask >> r.channel) & 1) == 0 {
                    continue;
                }
            }
            resolved.push(r);
        }
        let queue = ScheduledEventQueue::from_events(resolved);
        let active_frames = ((plan.length_seconds * 44_100.0).round() as usize).max(1);
        let tail_frames = (tail * 44_100.0).round() as usize;

        self.offline = Some(OfflineRenderState::new(
            queue,
            active_frames,
            tail_frames,
            capture_bus_stems,
        ));
        self.offline_metrics_json.clear();
        Ok(())
    }

    pub fn offline_step(&mut self, max_frames: usize) -> usize {
        let Some(ref mut st) = self.offline else {
            return 0;
        };
        if st.cursor >= st.total_frames {
            return 0;
        }
        let count = max_frames.min(OFFLINE_MAX_CHUNK).min(st.total_frames - st.cursor);
        for local_i in 0..count {
            let frame_idx = (st.cursor + local_i) as u64;
            while let Some(ev) = st.queue.pop_if_due(frame_idx) {
                self.pool.apply_scheduled_event(ev);
            }
            let mb = self.pool.render_multi_bus_frame();
            let l = mb.mix.left;
            let r = mb.mix.right;
            if !l.is_finite() || !r.is_finite() {
                st.nan_count += 1;
            }
            let lc = if l.is_finite() { l } else { 0.0 };
            let rc = if r.is_finite() { r } else { 0.0 };
            if lc.abs() > 1.0 {
                st.clip_count += 1;
            }
            if rc.abs() > 1.0 {
                st.clip_count += 1;
            }
            st.peak_l = st.peak_l.max(lc.abs());
            st.peak_r = st.peak_r.max(rc.abs());
            st.sum_sq_l += (lc as f64) * (lc as f64);
            st.sum_sq_r += (rc as f64) * (rc as f64);
            st.sum_l += lc as f64;
            st.sum_r += rc as f64;
            if st.first_nz.is_none() && (lc.abs() > 1e-6 || rc.abs() > 1e-6) {
                st.first_nz = Some(st.cursor + local_i);
            }
            st.bus_sq[0] +=
                0.5 * ((mb.dry_a.left as f64).powi(2) + (mb.dry_a.right as f64).powi(2));
            st.bus_sq[1] +=
                0.5 * ((mb.dry_b.left as f64).powi(2) + (mb.dry_b.right as f64).powi(2));
            st.bus_sq[2] +=
                0.5 * ((mb.dry_c.left as f64).powi(2) + (mb.dry_c.right as f64).powi(2));
            st.bus_sq[3] +=
                0.5 * ((mb.dry_d.left as f64).powi(2) + (mb.dry_d.right as f64).powi(2));
            if st.cursor + local_i >= st.active_frames {
                st.tail_sq += 0.5 * ((lc as f64).powi(2) + (rc as f64).powi(2));
            }
            st.left[0][local_i] = lc;
            st.right[0][local_i] = rc;
            if st.capture_bus_stems {
                st.left[1][local_i] = mb.dry_a.left;
                st.right[1][local_i] = mb.dry_a.right;
                st.left[2][local_i] = mb.dry_b.left;
                st.right[2][local_i] = mb.dry_b.right;
                st.left[3][local_i] = mb.dry_c.left;
                st.right[3][local_i] = mb.dry_c.right;
                st.left[4][local_i] = mb.dry_d.left;
                st.right[4][local_i] = mb.dry_d.right;
            }
        }
        st.cursor += count;
        count
    }

    pub fn finalize_offline_metrics_json(&mut self) -> Result<usize, String> {
        let Some(ref st) = self.offline else {
            return Err("No active offline render session".to_string());
        };
        let metrics = st.finish_metrics();
        let json = serde_json::to_vec(&metrics).map_err(|e| e.to_string())?;
        let len = json.len();
        self.offline_metrics_json = json;
        Ok(len)
    }
}

impl Default for WasmVastEngine {
    fn default() -> Self {
        Self::new()
    }
}

// MARK: - C ABI exports for Browser AudioWorklet & Node Offline/Live Runtime

#[no_mangle]
pub extern "C" fn vast_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let layout = Layout::from_size_align(len, 8).unwrap();
    unsafe { alloc(layout) }
}

#[no_mangle]
pub unsafe extern "C" fn vast_dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let layout = Layout::from_size_align(len, 8).unwrap();
    dealloc(ptr, layout);
}

#[no_mangle]
pub extern "C" fn vast_new() -> *mut WasmVastEngine {
    Box::into_raw(Box::new(WasmVastEngine::new()))
}

#[no_mangle]
pub unsafe extern "C" fn vast_free(engine: *mut WasmVastEngine) {
    if !engine.is_null() {
        drop(Box::from_raw(engine));
    }
}

#[no_mangle]
pub extern "C" fn vast_owner_tables_len() -> usize {
    krz_format::ORIGINAL_OWNER_COMMAND_TABLES.len()
}

#[no_mangle]
pub unsafe extern "C" fn vast_last_error_ptr(engine: *const WasmVastEngine) -> *const u8 {
    engine
        .as_ref()
        .map_or(std::ptr::null(), |e| e.last_error.as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn vast_last_error_len(engine: *const WasmVastEngine) -> usize {
    engine.as_ref().map_or(0, |e| e.last_error.len())
}

#[no_mangle]
pub unsafe extern "C" fn vast_reset_session(
    engine: *mut WasmVastEngine,
    voice_capacity: u32,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    match e.reset_session(voice_capacity) {
        Ok(()) => 0,
        Err(err) => {
            e.set_err(err);
            -2
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_channel_layer_mute(
    engine: *mut WasmVastEngine,
    channel: u32,
    mute_mask: u32,
) {
    if let Some(e) = engine.as_mut() {
        if (channel as usize) < 16 {
            e.pool.channel_layer_mute_masks[channel as usize] = mute_mask;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_sample_rate(engine: *mut WasmVastEngine, sr: f32) {
    if let Some(e) = engine.as_mut() {
        if sr.is_finite() && sr >= 8000.0 {
            e.host_sample_rate = sr as f64;
            e.resampler_primed = false;
            e.resample_phase = 0.0;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_load_pcm_rom(
    engine: *mut WasmVastEngine,
    ptr: *const u8,
    len: usize,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    if ptr.is_null() {
        e.set_err("Null PCM ROM pointer");
        return -2;
    }
    let bytes = slice::from_raw_parts(ptr, len);
    match e.pool.arena.load_rom_bytes(bytes) {
        Ok(()) => {
            e.pcm_loaded = true;
            e.clear_err();
            0
        }
        Err(err) => {
            e.set_err(format!("load_rom_bytes failed: {err}"));
            -3
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_is_pcm_loaded(engine: *const WasmVastEngine) -> u32 {
    engine.as_ref().map_or(0, |e| u32::from(e.pcm_loaded))
}

#[no_mangle]
pub unsafe extern "C" fn vast_load_factory_effects(
    engine: *mut WasmVastEngine,
    ptr: *const u8,
    len: usize,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    if ptr.is_null() {
        e.set_err("Null factory-effects pointer");
        return -2;
    }
    let Ok(text) = std::str::from_utf8(slice::from_raw_parts(ptr, len)) else {
        e.set_err("Invalid UTF-8 in factory-effects.json");
        return -3;
    };
    match FactoryEffectCatalog::from_json_str(text) {
        Ok(cat) => {
            let count = cat.presets.len() as i32;
            e.effects = cat;
            e.clear_err();
            count
        }
        Err(err) => {
            e.set_err(err);
            -4
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_register_ram_wav(
    engine: *mut WasmVastEngine,
    key_ptr: *const u8,
    key_len: usize,
    wav_ptr: *const u8,
    wav_len: usize,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    if key_ptr.is_null() || wav_ptr.is_null() || key_len == 0 || wav_len == 0 {
        e.set_err("Empty RAM WAV registration arguments");
        return -2;
    }
    let Ok(key) = std::str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        e.set_err("Invalid UTF-8 RAM WAV key");
        return -3;
    };
    let wav = slice::from_raw_parts(wav_ptr, wav_len).to_vec();
    e.ram_wavs.insert(key.to_lowercase(), wav);
    e.clear_err();
    0
}

#[no_mangle]
pub unsafe extern "C" fn vast_register_bank_ram_wav(
    engine: *mut WasmVastEngine,
    bank_ptr: *const u8,
    bank_len: usize,
    key_ptr: *const u8,
    key_len: usize,
    wav_ptr: *const u8,
    wav_len: usize,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    if bank_ptr.is_null()
        || key_ptr.is_null()
        || wav_ptr.is_null()
        || bank_len == 0
        || key_len == 0
        || wav_len == 0
    {
        e.set_err("Empty bank RAM WAV registration arguments");
        return -2;
    }
    let Ok(bank) = std::str::from_utf8(slice::from_raw_parts(bank_ptr, bank_len)) else {
        e.set_err("Invalid UTF-8 bank name");
        return -3;
    };
    let Ok(key) = std::str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        e.set_err("Invalid UTF-8 RAM WAV key");
        return -4;
    };
    let wav = slice::from_raw_parts(wav_ptr, wav_len).to_vec();
    let scoped = format!("{}|{}", bank.to_lowercase(), key.to_lowercase());
    e.bank_ram_wavs.insert(scoped, wav);
    e.clear_err();
    0
}

#[no_mangle]
pub unsafe extern "C" fn vast_select_patch_json(
    engine: *mut WasmVastEngine,
    channel: u32,
    id_ptr: *const u8,
    id_len: usize,
    json_ptr: *const u8,
    json_len: usize,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    if id_ptr.is_null() || json_ptr.is_null() {
        e.set_err("Null patch pointer");
        return -2;
    }
    let Ok(id) = std::str::from_utf8(slice::from_raw_parts(id_ptr, id_len)) else {
        e.set_err("Invalid UTF-8 patch id");
        return -3;
    };
    let Ok(json_str) = std::str::from_utf8(slice::from_raw_parts(json_ptr, json_len)) else {
        e.set_err("Invalid UTF-8 patch JSON");
        return -4;
    };
    match e.select_patch_json(channel as usize, id, json_str) {
        Ok(()) => {
            e.clear_err();
            0
        }
        Err(err) => {
            e.set_err(err);
            -5
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_edit_program_json(
    engine: *mut WasmVastEngine,
    channel: u32,
    json_ptr: *const u8,
    json_len: usize,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    if json_ptr.is_null() {
        e.set_err("Null program edit pointer");
        return -2;
    }
    let Ok(json_str) = std::str::from_utf8(slice::from_raw_parts(json_ptr, json_len)) else {
        e.set_err("Invalid UTF-8 program edit JSON");
        return -3;
    };
    match e.edit_program_json(channel as usize, json_str) {
        Ok(()) => {
            e.clear_err();
            0
        }
        Err(err) => {
            e.set_err(err);
            -4
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_channel_mix(
    engine: *mut WasmVastEngine,
    channel: u32,
    gain_db: f32,
    pan: f32,
) {
    if let Some(e) = engine.as_mut() {
        if (channel as usize) < 16 {
            e.pool.set_channel_mix(channel as usize, gain_db, pan);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_channel_output_pair(
    engine: *mut WasmVastEngine,
    channel: u32,
    pair: i32,
) {
    if let Some(e) = engine.as_mut() {
        if (channel as usize) < 16 {
            let mapped = if pair < 0 { None } else { Some((pair as usize).min(3)) };
            e.pool.set_channel_output_pair(mapped, channel as usize);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_bus_folddown(
    engine: *mut WasmVastEngine,
    b: u32,
    c: u32,
    d: u32,
) {
    if let Some(e) = engine.as_mut() {
        e.pool.set_bus_folddown(b != 0, c != 0, d != 0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_master_json(
    engine: *mut WasmVastEngine,
    json_ptr: *const u8,
    json_len: usize,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    if json_ptr.is_null() {
        e.set_err("Null master pointer");
        return -2;
    }
    let Ok(json_str) = std::str::from_utf8(slice::from_raw_parts(json_ptr, json_len)) else {
        e.set_err("Invalid UTF-8 master JSON");
        return -3;
    };
    match e.apply_master_json(json_str) {
        Ok(()) => {
            e.clear_err();
            0
        }
        Err(err) => {
            e.set_err(err);
            -4
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_effect_json(
    engine: *mut WasmVastEngine,
    json_ptr: *const u8,
    json_len: usize,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    if json_ptr.is_null() {
        e.set_err("Null effect pointer");
        return -2;
    }
    let Ok(json_str) = std::str::from_utf8(slice::from_raw_parts(json_ptr, json_len)) else {
        e.set_err("Invalid UTF-8 effect JSON");
        return -3;
    };
    match e.apply_effect_json(json_str) {
        Ok(()) => {
            e.clear_err();
            0
        }
        Err(err) => {
            e.set_err(err);
            -4
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_effect_wet_dry(engine: *mut WasmVastEngine, percent: i32) {
    if let Some(e) = engine.as_mut() {
        e.pool.set_effect_wet_dry_percent(percent);
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_effect_bypass(engine: *mut WasmVastEngine, bypassed: u32) {
    if let Some(e) = engine.as_mut() {
        e.pool.set_effect_bypassed(bypassed != 0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_tempo(engine: *mut WasmVastEngine, bpm: f32) {
    if let Some(e) = engine.as_mut() {
        e.pool.set_tempo(bpm);
        e.pool.start_clock();
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_note_on(
    engine: *mut WasmVastEngine,
    channel: u32,
    midi: i32,
    velocity: f32,
) {
    if let Some(e) = engine.as_mut() {
        let ch = (channel as usize).min(15);
        let layers = e.pool.scheduled_layer_plans[ch].clone();
        let mask = e.pool.channel_layer_mute_masks[ch];
        e.pool.trigger_layers(midi, velocity, &layers, ch, mask);
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_note_off(
    engine: *mut WasmVastEngine,
    channel: u32,
    midi: i32,
    rel_vel: f32,
) {
    if let Some(e) = engine.as_mut() {
        e.pool.note_off(midi, (channel as usize).min(15), rel_vel);
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_control_source(
    engine: *mut WasmVastEngine,
    channel: u32,
    source: u32,
    value: f32,
) {
    if let Some(e) = engine.as_mut() {
        e.pool
            .set_control_source(source as usize, value, (channel as usize).min(15));
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_pitch_bend(engine: *mut WasmVastEngine, channel: u32, norm: f32) {
    if let Some(e) = engine.as_mut() {
        e.pool.set_control_source(
            CtlSrc::P_WHEEL,
            norm.clamp(-1.0, 1.0),
            (channel as usize).min(15),
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_hush(engine: *mut WasmVastEngine) {
    if let Some(e) = engine.as_mut() {
        e.pool.all_notes_off(None);
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_panic(engine: *mut WasmVastEngine) {
    if let Some(e) = engine.as_mut() {
        e.pool.panic_reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_set_test_tone(
    engine: *mut WasmVastEngine,
    freq_hz: f32,
    gain: f32,
) {
    if let Some(e) = engine.as_mut() {
        e.test_tone_hz = freq_hz.max(0.0);
        e.test_tone_gain = gain.clamp(0.0, 1.0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_left_ptr(engine: *const WasmVastEngine) -> *const f32 {
    engine.as_ref().map_or(std::ptr::null(), |e| e.left_buf.as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn vast_right_ptr(engine: *const WasmVastEngine) -> *const f32 {
    engine.as_ref().map_or(std::ptr::null(), |e| e.right_buf.as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn vast_render_128(engine: *mut WasmVastEngine) -> u64 {
    engine.as_mut().map_or(0, |e| e.render_128())
}

// MARK: - Sample-Accurate Offline Plan Runner Exports

#[no_mangle]
pub unsafe extern "C" fn vast_offline_begin(
    engine: *mut WasmVastEngine,
    plan_json_ptr: *const u8,
    plan_json_len: usize,
    solo_channel_mask: u32,
    capture_bus_stems: u32,
) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    if plan_json_ptr.is_null() || plan_json_len == 0 {
        e.set_err("Empty plan JSON");
        return -2;
    }
    let Ok(text) = std::str::from_utf8(slice::from_raw_parts(plan_json_ptr, plan_json_len)) else {
        e.set_err("Invalid UTF-8 in vast-plan-v1 JSON");
        return -3;
    };
    match e.offline_begin(text, solo_channel_mask, capture_bus_stems != 0) {
        Ok(()) => {
            e.clear_err();
            0
        }
        Err(err) => {
            e.set_err(err);
            -4
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_offline_step(
    engine: *mut WasmVastEngine,
    max_frames: usize,
) -> usize {
    engine.as_mut().map_or(0, |e| e.offline_step(max_frames))
}

#[no_mangle]
pub unsafe extern "C" fn vast_offline_left_ptr(
    engine: *const WasmVastEngine,
    bus: u32,
) -> *const f32 {
    let Some(e) = engine.as_ref() else {
        return std::ptr::null();
    };
    let Some(ref st) = e.offline else {
        return std::ptr::null();
    };
    let idx = bus as usize;
    if idx < 5 && !st.left[idx].is_empty() {
        st.left[idx].as_ptr()
    } else {
        std::ptr::null()
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_offline_right_ptr(
    engine: *const WasmVastEngine,
    bus: u32,
) -> *const f32 {
    let Some(e) = engine.as_ref() else {
        return std::ptr::null();
    };
    let Some(ref st) = e.offline else {
        return std::ptr::null();
    };
    let idx = bus as usize;
    if idx < 5 && !st.right[idx].is_empty() {
        st.right[idx].as_ptr()
    } else {
        std::ptr::null()
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_offline_metrics_json_len(engine: *mut WasmVastEngine) -> i32 {
    let Some(e) = engine.as_mut() else {
        return -1;
    };
    match e.finalize_offline_metrics_json() {
        Ok(len) => len as i32,
        Err(err) => {
            e.set_err(err);
            -2
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn vast_offline_metrics_json_ptr(
    engine: *const WasmVastEngine,
) -> *const u8 {
    engine
        .as_ref()
        .map_or(std::ptr::null(), |e| e.offline_metrics_json.as_ptr())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_copy_render_128_produces_test_tone() {
        let mut engine = WasmVastEngine::new();
        engine.test_tone_hz = 440.0;
        engine.test_tone_gain = 0.25;
        let frames = engine.render_128();
        assert_eq!(frames, 128);
        let peak = engine.left_buf.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(peak > 0.2, "expected non-silent test tone, peak={peak}");
    }

    #[test]
    fn resampler_48khz_produces_finite_audio() {
        let mut engine = WasmVastEngine::new();
        engine.host_sample_rate = 48_000.0;
        engine.test_tone_hz = 440.0;
        engine.test_tone_gain = 0.25;
        for _ in 0..8 {
            engine.render_128();
            assert!(engine.left_buf.iter().all(|x| x.is_finite()));
            assert!(engine.right_buf.iter().all(|x| x.is_finite()));
        }
    }

    #[test]
    fn offline_begin_step_and_metrics_work() {
        let mut engine = WasmVastEngine::new();
        let plan = r#"{
            "format": "vast-plan-v1",
            "sampleRate": 44100,
            "bpm": 120,
            "lengthSeconds": 0.1,
            "tailSeconds": 0.05,
            "channels": [],
            "events": []
        }"#;
        engine.offline_begin(plan, 0, true).unwrap();
        let mut total = 0usize;
        loop {
            let n = engine.offline_step(4096);
            if n == 0 {
                break;
            }
            total += n;
        }
        assert_eq!(total, 6615);
        let len = engine.finalize_offline_metrics_json().unwrap();
        assert!(len > 50);
        let v: Value = serde_json::from_slice(&engine.offline_metrics_json).unwrap();
        assert_eq!(v["totalFrames"], 6615);
        assert_eq!(v["nanCount"], 0);
    }
}
