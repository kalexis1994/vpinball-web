//! The web host supplies device events and data, the shared UI produces each page.
use super::{Player, clock_ms, with_player};
use vpw_math::Vec2;
use vpw_ui::interface::Screen;
use wasm_bindgen::prelude::*;

impl Player {
    pub(super) fn refresh_score(&mut self, now: f64) {
        if self.flex_score.is_some()
            && let Some(table) = &self.table
        {
            let window = table.pin_display().media.borrow().score_window();
            if self.interface.state.model.pup_score_window != window {
                self.interface.state.model.pup_score_window = window;
                if self.interface.page.as_ref().is_some_and(|page| page.live) {
                    self.interface.page = Some(self.interface.state.page());
                }
                self.next_score = 0.;
            }
        }
        if !self
            .interface
            .page
            .as_ref()
            .is_some_and(|p| p.live && p.score.is_some())
        {
            self.next_score = 0.;
            return;
        }
        if now < self.next_score {
            return;
        }
        let pixels = super::display_pixels(self, 512, 128, self.next_score == 0.);
        self.next_score = now
            + if self.scripted_score.is_some() || self.flex_score.is_some() {
                1000. / 30.
            } else {
                100.
            };
        if !pixels.is_empty() {
            self.renderer.ui_image("@score", 512, 128, &pixels);
        }
    }
    pub(super) fn paint_interface(&mut self, now_ms: f64) {
        if self.interface.page.is_none() {
            return;
        }
        let Some(resized) = self.visible_size() else {
            return;
        };
        if let Some((w, h)) = resized {
            self.cancel_benchmark("Window resized");
            self.renderer.resize(w, h);
            self.interface.rebuild = true;
        }
        self.advance_benchmark();
        let ui = &mut self.interface;
        if !ui.needs_frame(now_ms) {
            return;
        }
        let pause = ui.state.screen == Screen::Pause;
        let rebuild = ui.rebuild;
        let Some(frame) = ui.frame_at(now_ms) else {
            return;
        };
        let result = if pause {
            self.renderer.present_ui(frame, rebuild)
        } else {
            self.renderer.present_screen(frame)
        };
        match result {
            Ok(true) => {
                ui.dirty = false;
                ui.rebuild = false;
            }
            Ok(false) => {
                ui.dirty = true;
            }
            Err(error) => log::warn!("UI frame unavailable: {error:?}"),
        }
    }
}

/// Semantic controls are available before their animated frame is presented.
/// Capture tools need the final paint, including a completed key release.
#[wasm_bindgen(js_name=interfaceSettled)]
pub fn interface_settled() -> bool {
    with_player(|player| {
        let ui = &player.interface;
        player.paused && ui.page.is_some() && !ui.dirty && !ui.rebuild && !ui.animating()
    })
    .unwrap_or(false)
}

#[wasm_bindgen(js_name=interfacePointer)]
pub fn interface_pointer(kind: &str, pointer: i32, x: f32, y: f32) -> Result<String, JsValue> {
    handle_event(
        "pointer",
        serde_json::Value::Null,
        Some((kind, pointer, Vec2::new(x, y))),
    )
}

fn cabinet_action(player: &mut Player, action: vpw_ui::interface::CabinetAction) {
    use vpw_ui::interface::CabinetAction::*;
    let Some(table) = player.table.as_mut() else {
        return;
    };
    match action {
        Key(code, pressed) if code == "Digit1" => player.touch_switches.start(table, pressed),
        Key(code, pressed) => {
            table.key(&code, pressed);
        }
        Coin => player.touch_switches.coin(table),
        Pull(amount) => player.touch_switches.pull(table, amount),
        Release => player.touch_switches.release(table),
        NewBall => {
            table.request_new_ball();
        }
    }
}

#[wasm_bindgen(js_name=interfacePreviewPending)]
pub fn interface_preview_pending(key: &str) {
    with_player(|player| player.interface.preview_pending(key));
}

#[wasm_bindgen(js_name=interfaceThumbnail)]
pub fn interface_thumbnail(key: &str, bytes: &[u8]) {
    with_player(|player| {
        if !player
            .interface
            .page
            .as_ref()
            .is_some_and(|p| p.nodes.iter().any(|n| n.id == key && n.role == "image"))
        {
            return;
        }
        let uploaded = player.renderer.ui_thumbnail(key, bytes);
        player.interface.preview_finished(key, uploaded);
    });
}

#[wasm_bindgen(js_name=interfaceEvent)]
pub fn interface_event(kind: &str, json: &str) -> Result<String, JsValue> {
    let data: serde_json::Value =
        serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    handle_event(kind, data, None)
}

fn handle_event(
    kind: &str,
    mut data: serde_json::Value,
    pointer: Option<(&str, i32, Vec2)>,
) -> Result<String, JsValue> {
    with_player(|player| {
        let previous = player.interface.state.screen;
        if kind == "stats"
            && player
                .table
                .as_ref()
                .is_some_and(|t| t.pin_display().screen(1).is_some())
        {
            data["fullDmd"] = true.into();
        }
        if kind == "stats"
            && player.interface.state.model.monitor == vpw_ui::telemetry::MonitorMode::Full
        {
            // Linear memory capacity of the player instance, excluding other workers and VRAM.
            data["wasmMiB"] = serde_json::json!(core::arch::wasm32::memory_size(0) as f64 / 16.);
        }
        if kind == "init" {
            player.interface.state.model.occlusion_unavailable =
                !player.renderer.supports_ambient_occlusion();
        }
        let previous_flat = player.interface.state.model.settings["flat"].as_bool();
        let previous_camera = player.interface.state.model.settings["camera"]
            .as_str()
            .and_then(super::view_from_name);
        let response = if let Some((phase, id, point)) = pointer {
            let input = player.interface.pointer(phase, id, point)?;
            if let Some(action) = input.cabinet {
                cabinet_action(player, action);
            }
            if input.page.is_empty() {
                return Ok(String::new());
            }
            input.page
        } else {
            player.interface.dispatch(kind, data)?
        };
        if previous == Screen::Pause && player.interface.state.screen != Screen::Pause {
            player.cancel_benchmark("Left pause menu");
        } else if player.interface.state.model.benchmark_requested {
            player.request_benchmark();
        }
        if previous == Screen::PauseAudio
            && matches!(kind, "activate" | "range" | "pointer" | "adjust")
            && let Some(table) = player.table.as_mut()
        {
            let settings = &player.interface.state.model.settings;
            table.set_machine_volume(settings["volumeMachine"].as_f64().unwrap_or(1.) as f32);
            table.set_table_volume(settings["volumeTable"].as_f64().unwrap_or(1.) as f32);
        }
        if let Some(view) = player.interface.state.model.settings["camera"]
            .as_str()
            .and_then(super::view_from_name)
            && (kind == "game" || Some(view) != previous_camera)
        {
            player.cancel_benchmark("Camera changed");
            player.renderer.set_view(view);
            // Camera changes can land between telemetry samples. Recompute both
            // the score dock and the side column before drawing the new view.
            if player.interface.state.screen == Screen::Game {
                let stats = &mut player.interface.state.model.stats;
                let glass = player.renderer.backbox_screen_rect();
                stats["backbox"] = glass.is_some().into();
                stats["backboxRect"] = serde_json::json!(glass);
                stats["playfield"] = serde_json::json!(player.renderer.playfield_screen_rect());
                player.interface.page = Some(player.interface.state.page());
                player.next_score = 0.;
            }
            player.interface.rebuild = true;
        }
        let flat = player.interface.state.model.settings["flat"].as_bool();
        let flat_changed = flat != previous_flat && matches!(previous, Screen::Graphics { .. });
        if flat_changed {
            player.renderer.set_flat(flat.unwrap_or_default());
        }
        if matches!(kind, "init" | "settings" | "game")
            || previous == Screen::Settings
            || matches!(previous, Screen::Graphics { .. })
        {
            let options = vpw_ui::graphics::Graphics::read(&player.interface.state.model.settings);
            if flat_changed
                || player.renderer.graphics() != options
                || player.adaptive != options.adaptive
            {
                player.renderer.set_graphics(options);
                player.adaptive = options.adaptive;
                player.scale_tier = 0;
                player.frozen = 0;
                player.climb_lockout = 0;
                player.calm = 0;
                player.judging = None;
                player.apply_scale();
                player.interface.rebuild = true;
            }
        }
        if previous != player.interface.state.screen {
            player.next_score = 0.;
            if previous == Screen::Game
                && let Some(table) = player.table.as_mut()
            {
                player.touch_switches.cancel(table);
            }
        }
        let paused = player.interface.state.screen != Screen::Game;
        if player.paused && !paused {
            player.stats.interrupt();
            player.renderer.take_reflection_stats();
            player.last_ms = clock_ms();
            player.finished_ms = player.last_ms;
        }
        player.paused = paused;
        Ok(response)
    })
    .unwrap_or_else(|| Err("Player is not ready".to_owned()))
    .map_err(JsValue::from)
}
