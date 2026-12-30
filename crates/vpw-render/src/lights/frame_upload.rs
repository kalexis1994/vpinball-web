//! Geometry depends on which lamps contribute. A fade within the same set
//! changes only the lamp texture and the transmitted-light cache key.
use super::GpuLight;
use std::ops::Range;

#[derive(Default)]
pub(super) struct FrameUpload {
    rows: Vec<GpuLight>,
    enabled: Vec<bool>,
    pub room: Option<bool>,
    pub indices: Vec<u32>,
}

impl FrameUpload {
    /// Coalesce changed rows into one queue write, including any unchanged
    /// rows between them. Compare membership separately from RGB and level.
    fn update(&mut self, lamps: impl Iterator<Item = (GpuLight, bool)>) -> (Range<usize>, bool) {
        let mut first = self.rows.len();
        let mut end = 0;
        let mut membership_changed = false;
        for (index, (row, enabled)) in lamps.enumerate() {
            if index == self.rows.len() {
                self.rows.push(row);
                self.enabled.push(enabled);
                membership_changed = true;
                end = index + 1;
            } else {
                if self.enabled[index] != enabled {
                    self.enabled[index] = enabled;
                    membership_changed = true;
                }
                if self.rows[index] != row {
                    self.rows[index] = row;
                    first = first.min(index);
                    end = index + 1;
                }
            }
        }
        (first.min(end)..end, membership_changed)
    }

    pub fn sync(
        &mut self,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        lamps: impl Iterator<Item = (GpuLight, bool)>,
    ) -> bool {
        let (range, membership_changed) = self.update(lamps);
        if !range.is_empty() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: range.start as u32,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&self.rows[range.clone()]),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(std::mem::size_of::<GpuLight>() as u32),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: 4,
                    height: range.len() as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
        membership_changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn fades_upload_only_the_changed_span_and_keep_geometry() {
        let mut cache = FrameUpload::default();
        let levels = |values: [f32; 4]| {
            values.into_iter().map(|level| {
                let mut row = GpuLight::zeroed();
                row.color[3] = level;
                (row, level > 0.)
            })
        };
        assert_eq!(cache.update(levels([1.; 4])), (0..4, true));
        assert_eq!(cache.update(levels([1.; 4])), (0..0, false));
        assert_eq!(cache.update(levels([1., 0.1, 1., 1.])), (1..2, false));
        assert_eq!(cache.update(levels([1., 0., 1., 0.5])), (1..4, true));
        assert_eq!(cache.update(levels([1.; 4])), (1..4, true));
    }

    #[test]
    fn room_visibility_can_change_without_a_texture_write() {
        let mut cache = FrameUpload::default();
        let row = GpuLight::zeroed();
        assert_eq!(cache.update([(row, false)].into_iter()), (0..1, true));
        assert_eq!(cache.update([(row, true)].into_iter()), (0..0, true));
    }
}
