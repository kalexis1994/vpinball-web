//! The pieces that move, on the GPU.
//!
//! The static scene bakes its transform once and never touches it again
//! ([`crate::scene`]). That is right for the three thousand parts of a table
//! that stand still and wrong for the dozen that do not: a flipper, a gate, a
//! spinner, a trigger, a bumper's ring, the plunger and the balls.
//!
//! Those go here. Each one keeps its vertices in a local frame, gets its own
//! model matrix in a uniform of its own, and gets its own draw call. Twelve
//! draw calls against a table's twenty-six does not move the needle, and it is
//! the only way a flipper can rotate without re-uploading its vertices.
//!
//! # How it is arranged
//!
//! One vertex buffer and one index buffer for **all** the moving pieces
//! together, same as the static scene: a part is a range of indices, and the
//! buffers are bound once for the whole pass. What changes per draw is group 1
//! (the material) and group 2 (the matrix).
//!
//! Balls are a special case: they all share one range of indices —the same
//! mesh, uploaded once— and differ only in their matrix. Slots for them are
//! reserved up front and hidden while unused, so that starting a multiball does
//! not allocate a buffer in the middle of a frame.

use crate::pipeline::TablePipeline;
use crate::scene::{GpuVertex, table_sampler, white_texture};
use vpw_math::{Mat4, Vec3};
use vpw_table::animation::AnimatedPart;
use vpw_table::geometry::{Material, Mesh, Scene};
use wgpu::util::DeviceExt;

/// How many balls can be on the table at once.
///
/// The most crowded multiball in existence does not reach a dozen. Reserving
/// eight and hiding the unused ones costs eight matrices worth of memory and
/// saves allocating anything while the ball is in play.
pub const MAX_BALLS: usize = 8;

/// What the vertex stage needs of each piece. Mirrors `struct Model` in
/// `dynamic_vs.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuModel {
    model: [[f32; 4]; 4],
    /// Inverse transpose of the above, for the normals.
    normal: [[f32; 4]; 4],
}

impl GpuModel {
    fn new(m: Mat4) -> Self {
        Self {
            model: m.to_cols_array_2d(),
            normal: m.inverse().transpose().to_cols_array_2d(),
        }
    }
}

/// The height a piece sorts by: the middle of it, in world space.
///
/// The original takes the mesh's own centre (`RenderDevice.cpp:2708` is handed
/// `m_d.m_vPosition` for a primitive); the middle of its bounds is the same
/// thing for anything symmetrical and closer to the truth for anything that is
/// not.
fn centre_z(mesh: &Mesh) -> f32 {
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for v in &mesh.vertices {
        let z = mesh
            .transform
            .transform_point3(vpw_math::Vec3::new(v.pos[0], v.pos[1], v.pos[2]))
            .z;
        lo = lo.min(z);
        hi = hi.max(z);
    }
    if lo > hi { 0.0 } else { (lo + hi) * 0.5 }
}

/// What a piece that is **light** needs remembering between frames.
///
/// See [`vpw_table::geometry::Additive`]. The layer is added in proportion to
/// how bright its lamp is right now against how bright that lamp is at full
/// power, so its material is rewritten whenever the lamp moves — and only
/// then.
struct LightLayer {
    /// The uniform holding the material, to write the new brightness into.
    uniform: wgpu::Buffer,
    /// Authored link for callers driving individual layers without a game.
    name: Option<String>,
    color: [f32; 3],
    /// Base alpha for standalone layers or resolved opacity from the game.
    alpha: f32,
    /// What was last written, so a still frame writes nothing.
    written: f32,
}

impl LightLayer {
    fn contributes(&self) -> bool {
        // SRC_ALPHA, ONE. A black additive tint has no effect even when
        // its lamp is live. Keep the script state for the next tint change.
        self.written != 0.0 && self.color != [0.0; 3]
    }
}

/// One moving piece: a range of indices, a material and a matrix.
struct Part {
    reflected: bool,
    bounds: (Vec3, Vec3),
    first_index: u32,
    index_count: u32,
    material: wgpu::BindGroup,
    material_uniform: wgpu::Buffer,
    material_transparent: bool,
    transparency_by_alpha: [bool; 2],
    image: String,
    image_revision: u32,
    appearance: [f32; 2],
    tint: [f32; 3],
    primitive_depth_mask: Option<bool>,
    model_buffer: wgpu::Buffer,
    model: wgpu::BindGroup,
    transparent: bool,
    /// Hidden pieces are skipped. Only the reserved ball slots use it.
    visible: bool,
    /// What was last written to `model_buffer`.
    ///
    /// Most of a table's moving parts stand still most of the time: measured on
    /// F-14, the median number that move between one frame and the next is
    /// **zero**, out of seventy-three. Writing them all anyway was four
    /// thousand pointless buffer writes a second, each one a trip out of wasm
    /// and into the GPU process. The lights already skip an unchanged write
    /// (`Lights::set_state`); this is the same thing for the parts.
    written: Mat4,
    /// Additive atlas contribution for a baked light.
    layer: Option<LightLayer>,
    /// Where this piece sorts among the see-through ones:
    /// `depthBias - center.z`, which is the original's key
    /// (`RenderDevice.cpp:2708`). Larger is drawn first.
    ///
    /// The height matters as much as the bias, and leaving it out is what put
    /// Circus's baked playfield over its flippers: both carry no bias at all,
    /// so with only the bias to go on the order fell back to whatever they
    /// happened to be uploaded in. With the height in it the playfield sits at
    /// −7 and the flippers at +15, so the field is drawn first and the
    /// flippers over it, which is the way round they are built.
    sort_key: f32,
}

/// Everything that moves, ready to draw.
pub struct DynamicParts {
    pub(crate) script_images: crate::script_images::ScriptImages,
    material_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: wgpu::TextureView,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    parts: Vec<Part>,
    /// Where the ball slots start inside `parts`. The table's own pieces come
    /// first, so an index into `parts` is also an index into the
    /// `Vec<AnimatedPart>` it was built from.
    first_ball: usize,
    /// The order the transparent pass walks `parts` in: by each piece's own
    /// depth bias, more negative last, which is what puts a baked table's
    /// overlay over its playfield. Pieces that set no bias keep the order they
    /// were uploaded in. See [`vpw_table::geometry::Mesh::depth_bias`].
    blended_order: Vec<usize>,
}

impl DynamicParts {
    /// The layout of group 2: one matrix per piece.
    pub fn model_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vpw-model-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
    }

    /// Uploads the table's moving pieces plus the ball slots.
    ///
    /// `scene` is only used to resolve materials and textures by name, which is
    /// why the balls —which are in no `.vpx`— carry their own.
    pub fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline: &TablePipeline,
        scene: &Scene,
        animated: &[AnimatedPart],
        ball: &Mesh,
        ball_material: &Material,
    ) -> Self {
        let mut images = crate::scene::SceneImages::default();
        let mut parts = Self::upload_with_images(
            device,
            queue,
            pipeline,
            scene,
            animated,
            (ball, ball_material),
            &mut images,
        );
        parts.script_images = crate::script_images::ScriptImages::new(
            scene.images.iter().map(std::borrow::Cow::Borrowed),
            images,
        );
        parts
    }

    pub(crate) fn upload_with_images(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline: &TablePipeline,
        scene: &Scene,
        animated: &[AnimatedPart],
        (ball, ball_material): (&Mesh, &Material),
        images: &mut crate::scene::SceneImages,
    ) -> Self {
        let sampler = table_sampler(device);
        let white = white_texture(device, queue);

        let mut vertices: Vec<GpuVertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut parts = Vec::with_capacity(animated.len() + MAX_BALLS);

        // A piece's vertices go in **unbaked**: the whole point is that its
        // transform is alive.
        let push_mesh = |m: &Mesh, vertices: &mut Vec<GpuVertex>, indices: &mut Vec<u32>| {
            let first_index = indices.len() as u32;
            let base = vertices.len() as u32;
            vertices.extend(m.vertices.iter().map(|v| GpuVertex {
                pos: v.pos,
                normal: v.normal,
                uv: v.uv,
            }));
            indices.extend(m.indices.iter().map(|i| i + base));
            (first_index, indices.len() as u32 - first_index)
        };

        let mut make_part = |device: &wgpu::Device,
                             mesh: &Mesh,
                             first_index: u32,
                             index_count: u32,
                             material: Option<&Material>,
                             image: Option<&vpw_table::geometry::Image>,
                             transform: Mat4,
                             visible: bool,
                             disable_lighting: f32,
                             depth_bias: f32,
                             centre_z: f32|
         -> (Part, wgpu::Buffer) {
            let with_alpha = images.prepare_alpha(device, queue, image);
            let slot = crate::scene::material_slot_cached(
                device,
                queue,
                &pipeline.material_layout,
                &sampler,
                &white,
                material,
                image,
                matches!(mesh.kind, vpw_table::geometry::MeshKind::Playfield),
                [disable_lighting, mesh.disable_lighting_below],
                &mut images.textures,
            );
            let transparent = material.is_some_and(|m| m.is_transparent(with_alpha));

            let model_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vpw-model"),
                contents: bytemuck::bytes_of(&GpuModel::new(transform)),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let model = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vpw-model-bg"),
                layout: &pipeline.model_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: model_buffer.as_entire_binding(),
                }],
            });
            (
                Part {
                    reflected: true,
                    bounds: mesh.vertices.iter().fold(
                        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
                        |(lo, hi), v| {
                            let p = Vec3::from_array(v.pos);
                            (lo.min(p), hi.max(p))
                        },
                    ),
                    first_index,
                    index_count,
                    written: transform,
                    material: slot.bind_group,
                    material_uniform: slot.uniform.clone(),
                    material_transparent: transparent,
                    transparency_by_alpha: [false, true]
                        .map(|alpha| material.is_some_and(|m| m.is_transparent(alpha))),
                    image: mesh.image.clone(),
                    image_revision: 0,
                    appearance: [disable_lighting, 0.0],
                    tint: [1.0; 3],
                    primitive_depth_mask: None,
                    model,
                    model_buffer,
                    transparent,
                    visible,
                    layer: None,
                    sort_key: depth_bias - centre_z,
                },
                slot.uniform,
            )
        };

        for part in animated {
            let (first_index, index_count) = push_mesh(&part.mesh, &mut vertices, &mut indices);
            let (mut part_made, uniform) = make_part(
                device,
                &part.mesh,
                first_index,
                index_count,
                scene.material(&part.mesh.material),
                scene.image(&part.mesh.image),
                part.mesh.transform,
                true,
                part.mesh.disable_lighting,
                part.mesh.depth_bias,
                match part.anim {
                    vpw_table::animation::Animation::Primitive { origin_z, .. } => origin_z,
                    _ => centre_z(&part.mesh),
                },
            );
            if let vpw_table::animation::Animation::Primitive { depth_mask, .. } = part.anim {
                part_made.primitive_depth_mask = Some(depth_mask);
                part_made.transparent |= !depth_mask;
            }
            // A piece that is light rather than a thing: its material is not a
            // surface at all, and its brightness follows a lamp. The slot's
            // uniform is overwritten rather than the group rebuilt, because it
            // will be overwritten again on the next frame the lamp moves.
            if let Some(a) = &part.mesh.additive {
                part_made.tint = a.color;
                queue.write_buffer(
                    &uniform,
                    0,
                    bytemuck::bytes_of(&crate::scene::additive_material(a.color, a.alpha)),
                );
                part_made.layer = Some(LightLayer {
                    uniform: uniform.clone(),
                    name: a.light.clone(),
                    color: a.color,
                    alpha: a.alpha,
                    written: a.alpha,
                });
            }
            let surface = scene.effects.surface(&part.mesh);
            part_made.reflected = surface.reflected;
            crate::scene::set_surface_effects(
                queue,
                &uniform,
                surface.strength,
                surface.shadow_light,
            );
            parts.push(part_made);
        }

        let first_ball = parts.len();
        let (ball_first, ball_count) = push_mesh(ball, &mut vertices, &mut indices);
        // The wear the ball carries: the table's own decal when it brought
        // one (`BLIF`), the made-here scratches when it did not. It rides the
        // mesh's own UVs, and the mesh turns with the physics' quaternion —
        // which is what finally makes the roll *visible*: a perfect mirror
        // looks the same from every orientation, scuffs do not.
        //
        // A table's decal is authored for the original's blending — marks in
        // the colour channels, coverage in the alpha, meant to be added over
        // its ball image — and fed to the material path raw it *becomes* the
        // ball: alpha near zero everywhere, so the steel vanishes and only
        // the scratches float. `ball_wear` folds it into the one shape the
        // shader wants: a multiplicative map, white where the steel is
        // untouched, dimmed where a mark scatters what the mirror would have
        // returned.
        let decal = soften(
            scene
                .image(&scene.ball_decal)
                .and_then(ball_wear)
                .unwrap_or_else(vpw_table::ball::scratches),
        );
        for _ in 0..MAX_BALLS {
            parts.push(
                make_part(
                    device,
                    ball,
                    ball_first,
                    ball_count,
                    Some(ball_material),
                    Some(&decal),
                    Mat4::IDENTITY,
                    false,
                    0.0,
                    0.0,
                    0.0,
                )
                .0,
            );
        }

        // And a shadow slot behind every ball slot: a soft dark disc
        // projected onto the playfield, which is most of what keeps a ball
        // looking like it is *on* the table — above all in the flat mode,
        // where the table under it is a photograph.
        let shadow_mesh = vpw_table::ball::shadow_mesh();
        let (shadow_first, shadow_count) = push_mesh(&shadow_mesh, &mut vertices, &mut indices);
        let shadow_material = vpw_table::ball::shadow_material();
        let shadow_image = vpw_table::ball::shadow_image();
        for _ in 0..MAX_BALLS {
            parts.push(
                make_part(
                    device,
                    &shadow_mesh,
                    shadow_first,
                    shadow_count,
                    Some(&shadow_material),
                    Some(&shadow_image),
                    Mat4::IDENTITY,
                    false,
                    0.0,
                    0.0,
                    0.0,
                )
                .0,
            );
        }

        // The order the transparent pass walks in, worked out once: by each
        // piece's own depth bias, more negative last. Stable, so everything at
        // the same bias — which is nearly every table — comes out exactly as
        // it went in.
        let blended_order = {
            let mut order: Vec<usize> = (0..parts.len()).collect();
            order.sort_by(|&a, &b| parts[b].sort_key.total_cmp(&parts[a].sort_key));
            order
        };

        Self {
            script_images: Default::default(),
            material_layout: pipeline.material_layout.clone(),
            sampler,
            white,
            vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vpw-dynamic-vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vpw-dynamic-indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
            parts,
            first_ball,
            blended_order,
        }
    }

    pub(crate) fn reflects(&self, index: usize) -> bool {
        self.parts[index].reflected && index < self.first_ball + MAX_BALLS
    }

    /// Pack visible balls so the shader can terminate at the first empty slot.
    pub(crate) fn shadow_balls(&self) -> [[f32; 4]; MAX_BALLS] {
        let mut spheres = [[0.0; 4]; MAX_BALLS];
        for (sphere, part) in spheres.iter_mut().zip(
            self.parts[self.first_ball..][..MAX_BALLS]
                .iter()
                .filter(|p| p.visible),
        ) {
            let m = part.written;
            *sphere = m
                .w_axis
                .truncate()
                .extend(m.x_axis.truncate().length())
                .to_array();
        }
        spheres
    }

    pub(crate) fn reflection_geometry(&self) -> &wgpu::Buffer {
        &self.vertices
    }

    pub(crate) fn reflected_parts(
        &self,
    ) -> impl Iterator<Item = ((Vec3, Vec3), Option<(Mat4, u32)>)> + '_ {
        self.parts.iter().enumerate().map(|(i, p)| {
            let state = (self.reflects(i) && p.visible && p.index_count != 0).then(|| {
                (
                    p.written,
                    p.image_revision ^ p.layer.as_ref().map_or(0, |layer| layer.written.to_bits()),
                )
            });
            (p.bounds, state)
        })
    }

    /// Keep the live material uniform so a swap cannot reset opacity or lighting.
    pub fn set_part_image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        index: usize,
        name: &str,
    ) {
        let Some(part) = self.parts.get_mut(index) else {
            return;
        };
        if part.image.eq_ignore_ascii_case(name) {
            return;
        }
        part.image.clear();
        part.image.push_str(name);
        part.image.make_ascii_lowercase();
        part.image_revision = part.image_revision.wrapping_add(1);
        let picture = self.script_images.resolve(device, queue, &part.image);
        let view = picture.as_ref().map_or(&self.white, |p| &p.view);
        part.material = crate::scene::material_binding(
            device,
            &self.material_layout,
            &part.material_uniform,
            view,
            &self.sampler,
        );
        if part.layer.is_some() {
            return;
        }
        let alpha = picture.as_ref().is_some_and(|p| p.translucent);
        part.material_transparent = part.transparency_by_alpha[usize::from(alpha)];
        part.transparent = part.primitive_depth_mask == Some(false)
            || part.material_transparent
            || part.appearance[1] != 0.0;
        let textured = f32::from(picture.is_some());
        let threshold = picture.map_or(-1.0, |p| p.alpha_test);
        use crate::scene::GpuMaterial;
        queue.write_buffer(
            &part.material_uniform,
            std::mem::offset_of!(GpuMaterial, flags) as u64,
            bytemuck::bytes_of(&textured),
        );
        queue.write_buffer(
            &part.material_uniform,
            (std::mem::offset_of!(GpuMaterial, extra) + 2 * size_of::<f32>()) as u64,
            bytemuck::bytes_of(&threshold),
        );
    }

    /// How many table pieces there are, not counting the ball slots.
    pub fn table_parts(&self) -> usize {
        self.first_ball
    }

    /// Moves one of the table's pieces.
    pub fn set_part_transform(&mut self, queue: &wgpu::Queue, index: usize, m: Mat4) {
        self.write(queue, index, Some(m));
    }

    pub fn set_part_tint(&mut self, queue: &wgpu::Queue, index: usize, tint: [f32; 3]) {
        let Some(part) = self.parts.get_mut(index) else {
            return;
        };
        if part.tint == tint {
            return;
        }
        part.tint = tint;
        part.image_revision = part.image_revision.wrapping_add(1);
        if let Some(layer) = &mut part.layer {
            layer.color = tint;
            queue.write_buffer(
                &layer.uniform,
                0,
                bytemuck::bytes_of(
                    &crate::scene::additive_material(tint, layer.written).base_color,
                ),
            );
        } else {
            queue.write_buffer(
                &part.material_uniform,
                std::mem::offset_of!(crate::scene::GpuMaterial, tint) as u64,
                bytemuck::bytes_of(&tint),
            );
        }
    }

    /// The original multiplies the final shaded alpha by the primitive's
    /// percentage. This stays independent of the texture cutout threshold.
    pub fn set_part_appearance(
        &mut self,
        queue: &wgpu::Queue,
        index: usize,
        opacity: f32,
        lighting: f32,
    ) {
        let Some(part) = self.parts.get_mut(index) else {
            return;
        };
        if let Some(layer) = &mut part.layer {
            layer.alpha = opacity;
            self.set_layer_level(queue, index, 1.0);
            return;
        }
        let appearance = [lighting, 1.0 - opacity.max(0.0)];
        if part.appearance == appearance {
            return;
        }
        part.appearance = appearance;
        part.image_revision = part.image_revision.wrapping_add(1);
        part.transparent = part.primitive_depth_mask == Some(false)
            || part.material_transparent
            || appearance[1] != 0.0;
        queue.write_buffer(
            &part.material_uniform,
            std::mem::offset_of!(crate::scene::GpuMaterial, blend) as u64,
            bytemuck::bytes_of(&appearance),
        );
    }

    pub fn set_part_visible(&mut self, index: usize, visible: bool) {
        if let Some(part) = self.parts.get_mut(index) {
            part.visible = visible;
        }
    }

    /// Moves ball `index`, or hides it with `None`. Its shadow follows: the
    /// ball's translation dropped to the playfield, its radius read back off
    /// the matrix — the transform is `translation · scale · rotation`, so a
    /// basis vector's length is the radius.
    pub fn set_ball_transform(&mut self, queue: &wgpu::Queue, index: usize, m: Option<Mat4>) {
        self.set_ball_pose(queue, index, m, true);
    }

    pub fn set_ball_pose(
        &mut self,
        queue: &wgpu::Queue,
        index: usize,
        m: Option<Mat4>,
        cast_shadow: bool,
    ) {
        if index >= MAX_BALLS {
            return;
        }
        self.write(queue, self.first_ball + index, m);
        let shadow = m.filter(|_| cast_shadow).map(|m| {
            let at = m.w_axis;
            let radius = m.x_axis.truncate().length().max(1.0);
            vpw_table::ball::shadow_transform(Vec3::new(at.x, at.y, 0.0), radius)
        });
        self.write(queue, self.first_ball + MAX_BALLS + index, shadow);
    }

    fn write(&mut self, queue: &wgpu::Queue, index: usize, m: Option<Mat4>) {
        let Some(part) = self.parts.get_mut(index) else {
            return;
        };
        match m {
            Some(m) => {
                part.visible = true;
                // An exact comparison on purpose: the question is not whether
                // the piece moved enough to see, it is whether the bytes about
                // to be sent are the ones already there.
                if m != part.written {
                    part.written = m;
                    queue.write_buffer(
                        &part.model_buffer,
                        0,
                        bytemuck::bytes_of(&GpuModel::new(m)),
                    );
                }
            }
            None => part.visible = false,
        }
    }

    /// Whether anything is going to be drawn in the given pass.
    pub fn any(&self, transparent: bool) -> bool {
        self.parts
            .iter()
            .any(|p| p.visible && p.transparent == transparent && p.index_count > 0)
    }

    /// The lamp each additive layer belongs to, by the part's index.
    ///
    /// Resolved by the caller against the *table's* lamps and not the
    /// renderer's, for the reason a bake exists at all: the lamps whose light
    /// has been baked into these layers are switched **invisible** in the file
    /// — their bulbs and halos are already painted into the bake — and an
    /// invisible light is not one this renderer carries. Its state is still
    /// live in the script, which is the only place left to ask. The flashers
    /// resolve their own light-map link the same way.
    pub fn layer_lights(&self) -> impl Iterator<Item = (usize, Option<&str>)> {
        self.parts
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.layer.as_ref().map(|l| (i, l.name.as_deref())))
    }

    /// How much of layer `index` to add: 0 for a lamp that is off, 1 for one at
    /// full power, and the fraction in between while it fades.
    ///
    /// The original's `m_currentIntensity / (m_intensity * m_intensity_scale)`
    /// (`Primitive::Render`). Writes nothing when the lamp has not moved,
    /// which on a table with hundreds of lamps and a handful changing is
    /// nearly every layer, every frame.
    pub fn set_layer_level(&mut self, queue: &wgpu::Queue, index: usize, level: f32) {
        let Some(part) = self.parts.get_mut(index) else {
            return;
        };
        let Some(layer) = &mut part.layer else { return };
        let alpha = layer.alpha * level.max(0.0);
        if alpha == layer.written {
            return;
        }
        layer.written = alpha;
        queue.write_buffer(
            &layer.uniform,
            0,
            bytemuck::bytes_of(&crate::scene::additive_material(layer.color, alpha).base_color),
        );
    }

    /// Whether anything is light rather than a thing.
    pub fn any_additive(&self) -> bool {
        self.parts.iter().any(|p| p.visible && p.layer.is_some())
    }

    /// Emits the draws for the additive pass: the pieces that are light. Group
    /// 0 and the additive pipeline have to be bound already.
    pub fn draw_additive(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.draw_additive_filtered(pass, |_| true);
    }

    pub(crate) fn draw_additive_filtered(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        visible: impl Fn(usize) -> bool,
    ) {
        if !self.any_additive() {
            return;
        }
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for (i, p) in self.parts.iter().enumerate() {
            // A layer with nothing left to add is skipped without changing
            // the script's visibility flag (primitive.cpp:1088).
            if !visible(i)
                || !p.visible
                || !p.layer.as_ref().is_some_and(LightLayer::contributes)
                || p.index_count == 0
            {
                continue;
            }
            pass.set_bind_group(1, &p.material, &[]);
            pass.set_bind_group(2, &p.model, &[]);
            pass.draw_indexed(p.first_index..p.first_index + p.index_count, 0, 0..1);
        }
    }

    /// Emits the draws for one of the two lit passes. Group 0 has to be bound
    /// already; the pipeline too.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, transparent: bool) {
        self.draw_filtered(pass, transparent, |_| true);
    }

    pub(crate) fn layer_depths(&self) -> impl Iterator<Item = (usize, f32, bool, bool)> + '_ {
        self.parts.iter().enumerate().filter_map(|(index, part)| {
            if !part.visible || part.index_count == 0 {
                return None;
            }
            match &part.layer {
                Some(layer) if layer.contributes() => Some((index, part.sort_key, true, false)),
                None if part.transparent => Some((
                    index,
                    part.sort_key,
                    false,
                    part.primitive_depth_mask == Some(true),
                )),
                _ => None,
            }
        })
    }

    pub(crate) fn draw_layers(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        indices: impl Iterator<Item = usize>,
    ) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for index in indices {
            let part = &self.parts[index];
            pass.set_bind_group(1, &part.material, &[]);
            pass.set_bind_group(2, &part.model, &[]);
            pass.draw_indexed(
                part.first_index..part.first_index + part.index_count,
                0,
                0..1,
            );
        }
    }

    pub(crate) fn draw_filtered(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        transparent: bool,
        visible: impl Fn(usize) -> bool,
    ) {
        if !self.any(transparent) {
            return;
        }
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        // The transparent pass has an order to keep; the opaque one has a
        // depth buffer and does not care.
        let order: &[usize] = if transparent {
            &self.blended_order
        } else {
            &[]
        };
        let walk: Box<dyn Iterator<Item = usize>> = if transparent {
            Box::new(order.iter().copied())
        } else {
            Box::new(0..self.parts.len())
        };
        for i in walk {
            if !visible(i) {
                continue;
            }
            let p = &self.parts[i];
            // A layer of light is drawn by `draw_additive` and nowhere else.
            if !p.visible || p.layer.is_some() || p.transparent != transparent || p.index_count == 0
            {
                continue;
            }
            pass.set_bind_group(1, &p.material, &[]);
            pass.set_bind_group(2, &p.model, &[]);
            pass.draw_indexed(p.first_index..p.first_index + p.index_count, 0, 0..1);
        }
    }
}

/// A table's ball decal, folded into the wear map the shader expects.
///
/// The original blends the decal over its ball image — marks in the colour
/// channels, coverage in the alpha (`BallShader.hlsl`, scratches mode). The
/// material path here has no second layer to blend: the ball's one texture
/// multiplies its reflections. So the decal becomes that multiplier — white
/// where it covers nothing, dimmed in proportion to how much mark it carries —
/// which is what a scratch does to a mirror: scatter part of what it would
/// have returned. `None` when the image cannot be decoded, and the caller
/// falls back to the scratches made in `vpw_table::ball`.
/// Blurs the wear until it reads as haze rather than engraving.
///
/// A decal's strokes are drawn pixel-sharp, and pixel-sharp marks on a curved
/// mirror look like cracks in it. Real wear is thousands of overlapping
/// micro-scratches, and what the eye gets of it is a soft smudge. Two passes
/// of a small box blur are that smudge; the horizontal pass wraps, because
/// the sphere's UV seam is a meridian and a blur that stopped at it would
/// draw the seam on the ball.
fn soften(mut wear: vpw_table::geometry::Image) -> vpw_table::geometry::Image {
    let (w, h) = (wear.width as usize, wear.height as usize);
    let Some(px) = wear.rgba.as_mut() else {
        return wear;
    };
    let mut gray: Vec<u16> = px.as_chunks::<4>().0.iter().map(|t| t[0] as u16).collect();
    let mut pass = vec![0u16; gray.len()];
    const R: isize = 2;
    for _ in 0..2 {
        // Horizontal, wrapping.
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0u32;
                for dx in -R..=R {
                    let sx = (x as isize + dx).rem_euclid(w as isize) as usize;
                    sum += gray[y * w + sx] as u32;
                }
                pass[y * w + x] = (sum / (2 * R + 1) as u32) as u16;
            }
        }
        // Vertical, clamped: the poles are not each other's neighbours.
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0u32;
                for dy in -R..=R {
                    let sy = (y as isize + dy).clamp(0, h as isize - 1) as usize;
                    sum += pass[sy * w + x] as u32;
                }
                gray[y * w + x] = (sum / (2 * R + 1) as u32) as u16;
            }
        }
    }
    for (texel, g) in px.as_chunks_mut::<4>().0.iter_mut().zip(&gray) {
        let v = *g as u8;
        texel[0] = v;
        texel[1] = v;
        texel[2] = v;
    }
    wear
}

fn ball_wear(image: &vpw_table::geometry::Image) -> Option<vpw_table::geometry::Image> {
    let rgba: std::borrow::Cow<[u8]> = match (&image.rgba, &image.encoded) {
        (Some(px), _) => std::borrow::Cow::Borrowed(px),
        (None, Some(bytes)) => {
            std::borrow::Cow::Owned(image::load_from_memory(bytes).ok()?.to_rgba8().into_raw())
        }
        (None, None) => return None,
    };
    if rgba.len() < (image.width * image.height * 4) as usize {
        return None;
    }
    let px = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|texel| {
            // The mark is the colour itself. Decals of this era are additive
            // maps — black adds nothing, a bright stroke is a scratch — and
            // their alpha is noise (F-14's "Scratches" never rises above 43).
            let mark = texel[..3].iter().copied().max().unwrap_or(0) as u32;
            // Well under half strength: wear is something noticed on the
            // second look, and at full weight the ball reads as damaged
            // rather than played.
            let dim = 255 - (mark / 4) as u8;
            [dim, dim, dim, 255]
        })
        .collect();
    Some(vpw_table::geometry::Image {
        name: "vpw-ball-wear".into(),
        encoded: None,
        rgba: Some(px),
        width: image.width,
        height: image.height,
        has_alpha: false,
        alpha_test: -1.0,
        redrawn: false,
    })
}
