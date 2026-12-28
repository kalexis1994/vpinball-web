//! Authored render options shared by the static and moving geometry paths.
use super::{Mesh, MeshKind};
use std::collections::HashMap;
use vpin::vpx::{
    VPX,
    gameitem::{GameItemEnum as Item, light::ShadowMode},
};

#[derive(Debug, Clone, Copy)]
pub struct ProbeSurface {
    pub reflected: bool,
    pub strength: f32,
    pub shadow_light: [f32; 4],
}

impl Default for ProbeSurface {
    fn default() -> Self {
        Self {
            reflected: true,
            strength: 0.0,
            shadow_light: [0.0; 4],
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct TableEffects {
    pub ao_scale: f32,
    pub surfaces: HashMap<String, ProbeSurface>,
    /// Light position and emitter radius, including lights hidden by a bake.
    pub shadow_lights: HashMap<String, [f32; 4]>,
}

impl TableEffects {
    pub fn from_table(table: &VPX) -> Self {
        let mut effects = Self::default();
        let settings = &table.gamedata;
        if settings.use_ao != Some(0) && settings.ao_scale.is_finite() {
            effects.ao_scale = settings.ao_scale.max(0.0);
        }
        for item in &table.gameitems {
            let Item::Light(light) = item else { continue };
            if !matches!(light.shadows, Some(ShadowMode::RaytracedBallShadows)) {
                continue;
            }
            let (x, y) = (light.center.x, light.center.y);
            let z = crate::builtin::surface_height(&table.gameitems, &light.surface, x, y);
            // Light::GetDefaultLightRadius for versions preceding LTRA.
            let radius = if light.is_bulb_light {
                0.45 * light.mesh_radius
            } else {
                10.0
            };
            effects.shadow_lights.insert(
                light.name.to_ascii_lowercase(),
                [x, y, z + light.height.unwrap_or_default(), radius.max(0.01)],
            );
        }
        for item in &table.gameitems {
            let mut surface = ProbeSurface::default();
            let (name, enabled) = match item {
                Item::Primitive(p) => {
                    if p.reflection_probe
                        .as_deref()
                        .is_some_and(|n| n.eq_ignore_ascii_case("Playfield Reflections"))
                    {
                        surface.strength = p.reflection_strength.unwrap_or_default().max(0.0);
                    }
                    if let Some(light) = &p.light_map {
                        surface.shadow_light = effects.shadow_light(light);
                    }
                    (&p.name, p.is_reflection_enabled)
                }
                Item::HitTarget(t) => (&t.name, Some(t.is_reflection_enabled)),
                Item::Ramp(part) => (&part.name, part.is_reflection_enabled),
                Item::Wall(part) => (&part.name, part.is_reflection_enabled),
                Item::Gate(part) => (&part.name, part.is_reflection_enabled),
                Item::Spinner(part) => (&part.name, part.is_reflection_enabled),
                Item::Rubber(part) => (&part.name, part.is_reflection_enabled),
                Item::Bumper(part) => (&part.name, part.is_reflection_enabled),
                Item::Trigger(part) => (&part.name, part.is_reflection_enabled),
                Item::Flipper(part) => (&part.name, part.is_reflection_enabled),
                Item::Plunger(part) => (&part.name, part.is_reflection_enabled),
                _ => continue,
            };
            surface.reflected = enabled.unwrap_or(true) && surface.strength == 0.0;
            if !surface.reflected || surface.shadow_light[3] > 0.0 {
                effects.surfaces.insert(name.clone(), surface);
            }
        }
        effects
    }

    pub fn shadow_light(&self, name: &str) -> [f32; 4] {
        self.shadow_lights
            .get(&name.to_ascii_lowercase())
            .copied()
            .unwrap_or_default()
    }

    pub fn surface(&self, mesh: &Mesh) -> ProbeSurface {
        if matches!(mesh.kind, MeshKind::Playfield) {
            return ProbeSurface {
                reflected: false,
                ..Default::default()
            };
        }
        // Mesh builders suffix individual pieces such as flipper rubbers.
        self.surfaces
            .get(&mesh.name)
            .or_else(|| self.surfaces.get(mesh.name.rsplit_once(" (")?.0))
            .copied()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vpin::vpx::gameitem::{light::Light, primitive::Primitive};

    #[test]
    fn hidden_lamps_drive_baked_maps_independently_of_probe_membership() {
        let mut table = VPX::default();
        table.gameitems.push(Item::Primitive(Primitive {
            name: "Panel".into(),
            light_map: Some("gI1".into()),
            reflection_probe: Some("playfield reflections".into()),
            reflection_strength: Some(0.35),
            is_reflection_enabled: Some(true),
            ..Default::default()
        }));
        table.gameitems.push(Item::Light(Light {
            name: "Gi1".into(),
            visible: Some(false),
            shadows: Some(ShadowMode::RaytracedBallShadows),
            is_bulb_light: true,
            height: Some(60.0),
            mesh_radius: 20.0,
            ..Default::default()
        }));
        let effects = TableEffects::from_table(&table);
        let panel = effects.surfaces["Panel"];
        assert!(!panel.reflected);
        assert_eq!(panel.strength, 0.35);
        assert_eq!(panel.shadow_light[2..], [60.0, 9.0]);
        assert_eq!(effects.shadow_light("missing"), [0.0; 4]);
    }

    #[test]
    fn table_ao_respects_legacy_defaults_and_explicit_disable() {
        let mut table = VPX::default();
        for (setting, scale, expected) in [
            (Some(0), 2.0, 0.0),
            (Some(1), 0.0, 0.0),
            (Some(-1), 1.75, 1.75),
            (None, 1.5, 1.5),
            (Some(1), f32::NAN, 0.0),
        ] {
            table.gamedata.use_ao = setting;
            table.gamedata.ao_scale = scale;
            assert_eq!(TableEffects::from_table(&table).ao_scale, expected);
        }
    }
}
