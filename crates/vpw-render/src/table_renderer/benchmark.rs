//! In-place shader trials. The caller holds the simulation and all scene uploads
//! while the benchmark runs. Only the scene pass is timed. Both image checks
//! use the live composite pipeline, without the pause menu.
mod readback;
use super::TableRenderer;
use crate::{camera::View, shader_variants::ShaderVariant, timing::Timer};
use readback::{Capture, Readback};

const DRAWS: usize = 5;
const BLOCK_BYTES: usize = DRAWS * 16;
const WARMUP: usize = 4;
const PAIRS: usize = 12;
const FINAL_CHECK: usize = 2 + WARMUP + 2 * PAIRS;

pub struct BenchmarkReport {
    pub gpu: bool,
    pub size: (u32, u32),
    pub samples: u32,
    pub output_size: (u32, u32),
    pub changed_pixels: usize,
    pub max_delta: u8,
    pub drift_pixels: usize,
    pub drift_max_delta: u8,
    pub reference_ms: Vec<f64>,
    pub current_ms: Vec<f64>,
}

impl BenchmarkReport {
    pub fn stable(&self) -> bool {
        within_rounding_noise(self.output_size, self.drift_pixels, self.drift_max_delta)
    }

    pub fn visually_equivalent(&self) -> bool {
        self.stable()
            && within_rounding_noise(self.output_size, self.changed_pixels, self.max_delta)
    }

    pub fn medians(&self) -> (f64, f64) {
        (
            median(self.reference_ms.clone()),
            median(self.current_ms.clone()),
        )
    }
}

// Even repeated draws of the same pipeline can differ by a single output
// level at isolated pixels. Bound both magnitude and area using output pixels.
fn within_rounding_noise((width, height): (u32, u32), changed: usize, delta: u8) -> bool {
    delta <= 1 && changed as u64 <= u64::from(width) * u64::from(height) / 10000
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    let middle = values.len() / 2;
    (values[middle] + values[(values.len() - 1) / 2]) * 0.5
}

pub struct ShaderBenchmark {
    reference: ShaderVariant,
    capture: Capture,
    times: Readback,
    timer: Option<Timer>,
    viewport: Option<[f32; 4]>,
    report: Option<BenchmarkReport>,
    started: Option<f64>,
    step: usize,
    clock: fn() -> f64,
}

impl TableRenderer {
    pub fn shader_benchmark(
        &self,
        frame: &vpw_ui::Frame,
        clock: fn() -> f64,
    ) -> Result<ShaderBenchmark, &'static str> {
        if self.gpu.adapter.get_info().backend == wgpu::Backend::Gl {
            return Err("Requires WebGPU");
        }
        if self.scene.is_none() || self.flat_on {
            return Err("Use a live 3D table");
        }
        let capture = Capture::new(&self.gpu)?;
        let device = &self.gpu.device;
        let mut timer = Timer::new(device);
        if let Some(timer) = &mut timer {
            timer.record_scenes();
        }
        let reference = ShaderVariant::compile(
            device,
            &self.gpu.queue,
            self.gpu.hdr_format,
            self.samples(),
            include_str!("../../fixtures/bfb90e3/material.wgsl"),
            include_str!("../../fixtures/bfb90e3/light.wgsl"),
            include_str!("../../fixtures/bfb90e3/flasher.wgsl"),
        );
        Ok(ShaderBenchmark {
            report: Some(BenchmarkReport {
                gpu: timer.is_some(),
                size: self.post.scene_size(),
                samples: self.samples(),
                output_size: self.gpu.size(),
                changed_pixels: 0,
                max_delta: 0,
                drift_pixels: 0,
                drift_max_delta: 0,
                reference_ms: Vec::with_capacity(PAIRS),
                current_ms: Vec::with_capacity(PAIRS),
            }),
            reference,
            capture,
            timer,
            times: Readback::new(device, (2 * BLOCK_BYTES) as u64),
            viewport: self.scene_viewport(Some(frame)),
            step: 0,
            started: None,
            clock,
        })
    }
}

fn reference_step(step: usize) -> bool {
    match step {
        0 => true,
        1 | FINAL_CHECK => false,
        _ => matches!((step - 2) % 4, 0 | 3),
    }
}

impl ShaderBenchmark {
    // Submit both variants together so that idle time, changing GPU clocks
    // and animation-frame scheduling affect the two equally. A wall clock
    // needs a separate completion callback for each side.
    fn blocks(&self) -> usize {
        if !self.checking() && self.timer.is_some() {
            2
        } else {
            1
        }
    }

    fn checking(&self) -> bool {
        self.step < 2 || self.step == FINAL_CHECK
    }

    fn readback(&self) -> &Readback {
        if self.checking() {
            &self.capture.readback
        } else {
            &self.times
        }
    }

    /// Advance at most one batch per animation frame. Dropping the trial even
    /// during a map always leaves the renderer on its production pipelines.
    pub fn advance(
        &mut self,
        renderer: &mut TableRenderer,
    ) -> Result<Option<BenchmarkReport>, &'static str> {
        if let Some(start) = self.started {
            let Some(end) = self.readback().poll() else {
                if (self.clock)() - start > 15000. {
                    return Err("GPU timed out");
                }
                return Ok(None);
            };
            let elapsed = end? - start;
            if self.checking() {
                let (changed, delta) = self.capture.check()?;
                if self.step == FINAL_CHECK {
                    let mut report = self.report.take().ok_or("Benchmark finished")?;
                    report.drift_pixels = changed;
                    report.drift_max_delta = delta;
                    return Ok(Some(report));
                }
                if let Some(report) = self.report.as_mut() {
                    report.changed_pixels = changed;
                    report.max_delta = delta;
                }
            } else if self.step >= 2 + WARMUP {
                self.collect_times(renderer, elapsed)?;
            } else {
                self.times.buffer.unmap();
            }
            self.step += self.blocks();
        }
        self.submit(renderer)?;
        Ok(None)
    }

    fn collect_times(
        &mut self,
        renderer: &TableRenderer,
        elapsed: f64,
    ) -> Result<(), &'static str> {
        let blocks = self.blocks();
        let report = self.report.as_mut().ok_or("Benchmark finished")?;
        self.times.read(|data| {
            for (index, block) in data
                .as_chunks::<BLOCK_BYTES>()
                .0
                .iter()
                .take(blocks)
                .enumerate()
            {
                let ms = if report.gpu {
                    let period = f64::from(renderer.gpu.queue.get_timestamp_period()) / 1e6;
                    scene_ms(block, period)
                } else {
                    Some(elapsed / DRAWS as f64)
                };
                let ms = ms
                    .filter(|v| *v > 0. && v.is_finite())
                    .ok_or("Invalid timing")?;
                if reference_step(self.step + index) {
                    report.reference_ms.push(ms);
                } else {
                    report.current_ms.push(ms);
                }
            }
            Ok(())
        })?
    }

    fn submit(&mut self, r: &mut TableRenderer) -> Result<(), &'static str> {
        let scene = r.scene.as_ref().ok_or("Table closed")?;
        let head = r.view.draws_backbox() && !r.backdrop_hides_head(r.view);
        let room = r.view == View::Cabinet;
        let desktop = r.view == View::Front && r.media_panel.is_none();
        let mut encoder = r.gpu.device.create_command_encoder(&Default::default());
        let checking = self.checking();
        let blocks = self.blocks();
        let live_timer = r.pipeline.timer.take();
        if !checking {
            r.pipeline.timer = self.timer.take();
        }
        for draw in 0..if checking { 1 } else { DRAWS } {
            for block in 0..blocks {
                let reference = reference_step(self.step + block);
                if reference {
                    self.reference
                        .swap_into(&mut r.pipeline, &mut r.lights, &mut r.flashers);
                }
                r.draw_scene(&mut encoder, scene, head, room, desktop);
                if reference {
                    self.reference
                        .swap_into(&mut r.pipeline, &mut r.lights, &mut r.flashers);
                }
                if let Some(timer) = &r.pipeline.timer {
                    let offset = block * BLOCK_BYTES + draw * 16;
                    timer.resolve_scene(&mut encoder, &self.times.buffer, offset as u64);
                }
            }
        }
        if !checking {
            self.timer = r.pipeline.timer.take();
        }
        r.pipeline.timer = live_timer;
        if checking {
            r.post.build_bloom(&mut encoder);
            r.post
                .present_timed(&mut encoder, &self.capture.view, None, self.viewport);
            self.capture.copy(&mut encoder);
        } else if self.timer.is_none() {
            // Fence the batch even on browsers without timestamp queries.
            encoder.clear_buffer(&self.times.buffer, 0, None);
        }
        let commands = encoder.finish();
        self.started = Some((self.clock)());
        r.gpu.queue.submit(Some(commands));
        self.readback().request(self.clock);
        Ok(())
    }
}

fn scene_ms(data: &[u8], period_ms: f64) -> Option<f64> {
    // Browser timestamps can be quantized to 65,536 ns. Average each block
    // before taking the median across blocks to preserve sub-step differences.
    if data.len() != BLOCK_BYTES {
        return None;
    }
    let mut total = 0u64;
    for bytes in data.as_chunks::<16>().0 {
        let [begin, end]: [u64; 2] = bytemuck::pod_read_unaligned(bytes);
        total = total.checked_add(end.checked_sub(begin)?)?;
    }
    Some(total as f64 * period_ms / DRAWS as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_noise_is_limited_in_both_area_and_magnitude() {
        let size = (1280, 720);
        assert!(within_rounding_noise(size, 92, 1));
        assert!(!within_rounding_noise(size, 93, 1));
        assert!(!within_rounding_noise(size, 1, 2));
    }

    #[test]
    fn each_pair_compares_both_orders_evenly() {
        let rounds = (2 + WARMUP..FINAL_CHECK).step_by(2);
        assert_eq!(
            rounds.clone().filter(|s| reference_step(*s)).count(),
            PAIRS / 2
        );
        for step in rounds {
            assert_ne!(reference_step(step), reference_step(step + 1));
        }
        assert!(reference_step(0) && !reference_step(1) && !reference_step(FINAL_CHECK));
    }

    #[test]
    fn average_quantized_times_and_reject_reversed_timestamps() {
        let mut times = [[1u64, 3]; DRAWS];
        times[0][1] = 4;
        assert_eq!(scene_ms(bytemuck::cast_slice(&times), 0.5), Some(1.1));
        times[1][1] = 0;
        assert_eq!(scene_ms(bytemuck::cast_slice(&times), 0.5), None);
        assert_eq!(median(vec![4., 3., 1., 2.]), 2.5);
    }
}
