use super::{Lighting, ToneMapper, Vec3, color};
use vpin::vpx::{color::Color, gamedata::GameData};

/// Unscaled PinTable properties. Keeping these values separate lets scripts
/// restore the room lights even after setting NightDay to zero.
#[derive(Clone, Copy, Debug)]
pub struct LightingSettings {
    pub global: f32,
    pub emission: u32,
    pub ambient: u32,
    pub light_scale: f32,
    pub env_scale: f32,
    pub range: f32,
    pub height: f32,
    pub bloom_strength: f32,
    right: f32,
    bottom: f32,
    exposure: f32,
    tone_mapper: ToneMapper,
    reflection_strength: f32,
}

impl LightingSettings {
    pub fn from_table(g: &GameData) -> Self {
        Self {
            global: g.global_emission_scale,
            emission: g.light0_emission.to_win_color(),
            ambient: g.light_ambient.to_win_color(),
            light_scale: g.light_emission_scale,
            env_scale: g.env_emission_scale,
            range: g.light_range,
            height: g.light_height,
            bloom_strength: g.bloom_strength,
            right: g.right,
            bottom: g.bottom,
            exposure: g.exposure.unwrap_or(1.0),
            tone_mapper: ToneMapper::from_table(g.tone_mapper.as_ref()),
            reflection_strength: g.playfield_reflection_strength,
        }
    }

    pub fn resolve(self) -> Lighting {
        let scale = self.light_scale * self.global;
        Lighting {
            lights: [
                Vec3::new(self.right * 0.5, self.bottom / 3.0, self.height),
                Vec3::new(self.right * 0.5, self.bottom * 2.0 / 3.0, self.height),
            ],
            emission: color(&Color::from_win_color(self.emission)).map(|c| c * scale),
            ambient: color(&Color::from_win_color(self.ambient)).map(|c| c * self.global),
            range: self.range,
            env_scale: self.env_scale * self.global,
            global: self.global,
            exposure: self.exposure,
            tone_mapper: self.tone_mapper,
            bloom_strength: self.bloom_strength,
            reflection_strength: self.reflection_strength,
        }
    }
}
