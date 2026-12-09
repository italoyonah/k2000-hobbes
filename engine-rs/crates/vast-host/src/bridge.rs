//! NDJSON stdin/stdout `--instrument-bridge` protocol matching `server/server.mjs` and `@krz/hobbes`.

use std::io::{self, BufRead, Write};
use std::time::Instant;

use serde_json::{json, Value};
use vast_core::effect_editor::{effect_schema_json, EffectDocument};
use vast_core::intonation::IntonationTable;
use vast_core::plan::{EffectControlMode, ResolvedEngineEvent, ScheduledBridgeEvent};
use vast_core::program_editor::{vast_schema_json, ProgramDocument};
use vast_core::receive_maps::ReceiveMap;
use vast_core::voice_pool::VoicePool;

use crate::bundle::BundleStore;
use crate::render::normalize_program_edit;

struct BridgeState {
    bundle: BundleStore,
    pool: VoicePool,
    channel_docs: Vec<Option<(String, ProgramDocument)>>,
    channel_base_ids: Vec<Option<String>>,
    effect_doc: EffectDocument,
    scheduled: Vec<ResolvedEngineEvent>,
    seq: u64,
    started_at: Instant,
    clock_running: bool,
    rendered_frames: u64,
}

impl BridgeState {
    fn new(bundle: BundleStore) -> Self {
        let mut pool = VoicePool::new(32);
        let _ = pool.arena.load_rom_bytes(&bundle.pcm_bytes);
        let effect_doc = EffectDocument::from_config(&pool.global_effect.configuration);
        Self {
            bundle,
            pool,
            channel_docs: (0..16).map(|_| None).collect(),
            channel_base_ids: (0..16).map(|_| None).collect(),
            effect_doc,
            scheduled: Vec::new(),
            seq: 0,
            started_at: Instant::now(),
            clock_running: true,
            rendered_frames: 0,
        }
    }

    fn current_rendered_frames(&mut self) -> u64 {
        if self.clock_running {
            let elapsed_frames = (self.started_at.elapsed().as_secs_f64() * 44_100.0) as u64;
            if elapsed_frames > self.rendered_frames {
                self.rendered_frames = elapsed_frames;
            }
        }
        self.rendered_frames
    }

    fn compile_and_select(&mut self, ch: usize) -> Result<(), String> {
        let Some((id, doc)) = self.channel_docs[ch].as_ref() else {
            return Err(format!("No program loaded on channel {ch}"));
        };
        let bank_key = id.split(':').next().unwrap_or("").to_lowercase();
        let patch_cfg = doc.compile(&mut self.pool.arena, |name| {
            self.bundle.load_ram_wav_for_bank(&bank_key, name)
        })?;
        let mute_mask = self.pool.channel_layer_mute_masks[ch];
        let layers = patch_cfg.live_layer_plan(0, 0);
        self.pool.select_program(patch_cfg, ch);
        self.pool.set_channel_layer_plan(ch, layers, mute_mask);
        Ok(())
    }

    fn handle_command(&mut self, msg: &Value) -> Result<Value, String> {
        let op = msg.get("op").and_then(|v| v.as_str()).unwrap_or("");
        match op {
            "getVastSchema" => Ok(json!({ "schema": vast_schema_json() })),
            "getEffectSchema" => Ok(json!({ "schema": effect_schema_json() })),
            "getSetupSchema" => Ok(json!({ "schema": { "maxZones": 8 } })),
            "getSongSchema" => Ok(json!({ "schema": { "ppq": 96, "maxTracks": 16 } })),
            "configureAudio" => {
                if let Some(f) = msg.get("busFolddown") {
                    let b = f.get("b").and_then(|v| v.as_bool()).unwrap_or(true);
                    let c = f.get("c").and_then(|v| v.as_bool()).unwrap_or(true);
                    let d = f.get("d").and_then(|v| v.as_bool()).unwrap_or(true);
                    self.pool.set_bus_folddown(b, c, d);
                }
                if let Some(pairs) = msg.get("channelOutputPairs").and_then(|v| v.as_object()) {
                    for (k, v) in pairs {
                        if let Ok(ch) = k.parse::<usize>() {
                            let mapped = if let Some(n) = v.as_i64() {
                                if n < 0 { None } else { Some(n as usize) }
                            } else if let Some(s) = v.as_str() {
                                match s {
                                    "A" => Some(0),
                                    "B" => Some(1),
                                    "C" => Some(2),
                                    "D" => Some(3),
                                    _ => None,
                                }
                            } else {
                                None
                            };
                            self.pool.set_channel_output_pair(mapped, ch);
                        }
                    }
                }
                Ok(json!({ "running": true }))
            }
            "configure" => {
                let ch = msg.get("channel").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if ch >= 16 {
                    return Err(format!("Invalid channel {ch}"));
                }
                if let Some(sel) = msg.get("patch").and_then(|v| v.as_str()) {
                    let (id, pf) = self.bundle.load_patch(sel)?;
                    let doc = ProgramDocument::from_patch_file(&id, &pf)?;
                    self.channel_base_ids[ch] = Some(id.clone());
                    self.channel_docs[ch] = Some((id, doc));
                    self.compile_and_select(ch)?;
                }
                if let Some(ctls) = msg.get("controls").and_then(|v| v.as_object()) {
                    let gain_db = ctls.get("level").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                    let pan = ctls.get("pan").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                    self.pool.set_channel_mix(ch, gain_db, pan);
                }
                Ok(json!({ "channel": ch }))
            }
            "revertProgram" => {
                let ch = msg.get("channel").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if ch >= 16 {
                    return Err(format!("Invalid channel {ch}"));
                }
                if let Some(id) = self.channel_base_ids[ch].clone() {
                    let (rid, pf) = self.bundle.load_patch(&id)?;
                    let doc = ProgramDocument::from_patch_file(&rid, &pf)?;
                    self.channel_docs[ch] = Some((rid, doc));
                    self.compile_and_select(ch)?;
                }
                Ok(json!({ "channel": ch }))
            }
            "setLayerMute" => {
                let ch = msg.get("channel").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if ch >= 16 {
                    return Err(format!("Invalid channel {ch}"));
                }
                let mut mask = 0u32;
                if let Some(arr) = msg.get("mutedLayers").and_then(|v| v.as_array()) {
                    for l in arr {
                        if let Some(idx) = l.as_u64() {
                            if idx < 32 {
                                mask |= 1u32 << idx;
                            }
                        }
                    }
                }
                self.pool.channel_layer_mute_masks[ch] = mask;
                Ok(json!({ "channel": ch, "muteMask": mask }))
            }
            "editProgram" => {
                let ch = msg.get("channel").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if ch >= 16 {
                    return Err(format!("Invalid channel {ch}"));
                }
                let edit_val = msg.get("edit").ok_or("Missing edit payload")?;
                let normalized = normalize_program_edit(edit_val)?;
                if let Some((_, doc)) = self.channel_docs[ch].as_mut() {
                    doc.apply_edit(&normalized, None)?;
                    self.compile_and_select(ch)?;
                }
                Ok(json!({ "channel": ch }))
            }
            "setMaster" => {
                if let Some(c) = msg.get("tuningCents").and_then(|v| v.as_f64()) {
                    self.pool.set_master_tuning(c as f32);
                }
                if let Some(t) = msg
                    .get("transposeSemitones")
                    .or_else(|| msg.get("transpose"))
                    .and_then(|v| v.as_i64())
                {
                    self.pool.set_master_transpose(t as i32);
                }
                let table = msg
                    .get("intonationId")
                    .and_then(|v| v.as_i64())
                    .and_then(|id| IntonationTable::by_id(id as i32).cloned());
                let tonic = msg.get("tonic").and_then(|v| v.as_i64()).map(|v| v as i32);
                let ks = msg.get("tonicKeySwitching").and_then(|v| v.as_bool());
                if table.is_some() || tonic.is_some() || ks.is_some() {
                    self.pool.set_intonation(table, tonic, ks);
                }
                if let Some(vid) = msg.get("velocityMapId").and_then(|v| v.as_i64()) {
                    if let Some(m) = ReceiveMap::factory_velocity(vid as i32) {
                        self.pool.set_receive_velocity_map(m);
                    }
                }
                if let Some(pid) = msg.get("pressureMapId").and_then(|v| v.as_i64()) {
                    if let Some(m) = ReceiveMap::factory_pressure(pid as i32) {
                        self.pool.set_receive_pressure_map(m);
                    }
                }
                Ok(json!({}))
            }
            "setEffect" => {
                let mode = match msg.get("mode").and_then(|v| v.as_str()) {
                    Some("program") => Some(EffectControlMode::Program),
                    Some("auto") => Some(EffectControlMode::Auto),
                    Some("setup") => Some(EffectControlMode::Setup),
                    Some("master") => Some(EffectControlMode::Master),
                    _ => None,
                };
                let owner = self.pool.effect_owner_channel.unwrap_or(0);
                if let Some(pid) = msg.get("presetId").and_then(|v| v.as_i64()) {
                    let preset = self
                        .bundle
                        .effects
                        .preset(pid as i32)
                        .ok_or_else(|| format!("Unknown presetId {pid}"))?;
                    let wet = msg
                        .get("wetDryPercent")
                        .and_then(|v| v.as_i64())
                        .map(|v| v as i32)
                        .unwrap_or(50);
                    self.effect_doc = EffectDocument::from_preset(preset, wet);
                    let cfg = self.effect_doc.compile(Some(pid as i32));
                    self.pool
                        .apply_effect_config(cfg, mode.or(Some(EffectControlMode::Master)), owner);
                } else {
                    if let Some(m) = mode {
                        self.pool.set_effect_mode(m, Some(owner));
                    }
                    if let Some(wet) = msg.get("wetDryPercent").and_then(|v| v.as_i64()) {
                        self.effect_doc.wet_dry_percent = wet as i32;
                        self.pool.set_effect_wet_dry_percent(wet as i32);
                    }
                }
                if let Some(b) = msg
                    .get("bypass")
                    .or_else(|| msg.get("bypassed"))
                    .and_then(|v| v.as_bool())
                {
                    self.pool.set_effect_bypassed(b);
                }
                Ok(json!({}))
            }
            "editEffect" => {
                let edit = msg
                    .get("edit")
                    .and_then(|v| v.as_object())
                    .ok_or("Missing edit object")?;
                self.effect_doc.apply_edit(edit, &self.bundle.effects)?;
                let mode = match msg.get("mode").and_then(|v| v.as_str()) {
                    Some("program") => Some(EffectControlMode::Program),
                    Some("auto") => Some(EffectControlMode::Auto),
                    Some("setup") => Some(EffectControlMode::Setup),
                    _ => Some(EffectControlMode::Master),
                };
                let owner = self.pool.effect_owner_channel.unwrap_or(0);
                let cfg = self.effect_doc.compile(None);
                self.pool.apply_effect_config(cfg, mode, owner);
                Ok(json!({}))
            }
            "setTransport" => {
                if let Some(bpm) = msg.get("bpm").and_then(|v| v.as_f64()) {
                    self.pool.set_tempo(bpm as f32);
                }
                match msg.get("action").and_then(|v| v.as_str()) {
                    Some("start") => {
                        self.clock_running = true;
                        self.pool.start_clock();
                    }
                    Some("stop") => {
                        self.clock_running = false;
                        self.pool.stop_clock();
                    }
                    _ => {}
                }
                Ok(json!({ "clockRunning": self.clock_running }))
            }
            "clockPing" => {
                let frames = self.current_rendered_frames();
                let host_ms = self.started_at.elapsed().as_secs_f64() * 1000.0;
                Ok(json!({
                    "frames": frames,
                    "renderedFrames": frames,
                    "sampleRate": 44100,
                    "hostTimeMs": host_ms,
                    "clientTimeMs": msg.get("clientTimeMs").cloned().unwrap_or(Value::Null),
                    "clockRunning": self.clock_running,
                }))
            }
            "scheduleBatch" => {
                let stream_id = msg.get("streamId").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let epoch = msg.get("epoch").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let mut accepted = 0usize;
                if let Some(arr) = msg.get("scheduledEvents").and_then(|v| v.as_array()) {
                    for raw in arr {
                        let ev: ScheduledBridgeEvent =
                            serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
                        self.seq += 1;
                        let r = ev
                            .resolve(stream_id, epoch, self.seq)
                            .map_err(|e| e.to_string())?;
                        self.scheduled.push(r);
                        accepted += 1;
                    }
                }
                Ok(json!({ "accepted": accepted }))
            }
            "scheduleCancel" => {
                let stream_id = msg.get("streamId").and_then(|v| v.as_u64()).map(|v| v as u32);
                let from_frame = msg.get("fromFrame").and_then(|v| v.as_u64()).unwrap_or(0);
                let release_active = msg
                    .get("releaseActive")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let before = self.scheduled.len();
                self.scheduled.retain(|ev| {
                    let match_stream = stream_id.map(|s| ev.stream_id == s).unwrap_or(true);
                    !(match_stream && ev.sample_frame >= from_frame)
                });
                if release_active {
                    self.pool.all_notes_off(None);
                }
                Ok(json!({ "cancelled": before - self.scheduled.len() }))
            }
            "panic" | "hush" => {
                self.scheduled.clear();
                self.pool.panic_reset();
                Ok(json!({}))
            }
            "ping" => Ok(json!({ "pong": true })),
            "quit" => Ok(json!({ "quit": true })),
            other => Err(format!("Unsupported bridge op: {other}")),
        }
    }
}

pub fn run_instrument_bridge(bundle: BundleStore) -> Result<(), String> {
    let mut state = BridgeState::new(bundle);

    let intonations: Vec<Value> = IntonationTable::FACTORY
        .iter()
        .map(|t| json!({ "id": t.id, "name": t.name, "cents": t.cents }))
        .collect();
    let velocity_maps: Vec<Value> = ReceiveMap::VELOCITY_SPECS
        .iter()
        .map(|(id, name, _)| json!({ "id": id, "name": name }))
        .collect();
    let pressure_maps: Vec<Value> = ReceiveMap::PRESSURE_SPECS
        .iter()
        .map(|(id, name, _)| json!({ "id": id, "name": name }))
        .collect();

    let ready = json!({
        "type": "ready",
        "protocol": "seance-instrument-v1",
        "engine": "vast-host-rs",
        "patches": state.bundle.patches_catalog_json(),
        "factoryEffects": state.bundle.factory_effects_catalog_json(),
        "userEffects": [],
        "userSetups": [],
        "userSongs": [],
        "userSamples": [],
        "userKeymaps": [],
        "intonations": intonations,
        "velocityMaps": velocity_maps,
        "pressureMaps": pressure_maps,
        "state": {
            "sampleRate": 44100,
            "voiceCapacity": 32,
        }
    });

    let stdout = io::stdout();
    let mut out = stdout.lock();
    writeln!(out, "{ready}").map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;

    let stdin = io::stdin();
    for line_res in stdin.lock().lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                let err_msg = json!({ "type": "error", "error": format!("Invalid JSON: {err}") });
                let _ = writeln!(out, "{err_msg}");
                let _ = out.flush();
                continue;
            }
        };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let is_quit = msg.get("op").and_then(|v| v.as_str()) == Some("quit");
        let resp = match state.handle_command(&msg) {
            Ok(mut payload) => {
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("type".to_string(), json!("ack"));
                    obj.insert("id".to_string(), id);
                    obj.insert("ok".to_string(), json!(true));
                    Value::Object(obj.clone())
                } else {
                    json!({ "type": "ack", "id": id, "ok": true, "result": payload })
                }
            }
            Err(err) => json!({ "type": "ack", "id": id, "ok": false, "error": err }),
        };
        let _ = writeln!(out, "{resp}");
        let _ = out.flush();
        if is_quit {
            break;
        }
    }
    Ok(())
}
