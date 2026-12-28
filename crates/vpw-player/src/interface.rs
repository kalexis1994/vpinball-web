//! The web host supplies device events and data, the shared UI produces each page.
use super::{Player, clock_ms, with_player};
use vpw_math::Vec2;
use vpw_ui::interface::Screen;
use wasm_bindgen::prelude::*;

impl Player {
    pub(super) fn refresh_score(&mut self, now: f64) {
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
        self.next_score = now + 100.;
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
        let ui = &mut self.interface;
        if let Some((w, h)) = resized {
            self.renderer.resize(w, h);
            ui.rebuild = true;
        }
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

#[wasm_bindgen(js_name=interfacePointer)]
pub fn interface_pointer(kind: &str, pointer: i32, x: f32, y: f32) {
    use vpw_ui::interface::CabinetAction::*;
    with_player(|player| {
        let Some(table) = player.table.as_mut() else {
            return;
        };
        let Some(action) = player.interface.pointer(kind, pointer, Vec2::new(x, y)) else {
            return;
        };
        match action {
            Key(code, pressed) => {
                table.key(&code, pressed);
            }
            Coin => {
                table.key("Digit5", true);
                player.coin_release_ms = Some(clock_ms() + 60.);
            }
            Pull(amount) => table.hold_plunger(amount),
            Release => table.let_go_of_plunger(),
            NewBall => {
                table.new_ball();
            }
        }
    });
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
        player.renderer.ui_thumbnail(key, bytes);
        player.interface.dirty = true;
    });
}

#[wasm_bindgen(js_name=interfaceEvent)]
pub fn interface_event(kind: &str, json: &str) -> Result<String, JsValue> {
    let data = serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    with_player(|player| {
        let previous = player.interface.state.screen;
        let response = player.interface.dispatch(kind, data)?;
        if previous != player.interface.state.screen {
            player.next_score = 0.;
            player.coin_release_ms = None;
        }
        let paused = player.interface.state.screen != Screen::Game;
        if player.paused && !paused {
            player.last_ms = clock_ms();
            player.finished_ms = player.last_ms;
        }
        player.paused = paused;
        Ok(response)
    })
    .unwrap_or_else(|| Err("Player is not ready".to_owned()))
    .map_err(JsValue::from)
}
