//! PinTable::ApplyLoadedVersionFixups uses the file version, independently
//! of the physics profile selected for the game.
use crate::flasher::BlendMode;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use vpin::vpx::{VPX, gameitem::GameItemEnum};

pub(super) type FlasherBlends = std::collections::HashMap<String, BlendMode>;

/// vpin 0.27 collapses ADDB to a boolean. Only nonzero records need a
/// second look, and only non-legacy values need to be kept.
pub(super) fn flasher_blends(table: &VPX, bytes: &[u8]) -> FlasherBlends {
    let mut blends = FlasherBlends::new();
    let mut file = None;
    for (index, item) in table.gameitems.iter().enumerate() {
        let GameItemEnum::Flasher(flasher) = item else {
            continue;
        };
        if !flasher.add_blend {
            continue;
        }
        let Some(storage) = file
            .get_or_insert_with(|| cfb::CompoundFile::open(Cursor::new(bytes)))
            .as_mut()
            .ok()
        else {
            break;
        };
        if let Ok(stream) = storage.open_stream(format!("/GameStg/GameItem{index}"))
            && let Ok(Some(mode)) = read_blend(stream)
            && mode != BlendMode::Add
        {
            blends.insert(flasher.name.clone(), mode);
        }
    }
    blends
}

fn read_blend(mut stream: impl Read + Seek) -> io::Result<Option<BlendMode>> {
    stream.seek(SeekFrom::Start(4))?;
    while let Some((tag, size)) = super::read_field_header(&mut stream)? {
        if &tag == b"ADDB" && size == 4 {
            let mut value = [0; 4];
            stream.read_exact(&mut value)?;
            return Ok(Some(BlendMode::from_number(i32::from_le_bytes(value))));
        }
        stream.seek(SeekFrom::Current(size.into()))?;
    }
    Ok(None)
}

/// vpin 0.27 gives an absent BLST the same value as an explicit 1.8.
/// Only inspect that ambiguous case. Preserve the parsed value on read errors.
pub(super) fn restore_bloom_default(table: &mut VPX, bytes: &[u8]) {
    if table.gamedata.bloom_strength == 1.8
        && let Ok(mut file) = cfb::CompoundFile::open(Cursor::new(bytes))
        && let Ok(stream) = file.open_stream("/GameStg/GameData")
        && let Ok(false) = has_bloom_strength(stream)
    {
        table.gamedata.bloom_strength = crate::geometry::Lighting::DEFAULT_BLOOM_STRENGTH;
    }
}

fn has_bloom_strength(mut stream: impl Read + Seek) -> io::Result<bool> {
    while let Some((tag, mut size)) = super::read_field_header(&mut stream)? {
        if &tag == b"BLST" && size == 4 {
            return Ok(true);
        }
        if &tag == b"CODE" && size == 0 {
            let mut length = [0; 4];
            stream.read_exact(&mut length)?;
            size = u32::from_le_bytes(length);
        }
        stream.seek(SeekFrom::Current(size.into()))?;
    }
    Ok(false)
}

pub(super) fn apply_legacy_defaults(table: &mut VPX) {
    if table.version.u32() >= 1080 {
        return;
    }
    let opaque: std::collections::HashSet<_> = crate::geometry::materials(table)
        .into_iter()
        .filter(|material| !material.opacity_active || material.opacity == 1.0)
        .map(|material| material.name.to_ascii_lowercase())
        .collect();
    for item in &mut table.gameitems {
        match item {
            GameItemEnum::Primitive(mesh) if mesh.name.eq_ignore_ascii_case("playfield_mesh") => {
                // Older players drew this mesh before the other parts and
                // ignored the primitive's visibility and static flags.
                mesh.is_visible = true;
                mesh.static_rendering = true;
                mesh.disable_lighting_below = Some(1.0);
                mesh.depth_bias = 100_000.0;
                mesh.backfaces_enabled = Some(false);
            }
            // Before 10.8 an opaque material discarded the texture alpha,
            // so the transmission buffer never lit it from underneath.
            GameItemEnum::Primitive(mesh)
                if opaque.contains(&mesh.material.to_ascii_lowercase()) =>
            {
                mesh.disable_lighting_below = Some(1.0);
            }
            GameItemEnum::Light(light) => {
                light.height = Some(if light.is_bulb_light {
                    light.bulb_halo_height
                } else {
                    light.show_reflection_on_ball = false;
                    0.0
                });
                if !light.is_bulb_light || light.visible == Some(false) {
                    light.show_bulb_mesh = false;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vpin::vpx::{
        gameitem::{light::Light, primitive::Primitive},
        version::Version,
    };

    #[test]
    fn a_missing_bloom_setting_differs_from_an_explicit_legacy_strength() {
        let mut data = b"\x04\0\0\0CODE\x04\0\0\0BLST".to_vec();
        let end = b"\x04\0\0\0ENDB";
        assert!(!has_bloom_strength(Cursor::new([data.as_slice(), end].concat())).unwrap());
        data.extend(b"\x08\0\0\0BLST");
        data.extend(1.8_f32.to_le_bytes());
        data.extend(end);
        assert!(has_bloom_strength(Cursor::new(data)).unwrap());
    }

    #[test]
    fn flasher_blend_uses_the_integer_tag_and_skips_embedded_text() {
        for (value, expected) in [
            (0_i32, BlendMode::Painted),
            (1, BlendMode::Add),
            (2, BlendMode::Absorb),
            (9, BlendMode::Absorb),
        ] {
            let mut bytes = vec![0; 4];
            bytes.extend(8_u32.to_le_bytes());
            bytes.extend(b"NAMEADDB");
            bytes.extend(8_u32.to_le_bytes());
            bytes.extend(b"ADDB");
            bytes.extend(value.to_le_bytes());
            assert_eq!(read_blend(Cursor::new(bytes)).unwrap(), Some(expected));
        }
    }

    #[test]
    fn only_legacy_tables_force_the_field_visible_and_lift_the_bulb_source() {
        for version in [1072, 1080, 1090] {
            let legacy = version < 1080;
            let mut table = VPX {
                version: Version::new(version),
                ..Default::default()
            };
            for name in ["PlayField_Mesh", "HiddenPhysics"] {
                table.add_game_item(GameItemEnum::Primitive(Primitive {
                    name: name.into(),
                    is_visible: false,
                    static_rendering: false,
                    depth_bias: 3.0,
                    ..Default::default()
                }));
            }
            table.add_game_item(GameItemEnum::Light(Light {
                is_bulb_light: true,
                bulb_halo_height: 23.0,
                height: Some(8.0),
                visible: Some(false),
                show_bulb_mesh: true,
                ..Default::default()
            }));
            apply_legacy_defaults(&mut table);
            let [
                GameItemEnum::Primitive(field),
                GameItemEnum::Primitive(hidden),
                GameItemEnum::Light(lamp),
            ] = table.gameitems.as_slice()
            else {
                unreachable!()
            };
            assert_eq!(field.is_visible, legacy);
            assert_eq!(field.static_rendering, legacy);
            assert_eq!(field.depth_bias, if legacy { 100_000.0 } else { 3.0 });
            assert!(!hidden.is_visible);
            assert_eq!(lamp.height, Some(if legacy { 23.0 } else { 8.0 }));
            assert_eq!(lamp.show_bulb_mesh, !legacy);
        }
    }
}
