//! Build opaque body and head ranges at upload time. Keep them out of VPX object
//! indices, physics, probes, light baking and the camera's fitting bounds.
use super::{BLACK, EDGE, FRAME, STEEL, Trim, body};
use crate::scene::{Batch, GpuVertex};
use vpw_math::Vec3;
#[cfg(test)]
mod tests;
use vpw_table::{
    animation::AnimatedPart,
    backbox::{Backbox, corners_of},
    geometry::{Bounds, Image, Mesh, MeshKind, Scene},
};

/// Authored backboxes and toppers can extend beyond our standard shell.
/// Keep their actual corners separate from the score panel's geometry.
pub(crate) fn authored_corners<'a>(
    field: Bounds,
    pieces: impl Iterator<Item = &'a Mesh>,
) -> Vec<Vec3> {
    let width = field.size().x.max(1.);
    let origin = field.min + Vec3::X * (0.5 * width);
    let mut corners = Vec::new();
    for mesh in pieces {
        if mesh.scenery
            || mesh.kind != MeshKind::Primitive
            || !mesh.visible
            || mesh.additive.is_some()
        {
            continue;
        }
        let Some(bounds) = mesh.bounds() else {
            continue;
        };
        let min = (bounds.min - origin) / width;
        let max = (bounds.max - origin) / width;
        if min.x >= -0.85
            && max.x <= 0.85
            && min.y >= -0.85
            && min.y <= 0.2
            && max.y <= 0.65
            && max.z > 0.8
            && max.z <= 2.4
        {
            corners.extend(
                corners_of(bounds.min, bounds.max)
                    .into_iter()
                    .filter(|p| p.z >= field.min.z),
            );
        }
    }
    corners
}

struct Fit {
    origin: Vec3,
    width: f32,
    length: f32,
    trim: Trim,
    room_has_body: bool,
}

impl Fit {
    fn measure<'a>(field: Bounds, pieces: impl Iterator<Item = &'a Mesh>) -> Option<Self> {
        let width = field.size().x;
        let length = field.size().y / width;
        if !field.min.is_finite()
            || !width.is_finite()
            || width <= 0.
            || !(0.5..=5.).contains(&length)
        {
            return None;
        }
        let origin = field.min + Vec3::X * (width * 0.5);
        let mut fit = Self {
            origin,
            width,
            length,
            trim: Trim::FULL,
            room_has_body: false,
        };
        for mesh in pieces {
            if !mesh.visible || mesh.additive.is_some() || mesh.kind != MeshKind::Primitive {
                continue;
            }
            let Some(bounds) = mesh.bounds() else {
                continue;
            };
            let min = (bounds.min - origin) / width;
            let max = (bounds.max - origin) / width;
            let span = max - min;
            // Require a deep box reaching the apron. A pair of blades or
            // the room floor can also be wider than the entire playfield.
            if min.x <= -0.5
                && max.x >= 0.5
                && span.x < 1.55
                && min.y < 0.15
                && (length - 0.06..length + 0.35).contains(&max.y)
                && min.z < -0.28
                && max.z >= -0.08
            {
                if !mesh.scenery {
                    return None;
                }
                fit.room_has_body = true;
            }
            if mesh.scenery || max.z < 0.015 || min.z > 0.14 {
                continue;
            }
            if min.y >= length - 0.04 && max.y >= length && span.x >= 0.94 {
                fit.trim.lock_bar = false;
            }
            if span.y > length * 0.7 && span.x < 1.25 {
                // Preserve interior wall art. Only a part extending outside
                // the playfield occupies the strip reserved for the rail.
                fit.trim.left_rail &= min.x > -0.515 || max.x < -0.57;
                fit.trim.right_rail &= max.x < 0.515 || min.x > 0.57;
            }
        }
        Some(fit)
    }
}

pub(crate) struct GameCabinet {
    head_indices: u32,
    vertices: Vec<GpuVertex>,
    indices: Vec<u32>,
    colors: Vec<[u8; 3]>,
    room_has_body: bool,
}

impl GameCabinet {
    pub fn for_table(scene: &Scene, animated: &[AnimatedPart]) -> Option<Self> {
        let pieces = scene
            .meshes
            .iter()
            .chain(animated.iter().map(|part| &part.mesh));
        let fit = Fit::measure(scene.playfield, pieces)?;
        let head = scene
            .meshes
            .iter()
            .any(|m| m.visible && m.kind == MeshKind::Backbox)
            .then(|| Backbox::for_scene(scene));
        Some(Self::build(fit, head, scene.cabinet_side.as_ref()))
    }

    fn build(fit: Fit, head: Option<Backbox>, art: Option<&image::RgbaImage>) -> Self {
        let mut cabinet = Self {
            head_indices: 0,
            vertices: Vec::new(),
            indices: Vec::new(),
            colors: Vec::new(),
            room_has_body: fit.room_has_body,
        };
        // The score and backglass stay live on their own geometry. Extend
        // the rear of the body up to the lower lip without crossing y=0.
        if let Some(head) = head {
            let corner = head.corners()[0];
            let rise = ((corner.z - fit.origin.z) / fit.width).clamp(0., 0.45);
            if rise > 0.02 {
                cabinet.block([-0.54, -0.17, 0.], [0.54, -0.002, rise], FRAME);
                cabinet.block([-0.55, -0.18, rise - 0.02], [0.55, 0., rise], EDGE);
                for side in [-0.38, 0.38] {
                    for row in 0..5 {
                        let z = rise * (0.3 + row as f32 * 0.09);
                        cabinet.block(
                            [side - 0.09, -0.002, z],
                            [side + 0.09, 0., z + rise * 0.045],
                            BLACK,
                        );
                    }
                }
            }
            cabinet.backbox(head, fit.origin, fit.width);
            cabinet.head_indices = cabinet.indices.len() as u32;
        }
        body(fit.length, fit.trim, |min, max, color| {
            cabinet.block(min, max, color)
        });
        cabinet.controls(fit.length + 0.05);
        if let Some(print) = art {
            cabinet.side_print(fit.length, print);
        } else {
            cabinet.stripes(fit.length);
        }
        for vertex in &mut cabinet.vertices {
            vertex.pos = (fit.origin + Vec3::from_array(vertex.pos) * fit.width).to_array();
        }
        cabinet
    }

    fn side_print(&mut self, length: f32, art: &image::RgbaImage) {
        // The palette occupies the first row, above the print.
        let w = art.width().max(256) as f32;
        let h = art.height() as f32 + 1.;
        for vertex in &mut self.vertices {
            vertex.uv = [vertex.uv[0] * 256. / w, 0.5 / h];
        }
        for side in [-1., 1.] {
            let x = side * 0.551;
            let start = self.vertices.len() as u32;
            for (y, z, u, v) in [
                (length, -0.05, 0., 0.),
                (-0.085, -0.05, 1., 0.),
                (-0.085, -0.58, 1., 1.),
                (length, -0.58, 0., 1.),
            ] {
                self.vertices.push(GpuVertex {
                    pos: [x, y, z],
                    normal: [side, 0., 0.],
                    uv: [u, (1.5 + v * (h - 2.)) / h],
                });
            }
            self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| start + i));
        }
    }

    fn stripes(&mut self, length: f32) {
        for (i, color) in [[236, 57, 100], [244, 154, 64], [48, 197, 197]]
            .into_iter()
            .enumerate()
        {
            let z = -0.13 - i as f32 * 0.074;
            for side in [-1., 1.] {
                let x = side * 0.551;
                self.face(
                    [
                        [x, -0.08, z],
                        [x, length, z - 0.22],
                        [x, length, z - 0.275],
                        [x, -0.08, z - 0.055],
                    ]
                    .map(Vec3::from_array),
                    Vec3::X * side,
                    color,
                );
            }
        }
    }

    // Follow the actual lean and aspect of the glass. The face itself
    // belongs to the table and remains available for live score updates.
    fn backbox(&mut self, head: Backbox, origin: Vec3, width: f32) {
        let base = self.vertices.len();
        let (w, h) = (head.width / (2. * width), head.height / (2. * width));
        self.block(
            [-w - 0.021, -0.18, -h - 0.021],
            [w + 0.021, -0.005, h + 0.021],
            FRAME,
        );
        for side in [-1., 1.] {
            let x = side * (w + 0.012);
            self.block(
                [x - 0.011, -0.006, -h - 0.02],
                [x + 0.011, 0.005, h + 0.02],
                EDGE,
            );
            let z = side * (h + 0.011);
            self.block([-w, -0.006, z - 0.011], [w, 0.005, z + 0.011], EDGE);
        }
        let rotation = vpw_math::Mat4::from_rotation_x(head.lean);
        for vertex in &mut self.vertices[base..] {
            vertex.pos = ((head.center - origin) / width
                + rotation.transform_vector3(vertex.pos.into()))
            .to_array();
            vertex.normal = rotation.transform_vector3(vertex.normal.into()).to_array();
        }
    }

    fn block(&mut self, min: [f32; 3], max: [f32; 3], color: [u8; 3]) {
        let corners = corners_of(min.into(), max.into());
        for (indices, normal, gain) in [
            ([4, 5, 7, 6], Vec3::Z, 1.04),
            ([6, 7, 3, 2], Vec3::Y, 0.84),
            ([0, 1, 5, 4], -Vec3::Y, 0.65),
            ([5, 7, 3, 1], Vec3::X, 0.68),
            ([6, 4, 0, 2], -Vec3::X, 0.75),
            ([0, 2, 3, 1], -Vec3::Z, 0.42),
        ] {
            let tint = color.map(|c| (c as f32 * gain) as u8);
            self.face(indices.map(|i| corners[i]), normal, tint);
        }
    }

    fn face(&mut self, points: [Vec3; 4], normal: Vec3, color: [u8; 3]) {
        let uv = self.swatch(color);
        let start = self.vertices.len() as u32;
        self.vertices.extend(points.map(|p| GpuVertex {
            pos: p.to_array(),
            normal: normal.to_array(),
            uv,
        }));
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| start + i));
    }

    fn controls(&mut self, front: f32) {
        let start = Vec3::new(-0.39, front, -0.18);
        let plunger = Vec3::new(0.39, front, -0.18);
        for center in [start, plunger] {
            self.dial(center, 0.052, 0.012, BLACK);
            self.dial(center + Vec3::Y * 0.012, 0.044, 0.006, EDGE);
        }
        self.dial(start + Vec3::Y * 0.018, 0.036, 0.015, [253, 183, 44]);
        self.dial(plunger + Vec3::Y * 0.018, 0.018, 0.06, STEEL);
        self.dial(plunger + Vec3::Y * 0.078, 0.048, 0.036, STEEL);
    }

    fn dial(&mut self, center: Vec3, radius: f32, height: f32, color: [u8; 3]) {
        let axis = Vec3::Y * height;
        let radial = |i| {
            let (sin, cos) = (i as f32 * std::f32::consts::TAU / 20.).sin_cos();
            Vec3::new(cos, 0., sin)
        };
        for i in 0..20 {
            let (a, b) = (radial(i), radial(i + 1));
            let normal = (a + b).normalize();
            let (p, q) = (center + a * radius, center + b * radius);
            let gain = 0.68 + 0.46 * normal.z - 0.15 * normal.x;
            self.face(
                [p, q, q + axis, p + axis],
                normal,
                color.map(|v| (v as f32 * gain) as u8),
            );
            self.face(
                [center + axis, q + axis, p + axis, center + axis],
                Vec3::Y,
                color,
            );
        }
    }

    // Constant UVs per face keep the sampler on a texel center even on
    // narrow rails. All enamel and metal finishes share one tiny texture.
    fn swatch(&mut self, color: [u8; 3]) -> [f32; 2] {
        let index = self
            .colors
            .iter()
            .position(|c| *c == color)
            .unwrap_or_else(|| {
                self.colors.push(color);
                self.colors.len() - 1
            });
        [(index as f32 + 0.5) / 256., 0.5]
    }

    pub fn palette(&self, art: Option<&image::RgbaImage>) -> Image {
        let width = art.map_or(256, |art| art.width().max(256));
        let height = art.map_or(1, |art| art.height() + 1);
        let mut rgba = vec![255; width as usize * 4];
        for (pixel, color) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(&self.colors) {
            pixel[..3].copy_from_slice(color);
        }
        if let Some(art) = art {
            for row in art.rows() {
                rgba.extend(row.flat_map(|p| p.0));
                rgba.resize(rgba.len() + (width - art.width()) as usize * 4, 255);
            }
        }
        Image {
            name: "__vpw_cabinet_palette".into(),
            width,
            height,
            rgba: Some(rgba),
            encoded: None,
            has_alpha: false,
            alpha_test: -1.,
            redrawn: false,
        }
    }

    pub fn append(
        self,
        vertices: &mut Vec<GpuVertex>,
        indices: &mut Vec<u32>,
        binding: usize,
    ) -> impl Iterator<Item = Batch> {
        let first_index = indices.len() as u32;
        let base = vertices.len() as u32;
        let mut bounds = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for v in &self.vertices {
            let p = Vec3::from_array(v.pos);
            bounds.0 = bounds.0.min(p);
            bounds.1 = bounds.1.max(p);
        }
        vertices.extend(self.vertices);
        indices.extend(self.indices.iter().map(|i| base + i));
        let body = Batch {
            reflected: false,
            bounds,
            first_index: first_index + self.head_indices,
            index_count: self.indices.len() as u32 - self.head_indices,
            binding,
            transparent: false,
            depth: bounds.0.y,
            depth_bias: 0.,
            sort_key: 0.,
            merged: 1,
            material: "Cabinet".into(),
            image: "__vpw_cabinet_palette".into(),
            textured: true,
            backbox: false,
            scenery: false,
            hide_in_room: self.room_has_body,
            culled: false,
        };
        let head = (self.head_indices > 0).then(|| Batch {
            first_index,
            index_count: self.head_indices,
            backbox: true,
            ..body.clone()
        });
        std::iter::once(body).chain(head)
    }
}
