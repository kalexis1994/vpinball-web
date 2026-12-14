//! Retain the planar reflection between frames. A moving piece damages both
//! its old and new screen bounds. Rebuild that rectangle, including the static
//! geometry behind it, so depth, transparency and intersections remain exact.

use crate::dynamic::DynamicParts;
use crate::lights::Lights;
use crate::pipeline::{DEPTH_FORMAT, TablePipeline};
use crate::post::Post;
use crate::scene::{GpuFrame, GpuScene};
use std::collections::HashSet;
use vpw_math::{Mat4, Vec3};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Rect {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Rect {
    fn full((w, h): (u32, u32)) -> Self {
        Self {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        }
    }
    fn empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
    fn include(&mut self, r: Self) {
        if r.empty() {
            return;
        }
        if self.empty() {
            *self = r;
            return;
        }
        self.left = self.left.min(r.left);
        self.top = self.top.min(r.top);
        self.right = self.right.max(r.right);
        self.bottom = self.bottom.max(r.bottom);
    }
    fn intersects(self, other: Self) -> bool {
        !self.empty()
            && self.left < other.right
            && self.right > other.left
            && self.top < other.bottom
            && self.bottom > other.top
    }
}

// With positive w the extrema of a projected box lie at its corners. A box
// straddling the eye plane can expand without bound, so use the whole target.
fn projected((lo, hi): (Vec3, Vec3), matrix: Mat4, size: (u32, u32)) -> Rect {
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    let mut behind = 0;
    for x in [lo.x, hi.x] {
        for y in [lo.y, hi.y] {
            for z in [lo.z, hi.z] {
                let p = matrix * Vec3::new(x, y, z).extend(1.);
                if !p.is_finite() {
                    return Rect::full(size);
                }
                if p.w <= 1e-5 {
                    behind += 1;
                    continue;
                }
                let uv = [0.5 + 0.5 * p.x / p.w, 0.5 - 0.5 * p.y / p.w];
                for i in 0..2 {
                    min[i] = min[i].min(uv[i]);
                    max[i] = max[i].max(uv[i]);
                }
            }
        }
    }
    if behind == 8 {
        return Rect::default();
    }
    if behind != 0 {
        return Rect::full(size);
    }
    // Leave a pixel for raster coverage at the edges, including MSAA samples.
    let bound = |v: f32, n: u32, upper: bool| {
        let at = v * n as f32;
        (if upper {
            at.ceil() + 1.
        } else {
            at.floor() - 1.
        })
        .clamp(0., n as f32) as u32
    };
    Rect {
        left: bound(min[0], size.0, false),
        top: bound(min[1], size.1, false),
        right: bound(max[0], size.0, true),
        bottom: bound(max[1], size.1, true),
    }
}

#[derive(PartialEq)]
struct Inputs {
    frame: GpuFrame,
    target: wgpu::TextureView,
    bindings: wgpu::BindGroup,
    geometry: wgpu::Buffer,
    moving_geometry: Option<wgpu::Buffer>,
}

#[derive(Default, Clone, Copy)]
pub struct ReflectionStats {
    pub reused: u32,
    pub partial: u32,
    pub full: u32,
    pub msaa_discards: u32,
    pub global_lighting: u32,
    pub transmission: u32,
    pub light_passes_reused: u32,
}

#[derive(Default)]
pub(crate) struct ReflectionCache {
    bypass: bool,
    full_streak: u8,
    previous: Option<Inputs>,
    transmission: Vec<(usize, crate::lights::GpuLight)>,
    pub stats: ReflectionStats,
    batches: Vec<Rect>,
    parts: Vec<(Option<(Mat4, u32)>, Rect)>,
    changed_images: HashSet<String>,
}

impl ReflectionCache {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.bypass = !enabled;
        self.invalidate();
    }

    pub fn invalidate(&mut self) {
        self.previous = None;
        self.full_streak = 0;
    }
    pub fn texture_changed(&mut self, name: &str) {
        self.changed_images.insert(name.to_owned());
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        post: &Post,
        pipeline: &TablePipeline,
        scene: &GpuScene,
        dynamic: Option<&DynamicParts>,
        lights: &Lights,
        frame: GpuFrame,
    ) -> bool {
        if self.bypass {
            self.stats.full += 1;
            let (color, resolve) = post.reflection_color();
            crate::pass::draw_reflection(
                encoder,
                color,
                resolve,
                post.reflection_depth(),
                pipeline,
                scene,
                dynamic,
            );
            return true;
        }
        let size = post.reflection_size();
        let full = Rect::full(size);
        let matrix = Mat4::from_cols_array_2d(&frame.view_proj);
        let inputs = Inputs {
            frame,
            target: post.reflection_depth().clone(),
            bindings: pipeline.mirror_bind_group.clone(),
            geometry: scene.vertices.clone(),
            moving_geometry: dynamic.map(|d| d.reflection_geometry().clone()),
        };
        let reset = self.previous.as_ref() != Some(&inputs)
            || self.transmission != lights.transmitted_lamps;
        let mut damage = Rect::default();
        let reproject = self.previous.as_ref().is_none_or(|old| {
            old.frame.view_proj != frame.view_proj
                || old.geometry != inputs.geometry
                || old.target != inputs.target
                || old.moving_geometry != inputs.moving_geometry
        });
        if reproject {
            self.batches.resize(scene.batches.len(), Rect::default());
            for b in &scene.batches {
                self.batches[b.binding] = projected(b.bounds, matrix, size);
            }
            self.parts.clear();
        }
        if reset {
            if !reproject && let Some(old) = &self.previous {
                if old.frame != frame {
                    self.stats.global_lighting += 1;
                } else if self.transmission != lights.transmitted_lamps {
                    self.stats.transmission += 1;
                }
            }
            damage = full;
            self.previous = Some(inputs);
            self.transmission.clone_from(&lights.transmitted_lamps);
        }
        if !self.changed_images.is_empty() {
            for b in &scene.batches {
                if self.changed_images.contains(&b.image) {
                    damage.include(self.batches[b.binding]);
                }
            }
            self.changed_images.clear();
        }
        if let Some(d) = dynamic {
            for (i, (bounds, current)) in d.reflected_parts().enumerate() {
                if i == self.parts.len() {
                    self.parts.push((None, Rect::default()));
                }
                let (old, area) = &mut self.parts[i];
                if current != *old {
                    damage.include(*area);
                    *area = current.map_or(Rect::default(), |(model, _)| {
                        projected(bounds, matrix * model, size)
                    });
                    damage.include(*area);
                    *old = current;
                }
            }
        }
        if damage.empty() {
            self.stats.reused += 1;
            return false;
        }
        let (color, resolve) = post.reflection_color();
        // When global illumination animates continuously, storing every MSAA
        // sample after resolving is wasted bandwidth. The resolved texture is
        // always kept, so an unchanged frame above can still reuse it. Restore
        // all samples once before resuming scissored draws.
        const DISCARD_AFTER: u8 = 3;
        let restore = resolve.is_some() && self.full_streak >= DISCARD_AFTER;
        self.full_streak = if damage == full {
            self.full_streak.saturating_add(1)
        } else {
            0
        };
        let discard = resolve.is_some() && self.full_streak >= DISCARD_AFTER;
        if restore {
            damage = full;
        }
        if discard {
            self.stats.msaa_discards += 1;
        }
        if damage == full {
            self.stats.full += 1;
        } else {
            self.stats.partial += 1;
        }
        let scissor = (damage != full).then(|| {
            [
                damage.left,
                damage.top,
                damage.right - damage.left,
                damage.bottom - damage.top,
            ]
        });
        crate::pass::reflection_pass(
            encoder,
            color,
            resolve,
            post.reflection_depth(),
            pipeline,
            scene,
            dynamic,
            scissor,
            |b| self.batches[b.binding].intersects(damage),
            |i| self.parts[i].1.intersects(damage),
            !discard,
        );
        true
    }
}

pub(crate) fn clear_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("vpw-reflection-clear"),
        source: wgpu::ShaderSource::Wgsl(
            r"
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 1.0, 1.0);
}

@fragment
fn fs() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
"
            .into(),
        ),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vpw-reflection-clear"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            targets: &[Some(format.into())],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}
