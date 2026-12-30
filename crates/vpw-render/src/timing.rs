//! Sample live frames only. At most one asynchronous readback is outstanding.
//! The render loop never waits for a query or maps an in-use buffer.
use std::sync::{Arc, Mutex};

#[derive(Default, Clone, Copy)]
pub struct GpuTimes {
    pub total_ms: f32,
    pub reflection_ms: f32,
    pub scene_ms: f32,
    pub post_ms: f32,
}

const COUNT: u32 = 6;
const BYTES: u64 = COUNT as u64 * 8;

pub(crate) struct Timer {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    result: Arc<Mutex<Option<Result<GpuTimes, ()>>>>,
    latest: Option<GpuTimes>,
    unread: bool,
    pending: bool,
    recording: bool,
    skip: u8,
}

impl Timer {
    pub fn new(device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vpw-gpu-timing"),
                size: BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as U;
        Some(Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("vpw-live-passes"),
                ty: wgpu::QueryType::Timestamp,
                count: COUNT,
            }),
            resolve: buffer(U::QUERY_RESOLVE | U::COPY_SRC),
            read: buffer(U::COPY_DST | U::MAP_READ),
            result: Default::default(),
            latest: None,
            unread: false,
            pending: false,
            recording: false,
            skip: 0,
        })
    }

    pub fn latest(&self) -> Option<GpuTimes> {
        self.latest
    }

    pub fn take_sample(&mut self) -> Option<GpuTimes> {
        if std::mem::take(&mut self.unread) {
            self.latest
        } else {
            None
        }
    }

    pub fn begin(&mut self) {
        if self.pending {
            let Some(result) = self.result.lock().unwrap().take() else {
                return;
            };
            self.latest = result.ok();
            self.unread = self.latest.is_some();
            self.pending = false;
        }
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        self.recording = true;
        self.skip = 5;
    }

    /// Benchmark passes use a private timer. Resolve before reusing its slots.
    pub(crate) fn record_scenes(&mut self) {
        self.recording = true;
    }

    pub(crate) fn resolve_scene(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        read: &wgpu::Buffer,
        offset: u64,
    ) {
        encoder.resolve_query_set(&self.queries, 3..5, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, read, offset, 16);
    }

    pub fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        if !self.recording {
            return;
        }
        encoder.resolve_query_set(&self.queries, 0..COUNT, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, BYTES);
    }

    pub fn submitted(&mut self, queue: &wgpu::Queue, lights: bool, reflection: bool) {
        if !self.recording {
            return;
        }
        self.recording = false;
        self.pending = true;
        let read = self.read.clone();
        let result = self.result.clone();
        let ms = queue.get_timestamp_period() / 1e6;
        self.read
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |status| {
                let sample = status.map_err(|_| ()).and_then(|_| {
                    let sample =
                        read.slice(..)
                            .get_mapped_range()
                            .map_err(|_| ())
                            .and_then(|data| {
                                let t: [u64; COUNT as usize] = bytemuck::pod_read_unaligned(&data);
                                timings(t, ms, lights, reflection).ok_or(())
                            });
                    read.unmap();
                    sample
                });
                *result.lock().unwrap() = Some(sample);
            });
    }
}

// Unwritten query slots may belong to an earlier frame. A skipped pass
// contributes zero, and the first pass actually submitted starts the span.
fn timings(t: [u64; 6], ms: f32, lights: bool, reflection: bool) -> Option<GpuTimes> {
    let [
        light_start,
        mirror_start,
        mirror_end,
        scene_start,
        scene_end,
        end,
    ] = t;
    let start = if lights {
        light_start
    } else if reflection {
        mirror_start
    } else {
        scene_start
    };
    Some(GpuTimes {
        total_ms: end.checked_sub(start)? as f32 * ms,
        reflection_ms: if reflection {
            mirror_end.checked_sub(mirror_start)? as f32 * ms
        } else {
            0.
        },
        scene_ms: scene_end.checked_sub(scene_start)? as f32 * ms,
        post_ms: end.checked_sub(scene_end)? as f32 * ms,
    })
}

pub(crate) enum Stage {
    Lights,
    Reflection,
    Scene,
    Composite,
}

pub(crate) fn stamps(
    timer: Option<&Timer>,
    stage: Stage,
) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
    let timer = timer.filter(|t| t.recording)?;
    let (start, end) = match stage {
        Stage::Lights => (Some(0), None),
        Stage::Reflection => (Some(1), Some(2)),
        Stage::Scene => (Some(3), Some(4)),
        Stage::Composite => (None, Some(5)),
    };
    Some(wgpu::RenderPassTimestampWrites {
        query_set: &timer.queries,
        beginning_of_pass_write_index: start,
        end_of_pass_write_index: end,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skipped_passes_ignore_stale_timestamps() {
        let sample = timings([100, 80, 40, 10, 30, 38], 0.5, false, false).unwrap();
        assert_eq!(sample.total_ms, 14.);
        assert_eq!(sample.scene_ms, 10.);
        assert_eq!(sample.reflection_ms, 0.);
        assert_eq!(sample.post_ms, 4.);
        assert!(timings([0, 80, 40, 10, 30, 38], 0.5, false, true).is_none());
    }
}
