//! Persistent player preferences. Table lighting remains the authoring baseline.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ToneCurve {
    #[default]
    Table,
    Reinhard,
    AgX,
    Filmic,
    Neutral,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Graphics {
    pub resolution: u8,
    pub adaptive: bool,
    pub shadows: bool,
    pub occlusion: bool,
    pub reflections: bool,
    pub indirect: bool,
    pub bloom: bool,
    pub tone_curve: ToneCurve,
    pub exposure: u8,
}

impl Default for Graphics {
    fn default() -> Self {
        Self::HIGH
    }
}

impl Graphics {
    pub const HIGH: Self = Self {
        resolution: 100,
        adaptive: true,
        shadows: true,
        occlusion: true,
        reflections: true,
        indirect: true,
        bloom: true,
        tone_curve: ToneCurve::Table,
        exposure: 100,
    };
    pub const MEDIUM: Self = Self {
        resolution: 85,
        occlusion: false,
        reflections: false,
        ..Self::HIGH
    };
    pub const LOW: Self = Self {
        resolution: 70,
        shadows: false,
        indirect: false,
        bloom: false,
        ..Self::MEDIUM
    };
    pub const PRESETS: [(&'static str, Self); 3] = [
        ("Low", Self::LOW),
        ("Medium", Self::MEDIUM),
        ("High", Self::HIGH),
    ];

    pub fn read(settings: &Value) -> Self {
        let mut graphics: Self =
            serde_json::from_value(settings["graphics"].clone()).unwrap_or_default();
        graphics.resolution = graphics.resolution.clamp(40, 100);
        graphics.exposure = graphics.exposure.clamp(50, 150);
        // Older saves and the platform adapter share this preference.
        graphics.adaptive = settings["adaptive"].as_bool().unwrap_or(graphics.adaptive);
        graphics
    }

    pub fn change(settings: &mut Value, key: &str) {
        let mut options = Self::read(settings);
        if let Some((_, preset)) = Self::PRESETS.iter().find(|(name, _)| *name == key) {
            options = *preset;
            settings["flat"] = Value::Bool(false);
        } else {
            match key {
                "flat" => {
                    settings["flat"] = Value::Bool(!settings["flat"].as_bool().unwrap_or(false))
                }
                "resolution" => {
                    options.resolution = match options.resolution {
                        100 => 85,
                        85 => 70,
                        70 => 55,
                        _ => 100,
                    }
                }
                "adaptive" => options.adaptive ^= true,
                "shadows" => options.shadows ^= true,
                "occlusion" => options.occlusion ^= true,
                "reflections" => options.reflections ^= true,
                "indirect" => options.indirect ^= true,
                "bloom" => options.bloom ^= true,
                "exposure" => {
                    options.exposure = match options.exposure {
                        100 => 125,
                        125 => 150,
                        150 => 50,
                        50 => 75,
                        _ => 100,
                    }
                }
                "tone" => {
                    use ToneCurve::*;
                    options.tone_curve = match options.tone_curve {
                        Table => Reinhard,
                        Reinhard => AgX,
                        AgX => Filmic,
                        Filmic => Neutral,
                        Neutral => Table,
                    };
                }
                _ => return,
            }
        }
        settings["adaptive"] = Value::Bool(options.adaptive);
        settings["graphics"] = serde_json::json!(options);
    }
}
