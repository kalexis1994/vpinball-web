//! Ordered, premultiplied UI quads for an sRGB surface or a spatial panel texture.
use vpw_ui::{Frame, GlyphAtlas};
use wgpu::util::DeviceExt;
mod images;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    bounds: [f32; 4],
    colour: [f32; 4],
    // Outlined plates have no texture, so their linear border RGB and width
    // can share the same instance attribute as a glyph's atlas rectangle.
    glyph_or_border: [f32; 4],
    shape: [f32; 4],
    geometry: [f32; 4],
}

pub struct UiRenderer {
    pipeline: wgpu::RenderPipeline,
    atlas: wgpu::BindGroup,
    instances: Vec<Instance>,
    buffer: Option<wgpu::Buffer>,
    previous: Option<Frame>,
    images: std::collections::HashMap<String, images::Image>,
}

impl UiRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vpw-ui"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("ui.wgsl"),
                    "\n",
                    include_str!("ui/cabinet.wgsl")
                )
                .into(),
            ),
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4,
            4 => Float32x4
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vpw-ui"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let mut glyphs = image::load_from_memory(GlyphAtlas::PNG)
            .expect("Embedded UI font")
            .into_luma8()
            .into_raw();
        glyphs.extend_from_slice(GlyphAtlas::ICONS);
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("vpw-ui-font"),
                size: wgpu::Extent3d {
                    width: GlyphAtlas::WIDTH,
                    height: GlyphAtlas::HEIGHT,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &glyphs,
        );
        let atlas = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vpw-ui-atlas"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&crate::overlay::sprite_sampler(
                        device,
                    )),
                },
            ],
        });
        Self {
            pipeline,
            atlas,
            instances: Vec::new(),
            buffer: None,
            previous: None,
            images: Default::default(),
        }
    }

    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        frame: &Frame,
    ) {
        if frame.quads.is_empty() || frame.size.min_element() <= 0.0 {
            return;
        }
        let changed = self.previous.as_ref().is_none_or(|prev| prev != frame);
        if changed {
            // The game owns the shared backglass until unload, including
            // while paused or while the front camera is active.
            self.images.retain(|key, _| {
                key == vpw_ui::interface::BACKGLASS_IMAGE
                    || key.starts_with("@pup-panel/")
                    || frame.images.iter().any(|image| &image.key == key)
            });
            self.instances.clear();
            for quad in &frame.quads {
                let origin = quad.bounds.origin / frame.size;
                let size = quad.bounds.size / frame.size;
                let [r, g, b, a] = quad.rgba.map(|byte| byte as f32 / 255.0);
                let linear = |v: f32| {
                    if v <= 0.04045 {
                        v / 12.92
                    } else {
                        ((v + 0.055) / 1.055).powf(2.4)
                    }
                };
                self.instances.push(Instance {
                    bounds: [origin.x, origin.y, size.x, size.y],
                    colour: [linear(r), linear(g), linear(b), a],
                    glyph_or_border: if let Some(border) = quad.border {
                        let [r, g, b] = border.rgb.map(|v| linear(v as f32 / 255.));
                        [r, g, b, border.width]
                    } else {
                        quad.uv.map_or([0.; 4], |uv| {
                            [uv.origin.x, uv.origin.y, uv.size.x, uv.size.y]
                        })
                    },
                    shape: [
                        quad.bounds.size.x,
                        quad.bounds.size.y,
                        if quad.uv.is_some() { -1.0 } else { quad.radius },
                        quad.finish as u8 as f32,
                    ],
                    geometry: [
                        quad.slant * quad.bounds.size.y / frame.size.x,
                        quad.cut,
                        frame.cabinet_progress,
                        f32::from(quad.border.is_some()),
                    ],
                });
            }
            for placement in &frame.images {
                if let Some(image) = self.images.get(&placement.key) {
                    let mut instance = image.instance(placement.bounds, frame.size);
                    instance.colour[3] = placement.opacity;
                    self.instances.push(instance);
                }
            }
            let bytes = bytemuck::cast_slice(&self.instances);
            if self
                .buffer
                .as_ref()
                .is_none_or(|b| b.size() < bytes.len() as u64)
            {
                self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("vpw-ui-instances"),
                    size: bytes.len().next_power_of_two() as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            let buffer = self.buffer.as_ref().unwrap();
            queue.write_buffer(buffer, 0, bytes);
            self.previous = Some(frame.clone());
        }
        let buffer = self.buffer.as_ref().unwrap();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vpw-ui"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.atlas, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        let mut index = frame.quads.len() as u32;
        let split = frame
            .overlay_start
            .map_or(index, |start| (start as u32).min(index));
        pass.draw(0..4, 0..split);
        for placement in &frame.images {
            if let Some(image) = self.images.get(&placement.key) {
                pass.set_bind_group(0, &image.bind, &[]);
                pass.draw(0..4, index..index + 1);
                index += 1;
            }
        }
        if split < frame.quads.len() as u32 {
            pass.set_bind_group(0, &self.atlas, &[]);
            pass.draw(0..4, split..frame.quads.len() as u32);
        }
    }
}
