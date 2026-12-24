use std::{error::Error, fs, path::Path};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PulseConfig {
    pub at_ms: f32,
    pub ms: f32,
    pub freq: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freq_end: Option<f32>,
    pub gain: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub pan: f32,
}

impl Default for PulseConfig {
    fn default() -> Self {
        Self {
            at_ms: 0.0,
            ms: 80.0,
            freq: 150.0,
            freq_end: None,
            gain: 1.0,
            attack_ms: 2.0,
            release_ms: 30.0,
            pan: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerPulse {
    pub mode: String,
    pub side: String,
    pub position: u8,
    pub amplitude: u8,
    pub frequency: u8,
    pub ms: u64,
}

impl Default for TriggerPulse {
    fn default() -> Self {
        Self {
            mode: "vibration".to_string(),
            side: "auto".to_string(),
            position: 0,
            amplitude: 8,
            frequency: 40,
            ms: 200,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LightColor {
    Named(String),
    Rgb([u8; 3]),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LightPulse {
    pub color: LightColor,
    pub scale: f32,
    pub ms: u64,
    pub blink_ms: u64,
}

impl Default for LightPulse {
    fn default() -> Self {
        Self {
            color: LightColor::Named("team".to_string()),
            scale: 1.0,
            ms: 1000,
            blink_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Effect {
    pub enabled: bool,
    pub gain: f32,
    pub cooldown_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pulses: Vec<PulseConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<TriggerPulse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lightbar: Option<LightPulse>,
}

impl Default for Effect {
    fn default() -> Self {
        Self {
            enabled: true,
            gain: 1.0,
            cooldown_ms: 0,
            pattern: None,
            pulses: Vec::new(),
            trigger: None,
            lightbar: None,
        }
    }
}

fn effect(pattern: &str, gain: f32, cooldown_ms: u64) -> Effect {
    Effect {
        gain,
        cooldown_ms,
        pattern: Some(pattern.to_string()),
        ..Effect::default()
    }
}

fn light(color: LightColor, scale: f32, ms: u64, blink_ms: u64) -> Option<LightPulse> {
    Some(LightPulse {
        color,
        scale,
        ms,
        blink_ms,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub hit: Effect,
    pub other_hit: Effect,
    pub crossbar: Effect,
    pub save: Effect,
    pub demo: Effect,
    pub demoed: Effect,
    pub goal_for: Effect,
    pub goal_against: Effect,
    pub countdown: Effect,
    pub round_start: Effect,
    pub win: Effect,
    pub loss: Effect,
    pub land: Effect,
    pub jump: Effect,
    pub air_jump: Effect,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            hit: Effect {
                trigger: Some(TriggerPulse {
                    frequency: 60,
                    ms: 120,
                    ..TriggerPulse::default()
                }),
                ..effect("thump", 1.0, 60)
            },
            other_hit: Effect {
                enabled: false,
                ..effect("click", 0.15, 60)
            },
            crossbar: effect("ping", 0.9, 200),
            save: effect("double", 0.6, 500),
            demo: Effect {
                trigger: Some(TriggerPulse::default()),
                ..effect("crash", 1.0, 300)
            },
            demoed: Effect {
                lightbar: Some(LightPulse {
                    scale: 0.08,
                    ms: 3000,
                    ..LightPulse::default()
                }),
                ..effect("rumble", 1.0, 300)
            },
            goal_for: Effect {
                lightbar: Some(LightPulse {
                    ms: 1500,
                    blink_ms: 120,
                    ..LightPulse::default()
                }),
                ..effect("rise", 1.0, 2000)
            },
            goal_against: effect("heavy", 0.8, 2000),
            countdown: effect("ticks", 0.6, 3500),
            round_start: effect("swell", 0.9, 1000),
            win: Effect {
                lightbar: light(LightColor::Rgb([0, 255, 0]), 1.0, 4000, 200),
                ..effect("fanfare", 0.9, 5000)
            },
            loss: Effect {
                lightbar: light(LightColor::Rgb([255, 0, 0]), 0.4, 4000, 0),
                ..effect("fall", 0.9, 5000)
            },
            land: effect("thud", 0.8, 150),
            jump: effect("tap", 0.9, 80),
            air_jump: effect("snap", 0.8, 80),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Scale {
    pub min: f32,
    pub full: f32,
    pub min_gain: f32,
}

impl Default for Scale {
    fn default() -> Self {
        Self {
            min: 0.0,
            full: 60.0,
            min_gain: 0.25,
        }
    }
}

impl Scale {
    pub fn strength(&self, value: f32) -> Option<f32> {
        if value < self.min {
            return None;
        }
        let span = (self.full - self.min).max(0.001);
        let position = ((value - self.min) / span).clamp(0.0, 1.0);
        Some(self.min_gain + (1.0 - self.min_gain) * position)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Scales {
    pub hit_kmh: Scale,
    pub crossbar_force: Scale,
    pub land_air_ms: Scale,
}

impl Default for Scales {
    fn default() -> Self {
        Self {
            hit_kmh: Scale::default(),
            crossbar_force: Scale {
                min: 0.0,
                full: 2500.0,
                min_gain: 0.4,
            },
            land_air_ms: Scale {
                min: 500.0,
                full: 2000.0,
                min_gain: 0.35,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerConfig {
    pub enabled: bool,
    pub freq: f32,
    pub gain: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<TriggerPulse>,
}

impl Default for LayerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            freq: 60.0,
            gain: 0.25,
            attack_ms: 40.0,
            release_ms: 120.0,
            trigger: Some(TriggerPulse {
                amplitude: 3,
                frequency: 30,
                ms: 0,
                ..TriggerPulse::default()
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Layers {
    pub boost: LayerConfig,
    pub supersonic: LayerConfig,
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            boost: LayerConfig::default(),
            supersonic: LayerConfig {
                enabled: true,
                freq: 110.0,
                gain: 0.12,
                attack_ms: 80.0,
                release_ms: 150.0,
                trigger: None,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HidConfig {
    pub enabled: bool,
    pub team_color: bool,
    pub idle_color: Option<[u8; 3]>,
    pub light_gamma: f32,
}

impl Default for HidConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            team_color: true,
            idle_color: Some([0, 0, 255]),
            light_gamma: 2.2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct InputConfig {
    pub jump_button: Option<String>,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            jump_button: Some("cross".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LookConfig {
    pub language: Option<String>,
    pub transparency: bool,
    pub system_accent: bool,
}

impl Default for LookConfig {
    fn default() -> Self {
        Self {
            language: None,
            transparency: true,
            system_accent: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    pub check: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self { check: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub stats_url: String,
    pub device: String,
    pub player_name: Option<String>,
    pub master_gain: f32,
    pub scorer_gain: f32,
    pub scales: Scales,
    pub hid: HidConfig,
    pub input: InputConfig,
    pub look: LookConfig,
    pub update: UpdateConfig,
    pub effects: Effects,
    pub layers: Layers,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            stats_url: "ws://127.0.0.1:49124".to_string(),
            device: "DualSense".to_string(),
            player_name: None,
            master_gain: 1.0,
            scorer_gain: 1.3,
            scales: Scales::default(),
            hid: HidConfig::default(),
            input: InputConfig::default(),
            look: LookConfig::default(),
            update: UpdateConfig::default(),
            effects: Effects::default(),
            layers: Layers::default(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, Box<dyn Error>> {
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    pub fn load_or_create(path: &Path) -> Result<Self, Box<dyn Error>> {
        if !path.exists() {
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
            Self::default().save(path)?;
        }
        Self::load(path)
    }

    pub fn save(&self, path: &Path) -> Result<(), Box<dyn Error>> {
        let draft = path.with_extension("json.tmp");
        fs::write(&draft, serde_json::to_string_pretty(self)? + "\n")?;
        fs::rename(&draft, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_never_exposes_a_partial_file() {
        let folder = std::env::temp_dir().join(format!("sense-league-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("config.json");
        Config::default().save(&path).unwrap();
        let writer = std::thread::spawn({
            let path = path.clone();
            move || (0..300).all(|_| Config::default().save(&path).is_ok())
        });
        let mut failures = Vec::new();
        while !writer.is_finished() {
            if let Err(error) = Config::load(&path) {
                failures.push(error.to_string());
            }
        }
        let saved = writer.join().unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert!(
            failures.is_empty(),
            "{} bad reads: {}",
            failures.len(),
            failures[0]
        );
        assert!(saved);
    }
}
