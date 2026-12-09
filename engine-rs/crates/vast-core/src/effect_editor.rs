//! Factory effect catalog (`factory-effects.json`) and live `EffectDocument` editor.
//! 1:1 port of Swift `FactoryEffectCatalog.swift` and `EffectEditor.swift`.

use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::effect::{
    EffectWetCommandPair, EffectWetRateModel, GlobalEffectConfig, GlobalEffectKind,
};

// MARK: - FactoryEffectCatalog

#[derive(Debug, Clone, Deserialize)]
struct FactoryEffectTableJson {
    schema: String,
    objects: Vec<FactoryEffectObjectJson>,
}

#[derive(Debug, Clone, Deserialize)]
struct FactoryEffectObjectJson {
    id: i32,
    name: String,
    configuration_id: i32,
    parameter_words: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactoryEffectPreset {
    pub id: i32,
    pub name: String,
    pub configuration_id: i32,
    pub parameter_words: Vec<i32>,
}

impl FactoryEffectPreset {
    pub fn config(&self, wet_dry_percent: i32) -> GlobalEffectConfig {
        let clamped = wet_dry_percent.clamp(0, 100);
        let wet_dry = (clamped as f32) / 100.0;
        let mut decoded = if GlobalEffectConfig::can_decode_original_words(
            self.configuration_id,
            &self.parameter_words,
        ) {
            GlobalEffectConfig::decoded_original(
                self.configuration_id,
                &self.parameter_words,
                self.id,
                &self.name,
                wet_dry,
            )
        } else {
            let mut d = GlobalEffectConfig::disabled();
            d.preset_id = self.id;
            d.preset_name = self.name.clone();
            d.configuration_id = self.configuration_id;
            d.parameter_words = self.parameter_words.clone();
            d.wet_dry = wet_dry;
            d
        };
        decoded.original_wet_dry_percent = Some(clamped);
        if decoded.kind != GlobalEffectKind::Disabled {
            decoded.wet_rate_model = EffectWetRateModel::ServiceClockZeroOrderHoldModel;
        }
        decoded.bind_original_wet_gain(Some(EffectWetCommandPair::from_base(clamped)));
        decoded
    }
}

#[derive(Debug, Clone, Default)]
pub struct FactoryEffectCatalog {
    pub presets: Vec<FactoryEffectPreset>,
    by_id: HashMap<i32, usize>,
}

impl FactoryEffectCatalog {
    pub fn from_presets(presets: Vec<FactoryEffectPreset>) -> Self {
        let mut by_id = HashMap::with_capacity(presets.len());
        for (i, p) in presets.iter().enumerate() {
            by_id.insert(p.id, i);
        }
        Self { presets, by_id }
    }

    pub fn from_json_str(json_str: &str) -> Result<Self, String> {
        let table: FactoryEffectTableJson =
            serde_json::from_str(json_str).map_err(|e| format!("parse factory-effects.json: {e}"))?;
        if table.schema != "k2vx-setup-v5-factory-effects-v1" {
            return Err(format!("Unexpected factory-effects schema: {}", table.schema));
        }
        let presets = table
            .objects
            .into_iter()
            .map(|o| FactoryEffectPreset {
                id: o.id,
                name: o.name,
                configuration_id: o.configuration_id,
                parameter_words: o.parameter_words,
            })
            .collect();
        Ok(Self::from_presets(presets))
    }

    pub fn preset(&self, id: i32) -> Option<&FactoryEffectPreset> {
        self.by_id.get(&id).map(|&i| &self.presets[i])
    }

    pub fn preset_by_name(&self, name: &str) -> Option<&FactoryEffectPreset> {
        let low = name.to_ascii_lowercase();
        self.presets.iter().find(|p| p.name.to_ascii_lowercase() == low)
    }
}

// MARK: - EffectParameterSpec & EffectEditMetadata

pub const EFFECT_CONFIG_NAMES: [&str; 27] = [
    "No Effect",
    "Stereo Chorus",
    "Stereo Flange",
    "Stereo Delay",
    "4-Tap Delay",
    "Ultimate Reverb",
    "Room Simulator",
    "Gated Reverb",
    "Reverse Reverb",
    "Parametric EQ",
    "Graphic EQ",
    "Parametric EQ + Delay + Mixer",
    "Parametric EQ + Chorus + Mixer",
    "Chorus + Room + Mixer",
    "Delay + Room + Mixer",
    "Chorus + Hall + Mixer",
    "Delay + Hall + Mixer",
    "EQ + Gated Reverb + Mixer",
    "EQ + Reverse Reverb + Mixer",
    "Parametric EQ + Chorus + Delay + Mixer",
    "Parametric EQ + Flange + Delay + Mixer",
    "Chorus + Delay + Room + Mixer",
    "Flange + Delay + Room + Mixer",
    "Chorus + Delay + Hall + Mixer",
    "Flange + Delay + Hall + Mixer",
    "EQ + Chorus + 4-Tap Delay + Mixer",
    "EQ + Flange + 4-Tap Delay + Mixer",
];

#[derive(Debug, Clone)]
pub struct EffectParameterSpec {
    pub index: usize,
    pub word_index: usize,
    pub label: &'static str,
    pub configuration_id: i32,
    pub routine: u32,
    pub min: i32,
    pub max: i32,
    pub unit: &'static str,
    pub choices: Option<&'static [&'static str]>,
}

impl EffectParameterSpec {
    pub fn new(configuration_id: i32, index: usize) -> Self {
        let row = (configuration_id - 1) as usize;
        let word_index = GlobalEffectConfig::SERIALIZED_WORD_INDICES[row][index];
        let label = GlobalEffectConfig::EDITOR_LABELS[row][index];
        let routine = GlobalEffectConfig::ORIGINAL_FORMATTER_ROUTINES[row][index];
        let (max, unit, choices): (i32, &'static str, Option<&'static [&'static str]>) = match routine {
            0x118e7e => (14, "Hz", None),
            0x118f36 => (21, "Hz", None),
            0x11916a => (28, "Hz", None),
            0x118f92 => (22, "Hz", None),
            0x118e1e => (12, "dB", None),
            0x119308 | 0x119364 => (
                if matches!(configuration_id, 15 | 17 | 22 | 23 | 24 | 25) { 147 } else { 222 },
                "ms",
                None,
            ),
            0x118c86 => (10, "%", None),
            0x118c2a => (10, "", None),
            0x119222 => (60, "ms", None),
            0x118c58 | 0x118cfe => (10, "ms", None),
            0x119250 => (65, "", None),
            0x1192da => (99, "%", None),
            0x1191c6 => (30, "s", None),
            0x118bfc | 0x118bce => (9, "", None),
            0x11927e => (70, "ms", None),
            0x118b74 => (4, "", Some(&["Studio", "Chamber", "Club", "Hall", "Arena"])),
            0x118fee => (23, "s", None),
            0x118b08 => (2, "", Some(&["Front", "Mid", "Back"])),
            0x1192ac => (80, "ms", None),
            0x118ae4 => (1, "", Some(&["Flat", "Decay"])),
            0x118dc2 => (11, "ms", None),
            0x118a9c => (1, "", Some(&["EQ", "Dry"])),
            0x118b3e => (2, "", Some(&["Wrm", "Sft", "Brt"])),
            0x118d62 => (11, "s", None),
            0x118eda => (21, "s", None),
            _ => (10, "", None),
        };
        Self {
            index,
            word_index,
            label,
            configuration_id,
            routine,
            min: 0,
            max,
            unit,
            choices,
        }
    }

    pub fn stored_max(&self) -> i32 {
        if matches!(self.routine, 0x119308 | 0x119364) {
            222
        } else {
            self.max
        }
    }

    pub fn specs_for_config(configuration_id: i32) -> Vec<Self> {
        if !(1..=27).contains(&configuration_id) {
            return Vec::new();
        }
        let row = (configuration_id - 1) as usize;
        (0..GlobalEffectConfig::EDITOR_LABELS[row].len())
            .map(|i| Self::new(configuration_id, i))
            .collect()
    }
}

// MARK: - EffectDocument

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectDocument {
    pub source_id: String,
    pub name: String,
    pub configuration_id: i32,
    pub words: Vec<i32>,
    pub wet_dry_percent: i32,
    pub is_dirty: bool,
}

impl EffectDocument {
    pub fn from_config(config: &GlobalEffectConfig) -> Self {
        let configuration_id = if (1..=27).contains(&config.configuration_id) {
            config.configuration_id
        } else {
            1
        };
        let source_id = if config.preset_id > 0 {
            format!("factory:{}", config.preset_id)
        } else {
            "custom".to_string()
        };
        let name = if config.preset_name.is_empty() {
            EFFECT_CONFIG_NAMES[(configuration_id - 1) as usize]
                .chars()
                .take(32)
                .collect()
        } else {
            config.preset_name.clone()
        };
        let mut words: Vec<i32> = config.parameter_words.iter().copied().take(21).collect();
        words.resize(21, 0);
        let wet_dry_percent = config
            .original_wet_dry_percent
            .unwrap_or_else(|| (config.wet_dry.clamp(0.0, 1.0) * 100.0).round() as i32);
        Self {
            source_id,
            name,
            configuration_id,
            words,
            wet_dry_percent,
            is_dirty: false,
        }
    }

    pub fn from_preset(preset: &FactoryEffectPreset, wet_dry_percent: i32) -> Self {
        Self::from_config(&preset.config(wet_dry_percent))
    }

    pub fn from_configuration_id(
        configuration_id: i32,
        factory_effects: &FactoryEffectCatalog,
    ) -> Result<Self, String> {
        if !(1..=27).contains(&configuration_id) {
            return Err("configurationId must be 1..=27".to_string());
        }
        if let Some(preset) = factory_effects
            .presets
            .iter()
            .find(|p| p.configuration_id == configuration_id)
        {
            return Ok(Self::from_preset(preset, 50));
        }
        let mut doc = Self::from_config(&GlobalEffectConfig::disabled());
        doc.configuration_id = configuration_id;
        doc.name = EFFECT_CONFIG_NAMES[(configuration_id - 1) as usize]
            .chars()
            .take(32)
            .collect();
        doc.wet_dry_percent = 50;
        for spec in EffectParameterSpec::specs_for_config(configuration_id) {
            doc.words[spec.word_index] = spec.max / 2;
        }
        Ok(doc)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(1..=27).contains(&self.configuration_id) {
            return Err("configurationId must be 1..=27".to_string());
        }
        if self.name.is_empty() || self.name.len() > 32 || self.name.trim().is_empty() {
            return Err("Effect name must be 1..=32 printable characters".to_string());
        }
        if !(0..=100).contains(&self.wet_dry_percent) {
            return Err("wetDryPercent must be 0..=100".to_string());
        }
        if self.words.len() != 21 {
            return Err("Expected 21 serialized words".to_string());
        }
        for spec in EffectParameterSpec::specs_for_config(self.configuration_id) {
            let v = self.words[spec.word_index];
            if !(spec.min..=spec.stored_max()).contains(&v) {
                return Err(format!("{} must be {}..={}", spec.label, spec.min, spec.stored_max()));
            }
        }
        Ok(())
    }

    pub fn apply_edit(
        &mut self,
        edit: &Map<String, Value>,
        factory_effects: &FactoryEffectCatalog,
    ) -> Result<(), String> {
        let parse_int = |v: &Value| -> Result<i32, String> {
            v.as_i64()
                .map(|n| n as i32)
                .or_else(|| {
                    v.as_f64()
                        .filter(|f| f.is_finite() && f.fract() == 0.0)
                        .map(|f| f as i32)
                })
                .ok_or_else(|| "Expected integer".to_string())
        };
        if edit.is_empty() {
            return Err("Empty effect edit".to_string());
        }
        let mut next = self.clone();
        if let Some(v) = edit.get("configurationId") {
            let id = parse_int(v)?;
            if id != self.configuration_id {
                next.words = Self::from_configuration_id(id, factory_effects)?.words;
                next.configuration_id = id;
            }
        }
        if let Some(v) = edit.get("name") {
            next.name = v.as_str().ok_or("Expected effect name")?.to_string();
        }
        if let Some(v) = edit.get("wetDryPercent") {
            next.wet_dry_percent = parse_int(v)?;
        }
        if let Some(v) = edit.get("words") {
            let arr = v.as_array().ok_or("Expected serialized words")?;
            let mut words = Vec::with_capacity(arr.len());
            for item in arr {
                words.push(parse_int(item)?);
            }
            let specs = EffectParameterSpec::specs_for_config(next.configuration_id);
            for spec in &specs {
                if let Some(&val) = words.get(spec.word_index) {
                    if val != next.words[spec.word_index] && !(spec.min..=spec.max).contains(&val) {
                        return Err(format!("{} must be {}..={}", spec.label, spec.min, spec.max));
                    }
                }
            }
            next.words = words;
        }
        next.validate()?;
        if let Some(v) = edit.get("params") {
            let rows = v.as_array().ok_or("Expected parameter array")?;
            let specs = EffectParameterSpec::specs_for_config(next.configuration_id);
            for row in rows {
                let obj = row.as_object().ok_or("Invalid effect parameter")?;
                let val_field = obj.get("value").ok_or("Invalid effect parameter")?;
                let index = obj.get("index").map(&parse_int).transpose()?.map(|x| x as usize);
                let word_index = obj.get("wordIndex").map(&parse_int).transpose()?.map(|x| x as usize);
                if index.is_none() && word_index.is_none() {
                    return Err("Unknown effect parameter index".to_string());
                }
                let spec = specs
                    .iter()
                    .find(|s| {
                        index.map(|i| s.index == i).unwrap_or(true)
                            && word_index.map(|w| s.word_index == w).unwrap_or(true)
                    })
                    .ok_or("Unknown effect parameter index")?;
                let ordinal = parse_int(val_field)?;
                if !(spec.min..=spec.max).contains(&ordinal) {
                    return Err(format!("{} must be {}..={}", spec.label, spec.min, spec.max));
                }
                next.words[spec.word_index] = ordinal;
            }
        }
        next.is_dirty = true;
        *self = next;
        Ok(())
    }

    pub fn compile(&self, preset_id: Option<i32>) -> GlobalEffectConfig {
        let mut config = GlobalEffectConfig::decoded_original(
            self.configuration_id,
            &self.words,
            preset_id.unwrap_or(0),
            &self.name,
            (self.wet_dry_percent as f32) / 100.0,
        );
        config.original_wet_dry_percent = Some(self.wet_dry_percent);
        if config.kind != GlobalEffectKind::Disabled {
            config.wet_rate_model = EffectWetRateModel::ServiceClockZeroOrderHoldModel;
        }
        config.bind_original_wet_gain(Some(EffectWetCommandPair::from_base(self.wet_dry_percent)));
        config
    }
}

pub fn effect_schema_json() -> Value {
    let configurations: Vec<Value> = (0..27usize)
        .map(|row| {
            let cfg_id = (row + 1) as i32;
            let labels = GlobalEffectConfig::EDITOR_LABELS[row];
            let params: Vec<Value> = (0..labels.len())
                .map(|idx| {
                    let spec = EffectParameterSpec::new(cfg_id, idx);
                    serde_json::json!({
                        "index": spec.index,
                        "wordIndex": spec.word_index,
                        "label": spec.label,
                        "formatterHex": format!("0x{:X}", spec.routine),
                        "min": spec.min,
                        "max": spec.max,
                        "unit": spec.unit,
                        "choices": spec.choices,
                    })
                })
                .collect();
            let ctls = GlobalEffectConfig::documented_controllers(cfg_id);
            serde_json::json!({
                "id": cfg_id,
                "name": EFFECT_CONFIG_NAMES[row],
                "kind": format!("{:?}", GlobalEffectConfig::ORIGINAL_KINDS[row]),
                "parameters": params,
                "realtimeControllers": ctls,
            })
        })
        .collect();
    serde_json::json!({
        "configurations": configurations,
    })
}
