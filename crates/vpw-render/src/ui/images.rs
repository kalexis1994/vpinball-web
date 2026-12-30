use super::{Instance, UiRenderer};
use crate::GpuContext;
use vpw_math::Vec2;
use vpw_ui::Rect;

#[derive(Clone)]
pub(super) struct Image {
    texture: wgpu::Texture,
    pub bind: wgpu::BindGroup,
}

impl Image {
    pub fn instance(&self, rect: Rect, viewport: Vec2) -> Instance {
        let image = Vec2::new(self.texture.width() as f32, self.texture.height() as f32);
        let fitted = image * (rect.size / image).min_element();
        let origin = (rect.origin + (rect.size - fitted) * 0.5) / viewport;
        let extent = fitted / viewport;
        Instance {
            bounds: [origin.x, origin.y, extent.x, extent.y],
            colour: [1.; 4],
            glyph_or_border: [0., 0., 1., 1.],
            shape: [fitted.x, fitted.y, 3., vpw_ui::Finish::Image as u8 as f32],
            geometry: [0.; 4],
        }
    }
}

impl UiRenderer {
    pub fn upload(&mut self, gpu: &GpuContext, key: &str, width: u32, height: u32, pixels: &[u8]) {
        if !(1..=2048).contains(&width)
            || !(1..=2048).contains(&height)
            || pixels.len() != (width * height * 4) as usize
        {
            return;
        }
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if self
            .images
            .get(key)
            .is_none_or(|i| i.texture.size() != extent)
        {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vpw-ui-image"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.bind_image(gpu, key, texture);
        }
        gpu.queue.write_texture(
            self.images[key].texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            extent,
        );
    }

    pub(crate) fn bind_image(&mut self, gpu: &GpuContext, key: &str, texture: wgpu::Texture) {
        self.previous = None;
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vpw-ui-image"),
            layout: &self.pipeline.get_bind_group_layout(0),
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
                        &gpu.device,
                    )),
                },
            ],
        });
        self.images.insert(key.into(), Image { texture, bind });
    }

    pub(crate) fn release_backglass(&mut self) {
        self.images.remove(vpw_ui::interface::BACKGLASS_IMAGE);
        self.images.retain(|key, _| !key.starts_with("@pup-panel/"));
        self.previous = None;
    }

    /// Reuse the HUD's pipeline, atlas and decoded textures, but keep separate
    /// instance buffers so both passes can run in one command submission.
    pub(crate) fn panel_renderer(&self) -> Self {
        Self {
            pipeline: self.pipeline.clone(),
            atlas: self.atlas.clone(),
            instances: Vec::new(),
            buffer: None,
            previous: None,
            images: Default::default(),
        }
    }

    pub(crate) fn share_panel_images(&mut self, source: &Self, frame: &vpw_ui::Frame) {
        for placement in &frame.images {
            let key = &placement.key;
            if key.starts_with("@pup-panel/")
                && let Some(image) = source.images.get(key)
                && self
                    .images
                    .get(key)
                    .is_none_or(|old| old.texture != image.texture)
            {
                self.images.insert(key.clone(), image.clone());
                self.previous = None;
            }
        }
    }
}
