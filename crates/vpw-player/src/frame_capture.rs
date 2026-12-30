//! Bounded, opt-in measurements. Do not serialize or cross the worker boundary per frame.
use super::with_player;
use serde_json::json;
use vpw_render::GpuTimes;
use wasm_bindgen::prelude::*;

const MAX_FRAMES: usize = 8192;

pub(super) struct Sample {
    pub now_ms: f64,
    pub presented: bool,
    pub ticks: u32,
    pub step_ms: f32,
    pub tick_timings: vpw_game::TickTimings,
    pub game_sync_ms: f64,
    pub animation_ms: f64,
    pub frame_timers_ms: f64,
    pub sync_ms: f32,
    pub render_ms: f32,
    pub moving_y: Option<f32>,
    pub gpu: Option<GpuTimes>,
}

pub(super) struct Capture {
    frames: Vec<Sample>,
    overflow: bool,
}

impl Capture {
    pub fn push(&mut self, frame: Sample) {
        if self.frames.len() < MAX_FRAMES {
            self.frames.push(frame);
        } else {
            self.overflow = true;
        }
    }

    fn export(self) -> String {
        let frames: Vec<_> = self
            .frames
            .into_iter()
            .map(|s| {
                json!({
                    "now": s.now_ms, "presented": s.presented, "ticks": s.ticks,
                    "step": s.step_ms, "physics": s.tick_timings.physics_ms, "board": s.tick_timings.board_ms,
                    "events": s.tick_timings.events_ms, "tickTimers": s.tick_timings.timers_ms,
                    "gameSync": s.game_sync_ms, "animation": s.animation_ms, "frameTimers": s.frame_timers_ms,
                    "sync": s.sync_ms, "render": s.render_ms, "movingY": s.moving_y,
                    // GPU times are asynchronous. This is the frame when the result arrived.
                    "gpu": s.gpu.map(|g| json!({"total":g.total_ms, "scene":g.scene_ms,
                        "reflection":g.reflection_ms, "post":g.post_ms})),
                })
            })
            .collect();
        json!({"frames": frames, "overflow": self.overflow}).to_string()
    }
}

#[wasm_bindgen(js_name = beginFrameCapture)]
pub fn begin_frame_capture() {
    with_player(|player| {
        player.renderer.take_gpu_sample();
        player.stats.capture = Some(Capture {
            frames: Vec::with_capacity(MAX_FRAMES),
            overflow: false,
        });
    });
}

#[wasm_bindgen(js_name = endFrameCapture)]
pub fn end_frame_capture() -> Option<String> {
    with_player(|player| player.stats.capture.take().map(Capture::export)).flatten()
}
