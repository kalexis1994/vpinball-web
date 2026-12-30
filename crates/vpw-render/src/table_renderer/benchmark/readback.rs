//! A single outstanding map. No blocking device polls on the browser thread.
use std::sync::{Arc, Mutex};
use wgpu::{Buffer, CommandEncoder, Device};

pub(super) struct Readback {
    pub buffer: Buffer,
    completed: Arc<Mutex<Option<Result<f64, &'static str>>>>,
}

impl Readback {
    pub fn new(device: &Device, size: u64) -> Self {
        Self {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vpw-trial-readback"),
                size,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            completed: Default::default(),
        }
    }

    pub fn request(&self, clock: fn() -> f64) {
        let completed = self.completed.clone();
        self.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                *completed.lock().unwrap() =
                    Some(result.map(|_| clock()).map_err(|_| "Readback failed"));
            });
    }

    pub fn poll(&self) -> Option<Result<f64, &'static str>> {
        self.completed.lock().unwrap().take()
    }

    pub fn read<T>(&self, decode: impl FnOnce(&[u8]) -> T) -> Result<T, &'static str> {
        let result = self
            .buffer
            .slice(..)
            .get_mapped_range()
            .map(|bytes| decode(&bytes));
        self.buffer.unmap();
        result.map_err(|_| "Readback unavailable")
    }
}

pub(super) struct Capture {
    texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub readback: Readback,
    stride: u32,
    reference: Vec<u8>,
}

impl Capture {
    pub fn new(gpu: &crate::GpuContext) -> Result<Self, &'static str> {
        let (width, height) = gpu.size();
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let bytes = u64::from(height) * u64::from(stride);
        if bytes > gpu.device.limits().max_buffer_size.min(48 << 20) {
            return Err("Reduce the window size");
        }
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vpw-trial-output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Ok(Self {
            view: texture.create_view(&Default::default()),
            texture,
            stride,
            readback: Readback::new(&gpu.device, bytes),
            reference: Vec::new(),
        })
    }

    pub fn copy(&self, encoder: &mut CommandEncoder) {
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    bytes_per_row: Some(self.stride),
                    ..Default::default()
                },
            },
            self.texture.size(),
        );
    }

    pub fn check(&mut self) -> Result<(usize, u8), &'static str> {
        let width = self.texture.width() as usize * 4;
        self.readback.read(|bytes| {
            let rows = bytes
                .chunks_exact(self.stride as usize)
                .map(|row| &row[..width]);
            if self.reference.is_empty() {
                self.reference
                    .reserve_exact(width * self.texture.height() as usize);
                for row in rows {
                    self.reference.extend_from_slice(row);
                }
                if !self
                    .reference
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel != &self.reference[..4])
                {
                    return Err("Empty scene");
                }
                return Ok((0, 0));
            }
            let mut changed = 0;
            let mut max_delta = 0;
            for (current, previous) in rows.zip(self.reference.chunks_exact_mut(width)) {
                if current == previous {
                    continue;
                }
                for (new, old) in current
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(previous.as_chunks::<4>().0)
                {
                    if new != old {
                        changed += 1;
                        for (a, b) in new.iter().zip(old) {
                            max_delta = max_delta.max(a.abs_diff(*b));
                        }
                    }
                }
                // Compare the final candidate to its own untimed image to
                // distinguish scene drift from a shader mismatch.
                previous.copy_from_slice(current);
            }
            Ok((changed, max_delta))
        })?
    }
}
