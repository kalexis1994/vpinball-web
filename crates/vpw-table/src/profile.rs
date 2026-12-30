//! Recover physics metadata skipped by vpin. Apply clearance changes only
//! during explicit profile conversion.
mod group_spaces;
mod rendering;
use crate::geometry::{self, Scene};
use crate::source::TableInput;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use vpin::vpx::VPX;
use vpw_physics::PhysicsProfile;

fn parse_vpx(bytes: &[u8]) -> io::Result<VPX> {
    let mut vpx = vpin::vpx::from_bytes(bytes)?;
    group_spaces::resolve_group_spaces(&mut vpx, bytes);
    rendering::restore_bloom_default(&mut vpx, bytes);
    rendering::apply_legacy_defaults(&mut vpx);
    Ok(vpx)
}

/// Parse a loose table or the primary table in a VPW or VPB container.
pub fn parse_for_play(bytes: &[u8]) -> io::Result<VPX> {
    parse_vpx(&TableInput::from_bytes(bytes)?.bytes)
}

pub fn read_for_play(bytes: &[u8]) -> io::Result<(VPX, Scene)> {
    let (vpx, scene, _) = read_with_profile(bytes, None)?;
    Ok((vpx, scene))
}

pub fn read_with_profile(
    bytes: &[u8],
    requested: Option<PhysicsProfile>,
) -> io::Result<(VPX, Scene, PhysicsProfile)> {
    Ok(ParsedTable::from_bytes(bytes)?.into_scene(requested))
}

/// Read a native table without buffering the compressed package or its assets.
pub fn read_path_with_profile(
    path: &std::path::Path,
    requested: Option<PhysicsProfile>,
) -> io::Result<(VPX, Scene, PhysicsProfile)> {
    let parsed = ParsedTable::from_path(path)?;
    Ok(parsed.into_scene(requested))
}

/// Capture the fields skipped by vpin before releasing the VPX byte buffer.
/// This also keeps the player's separate parse and geometry timings.
pub struct ParsedTable {
    artwork: crate::launcher::artwork::Artwork,
    pub embedded_rom: Option<crate::EmbeddedRom>,
    vpx: VPX,
    original: PhysicsProfile,
    depths: std::collections::BTreeMap<usize, f32>,
    flasher_blends: rendering::FlasherBlends,
}

impl ParsedTable {
    pub fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        Self::parse(TableInput::from_bytes(bytes)?)
    }

    pub fn from_path(path: &std::path::Path) -> io::Result<Self> {
        Self::parse(TableInput::from_path(path)?)
    }

    fn parse(input: TableInput<'_>) -> io::Result<Self> {
        let bytes = input.bytes.as_ref();
        let vpx = parse_vpx(bytes)?;
        if input.rom.is_some() {
            input.requirement(&vpx.gamedata.code.string)?;
        }
        Ok(Self {
            embedded_rom: input.rom,
            artwork: if input.artwork.panels.is_empty() {
                crate::launcher::catalog::local(bytes)
            } else {
                input.artwork
            },
            original: vpx_profile(bytes),
            depths: gate_depths(&vpx, bytes),
            flasher_blends: rendering::flasher_blends(&vpx, bytes),
            vpx,
        })
    }

    /// Build static diagnostics with the same authored settings as the game,
    /// without generating render meshes or starting the script.
    pub fn into_physics(self) -> (VPX, geometry::TablePhysics, crate::physics::Collision) {
        let mut physics = geometry::table_physics(&self.vpx);
        physics.profile = self.original;
        let collision =
            crate::physics::build_with_gate_depths(&self.vpx, self.original, &self.depths);
        (self.vpx, physics, collision)
    }

    /// Only explicit conversion of a legacy file applies the VPX migration
    /// wizard's gate clearance correction.
    pub fn into_scene(self, requested: Option<PhysicsProfile>) -> (VPX, Scene, PhysicsProfile) {
        self.build_scene(requested, None)
    }

    /// The player only needs artwork in the scene. Transfer the compressed
    /// image buffers instead of retaining a second set on the returned VPX.
    pub fn into_player_scene(mut self) -> (VPX, Scene, PhysicsProfile) {
        let images = std::mem::take(&mut self.vpx.images);
        self.build_scene(None, Some(images))
    }

    fn build_scene(
        self,
        requested: Option<PhysicsProfile>,
        owned_images: Option<Vec<vpin::vpx::image::ImageData>>,
    ) -> (VPX, Scene, PhysicsProfile) {
        let Self {
            embedded_rom: _,
            artwork,
            mut vpx,
            original,
            depths,
            flasher_blends,
        } = self;
        let active = requested.unwrap_or(original);
        if original == PhysicsProfile::V10_8 && active == PhysicsProfile::V10_9 {
            for index in 0..vpx.gameitems.len() {
                use vpin::vpx::gameitem::GameItemEnum;
                let GameItemEnum::Gate(gate) = &vpx.gameitems[index] else {
                    continue;
                };
                let depth = depths.get(&index).copied();
                let rise = ramp_lip_rise(&vpx, gate, depth);
                if let GameItemEnum::Gate(gate) = &mut vpx.gameitems[index] {
                    raise_low_gate(gate, depth, rise);
                }
            }
        }
        let mut scene = match owned_images {
            Some(images) => {
                geometry::extract_with_gate_depths(&vpx, depths, artwork, images.into_iter())
            }
            None => geometry::extract_with_gate_depths(
                &vpx,
                depths,
                artwork,
                vpx.images.iter().cloned(),
            ),
        };
        for flasher in &mut scene.flashers {
            if let Some(&mode) = flasher_blends.get(&flasher.name) {
                flasher.state.blend_mode = mode;
            }
        }
        scene.physics.profile = active;
        (vpx, scene, original)
    }
}

/// A legacy ramp can end under the open leaf, higher than the surface at
/// the axle center. Reserve clearance over that lip during conversion only.
fn ramp_lip_rise(vpx: &VPX, gate: &vpin::vpx::gameitem::gate::Gate, depth: Option<f32>) -> f32 {
    use vpin::vpx::gameitem::GameItemEnum;
    use vpw_math::Vec2;
    if gate.surface.is_empty() {
        return 0.0;
    }
    let Some(ramp) = vpx.gameitems.iter().find_map(|item| match item {
        GameItemEnum::Ramp(ramp) if ramp.name.eq_ignore_ascii_case(&gate.surface) => Some(ramp),
        _ => None,
    }) else {
        return 0.0;
    };
    let points = crate::dragpoint::from_vpin(&ramp.drag_points);
    let (Some(start), Some(end)) = (points.first(), points.last()) else {
        return 0.0;
    };
    let base = crate::builtin::ramp_surface_height(ramp, gate.center.x, gate.center.y);
    let (sin, cos) = gate.rotation.to_radians().sin_cos();
    let (half_span, reference, _) = gate_style(gate).dimensions();
    let reach = depth.unwrap_or(reference * gate.length);
    let mut rise = 0.0f32;
    for (point, height) in [(start, ramp.height_bottom), (end, ramp.height_top)] {
        let offset = point.pos.truncate() - Vec2::new(gate.center.x, gate.center.y);
        let across = offset.dot(Vec2::new(-sin, cos));
        if offset.dot(Vec2::new(cos, sin)).abs() <= half_span * gate.length
            && across.abs() <= reach
            && (gate.two_way || across <= 0.0)
        {
            rise = rise.max(height - base);
        }
    }
    rise
}

/// PhysicsProfileMigration::GateClearanceHeight also covers invisible gates.
/// Raise the axle only if the resting leaf will still intersect a standard ball.
fn raise_low_gate(gate: &mut vpin::vpx::gameitem::gate::Gate, depth: Option<f32>, rise: f32) {
    const DIAMETER: f32 = 50.0;
    let (_, reference, thickness) = gate_style(gate).dimensions();
    // A visible, bare wire may sit immediately under a second playfield.
    // Raising it for a nonexistent bracket would block the lane above.
    // Preserve the wizard's mounting allowance for hidden logic gates.
    let below = if gate.is_visible && !gate.show_bracket {
        thickness * gate.length
    } else {
        0.050 * gate.length
    };
    if gate.height - below >= DIAMETER + rise || gate.height + 0.088 * gate.length <= 0.0 {
        return;
    }
    let raised = ((DIAMETER + rise + below + 1.0) * 10.0).ceil() / 10.0;
    let hanging = depth.unwrap_or(reference * gate.length);
    let rest = gate.angle_min.min(gate.angle_max);
    if raised - hanging * rest.cos() - thickness * gate.length < DIAMETER {
        gate.height = raised;
    }
}

pub(crate) fn gate_style(gate: &vpin::vpx::gameitem::gate::Gate) -> vpw_physics::parts::GateStyle {
    use vpin::vpx::gameitem::gate::GateType;
    use vpw_physics::parts::GateStyle;
    match gate.gate_type {
        Some(GateType::WireRectangle) => GateStyle::Rectangle,
        Some(GateType::Plate) => GateStyle::Plate,
        Some(GateType::LongPlate) => GateStyle::LongPlate,
        _ => GateStyle::Wire,
    }
}

/// vpin 0.27 retains HGTH (axle offset) but skips HISC (physical depth).
/// Keep the extra dimensions keyed by game item index, including hidden gates.
fn gate_depths(vpx: &VPX, bytes: &[u8]) -> std::collections::BTreeMap<usize, f32> {
    let mut depths = std::collections::BTreeMap::new();
    if let Ok(mut file) = cfb::CompoundFile::open(Cursor::new(bytes)) {
        for (index, item) in vpx.gameitems.iter().enumerate() {
            if matches!(item, vpin::vpx::gameitem::GameItemEnum::Gate(_))
                && let Ok(stream) = file.open_stream(format!("/GameStg/GameItem{index}"))
                && let Ok(Some(depth)) = read_gate_depth(stream)
            {
                depths.insert(index, depth);
            }
        }
    }
    depths
}

/// Fixed-length BIFF fields shared by gate and group streams.
fn read_field_header(stream: &mut impl Read) -> io::Result<Option<([u8; 4], u32)>> {
    let mut header = [0; 8];
    stream.read_exact(&mut header)?;
    let size = u32::from_le_bytes(header[..4].try_into().unwrap());
    let tag = header[4..].try_into().unwrap();
    if &tag == b"ENDB" {
        return Ok(None);
    }
    Ok(size.checked_sub(4).map(|payload| (tag, payload)))
}

fn read_gate_depth(mut stream: impl Read + Seek) -> io::Result<Option<f32>> {
    stream.seek(SeekFrom::Start(4))?; // game item type
    while let Some((tag, payload)) = read_field_header(&mut stream)? {
        if &tag == b"HISC" && payload == 4 {
            let mut value = [0; 4];
            stream.read_exact(&mut value)?;
            let depth = f32::from_le_bytes(value);
            return Ok((depth.is_finite() && depth >= 0.0).then_some(depth));
        }
        stream.seek(SeekFrom::Current(payload.into()))?;
    }
    Ok(None)
}

/// VPX loads pre-profile tables and unknown identifiers with the 10.8 rules.
pub fn physics_profile(bytes: &[u8]) -> PhysicsProfile {
    TableInput::from_bytes(bytes)
        .map(|input| vpx_profile(&input.bytes))
        .unwrap_or_default()
}

fn vpx_profile(bytes: &[u8]) -> PhysicsProfile {
    let Ok(mut file) = cfb::CompoundFile::open(Cursor::new(bytes)) else {
        return PhysicsProfile::default();
    };
    let Ok(stream) = file.open_stream("/GameStg/GameData") else {
        return PhysicsProfile::default();
    };
    read_records(stream).unwrap_or_default()
}

fn read_records(mut stream: impl Read + Seek) -> io::Result<PhysicsProfile> {
    let mut header = [0; 8];
    loop {
        stream.read_exact(&mut header)?;
        let size = u32::from_le_bytes(header[..4].try_into().unwrap());
        // Record length includes the four-byte tag, excluding the size itself.
        let Some(payload) = size.checked_sub(4) else {
            return Ok(PhysicsProfile::default());
        };
        match &header[4..] {
            b"PHPR" => {
                let mut value = [0; 4];
                if payload == 4 {
                    stream.read_exact(&mut value)?;
                }
                return Ok(if i32::from_le_bytes(value) == 1 {
                    PhysicsProfile::V10_9
                } else {
                    PhysicsProfile::V10_8
                });
            }
            b"ENDB" => return Ok(PhysicsProfile::default()),
            // The script stores its own length outside the usual BIFF record.
            b"CODE" if payload == 0 => {
                let mut length = [0; 4];
                stream.read_exact(&mut length)?;
                stream.seek(SeekFrom::Current(i64::from(u32::from_le_bytes(length))))?;
            }
            _ => {
                stream.seek(SeekFrom::Current(i64::from(payload)))?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn player_transfers_encoded_artwork_without_copying_its_allocation() {
        use vpin::vpx::image::{ImageData, ImageDataJpeg};
        let bytes = vpin::vpx::to_bytes(&VPX::default()).unwrap();
        let mut parsed = ParsedTable::from_bytes(&bytes).unwrap();
        let data = vec![0x76, 0x2f, 0x31, 0x01];
        let allocation = data.as_ptr();
        parsed.vpx.images.push(ImageData {
            name: "atlas".into(),
            path: "atlas.exr".into(),
            internal_name: None,
            width: 8,
            height: 8,
            link: None,
            alpha_test_value: -1.,
            is_opaque: None,
            is_signed: None,
            jpeg: Some(ImageDataJpeg {
                name: "atlas".into(),
                path: "atlas.exr".into(),
                internal_name: None,
                data,
            }),
            bits: None,
            md5_hash: None,
        });
        let (vpx, scene, _) = parsed.into_player_scene();
        let image = scene.image("atlas").unwrap();
        assert!(vpx.images.is_empty());
        assert!(!image.has_alpha);
        assert_eq!(image.encoded.as_ref().unwrap().as_ptr(), allocation);
    }

    #[test]
    fn gate_depth_is_independent_of_the_pivot_height() {
        let mut data = 10u32.to_le_bytes().to_vec();
        for (tag, number) in [(b"HGTH", 50.0f32), (b"HISC", 28.5)] {
            data.extend(8u32.to_le_bytes());
            data.extend(tag);
            data.extend(number.to_le_bytes());
        }
        assert_eq!(read_gate_depth(Cursor::new(&data)).unwrap(), Some(28.5));
        data.pop();
        assert!(read_gate_depth(Cursor::new(&data)).is_err());
    }

    #[test]
    fn gate_conversion_preserves_rest_contact_and_clears_the_ball() {
        let mut gate = vpin::vpx::gameitem::gate::Gate {
            length: 90.0,
            height: 50.0,
            angle_min: 0.0,
            angle_max: 1.57,
            ..Default::default()
        };
        raise_low_gate(&mut gate, None, 0.0);
        assert_eq!(gate.height, 55.5);
        gate.height = 50.0;
        raise_low_gate(&mut gate, Some(3.0), 0.0);
        assert_eq!(gate.height, 50.0);
        raise_low_gate(&mut gate, None, 10.0);
        assert_eq!(gate.height, 65.5);
        gate.is_visible = true;
        gate.show_bracket = false;
        gate.height = 50.0;
        gate.gate_type = Some(vpin::vpx::gameitem::gate::GateType::WireW);
        raise_low_gate(&mut gate, None, 0.0);
        assert_eq!(gate.height, 51.6);
    }

    fn record(value: i32) -> Vec<u8> {
        [8u32.to_le_bytes(), *b"PHPR", value.to_le_bytes()].concat()
    }

    #[test]
    fn skips_embedded_tags_and_rejects_bad_records() {
        let mut data = [16u32.to_le_bytes(), *b"NAME"].concat();
        data.extend(record(1));
        data.extend([4u32.to_le_bytes(), *b"CODE", 12u32.to_le_bytes()].concat());
        data.extend(record(1));
        data.extend(record(0));
        assert_eq!(
            read_records(Cursor::new(data)).unwrap(),
            PhysicsProfile::V10_8
        );
        for bytes in [
            record(-1),
            record(2),
            record(1)[..10].to_vec(),
            b"\x03\0\0\0PHPR".to_vec(),
            b"\x04\0\0\0PHPR".to_vec(),
        ] {
            assert_eq!(
                read_records(Cursor::new(bytes)).unwrap_or_default(),
                PhysicsProfile::V10_8
            );
        }
    }

    #[test]
    fn loading_an_explicit_depth_preserves_the_authored_axle_and_mesh_scale() {
        use vpin::vpx::gameitem::{
            GameItemEnum,
            gate::{Gate, GateType},
        };
        use vpw_physics::engine::Shape;
        let mut table = VPX::default();
        table.add_game_item(GameItemEnum::Gate(Gate {
            name: "TestGate".into(),
            height: 50.0,
            length: 100.0,
            gate_type: Some(GateType::Plate),
            angle_min: 0.0,
            angle_max: 1.57,
            ..Default::default()
        }));
        let bytes = vpin::vpx::to_bytes(&table).unwrap();
        let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).unwrap();
        for (name, tag, payload, offset) in [
            ("GameStg/GameData", b"PHPR", 1u32.to_le_bytes(), 0),
            ("GameStg/GameItem0", b"HISC", 17.5f32.to_le_bytes(), 4),
        ] {
            let mut data = Vec::new();
            file.open_stream(name)
                .unwrap()
                .read_to_end(&mut data)
                .unwrap();
            let mut stream = file.create_stream(name).unwrap();
            stream.write_all(&data[..offset]).unwrap();
            stream.write_all(&8u32.to_le_bytes()).unwrap();
            stream.write_all(tag).unwrap();
            stream.write_all(&payload).unwrap();
            stream.write_all(&data[offset..]).unwrap();
        }
        let bytes = file.into_inner().into_inner();
        let (vpx, scene, _) = read_with_profile(&bytes, Some(PhysicsProfile::V10_9)).unwrap();
        assert_eq!(scene.gate_depths.get(&0), Some(&17.5));
        let GameItemEnum::Gate(gate) = &vpx.gameitems[0] else {
            panic!("gate expected")
        };
        assert_eq!(gate.height, 50.0);
        let scale = crate::builtin::gate_scale(gate, scene.gate_depths.get(&0).copied());
        assert!((scale.z_axis.z - 50.0).abs() < 0.001);
        let collision =
            crate::physics::build_with_gate_depths(&vpx, scene.physics.profile, &scene.gate_depths);
        assert!(
            collision
                .shapes
                .iter()
                .any(|s| matches!(s,Shape::Gate(leaf) if (leaf.seg.z_low-32.0).abs()<0.001))
        );
    }

    #[test]
    fn reads_the_table_profile_from_a_real_compound_stream() {
        let bytes = vpin::vpx::to_bytes(&VPX::default()).unwrap();
        assert_eq!(
            read_for_play(&bytes).unwrap().1.physics.profile,
            PhysicsProfile::V10_8
        );
        for (id, expected) in [
            (0, PhysicsProfile::V10_8),
            (1, PhysicsProfile::V10_9),
            (2, PhysicsProfile::V10_8),
        ] {
            let mut file = cfb::CompoundFile::open(Cursor::new(bytes.clone())).unwrap();
            let mut data = Vec::new();
            file.open_stream("GameStg/GameData")
                .unwrap()
                .read_to_end(&mut data)
                .unwrap();
            {
                let mut stream = file.create_stream("GameStg/GameData").unwrap();
                stream.write_all(&record(id)).unwrap();
                stream.write_all(&data).unwrap();
            }
            let (vpx, scene) = read_for_play(&file.into_inner().into_inner()).unwrap();
            assert_eq!(scene.physics.profile, expected);
            assert_eq!(vpx.gamedata.gravity, VPX::default().gamedata.gravity);
        }
    }
}
