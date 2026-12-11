//! Offline `vast-plan-v1` renderer, 16-bit stereo PCM WAV writer, and waveform telemetry.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value};
use vast_core::effect_editor::{EffectDocument, FactoryEffectCatalog};
use vast_core::intonation::IntonationTable;
use vast_core::plan::{EffectControlMode, ScheduledEventKind, VastPlan, VastPlanEffect};
use vast_core::program_editor::ProgramDocument;
use vast_core::receive_maps::ReceiveMap;
use vast_core::voice_pool::{ScheduledEventQueue, VoicePool};

use crate::bundle::BundleStore;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BusRms {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveformMetrics {
    pub sample_rate: u32,
    pub total_frames: usize,
    pub duration_sec: f64,
    pub peak_left: f32,
    pub peak_right: f32,
    #[serde(rename = "rmsLeftDB")]
    pub rms_left_db: f32,
    #[serde(rename = "rmsRightDB")]
    pub rms_right_db: f32,
    pub clip_count: usize,
    pub nan_count: usize,
    pub dc_offset_left: f32,
    pub dc_offset_right: f32,
    pub first_non_zero_frame: Option<usize>,
    #[serde(rename = "perBusRMS")]
    pub per_bus_rms: BusRms,
    #[serde(rename = "tailRMSDB")]
    pub tail_rms_db: f32,
    pub spectral_centroid_curve: Vec<f32>,
    pub fundamental_hz: Option<f32>,
}

pub fn normalize_program_edit(edit_val: &Value) -> Result<Map<String, Value>, String> {
    let mut map = edit_val
        .as_object()
        .ok_or("Program edit must be a JSON object")?
        .clone();
    if let Some(values) = map.remove("values") {
        let fields = values
            .as_object()
            .ok_or("Expected program edit values to be an object")?;
        for (k, v) in fields {
            if map.contains_key(k) {
                return Err(format!("Duplicate program edit field '{k}'"));
            }
            map.insert(k.clone(), v.clone());
        }
    }
    let alias_key = map
        .get("action")
        .or_else(|| map.get("section"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    if let Some(name) = alias_key {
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

pub fn apply_plan_effect(
    fx: &VastPlanEffect,
    effects: &FactoryEffectCatalog,
    pool: &mut VoicePool,
) -> Result<(), String> {
    if let Some(w) = fx.wet_dry_percent {
        if !(0..=100).contains(&w) {
            return Err(format!("Invalid wetDryPercent: {w}"));
        }
    }
    if let Some(eid) = fx.effect_id.as_deref() {
        return Err(format!(
            "User effectId {eid} is not supported by the offline renderer (use presetId or configId)"
        ));
    }
    let mut doc: Option<EffectDocument> = None;
    if let Some(pid) = fx.preset_id {
        let preset = effects
            .preset(pid)
            .ok_or_else(|| format!("Unknown effect presetId {pid}"))?;
        doc = Some(EffectDocument::from_preset(preset, 50));
    }
    if let Some(cid) = fx.config_id {
        if let Some(ref mut d) = doc {
            let mut m = Map::new();
            m.insert("configurationId".to_string(), Value::from(cid));
            d.apply_edit(&m, effects)?;
        } else {
            doc = Some(EffectDocument::from_configuration_id(cid, effects)?);
        }
    }
    if let Some(edits) = fx.param_edits.as_ref() {
        if !edits.is_empty() {
            let d = doc.get_or_insert_with(|| {
                EffectDocument::from_config(&pool.global_effect.configuration)
            });
            let mut m = Map::new();
            m.insert("params".to_string(), Value::Array(edits.clone()));
            d.apply_edit(&m, effects)?;
        }
    }
    let owner = pool.effect_owner_channel.unwrap_or(0);
    if let Some(mut d) = doc {
        if let Some(wet) = fx.wet_dry_percent {
            d.wet_dry_percent = wet;
        }
        let compiled = d.compile(fx.preset_id);
        let mode = fx.mode.unwrap_or(EffectControlMode::Master);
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
    Ok(())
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

pub fn write_stereo_wav_16(path: &Path, left: &[f32], right: &[f32], sample_rate: u32) -> Result<(), String> {
    let frames = left.len().min(right.len());
    let data_bytes = (frames * 4) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut w = BufWriter::new(file);
    w.write_all(b"RIFF").map_err(|e| e.to_string())?;
    w.write_all(&riff_size.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(b"WAVEfmt ").map_err(|e| e.to_string())?;
    w.write_all(&16u32.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&1u16.to_le_bytes()).map_err(|e| e.to_string())?; // PCM
    w.write_all(&2u16.to_le_bytes()).map_err(|e| e.to_string())?; // Stereo
    w.write_all(&sample_rate.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&(sample_rate * 4).to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&4u16.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&16u16.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(b"data").map_err(|e| e.to_string())?;
    w.write_all(&data_bytes.to_le_bytes()).map_err(|e| e.to_string())?;
    for i in 0..frames {
        let l = (left[i].clamp(-1.0, 1.0) * 32767.0) as i16;
        let r = (right[i].clamp(-1.0, 1.0) * 32767.0) as i16;
        w.write_all(&l.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&r.to_le_bytes()).map_err(|e| e.to_string())?;
    }
    w.flush().map_err(|e| e.to_string())
}

pub fn render_vast_plan(
    bundle: &mut BundleStore,
    plan: &VastPlan,
    out_wav: Option<&Path>,
    solo_channels: Option<&BTreeSet<u8>>,
) -> Result<WaveformMetrics, String> {
    if plan.format != "vast-plan-v1" {
        return Err(format!("Unsupported plan format: {}", plan.format));
    }
    let sr = plan.sample_rate.unwrap_or(44_100);
    if sr != 44_100 {
        return Err(format!("Unsupported sampleRate {sr} (expected 44100)"));
    }
    let tail = plan.tail_seconds.unwrap_or(0.5);
    let capacity = plan.voice_capacity.unwrap_or(24);
    let bpm = plan.bpm.unwrap_or(120.0);
    if !(plan.length_seconds > 0.0 && plan.length_seconds <= 120.0)
        || !(0.0..=30.0).contains(&tail)
        || !(1..=64).contains(&capacity)
        || !(20.0..=300.0).contains(&bpm)
    {
        return Err("Invalid plan header or render limits".to_string());
    }

    let active_frames = ((plan.length_seconds * 44_100.0).round() as usize).max(1);
    let tail_frames = (tail * 44_100.0).round() as usize;
    let total_frames = active_frames + tail_frames;

    let mut pool = VoicePool::new(capacity);
    pool.arena
        .load_rom_bytes(&bundle.pcm_bytes)
        .map_err(|e| format!("load PCM ROM: {e}"))?;

    if let Some(m) = plan.master.as_ref() {
        if let Some(c) = m.tuning_cents {
            pool.set_master_tuning(c);
        }
        if let Some(t) = m.transpose {
            pool.set_master_transpose(t);
        }
        let table = match m.intonation_id {
            Some(id) => Some(
                IntonationTable::by_id(id)
                    .cloned()
                    .ok_or_else(|| format!("Invalid intonationId {id}"))?,
            ),
            None => None,
        };
        pool.set_intonation(table, m.tonic, m.tonic_key_switching);
        if let Some(vid) = m.velocity_map_id {
            let map = ReceiveMap::factory_velocity(vid)
                .ok_or_else(|| format!("Invalid velocityMapId {vid}"))?;
            pool.set_receive_velocity_map(map);
        }
        if let Some(pid) = m.pressure_map_id {
            let map = ReceiveMap::factory_pressure(pid)
                .ok_or_else(|| format!("Invalid pressureMapId {pid}"))?;
            pool.set_receive_pressure_map(map);
        }
    }

    if let Some(a) = plan.audio.as_ref() {
        if let Some(f) = a.bus_folddown.as_ref() {
            pool.set_bus_folddown(f.b, f.c, f.d);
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
                pool.set_channel_output_pair(mapped, ch);
            }
        }
    }

    for part in &plan.channels {
        if let Some(solo) = solo_channels {
            if !solo.contains(&part.channel) {
                continue;
            }
        }
        if part.channel >= 16 {
            return Err(format!("Invalid channel {}", part.channel));
        }
        let (resolved_id, pf) = bundle.load_patch(&part.patch)?;
        let mut doc = ProgramDocument::from_patch_file(&resolved_id, &pf)?;
        if let Some(edits) = part.program_edits.as_ref() {
            for edit_val in edits {
                let normalized = normalize_program_edit(edit_val)?;
                doc.apply_edit(&normalized, None)?;
            }
        }
        let bank_key = resolved_id
            .split(':')
            .next()
            .unwrap_or("")
            .to_lowercase();
        let patch_cfg = doc.compile(&mut pool.arena, |name| {
            bundle.load_ram_wav_for_bank(&bank_key, name)
        })?;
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

    if let Some(fx) = plan.effect.as_ref() {
        apply_plan_effect(fx, &bundle.effects, &mut pool)?;
    }

    pool.set_tempo(bpm as f32);
    pool.start_clock();

    let mut resolved = Vec::with_capacity(plan.events.len());
    for (i, ev) in plan.events.iter().enumerate() {
        let r = ev
            .resolve(0, 0, i as u64)
            .map_err(|e| format!("Invalid event #{i}: {e}"))?;
        if let Some(solo) = solo_channels {
            let is_global = matches!(
                r.kind,
                ScheduledEventKind::FxWetDry
                    | ScheduledEventKind::FxController
                    | ScheduledEventKind::IntonationTonic
            );
            if !is_global && !solo.contains(&r.channel) {
                continue;
            }
        }
        resolved.push(r);
    }
    let mut queue = ScheduledEventQueue::from_events(resolved);

    let mut left = Vec::with_capacity(total_frames);
    let mut right = Vec::with_capacity(total_frames);

    let mut peak_l = 0.0f32;
    let mut peak_r = 0.0f32;
    let mut sum_sq_l = 0.0f64;
    let mut sum_sq_r = 0.0f64;
    let mut sum_l = 0.0f64;
    let mut sum_r = 0.0f64;
    let mut clip_count = 0usize;
    let mut nan_count = 0usize;
    let mut first_nz: Option<usize> = None;
    let mut bus_sq = [0.0f64; 4];
    let mut tail_sq = 0.0f64;

    for i in 0..total_frames {
        let frame_idx = i as u64;
        while let Some(ev) = queue.pop_if_due(frame_idx) {
            pool.apply_scheduled_event(ev);
        }
        let mb = pool.render_multi_bus_frame();
        let l = mb.mix.left;
        let r = mb.mix.right;
        if !l.is_finite() || !r.is_finite() {
            nan_count += 1;
        }
        let lc = if l.is_finite() { l } else { 0.0 };
        let rc = if r.is_finite() { r } else { 0.0 };
        if lc.abs() > 1.0 {
            clip_count += 1;
        }
        if rc.abs() > 1.0 {
            clip_count += 1;
        }
        peak_l = peak_l.max(lc.abs());
        peak_r = peak_r.max(rc.abs());
        sum_sq_l += (lc as f64) * (lc as f64);
        sum_sq_r += (rc as f64) * (rc as f64);
        sum_l += lc as f64;
        sum_r += rc as f64;
        if first_nz.is_none() && (lc.abs() > 1e-6 || rc.abs() > 1e-6) {
            first_nz = Some(i);
        }
        bus_sq[0] += 0.5 * ((mb.dry_a.left as f64).powi(2) + (mb.dry_a.right as f64).powi(2));
        bus_sq[1] += 0.5 * ((mb.dry_b.left as f64).powi(2) + (mb.dry_b.right as f64).powi(2));
        bus_sq[2] += 0.5 * ((mb.dry_c.left as f64).powi(2) + (mb.dry_c.right as f64).powi(2));
        bus_sq[3] += 0.5 * ((mb.dry_d.left as f64).powi(2) + (mb.dry_d.right as f64).powi(2));
        if i >= active_frames {
            tail_sq += 0.5 * ((lc as f64).powi(2) + (rc as f64).powi(2));
        }
        left.push(lc);
        right.push(rc);
    }

    if let Some(wav_path) = out_wav {
        write_stereo_wav_16(wav_path, &left, &right, sr)?;
    }

    Ok(WaveformMetrics {
        sample_rate: sr,
        total_frames,
        duration_sec: (total_frames as f64) / (sr as f64),
        peak_left: peak_l,
        peak_right: peak_r,
        rms_left_db: rms_db(sum_sq_l, total_frames),
        rms_right_db: rms_db(sum_sq_r, total_frames),
        clip_count,
        nan_count,
        dc_offset_left: (sum_l / (total_frames as f64)) as f32,
        dc_offset_right: (sum_r / (total_frames as f64)) as f32,
        first_non_zero_frame: first_nz,
        per_bus_rms: BusRms {
            a: rms_db(bus_sq[0], total_frames),
            b: rms_db(bus_sq[1], total_frames),
            c: rms_db(bus_sq[2], total_frames),
            d: rms_db(bus_sq[3], total_frames),
        },
        tail_rms_db: rms_db(tail_sq, tail_frames),
        spectral_centroid_curve: Vec::new(),
        fundamental_hz: None,
    })
}
