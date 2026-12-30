//! The pause menu owns the lifetime of a comparison. Never advance a live table.
use super::{Player, clock_ms, with_player};
use serde_json::{Value, json};
use vpw_render::table_renderer::{BenchmarkReport, ShaderBenchmark};
use vpw_ui::interface::Screen;
use wasm_bindgen::prelude::*;

#[derive(Default)]
pub(super) struct Trial {
    running: Option<ShaderBenchmark>,
    status: Value,
}

#[wasm_bindgen(js_name = shaderBenchmarkStatus)]
pub fn shader_benchmark_status() -> String {
    with_player(|player| player.benchmark.status.to_string()).unwrap_or_default()
}

impl Player {
    pub(super) fn request_benchmark(&mut self) {
        self.benchmark.status = json!({"state":"running"});
    }

    pub(super) fn cancel_benchmark(&mut self, message: &str) {
        if self.benchmark.status["state"] != "running" {
            return;
        }
        self.benchmark.status = json!({"state":"error", "error":message});
        self.finish_benchmark(["Benchmark stopped".into(), message.into()]);
    }

    fn finish_benchmark(&mut self, lines: [String; 2]) {
        self.benchmark.running = None;
        let ui = &mut self.interface;
        ui.state.model.benchmark_requested = false;
        if ui.state.screen == Screen::Pause {
            ui.state.model.benchmark = Some(lines);
            ui.page = Some(ui.state.page());
            ui.dirty = true;
            // Restore live bloom even after a failed visual comparison.
            ui.rebuild = true;
        }
    }

    pub(super) fn advance_benchmark(&mut self) {
        if self.interface.state.screen != Screen::Pause || self.interface.rebuild {
            return;
        }
        if self.interface.state.model.benchmark_requested {
            // Paint the status and finish the menu transition before timing.
            if self.interface.dirty || self.interface.animating() {
                return;
            }
            self.interface.state.model.benchmark_requested = false;
            if self.benchmark.running.is_none() {
                let Some(page) = self.interface.page.as_ref() else {
                    return;
                };
                match self.renderer.shader_benchmark(&page.frame, clock_ms) {
                    Ok(trial) => self.benchmark.running = Some(trial),
                    Err(reason) => return self.cancel_benchmark(reason),
                }
            }
        }
        let Some(trial) = self.benchmark.running.as_mut() else {
            return;
        };
        match trial.advance(&mut self.renderer) {
            Err(reason) => self.cancel_benchmark(reason),
            Ok(Some(report)) => self.report_benchmark(report),
            Ok(None) => {}
        }
    }

    fn report_benchmark(&mut self, report: BenchmarkReport) {
        if !report.stable() {
            self.cancel_benchmark("Scene changed");
            self.benchmark.status["driftPixels"] = json!(report.drift_pixels);
            self.benchmark.status["driftMaxDelta"] = json!(report.drift_max_delta);
            self.benchmark.status["changedPixels"] = json!(report.changed_pixels);
            self.benchmark.status["maxDelta"] = json!(report.max_delta);
            return;
        }
        let (before, after) = report.medians();
        let (width, height) = report.size;
        let source = if report.gpu { "GPU" } else { "Submit + wait" };
        self.benchmark.status = json!({
            "state":"done", "reference":"bfb90e3", "source":source,
            "width":width, "height":height, "msaa":report.samples,
            "referenceMs":report.reference_ms, "currentMs":report.current_ms,
            "beforeMs":before, "afterMs":after, "identical":report.changed_pixels == 0,
            "changedPixels":report.changed_pixels, "maxDelta":report.max_delta,
            "driftPixels":report.drift_pixels, "driftMaxDelta":report.drift_max_delta,
            "outputSize": report.output_size, "visuallyEquivalent": report.visually_equivalent(),
        });
        let visual = if !report.visually_equivalent() {
            "Image mismatch".to_owned()
        } else if report.changed_pixels == 0 {
            "Pixels match".to_owned()
        } else {
            format!("{} px +/-1", report.changed_pixels)
        };
        self.finish_benchmark([
            format!("{source}   {width}x{height}   {visual}"),
            format!("Before {before:.3} ms   Now {after:.3} ms"),
        ]);
    }
}
