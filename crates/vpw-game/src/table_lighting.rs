use super::{Value, VbResult};
use vpw_table::geometry::LightingSettings;

pub fn get(settings: LightingSettings, name: &str) -> Option<Value> {
    let number = |v: f32| Value::Double(f64::from(v));
    Some(match name {
        // VPX quantizeUnsignedPercent uses 101 bins, including both endpoints.
        "nightday" => Value::Long(((settings.global * 101.0) as i32).clamp(0, 100)),
        "lightambient" => Value::Long(settings.ambient as i32),
        "light0emission" => Value::Long(settings.emission as i32),
        "lightheight" => number(settings.height),
        "lightrange" => number(settings.range),
        "lightemissionscale" => number(settings.light_scale),
        "environmentemissionscale" => number(settings.env_scale),
        "bloomstrength" => number(settings.bloom_strength),
        _ => return None,
    })
}

pub fn set(settings: &mut LightingSettings, name: &str, value: Value) -> VbResult<()> {
    match name {
        "nightday" => settings.global = value.to_int()?.clamp(0, 100) as f32 / 100.0,
        "lightambient" => settings.ambient = value.to_int()? as u32,
        "light0emission" => settings.emission = value.to_int()? as u32,
        "lightheight" => settings.height = value.to_number()? as f32,
        "lightrange" => settings.range = value.to_number()? as f32,
        "lightemissionscale" => settings.light_scale = value.to_number()? as f32,
        "environmentemissionscale" => settings.env_scale = value.to_number()? as f32,
        "bloomstrength" => settings.bloom_strength = value.to_number()? as f32,
        _ => {}
    }
    Ok(())
}
