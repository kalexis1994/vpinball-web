//! The lights on the GPU.
//!
//! They get their own pipelines and their own pass, after the geometry: they
//! are drawn **additively** over what is already there, without writing depth
//! — but testing it, so that an insert is not visible through a ramp that
//! covers it.
//!
//! The original draws them with `blend_modulate_vs_add` at 0.0001, which is its
//! way of saying "pure additive without turning blending off"
//! (`light.cpp:781`).
//!
//! # A lit insert is a texture, lit
//!
//! A classic light with a picture is not a halo. The original draws it with
//! the `light_with_texture` technique (`light.cpp:808-811`): the picture is
//! bound as `tex_light_color`, the light lies on a surface whose *material* is
//! set on the shader (`:807`), and the fragment lights the picture's texel
//! through that material before folding the halo into it. So such a light
//! needs what a piece of the table needs — a material block and a texture —
//! and it gets them the way a piece of the table does: through
//! [`crate::scene::material_slot`], into the pipeline's material layout. Two
//! lights on the same surface with the same picture share one slot; F-14 has
//! sixty inserts and one picture between them.

use std::collections::HashMap;
use wgpu::util::DeviceExt;

/// What the shader needs from each light.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuLight {
    /// xyz = center, w = 1 / range
    center: [f32; 4],
    /// rgb = center color, a = intensity
    color: [f32; 4],
    /// rgb = edge color, a = falloff exponent
    color2: [f32; 4],
    /// x = how much the halo modulates rather than adds, y = how much of it
    /// reaches the transmitted-light buffer, z = image mode (the picture as it
    /// is, not lit).
    blend: [f32; 4],
}

/// One vertex of a light's mesh: where it is, where on the insert's picture
/// it looks (`light.cpp:515-520`), and which lamp it belongs to. The id is
/// what lets every lamp of a class share one draw call: the vertex stage
/// fetches that lamp's row of the data texture. A light with no picture
/// carries zero uvs; the untextured techniques never read them.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuLightVertex {
    pos: [f32; 3],
    uv: [f32; 2],
    id: u32,
}

/// One uploaded light: where its indices live in the master list, and its
/// data block.
pub struct Light {
    /// This lamp's slice of [`Lights::master_indices`]: start, count.
    range: (u32, u32),
    /// This lamp's row of the data texture, kept on the CPU so a change can
    /// be written without rebuilding the parts that did not move.
    data: GpuLight,
    /// The two colours as the file gives them, before the incandescent fader
    /// tints them by the filament's temperature. Kept because that tint is a
    /// *ratio* applied to the originals every frame, and folding it into
    /// `data` would compound it.
    base_color: [f32; 3],
    base_color2: [f32; 3],
    /// The lamp itself: the level it is showing, where in the blink pattern it
    /// is, how hot its filament is. See `vpw_table::light::Lamp`.
    lamp: vpw_table::light::Lamp,
    /// Whether this one blends as a bulb rather than as a flat additive disc.
    bulb: bool,
    sort_depth: f32,
    /// Whether it belongs to the room the machine stands in rather than to the
    /// machine. See [`vpw_table::light::Light::scenery`].
    scenery: bool,
    /// `TRMS`. Zero keeps the lamp out of the transmitted-light pass entirely
    /// (`light.cpp:600`).
    transmission: f32,
    /// Whether the **file** declared this one a blinker. See
    /// [`Lights::blinks`].
    blinking: bool,
    /// The insert's picture, as an index into [`Lights::texel_binds`], when
    /// it has one that resolved. `None` is the original's null `offTexel`
    /// (`light.cpp:708`), which takes the halo-only technique (`:823`).
    texel: Option<usize>,
    /// Whether the light is drawn at zero intensity. See
    /// `vpw_table::light::Light::drawn_when_off`.
    drawn_when_off: bool,
    /// The lamp at full power, kept so a baked lamp's live level can be read
    /// as a fraction of the level its bake was traced at.
    full: f32,
    /// Which baked group this lamp's illumination lives in, if any. Its halo
    /// still draws — the glow is the bulb itself — but it leaves the frame's
    /// point-light table, or the light would arrive twice, and the halo
    /// shrinks to the bulb ([`BAKED_HALO_SHRINK`]).
    baked: Option<u8>,
    /// `1 / falloff` as uploaded, so baking and unbaking can set the halo's
    /// reach absolutely rather than compounding a factor on every call.
    range_w: f32,
}

/// How strongly a lit bulb lights the surfaces around it, per unit of its
/// own intensity. See `GpuFrame::gi` for why this exists at all.
///
/// Calibrated on F-14's attract: its GI bulbs run at 8 with a falloff of 200,
/// and this puts the wood under them at the level a photograph of the real
/// machine shows — legible artwork in the bulbs' own red and blue, well short
/// of daylight. Not a physical constant: the original's intensities are halo
/// numbers, and this is the bridge from "how bright the halo paints" to "how
/// much light the bulb sheds".
pub const GI_ILLUMINATION: f32 = 0.15;

/// How much a baked lamp's halo shrinks.
///
/// A bulb's halo does two jobs in the original: the glow of the bulb itself,
/// and — through the modulate blend — a crude lighting of the field around
/// it. For a baked lamp the second job is done properly by the lightmap, so
/// its halo keeps only the first: the same brightness over a quarter of the
/// reach, which reads as a bulb and not as a floodlight drawn twice.
pub const BAKED_HALO_SHRINK: f32 = 4.0;

/// One bounce, for the shadows.
///
/// Direct light ends at each bulb's falloff, and a field lit by thirty bulbs
/// still keeps black patches wherever none of them reach — the flippers, a
/// far corner. A real machine has no black patches: the glass above, the
/// plastics and the wood itself scatter the light everywhere. This is that
/// first bounce, as a flat ambient term: the lit bulbs' total flux spread
/// over the field's area, in their average colour. It rises and falls with
/// the GI itself, so a game that cuts the GI for a light show still cuts the
/// room to black. Calibrated so the shadowed flanks sit at a fraction of the
/// lit field — the way a photograph of a machine in a dark arcade shows them —
/// rather than at nothing.
pub const GI_BOUNCE: f32 = 0.006;

/// The general illumination, gathered for one frame.
///
/// Two halves of the same light: the brightest lit bulbs as the frame's point
/// lights — two `vec4` rows per bulb, `[x, y, z, 1/range]` then
/// `[r·K, g·K, b·K, falloff_power]`, the colour already at the lamp's current
/// level and the calibration — and their first bounce as a flat colour.
#[derive(Default)]
pub struct Gi {
    pub rows: Vec<[[f32; 4]; 2]>,
    pub bounce: [f32; 3],
    /// Each baked group's live level, 0 to 1: what scales its lightmap layer
    /// this frame. Zero everywhere when nothing is baked, which also blanks
    /// the black stand-in texture.
    pub levels: [f32; 4],
}

impl Gi {
    /// Ignore the unlit suffix once per frame. Interior gaps keep their atlas
    /// indices, and even the faintest nonzero level still contributes.
    pub(crate) fn baked_layer_limit(&self, uploaded_layers: u32) -> u32 {
        let count = self.levels.len().min(uploaded_layers as usize);
        self.levels[..count]
            .iter()
            .rposition(|&level| level != 0.0)
            .map_or(0, |index| index as u32 + 1)
    }
}

#[test]
fn baked_layer_limit_preserves_fades_and_nonconsecutive_atlas_indices() {
    let mut gi = Gi::default();
    assert_eq!(gi.baked_layer_limit(4), 0);
    gi.levels = [1.0, 0.0, f32::EPSILON, -0.0];
    assert_eq!(gi.baked_layer_limit(0), 0);
    assert_eq!(gi.baked_layer_limit(2), 1);
    assert_eq!(gi.baked_layer_limit(4), 3);
    gi.levels[3] = 0.5;
    assert_eq!(gi.baked_layer_limit(4), 4);
    gi.levels[2..].fill(0.0);
    assert_eq!(gi.baked_layer_limit(4), 1);
}

/// Which of the four draws a call is making. They differ in the blend, in
/// whether they test depth, and in which lights they take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    /// A flat additive disc, depth-tested: the classic light with no picture.
    Classic,
    /// The classic light with a picture — the lit insert — depth-tested and
    /// added one-to-one.
    Texel,
    /// The modulating halo of a bulb light, depth-tested.
    Bulb,
}

impl Light {
    /// Pushes whatever the lamp has just changed into its data row. The GPU
    /// copy follows in one piece on the next [`Lights::prepare`] — hundreds
    /// of lamps fit in a twenty-eight-kilobyte texture, and one upload a
    /// frame beats a queue write per blink.
    fn write(&mut self) {
        let intensity = self.lamp.level();
        let tint = self.lamp.tint();
        self.data.color[3] = intensity;
        if tint == [1.0; 3] {
            return;
        }
        for (i, t) in tint.iter().enumerate() {
            self.data.color[i] = self.base_color[i] * t;
            self.data.color2[i] = self.base_color2[i] * t;
        }
    }
}

/// One run of the per-frame index list: a pipeline, the picture it binds if
/// it is the lit-insert one, and the slice of indices it draws. What used to
/// be a draw call per lamp is one of these per *class* — plus one per
/// distinct insert picture, which F-14 keeps to one for its sixty inserts.
struct Segment {
    depth: Option<f32>,
    which: Which,
    texel: Option<usize>,
    start: u32,
    count: u32,
}

/// Where a lamp stands and how far its light can reach, kept on the CPU from
/// upload. The flat bake ([`crate::flat`]) projects this to the screen to
/// decide how large a sprite each lamp's light needs.
#[derive(Debug, Clone, Copy)]
pub struct Footprint {
    pub center: vpw_math::Vec3,
    /// The falloff radius: past it the lamp lights nothing, halo or GI.
    pub radius: f32,
    /// The lamp mesh's own extent — an insert's artwork can be wider than
    /// its falloff.
    pub bounds: (vpw_math::Vec3, vpw_math::Vec3),
    /// Whether this lamp's illumination lives in a baked lightmap layer,
    /// which spreads over the whole field rather than staying inside the
    /// falloff.
    pub baked: bool,
}

pub struct Lights {
    pub pipeline: wgpu::RenderPipeline,
    /// The same shape with no depth test and the transmission scale folded in,
    /// for the transmitted-light pass.
    flat: wgpu::RenderPipeline,
    /// A bulb light's halo, which modulates as well as adds. See `fs_bulb`.
    bulb: wgpu::RenderPipeline,
    /// The lit insert: a picture lit through its surface's material with the
    /// halo folded in. See `fs_texel`.
    texel: wgpu::RenderPipeline,
    pub layout: wgpu::BindGroupLayout,
    /// Every lamp's mesh in one vertex buffer, id per vertex.
    vertices: Option<wgpu::Buffer>,
    /// Every lamp's indices, on the CPU: [`Lights::prepare`] copies the lit
    /// lamps' slices into the frame's index buffer.
    master_indices: Vec<u32>,
    /// The data texture: four texels per lamp, one row each.
    data_tex: Option<wgpu::Texture>,
    data_bind: Option<wgpu::BindGroup>,
    /// The lit inserts' pictures, shared per (material, image).
    texel_binds: Vec<wgpu::BindGroup>,
    /// The index buffer [`Lights::prepare`] fills for the frame, and how many
    /// indices fit in it before it must grow.
    frame_indices: Option<wgpu::Buffer>,
    frame_capacity: usize,
    /// What [`Lights::draw`] runs this frame.
    segments: Vec<Segment>,
    /// The transmitted-light pass's slice of the frame indices.
    transmitted_range: (u32, u32),
    pub(crate) transmitted_lamps: Vec<(usize, GpuLight)>,
    /// Whether a lamp changed since the data texture was last written.
    dirty: bool,
    /// What goes in the material's slot for a light that has no picture.
    ///
    /// The light's own data is at group 2 so that a lit insert can take the
    /// material shader's group 1 unchanged, and a light without a picture has
    /// nothing to put there. WebGPU lets a pipeline layout leave the slot
    /// empty, but whether a draw then has to bind *something* to it is the
    /// kind of question two implementations answer differently; an empty
    /// bind group is the answer they all accept.
    empty: wgpu::BindGroup,
    pub lights: Vec<Light>,
    /// The lamps' names, in the same order, so a caller can find the one the
    /// script is talking about.
    pub names: Vec<String>,
    /// Each lamp mesh's extent, in the same order, kept from upload for
    /// [`Lights::footprint`].
    mesh_bounds: Vec<(vpw_math::Vec3, vpw_math::Vec3)>,
    /// The playfield's area in VPU², learned at upload. What the bounce
    /// divides the lit flux by: the same bulbs in a bigger room make a dimmer
    /// wall.
    field_area: f32,
    /// Whether the GI departure applies at all. A table that ships its own
    /// lightmaps was authored with its light transport in it, and adding ours
    /// on top would light everything twice (`crate::bake::prebaked`).
    departure: bool,
}

impl Lights {
    /// The general illumination as the frame wants it. See [`Gi`].
    ///
    /// Bulbs only: a classic light is an insert, a picture in the surface,
    /// and its light pass already adds it. Ordered by emitted flux —
    /// intensity times the square of the range — so a wide dim GI string
    /// outranks a small bright insert, which is the ordering that matters
    /// for lighting a room.
    pub fn gi_sources(&self, max: usize) -> Gi {
        if !self.departure {
            return Gi {
                rows: Vec::new(),
                bounce: [0.0; 3],
                levels: [0.0; 4],
            };
        }
        let mut lit: Vec<(f32, &Light)> = self
            .lights
            .iter()
            .filter(|l| l.bulb)
            .filter_map(|l| {
                let level = l.data.color[3];
                if level <= 0.0 {
                    return None;
                }
                let range = 1.0 / l.data.center[3].max(1e-6);
                Some((level * range * range, l))
            })
            .collect();
        // The bounce takes every lit bulb — the baked ones included, since a
        // bake holds direct light and its shadows, not the scatter — and the
        // cut below only the strongest: a bulb too dim to matter as a point
        // still warms the room.
        let mut bounce = [0.0f32; 3];
        if self.field_area > 0.0 {
            // Still in file order here, before sorting or limiting highlights.
            for &(flux, l) in &lit {
                for (b, c) in bounce.iter_mut().zip(&l.data.color[..3]) {
                    *b += c * flux * GI_BOUNCE / self.field_area;
                }
            }
        }

        // How lit each baked group is, against the full level its bake was
        // traced at. On F-14 the warm string is the relay's and all-or-
        // nothing while the red and blue strings flash on their own; the
        // per-group average keeps every case honest.
        let (mut level_sum, mut full_sum) = ([0.0f32; 4], [0.0f32; 4]);
        for l in &self.lights {
            let Some(g) = l.baked else { continue };
            let g = g as usize;
            if g < 4 {
                level_sum[g] += l.data.color[3];
                full_sum[g] += l.full;
            }
        }
        let mut levels = [0.0f32; 4];
        for g in 0..4 {
            if full_sum[g] > 0.0 {
                levels[g] = level_sum[g] / full_sum[g];
            }
        }
        lit.sort_by(|a, b| b.0.total_cmp(&a.0));
        lit.truncate(max);
        if std::env::var("VPW_GI_DEBUG").is_ok() {
            for (flux, l) in &lit {
                eprintln!(
                    "GI pick: flux {flux:.0} level {} color {:?} range {:.0} power {}",
                    l.data.color[3],
                    &l.data.color[..3],
                    1.0 / l.data.center[3],
                    l.data.color2[3]
                );
            }
        }
        let rows = lit
            .iter()
            .map(|(_, l)| {
                let level = l.data.color[3] * GI_ILLUMINATION;
                // A baked lamp stays in the table for the ball's glints —
                // steel mirrors every lit bulb — but its diffuse job is the
                // lightmap's now, and the sign of the falloff power is how
                // the shader tells the two apart.
                let power = if l.baked.is_some() {
                    -l.data.color2[3]
                } else {
                    l.data.color2[3]
                };
                [
                    l.data.center,
                    [
                        l.data.color[0] * level,
                        l.data.color[1] * level,
                        l.data.color[2] * level,
                        power,
                    ],
                ]
            })
            .collect();
        Gi {
            rows,
            bounce,
            levels,
        }
    }

    /// Marks each group's lamps as living in that layer of the baked
    /// lightmap. Resolved by name rather than index, because a bake can come
    /// back from a cache that outlived the scene it was traced from.
    pub fn set_baked_groups(&mut self, groups: &[Vec<String>]) {
        for l in &mut self.lights {
            l.baked = None;
        }
        for (g, names) in groups.iter().take(4).enumerate() {
            for name in names {
                for (i, existing) in self.names.iter().enumerate() {
                    if existing.eq_ignore_ascii_case(name) {
                        self.lights[i].baked = Some(g as u8);
                    }
                }
            }
        }
        // The halo of a baked lamp hugs its bulb; everyone else's reach is
        // put back where the file had it.
        for l in &mut self.lights {
            let shrink = if l.baked.is_some() {
                BAKED_HALO_SHRINK
            } else {
                1.0
            };
            l.data.center[3] = l.range_w * shrink;
        }
        self.dirty = true;
    }

    /// Builds the pipelines against the table's own layouts.
    ///
    /// The lit insert needs the material shader's frame — the environment
    /// map, for the light loop — and its material layout; the halos need only
    /// the frame uniform. The transmitted-light pass is drawn with the frame
    /// layout that leaves the transmitted-light texture *out*, because that
    /// pass is the one writing it.
    pub fn new(
        device: &wgpu::Device,
        pipeline: &crate::pipeline::TablePipeline,
        color_format: wgpu::TextureFormat,
        samples: u32,
    ) -> Self {
        Self::with_shaders(
            device,
            pipeline,
            color_format,
            samples,
            include_str!("material.wgsl"),
            include_str!("light.wgsl"),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn swap_pipelines(&mut self, other: &mut Self) {
        std::mem::swap(&mut self.pipeline, &mut other.pipeline);
        std::mem::swap(&mut self.flat, &mut other.flat);
        std::mem::swap(&mut self.bulb, &mut other.bulb);
        std::mem::swap(&mut self.texel, &mut other.texel);
    }

    pub(crate) fn with_shaders(
        device: &wgpu::Device,
        pipeline: &crate::pipeline::TablePipeline,
        color_format: wgpu::TextureFormat,
        samples: u32,
        material: &str,
        light: &str,
    ) -> Self {
        // One module, the material shader with the light stages after it. See
        // the header of `light.wgsl` for why the two share a module.
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vpw-light-shader"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{}{}{}", material, include_str!("ball_shadows.wgsl"), light).into(),
            ),
        });

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vpw-light-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Texture {
                    // Rgba32Float, fetched with `textureLoad`: unfilterable
                    // is a statement of fact, not a restriction.
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let empty_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vpw-light-empty-layout"),
            entries: &[],
        });
        let empty = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vpw-light-empty-bg"),
            layout: &empty_layout,
            entries: &[],
        });

        // Three pipeline layouts: the halos in the scene, the halos in the
        // transmitted-light pass, and the lit insert with its material.
        let halo_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vpw-light-pipeline-layout"),
            bind_group_layouts: &[
                Some(&pipeline.frame_layout),
                Some(&empty_layout),
                Some(&layout),
            ],
            immediate_size: 0,
        });
        let transmitted_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vpw-light-transmitted-pipeline-layout"),
            bind_group_layouts: &[
                Some(&pipeline.light_frame_layout),
                Some(&empty_layout),
                Some(&layout),
            ],
            immediate_size: 0,
        });
        let texel_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vpw-light-texel-pipeline-layout"),
            bind_group_layouts: &[
                Some(&pipeline.frame_layout),
                Some(&pipeline.material_layout),
                Some(&layout),
            ],
            immediate_size: 0,
        });

        let attributes = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuLightVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Uint32,
                    offset: 20,
                    shader_location: 2,
                },
            ],
        })];

        // In the scene the halo must be occluded — an insert under a ramp is
        // not visible through it — so it tests depth without writing it. In the
        // transmitted-light pass there is no depth buffer at all and there
        // should not be: the question there is where the lamp light *is*, not
        // what can see it, and the original disables z for the same pass with
        // the same reasoning (`Renderer.cpp:1496`).
        let tested = || {
            Some(wgpu::DepthStencilState {
                format: crate::pipeline::DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            })
        };

        let make = |name: &str,
                    pipeline_layout: &wgpu::PipelineLayout,
                    entry: &str,
                    blend: wgpu::BlendComponent,
                    depth: Option<wgpu::DepthStencilState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_light"),
                    buffers: &attributes,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: Some(wgpu::BlendState {
                            color: blend,
                            alpha: wgpu::BlendComponent::REPLACE,
                        }),
                        write_mask: wgpu::ColorWrites::COLOR,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                // The depth test doubles as the address: a halo with one is
                // drawn in the scene pass, which is multisampled; the flat
                // one draws into the transmitted-light buffer, which is not.
                multisample: wgpu::MultisampleState {
                    count: if depth.is_some() { samples } else { 1 },
                    ..Default::default()
                },
                depth_stencil: depth,
                multiview_mask: None,
                cache: None,
            })
        };

        // Additive: the light **adds** to what is already there. The alpha the
        // shader returns modulates how much it adds at the edge of the halo,
        // where the attenuation has already faded it out.
        let additive = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline_classic = make("vpw-lights", &halo_layout, "fs_classic", additive, tested());
        let flat = make(
            "vpw-lights-flat",
            &transmitted_layout,
            "fs_transmitted",
            additive,
            None,
        );
        // The bulb halo's blend, which is where a bulb light differs from a
        // classic one. See `fs_bulb` in `light.wgsl` for what the three
        // settings compute; `light.cpp:827` is where the original sets them.
        let bulb = make(
            "vpw-lights-bulb",
            &halo_layout,
            "fs_bulb",
            wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                operation: wgpu::BlendOperation::ReverseSubtract,
            },
            tested(),
        );
        // The lit insert is added whole — `SRCBLEND ONE`, `DESTBLEND ONE`
        // (`light.cpp:815-817`), with the note that "TOTAN and Flintstones
        // inserts break if alpha blending is disabled here". Its alpha is the
        // overlay's and means nothing to the blend; scaling by it, the way the
        // halo is, would fade the artwork by the picture's own alpha channel.
        let texel = make(
            "vpw-lights-texel",
            &texel_layout,
            "fs_texel",
            wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            tested(),
        );

        Self {
            pipeline: pipeline_classic,
            bulb,
            flat,
            texel,
            layout,
            empty,
            vertices: None,
            master_indices: Vec::new(),
            data_tex: None,
            data_bind: None,
            texel_binds: Vec::new(),
            frame_indices: None,
            frame_capacity: 0,
            segments: Vec::new(),
            transmitted_range: (0, 0),
            transmitted_lamps: Vec::new(),
            dirty: false,
            lights: Vec::new(),
            names: Vec::new(),
            mesh_bounds: Vec::new(),
            field_area: 0.0,
            departure: true,
        }
    }

    /// Uploads a table's lights, pictures included.
    ///
    /// The scene is needed and not just its lights: an insert's picture is
    /// one of the table's images and the material it is lit through is one of
    /// the table's materials, both resolved by name the way the original's
    /// `GetImage` and `GetSurfaceMaterial` resolve them (`light.cpp:373`,
    /// `:708`).
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline: &crate::pipeline::TablePipeline,
        scene: &vpw_table::geometry::Scene,
    ) {
        let lights = &scene.lights;
        self.names = lights.iter().map(|l| l.name.clone()).collect();
        self.mesh_bounds = lights
            .iter()
            .map(|l| {
                let mut min = vpw_math::Vec3::splat(f32::MAX);
                let mut max = vpw_math::Vec3::splat(f32::MIN);
                for v in &l.vertices {
                    let p = vpw_math::Vec3::new(v[0], v[1], v[2]);
                    min = min.min(p);
                    max = max.max(p);
                }
                if l.vertices.is_empty() {
                    (l.center, l.center)
                } else {
                    (min, max)
                }
            })
            .collect();
        let b = &scene.playfield;
        self.field_area = ((b.max.x - b.min.x) * (b.max.y - b.min.y)).abs();
        self.departure = !crate::bake::prebaked(scene);

        // The same sampler and the same fallback as the table's pieces, so an
        // insert samples its picture exactly the way the playfield under it
        // samples the same picture. The original asks for clamp addressing
        // here (`light.cpp:811`) where the table's pieces wrap; the insert's
        // coordinates are inside the table and so inside 0..1, and the one
        // texel at the border where the two differ is not worth a second
        // sampler.
        let sampler = crate::scene::table_sampler(device);
        let white = crate::scene::white_texture(device, queue);
        // One slot per (surface material, picture): the picture is uploaded
        // once, not once per insert.
        let mut slots: HashMap<(String, String), Option<usize>> = HashMap::new();
        self.texel_binds.clear();

        let mut vertices: Vec<GpuLightVertex> = Vec::new();
        let mut master: Vec<u32> = Vec::new();

        self.lights =
            lights
                .iter()
                .enumerate()
                .map(|(id, l)| {
                    // The lamp starts where the file leaves it — lit if the file
                    // says lit — rather than at zero with a fade to climb out of.
                    let lamp = vpw_table::light::Lamp::new(l);
                    let tint = lamp.tint();
                    let data = GpuLight {
                        center: [
                            l.center.x,
                            l.center.y,
                            l.center.z,
                            1.0 / l.falloff_radius.max(1.0),
                        ],
                        color: [
                            l.color[0] * tint[0],
                            l.color[1] * tint[1],
                            l.color[2] * tint[2],
                            lamp.level(),
                        ],
                        blend: [
                            l.modulate,
                            l.transmission_scale,
                            if l.image_mode { 1.0 } else { 0.0 },
                            scene.effects.shadow_light(&l.name)[3],
                        ],
                        color2: [
                            l.color2[0] * tint[0],
                            l.color2[1] * tint[1],
                            l.color2[2] * tint[2],
                            l.falloff_power.max(0.1),
                        ],
                    };
                    let texel = if l.image.is_empty() {
                        None
                    } else {
                        let key = (
                            l.surface_material.to_ascii_lowercase(),
                            l.image.to_ascii_lowercase(),
                        );
                        *slots.entry(key).or_insert_with(|| {
                            let slot = crate::scene::material_slot(
                                device,
                                queue,
                                &pipeline.material_layout,
                                &sampler,
                                &white,
                                scene.material(&l.surface_material),
                                scene.image(&l.image),
                                false,
                            );
                            // A name that is not one of the table's images is
                            // the original's null `offTexel`: the halo alone.
                            if slot.textured {
                                self.texel_binds.push(slot.bind_group);
                                Some(self.texel_binds.len() - 1)
                            } else {
                                None
                            }
                        })
                    };

                    let base = vertices.len() as u32;
                    vertices.extend(l.vertices.iter().enumerate().map(|(i, &pos)| {
                        GpuLightVertex {
                            pos,
                            uv: l.uvs.get(i).copied().unwrap_or([0.0; 2]),
                            id: id as u32,
                        }
                    }));
                    let start = master.len() as u32;
                    master.extend(l.indices.iter().map(|&i| i + base));

                    Light {
                        range: (start, l.indices.len() as u32),
                        data,
                        base_color: l.color,
                        base_color2: l.color2,
                        lamp,
                        bulb: l.is_bulb,
                        sort_depth: l.sort_depth,
                        scenery: l.scenery,
                        transmission: l.transmission_scale,
                        blinking: l.blinking,
                        full: l.intensity,
                        baked: None,
                        range_w: 1.0 / l.falloff_radius.max(1.0),
                        // Only with a picture that resolved: a light whose picture
                        // is missing falls back to the halo, and a halo at zero
                        // intensity is nothing.
                        drawn_when_off: texel.is_some() && l.drawn_when_off(),
                        texel,
                    }
                })
                .collect();

        self.master_indices = master;
        self.vertices = (!vertices.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vpw-light-vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });

        // The data texture: one row per lamp, four texels wide. Height one
        // minimum so a table without lamps still binds something.
        let rows = self.lights.len().max(1) as u32;
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vpw-light-data"),
            size: wgpu::Extent3d {
                width: 4,
                height: rows,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.data_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vpw-light-data-bg"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())),
            }],
        }));
        self.data_tex = Some(tex);
        self.frame_indices = None;
        self.frame_capacity = 0;
        self.dirty = true;
    }

    /// Writes the frame's index list and, when a lamp changed, the data
    /// texture. Once per frame, before any pass records: what used to be a
    /// bind-and-draw per lamp becomes a texture upload and a few
    /// `draw_indexed` ranges.
    ///
    /// `levels` overrides what every lamp says it is showing — the flat bake
    /// photographs the table with levels of its own choosing, and the real
    /// ones come back on the next prepared frame.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        levels: Option<&[f32]>,
        room: bool,
    ) {
        self.segments.clear();
        self.transmitted_range = (0, 0);
        self.transmitted_lamps.clear();
        if self.lights.is_empty() {
            return;
        }

        if self.dirty || levels.is_some() {
            let rows: Vec<GpuLight> = match levels {
                Some(lv) => self
                    .lights
                    .iter()
                    .enumerate()
                    .map(|(i, l)| {
                        let mut d = l.data;
                        d.color[3] = lv.get(i).copied().unwrap_or(0.0);
                        d
                    })
                    .collect(),
                None => self.lights.iter().map(|l| l.data).collect(),
            };
            if let Some(tex) = &self.data_tex {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(&rows),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(64),
                        rows_per_image: Some(rows.len() as u32),
                    },
                    wgpu::Extent3d {
                        width: 4,
                        height: rows.len() as u32,
                        depth_or_array_layers: 1,
                    },
                );
            }
            // A forced view is a loan: the real levels go back up next frame.
            self.dirty = levels.is_some();
        }

        let level = |i: usize, l: &Light| {
            // A lamp belonging to a room nobody is inside is off, which is the
            // cheapest way to say "not drawn and not lighting anything": it
            // falls out of every list below on the test each of them already
            // makes.
            if l.scenery && !room {
                return 0.0;
            }
            levels
                .and_then(|v| v.get(i).copied())
                .unwrap_or_else(|| l.lamp.level())
        };

        let mut ix: Vec<u32> = Vec::new();
        let push = |ix: &mut Vec<u32>, master: &[u32], l: &Light| {
            let (s, n) = l.range;
            ix.extend_from_slice(&master[s as usize..(s + n) as usize]);
        };

        // The original's order: classic discs, lit inserts, bulbs.
        let start = ix.len() as u32;
        for (i, l) in self.lights.iter().enumerate() {
            if !l.bulb && l.texel.is_none() && level(i, l) > 0.0 {
                push(&mut ix, &self.master_indices, l);
            }
        }
        if ix.len() as u32 > start {
            self.segments.push(Segment {
                depth: None,
                which: Which::Classic,
                texel: None,
                start,
                count: ix.len() as u32 - start,
            });
        }

        for t in 0..self.texel_binds.len() {
            let start = ix.len() as u32;
            for (i, l) in self.lights.iter().enumerate() {
                // A lit insert draws dark too (`light.cpp:713-718`), when its
                // picture says so.
                if l.texel == Some(t) && (level(i, l) > 0.0 || l.drawn_when_off) {
                    push(&mut ix, &self.master_indices, l);
                }
            }
            if ix.len() as u32 > start {
                self.segments.push(Segment {
                    depth: None,
                    which: Which::Texel,
                    texel: Some(t),
                    start,
                    count: ix.len() as u32 - start,
                });
            }
        }

        // Keep coplanar bulbs batched. Only a different sorting depth
        // requires a new run that can interleave with a painted layer.
        for (i, l) in self.lights.iter().enumerate() {
            if l.bulb && level(i, l) > 0.0 {
                let start = ix.len() as u32;
                push(&mut ix, &self.master_indices, l);
                if let Some(last) = self.segments.last_mut()
                    && last.depth == Some(l.sort_depth)
                {
                    last.count += ix.len() as u32 - start;
                } else {
                    self.segments.push(Segment {
                        depth: Some(l.sort_depth),
                        which: Which::Bulb,
                        texel: None,
                        start,
                        count: ix.len() as u32 - start,
                    });
                }
            }
        }

        // The transmitted-light buffer takes bulbs with something to
        // transmit, and only those (`light.cpp:600`).
        let start = ix.len() as u32;
        for (i, l) in self.lights.iter().enumerate() {
            if l.bulb && l.transmission > 0.0 && level(i, l) > 0.0 {
                let mut data = l.data;
                data.color[3] = level(i, l);
                self.transmitted_lamps.push((i, data));
                push(&mut ix, &self.master_indices, l);
            }
        }
        self.transmitted_range = (start, ix.len() as u32 - start);

        if ix.is_empty() {
            return;
        }
        if ix.len() > self.frame_capacity {
            self.frame_capacity = ix.len().next_power_of_two();
            self.frame_indices = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vpw-light-frame-indices"),
                size: (self.frame_capacity * 4) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(buffer) = &self.frame_indices {
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&ix));
        }
    }

    /// Turns a lamp on, off, or part way, with no fade at all.
    ///
    /// `state` is the original's `m_inPlayState` — 0 off, 1 on,
    /// `vpw_table::light::BLINKING` for the pattern, or any level in between
    /// from a 10.8 table — and `scale` is the script's `IntensityScale`, which
    /// a table uses to dim a lamp rather than switch it.
    ///
    /// For a caller with no clock to offer. Everything drawing a table should
    /// use [`Lights::animate`] instead: the fade is not decoration, it is what
    /// separates a bulb from a switch.
    pub fn set_state(&mut self, index: usize, state: f32, scale: f32) {
        let Some(light) = self.lights.get_mut(index) else {
            return;
        };
        if light.lamp.snap(state, scale) {
            light.write();
            self.dirty = true;
        }
    }

    /// One frame of a lamp's life: `Light::UpdateAnimation`, `light.cpp:299`.
    ///
    /// `dt_ms` is how much **table** time the frame was worth. The fade, the
    /// blink pattern and the filament all run off it, so a fade that keeps
    /// going while the physics is stopped would drift away from the game it
    /// belongs to.
    ///
    /// Writes nothing when nothing moved, which is almost always: a table has
    /// hundreds of lamps and a handful change on any given frame.
    pub fn animate(&mut self, index: usize, state: f32, scale: f32, dt_ms: f32) {
        let Some(light) = self.lights.get_mut(index) else {
            return;
        };
        if light.lamp.update(state, scale, dt_ms) {
            light.write();
            self.dirty = true;
        }
    }

    /// Synchronize with the lamp already evaluated by the script host.
    pub fn sync_lamp(&mut self, index: usize, source: &vpw_table::light::Lamp) {
        if let Some(light) = self.lights.get_mut(index)
            && light.lamp.sync_output(source)
        {
            light.write();
            self.dirty = true;
        }
    }

    /// The level lamp `index` is showing right now — the intensity the shader
    /// multiplies by, absolute rather than a fraction.
    pub fn level(&self, index: usize) -> f32 {
        self.lights.get(index).map_or(0.0, |l| l.data.color[3])
    }

    /// The level lamp `index` shows at full power, from the file.
    pub fn full_level(&self, index: usize) -> f32 {
        self.lights.get(index).map_or(0.0, |l| l.full)
    }

    /// Where lamp `index` stands and how far it reaches. See [`Footprint`].
    pub fn footprint(&self, index: usize) -> Option<Footprint> {
        let l = self.lights.get(index)?;
        Some(Footprint {
            center: vpw_math::Vec3::new(l.data.center[0], l.data.center[1], l.data.center[2]),
            // From the uploaded range, not the live one: a baked lamp's halo
            // was shrunk, and the question here is how far the *light* goes.
            radius: 1.0 / l.range_w.max(1e-6),
            bounds: self.mesh_bounds.get(index).copied().unwrap_or_default(),
            baked: l.baked.is_some(),
        })
    }

    /// The general illumination with exactly one lamp lit, at full power:
    /// what the world looks like when only lamp `index` is on, which is the
    /// photograph the flat bake takes. The bounce is left out — it is a
    /// whole-room term and would paint the lamp's sprite over every corner of
    /// the screen; the live frame still carries it for the pieces drawn live.
    pub fn gi_solo(&self, index: usize) -> Gi {
        let mut gi = Gi {
            rows: Vec::new(),
            bounce: [0.0; 3],
            levels: [0.0; 4],
        };
        let Some(l) = self.lights.get(index) else {
            return gi;
        };
        if !self.departure {
            return gi;
        }
        // The lamp's share of its baked group's lightmap layer, at full.
        if let Some(g) = l.baked {
            let g = g as usize;
            if g < 4 {
                let full_sum: f32 = self
                    .lights
                    .iter()
                    .filter(|o| o.baked == Some(g as u8))
                    .map(|o| o.full)
                    .sum();
                if full_sum > 0.0 {
                    gi.levels[g] = l.full / full_sum;
                }
            }
        }
        if l.bulb {
            let level = l.full * GI_ILLUMINATION;
            let power = if l.baked.is_some() {
                -l.data.color2[3]
            } else {
                l.data.color2[3]
            };
            gi.rows.push([
                l.data.center,
                [
                    l.data.color[0] * level,
                    l.data.color[1] * level,
                    l.data.color[2] * level,
                    power,
                ],
            ]);
        }
        gi
    }

    /// Whether the file declared lamp `index` a blinker.
    ///
    /// For a caller whose source of lamp states cannot say so itself. The
    /// original keeps one number, `m_inPlayState`, and two is the value that
    /// means "run the pattern" (`light.cpp:315`) — but a port whose script
    /// layer stores the state as on-or-off has thrown that value away by the
    /// time it gets here, and every blinking lamp on the table sits
    /// permanently lit. This is what such a caller can fall back on.
    pub fn blinks(&self, index: usize) -> bool {
        self.lights.get(index).is_some_and(|l| l.blinking)
    }

    /// How many of the uploaded lights are lit inserts — a picture lit through
    /// a material — rather than halos.
    pub fn textured(&self) -> usize {
        self.lights.iter().filter(|l| l.texel.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.lights.is_empty()
    }

    pub fn len(&self) -> usize {
        self.lights.len()
    }

    /// Emits the lights into the scene, from what [`Lights::prepare`] laid
    /// out: the shared buffers once, then one `draw_indexed` per segment.
    ///
    /// `frame` is the table's full frame bind group, environment and all: the
    /// lit insert goes through the light loop, and the light loop reads the
    /// environment map.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) {
        self.draw_segments(pass, frame, 0..self.segments.len());
    }

    pub(crate) fn layer_depths(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.segments.iter().enumerate().map(|(index, segment)| {
            // Classic inserts are coplanar overlays immediately after opaques.
            (index, segment.depth.unwrap_or(f32::INFINITY))
        })
    }

    pub(crate) fn draw_segments(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frame: &wgpu::BindGroup,
        segment_indices: impl Iterator<Item = usize>,
    ) {
        let (Some(vertices), Some(indices), Some(data)) =
            (&self.vertices, &self.frame_indices, &self.data_bind)
        else {
            return;
        };
        if self.segments.is_empty() {
            return;
        }
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(2, data, &[]);
        let mut previous = None;
        let draws = segment_indices.map(|i| {
            let seg = &self.segments[i];
            ((seg.which, seg.texel), seg.start..seg.start + seg.count)
        });
        for ((which, texel), range) in crate::pass::contiguous_draws(draws) {
            if previous != Some(which) {
                pass.set_pipeline(match which {
                    Which::Classic => &self.pipeline,
                    Which::Texel => &self.texel,
                    Which::Bulb => &self.bulb,
                });
                previous = Some(which);
            }
            let binding = texel.map_or(&self.empty, |t| &self.texel_binds[t]);
            pass.set_bind_group(1, binding, &[]);
            pass.draw_indexed(range, 0, 0..1);
        }
    }

    /// The transmitted-light slice of the same frame, into a pass with no
    /// depth buffer. `frame` is the reduced frame bind group, the one without
    /// the transmitted-light texture.
    pub fn draw_flat(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) {
        let (Some(vertices), Some(indices), Some(data)) =
            (&self.vertices, &self.frame_indices, &self.data_bind)
        else {
            return;
        };
        let (start, count) = self.transmitted_range;
        if count == 0 {
            return;
        }
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.empty, &[]);
        pass.set_bind_group(2, data, &[]);
        pass.set_pipeline(&self.flat);
        pass.draw_indexed(start..start + count, 0, 0..1);
    }
}
