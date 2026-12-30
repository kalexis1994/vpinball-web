//! Render the selected media layers into the cabinet's existing glass mesh.
use super::TableRenderer;
use crate::{GpuContext, scene, ui::UiRenderer};
use vpw_math::Vec2;
use vpw_table::{backbox::DISPLAY_IMAGE, backglass::BACKGLASS_IMAGE};
use vpw_ui::Frame;
use wgpu::util::DeviceExt;

pub(super) struct MediaPanel {
    painter: UiRenderer,
    target: wgpu::TextureView,
    score_mesh: Option<(usize, u32)>,
    frame: Frame,
    layout: Option<(u8, Option<[f32; 4]>)>,
    pub(super) dirty: bool,
    revision: u64,
}

impl MediaPanel {
    pub(super) fn score_changed(&mut self) {
        if self.frame.images.iter().any(|image| image.key == "@score") {
            self.dirty = true;
        }
    }

    pub(super) fn draw(
        &mut self,
        gpu: &GpuContext,
        hud: &UiRenderer,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        if !self.dirty {
            return;
        }
        self.painter.share_panel_images(hud, &self.frame);
        self.painter
            .draw(&gpu.device, &gpu.queue, encoder, &self.target, &self.frame);
        self.dirty = false;
        self.revision += 1;
    }
}

fn texture_size(aspect: f32) -> Vec2 {
    // Bound the offscreen pass even with unusually tall authored artwork.
    let longest = 768.;
    Vec2::new(longest * aspect.min(1.), longest / aspect.max(1.))
        .round()
        .max(Vec2::ONE)
}

impl TableRenderer {
    /// The pack geometry is fixed until unload. Decoder uploads only change
    /// texture contents unless the active layers or score aperture change.
    pub fn cabinet_media_layout(&self, layers: u8, window: Option<[f32; 4]>) -> Option<Vec2> {
        if !self.built_head || !self.view.draws_backbox() {
            return None;
        }
        if self
            .media_panel
            .as_ref()
            .is_some_and(|panel| panel.layout == Some((layers, window)))
        {
            return None;
        }
        let (_, head) = self.framing?;
        Some(texture_size(head.width / head.height))
    }

    pub fn cabinet_media_stats(&self) -> Option<(u64, bool)> {
        let panel = self.media_panel.as_ref()?;
        Some((
            panel.revision,
            panel.frame.images.iter().any(|i| i.key == "@score"),
        ))
    }

    pub fn set_cabinet_media(&mut self, frame: Frame, layers: u8, window: Option<[f32; 4]>) {
        if self.media_panel.is_none() {
            self.install_media_panel(frame.size);
        }
        let (Some(panel), Some(scene)) = (&mut self.media_panel, &mut self.scene) else {
            return;
        };
        panel.layout = Some((layers, window));
        let embedded = frame.images.iter().any(|i| i.key == "@score");
        if let Some((index, count)) = panel.score_mesh {
            // Keep the speaker panel, but disable its duplicate score quad.
            scene.batches[index].index_count = if embedded { 0 } else { count };
        }
        if embedded
            && !panel.frame.images.iter().any(|i| i.key == "@score")
            && let Some(score) = scene.redrawn.get(DISPLAY_IMAGE)
        {
            panel.painter.bind_image(&self.gpu, "@score", score.clone());
        }
        panel.frame = frame;
        panel.dirty = true;
    }

    fn install_media_panel(&mut self, size: Vec2) {
        let (Some(hud), Some(scene)) = (&self.ui, &mut self.scene) else {
            return;
        };
        let Some(glass) = scene
            .batches
            .iter()
            .find(|b| b.backbox && b.image == BACKGLASS_IMAGE)
        else {
            return;
        };
        let score_mesh = scene
            .batches
            .iter()
            .enumerate()
            .find(|(_, b)| b.backbox && b.image == DISPLAY_IMAGE)
            .map(|(index, b)| (index, b.index_count));
        let device = &self.gpu.device;
        let target = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("vpw-cabinet-media"),
                size: wgpu::Extent3d {
                    width: size.x as u32,
                    height: size.y as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.gpu.format(),
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mut material = scene::GpuMaterial::from_inputs(&Default::default(), true, -1.);
        material.extra[3] = 3.; // Backlit glass, matching the static artwork.
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("vpw-cabinet-media-material"),
            contents: bytemuck::bytes_of(&material),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        scene.bind_groups[glass.binding] = scene::material_binding(
            device,
            &self.pipeline.material_layout,
            &uniform,
            &target,
            &scene::clamped_sampler(device),
        );
        self.media_panel = Some(MediaPanel {
            target,
            painter: hud.panel_renderer(),
            score_mesh,
            frame: Frame::new(size),
            layout: None,
            dirty: true,
            revision: 0,
        });
        self.invalidate_flat();
        self.reflection_cache.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_texture_preserves_orientation_and_limits_its_longest_edge() {
        assert_eq!(texture_size(16. / 9.), Vec2::new(768., 432.));
        assert_eq!(texture_size(0.75), Vec2::new(576., 768.));
    }
}
