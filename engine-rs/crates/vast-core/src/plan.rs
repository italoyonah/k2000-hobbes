//! Complete `vast-plan-v1` offline & live schedule contract matching
//! `VASTPlanRenderer.swift`, `ScheduledEventQueue.swift`, and `@krz/hobbes`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

use crate::SAMPLE_RATE;

#[derive(Debug, Error)]
pub enum PlanError {
    #[error("unsupported vast-plan format: {0}")]
    UnsupportedFormat(String),
    #[error("invalid or conflicting event timing")]
    InvalidEventTiming,
    #[error("invalid scheduled event payload for {kind:?} on channel {channel}")]
    InvalidEventPayload { kind: ScheduledEventKind, channel: u8 },
    #[error("invalid channel index {0} (must be 0..15)")]
    InvalidChannel(u8),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VastPlan {
    #[serde(default = "default_format")]
    pub format: String,
    #[serde(default)]
    pub sample_rate: Option<u32>,
    #[serde(default)]
    pub bpm: Option<f64>,
    pub length_seconds: f64,
    #[serde(default)]
    pub tail_seconds: Option<f64>,
    #[serde(default)]
    pub voice_capacity: Option<usize>,
    #[serde(default)]
    pub master: Option<VastPlanMaster>,
    #[serde(default)]
    pub audio: Option<VastPlanAudio>,
    #[serde(default)]
    pub effect: Option<VastPlanEffect>,
    pub channels: Vec<VastPlanChannel>,
    pub events: Vec<ScheduledBridgeEvent>,
}

fn default_format() -> String {
    "vast-plan-v1".to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VastPlanMaster {
    #[serde(default)]
    pub tuning_cents: Option<f32>,
    #[serde(default)]
    pub transpose: Option<i32>,
    #[serde(default)]
    pub intonation_id: Option<i32>,
    #[serde(default)]
    pub tonic: Option<i32>,
    #[serde(default)]
    pub tonic_key_switching: Option<bool>,
    #[serde(default)]
    pub velocity_map_id: Option<i32>,
    #[serde(default)]
    pub pressure_map_id: Option<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BusFolddown {
    pub b: bool,
    pub c: bool,
    pub d: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VastPlanAudio {
    #[serde(default)]
    pub bus_folddown: Option<BusFolddown>,
    #[serde(default)]
    pub channel_output_pairs: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EffectControlMode {
    Auto,
    Program,
    Setup,
    Master,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectParamEdit {
    pub index: usize,
    pub value: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VastPlanEffect {
    #[serde(default)]
    pub mode: Option<EffectControlMode>,
    #[serde(default)]
    pub preset_id: Option<i32>,
    #[serde(default)]
    pub effect_id: Option<String>,
    #[serde(default)]
    pub wet_dry_percent: Option<i32>,
    #[serde(default)]
    pub bypassed: Option<bool>,
    #[serde(default)]
    pub config_id: Option<i32>,
    #[serde(default)]
    pub param_edits: Option<Vec<serde_json::Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VastPlanChannel {
    pub channel: u8,
    pub patch: String,
    #[serde(default, rename = "gainDB")]
    pub gain_db: Option<f32>,
    #[serde(default)]
    pub pan: Option<f32>,
    #[serde(default)]
    pub muted_layers: Option<Vec<usize>>,
    #[serde(default)]
    pub program_edits: Option<Vec<serde_json::Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScheduledEventKind {
    NoteOn,
    NoteOff,
    ControlSource,
    PolyPressure,
    FxController,
    FxWetDry,
    PitchBend,
    LayerMute,
    IntonationTonic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledBridgeEvent {
    #[serde(default)]
    pub sample_frame: Option<u64>,
    #[serde(default)]
    pub time_seconds: Option<f64>,
    pub kind: ScheduledEventKind,
    #[serde(default)]
    pub channel: Option<u8>,
    #[serde(default)]
    pub data1: Option<u16>,
    #[serde(default)]
    pub data2: Option<f32>,
    #[serde(default)]
    pub data3: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedEngineEvent {
    pub sample_frame: u64,
    pub seq: u64,
    pub stream_id: u32,
    pub epoch: u32,
    pub kind: ScheduledEventKind,
    pub channel: u8,
    pub data1: u16,
    pub data2: f32,
    pub data3: u32,
}

impl ScheduledBridgeEvent {
    pub fn resolve(
        &self,
        stream_id: u32,
        epoch: u32,
        seq: u64,
    ) -> Result<ResolvedEngineEvent, PlanError> {
        let frame = match (self.sample_frame, self.time_seconds) {
            (Some(_), Some(_)) => return Err(PlanError::InvalidEventTiming),
            (None, Some(t)) => {
                if !t.is_finite() || t < 0.0 {
                    return Err(PlanError::InvalidEventTiming);
                }
                (t * SAMPLE_RATE as f64).round() as u64
            }
            (Some(f), None) => f,
            (None, None) => 0,
        };
        let channel = self.channel.unwrap_or(0);
        if channel >= 16 {
            return Err(PlanError::InvalidChannel(channel));
        }
        let d2 = self.data2.unwrap_or(0.0);
        if !d2.is_finite() {
            return Err(PlanError::InvalidEventPayload {
                kind: self.kind,
                channel,
            });
        }
        let valid = match self.kind {
            ScheduledEventKind::NoteOn
            | ScheduledEventKind::NoteOff
            | ScheduledEventKind::PolyPressure
            | ScheduledEventKind::FxController => {
                self.data1.is_some_and(|v| v < 128)
                    && self.data2.is_some_and(|v| (0.0..=1.0).contains(&v))
            }
            ScheduledEventKind::ControlSource => {
                self.data1.is_some_and(|v| v < 256) && self.data2.is_some()
            }
            ScheduledEventKind::FxWetDry => self.data1.is_some_and(|v| v <= 100),
            ScheduledEventKind::PitchBend => {
                self.data2.is_some_and(|v| (-1.0..=1.0).contains(&v))
            }
            ScheduledEventKind::LayerMute => self.data3.is_some(),
            ScheduledEventKind::IntonationTonic => self.data1.is_some_and(|v| v < 12),
        };
        if !valid {
            return Err(PlanError::InvalidEventPayload {
                kind: self.kind,
                channel,
            });
        }
        Ok(ResolvedEngineEvent {
            sample_frame: frame,
            seq,
            stream_id,
            epoch,
            kind: self.kind,
            channel,
            data1: self.data1.unwrap_or(0),
            data2: d2,
            data3: self.data3.unwrap_or(0),
        })
    }
}

impl VastPlan {
    pub fn validate(&self) -> Result<(), PlanError> {
        if self.format != "vast-plan-v1" {
            return Err(PlanError::UnsupportedFormat(self.format.clone()));
        }
        for ch in &self.channels {
            if ch.channel >= 16 {
                return Err(PlanError::InvalidChannel(ch.channel));
            }
        }
        for (i, ev) in self.events.iter().enumerate() {
            ev.resolve(1, 0, i as u64)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_complete_vast_plan_v1_with_master_audio_effect_and_all_event_kinds() {
        let json = r#"{
            "format": "vast-plan-v1",
            "sampleRate": 44100,
            "bpm": 120.0,
            "lengthSeconds": 2.0,
            "tailSeconds": 0.75,
            "voiceCapacity": 24,
            "master": {
                "tuningCents": -12.5,
                "transpose": 0,
                "intonationId": 1,
                "tonic": 2,
                "tonicKeySwitching": false
            },
            "audio": {
                "busFolddown": { "b": true, "c": true, "d": true },
                "channelOutputPairs": { "0": "B" }
            },
            "effect": {
                "mode": "master",
                "presetId": 4,
                "wetDryPercent": 58,
                "bypassed": false,
                "paramEdits": [{ "index": 0, "value": 42 }]
            },
            "channels": [
                { "channel": 0, "patch": "rom:0x0001", "pan": -0.5, "gainDB": -6.0, "mutedLayers": [], "programEdits": [] }
            ],
            "events": [
                { "sampleFrame": 0, "channel": 0, "kind": "noteOn", "data1": 60, "data2": 0.8 },
                { "sampleFrame": 4410, "channel": 0, "kind": "controlSource", "data1": 1, "data2": 0.5 },
                { "sampleFrame": 8820, "channel": 0, "kind": "fxWetDry", "data1": 45 },
                { "sampleFrame": 13230, "channel": 0, "kind": "intonationTonic", "data1": 7 },
                { "timeSeconds": 0.5, "channel": 0, "kind": "noteOff", "data1": 60, "data2": 0.0 }
            ]
        }"#;
        let plan: VastPlan = serde_json::from_str(json).unwrap();
        plan.validate().unwrap();
        assert_eq!(plan.voice_capacity, Some(24));
        assert_eq!(plan.effect.as_ref().unwrap().mode, Some(EffectControlMode::Master));
        let off = plan.events[4].resolve(1, 0, 4).unwrap();
        assert_eq!(off.sample_frame, 22_050);
    }
}
