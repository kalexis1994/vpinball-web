//! Keep half-float lightmaps in their authored precision. The general image
//! decoder materializes two full RGB32F images before the RGBA16F upload.
use exr::block::reader::{ChunksReader, Reader};
use exr::meta::{BlockDescription, attribute::SampleType};
use std::io::Cursor;

#[cfg(test)]
mod tests;

pub(crate) struct ScanlineExr<'a> {
    reader: Reader<Cursor<&'a [u8]>>,
    width: u32,
    height: u32,
    channels: usize,
}

impl<'a> ScanlineExr<'a> {
    /// Leave cropped windows, tiled or multilayer EXRs, other channel layouts
    /// and device-dependent downscaling to the general decoder.
    pub(crate) fn open(bytes: &'a [u8], limits: &wgpu::Limits) -> Option<Self> {
        if !bytes.starts_with(b"\x76\x2f\x31\x01") {
            return None;
        }
        let reader = exr::block::read(Cursor::new(bytes), false).ok()?;
        let [header] = reader.headers() else {
            return None;
        };
        if header.deep
            || !matches!(header.blocks, BlockDescription::ScanLines)
            || header.data_window() != header.shared_attributes.display_window
            || header.channels.uniform_sample_type != Some(SampleType::F16)
        {
            return None;
        }
        let width = u32::try_from(header.layer_size.width()).ok()?;
        let height = u32::try_from(header.layer_size.height()).ok()?;
        if super::fitted_dimensions(width, height, limits, 8)? != (width, height) {
            return None;
        }
        let channels = header.channels.list.len();
        // The file stores one channel at a time within a row, in lexical order.
        let expected = match channels {
            3 => b"BGR".as_slice(),
            4 => b"ABGR".as_slice(),
            _ => return None,
        };
        for (channel, name) in header.channels.list.iter().zip(expected) {
            if channel.name.as_slice() != [*name] || channel.sampling != exr::math::Vec2(1, 1) {
                return None;
            }
        }
        Some(Self {
            reader,
            width,
            height,
            channels,
        })
    }

    fn stream(self, mut write: impl FnMut(u32, u32, &[u16])) -> Option<()> {
        let mut blocks = self
            .reader
            .all_chunks(false)
            .ok()?
            .sequential_decompressor(false);
        let width = self.width as usize;
        let mut rows_written = vec![false; self.height as usize];
        let mut pixels = Vec::new();
        while let Some(block) = blocks.decompress_next_block() {
            let block = block.ok()?;
            let start = block.index.pixel_position.y();
            let rows = block.index.pixel_size.height();
            let range = rows_written.get_mut(start..start.checked_add(rows)?)?;
            if block.index.pixel_position.x() != 0
                || block.index.pixel_size.width() != width
                || range.contains(&true)
                || block.data.len() != rows * width * self.channels * 2
            {
                return None;
            }
            range.fill(true);
            pixels.resize(rows * width * 4, half::f16::ONE.to_bits());
            for (row, output) in block
                .data
                .chunks_exact(width * self.channels * 2)
                .zip(pixels.chunks_exact_mut(width * 4))
            {
                for (component, plane) in row.chunks_exact(width * 2).rev().enumerate() {
                    let samples = plane.as_chunks::<2>().0;
                    for (pixel, &sample) in output.as_chunks_mut::<4>().0.iter_mut().zip(samples) {
                        pixel[component] = clamp_half(u16::from_ne_bytes(sample));
                    }
                }
            }
            write(start as u32, rows as u32, &pixels);
        }
        rows_written.iter().all(|&written| written).then_some(())
    }

    pub(crate) fn upload(
        self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        name: &str,
    ) -> Option<wgpu::Texture> {
        let size = wgpu::Extent3d {
            width: self.width,
            height: self.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(name),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.stream(|y, height, pixels| {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d { x: 0, y, z: 0 },
                    ..texture.as_image_copy()
                },
                bytemuck::cast_slice(pixels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width * 8),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d { height, ..size },
            );
        })
        .or_else(|| {
            log::warn!("Could not stream EXR texture {name}");
            None
        })?;
        Some(texture)
    }
}

// Match create_hdr_texture's [0, 65504] clamp without converting finite
// nonnegative samples to f32 and back. Preserve signed zero and NaNs.
fn clamp_half(bits: u16) -> u16 {
    match bits {
        0x8001..=0xfc00 => 0,
        0x7c00 => 0x7bff,
        _ => bits,
    }
}
