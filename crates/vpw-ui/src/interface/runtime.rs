//! Device-independent event boundary. Hosts execute returned effects and supply
//! the resulting catalog, settings, telemetry or import metadata.
use super::{
    Interface, Page, Screen,
    motion::{Clip, Motion},
};
use crate::telemetry::MonitorMode;
use serde_json::{Value, json};
use vpw_math::Vec2;

#[derive(Default)]
pub struct Runtime {
    pub(super) pointers: super::cabinet::Pointers,
    pub(super) motion: Motion,
    pub state: Interface,
    pub page: Option<Page>,
    pub rebuild: bool,
    pub dirty: bool,
}
impl Runtime {
    pub fn dispatch(&mut self, kind: &str, data: Value) -> Result<String, String> {
        let ui = &mut self.state;
        if matches!(kind, "focus" | "next" | "previous")
            && ui
                .press
                .as_ref()
                .is_some_and(|press| press.pointer.is_none())
        {
            ui.press = None;
        }
        if matches!(
            kind,
            "resize" | "catalog" | "search" | "activate" | "submit" | "back" | "blur"
        ) {
            ui.press = None;
        }
        if matches!(
            kind,
            "init" | "resize" | "activate" | "submit" | "back" | "blur" | "key-release"
        ) {
            ui.volume_drag = None;
        }
        let mut effect = Value::Null;
        let name = data.as_str().unwrap_or_default();
        let old = ui.screen;
        let size_before = ui.size;
        let previous_index = ui.index;
        let previous_filter = ui.ready_only;
        let previous_tab = super::settings::TABS
            .iter()
            .position(|(id, _)| *id == ui.tab);
        match kind {
            "init" => {
                ui.model.online = data["online"] == true;
                ui.model.settings = data["settings"].clone();
                ui.model.touch = data["touch"] == true;
                ui.model.fullscreen = data["fullscreen"].as_bool();
                ui.model.monitor = if data["monitor"] == true {
                    MonitorMode::Full
                } else {
                    serde_json::from_value(data["settings"]["monitorMode"].clone())
                        .unwrap_or_default()
                };
                ui.size = size(&data);
            }
            "account" if ui.screen == Screen::Account => {
                ui.model.account = serde_json::from_value(data).map_err(|e| e.to_string())?;
                ui.focus.clear();
                self.rebuild = true;
            }
            "accountText" if ui.screen == Screen::Account => {
                ui.model.account.input = name.to_owned();
                ui.model.account.error.clear();
            }
            "resize" => {
                ui.size = size(&data);
                self.rebuild = true;
            }
            "catalog" => {
                ui.model.standings.clear();
                ui.model.catalog = serde_json::from_value(data).map_err(|e| e.to_string())?
            }
            "standings" if ui.model.online && ui.screen == Screen::Home => {
                ui.model.standings = serde_json::from_value(data).map_err(|e| e.to_string())?;
                self.rebuild = true;
            }
            "bundle" if ui.screen == Screen::Export => ui.export_event(data)?,
            "artUnavailable" if ui.screen == Screen::Export => ui.export.editor.error = true,
            "review" => {
                ui.model.review = Some(serde_json::from_value(data).map_err(|e| e.to_string())?);
                ui.show(Screen::Review);
            }
            "stored" => {
                ui.model.review = None;
                ui.model.errors = serde_json::from_value(data).unwrap_or_default();
                ui.show(Screen::Content);
            }
            "progress" => {
                ui.model.progress = format!(
                    "{} / {}    {}",
                    data["done"].as_u64().unwrap_or(0) + 1,
                    data["total"],
                    data["name"].as_str().unwrap_or("")
                );
                ui.model.title = if data["stage"] == "matching" {
                    "Matching ROMs"
                } else {
                    "Local files"
                }
                .into();
                if data["total"] == 0 {
                    ui.model.progress.clear();
                }
                ui.show(Screen::Loading);
            }
            "error" => {
                ui.model.errors = vec![name.into()];
                ui.model.review = None;
                ui.show(Screen::Content);
            }
            "debug" => {
                ui.model.title = name.into();
                ui.show(Screen::Loading);
            }
            "game" => {
                ui.model.frame_history = Default::default();
                ui.model.notice.clear();
                ui.model.stats = Value::Null;
                ui.show(Screen::Game);
            }
            "quit" => {
                ui.show(Screen::Home);
                ui.model.held.clear();
            }
            "settings" => ui.model.settings = data,
            "fullscreen" => ui.model.fullscreen = data.as_bool(),
            "toggleFullscreen" if ui.model.fullscreen.is_some() => {
                effect = ui.activate("fullscreen", None)
            }
            "togglePause" if matches!(ui.screen, Screen::Game | Screen::Pause) => {
                effect = ui.activate("back", None)
            }
            "camera" if ui.screen == Screen::Game => effect = ui.activate("set:camera", None),
            "update" => ui.model.update = true,
            "stats" if ui.screen == Screen::Game => {
                if let Some(notice) = data["notice"].as_str() {
                    ui.model.notice = notice.into();
                }
                ui.model.stats = data;
            }

            "notice" => ui.model.notice = name.into(),
            "search" if ui.screen != Screen::Account => {
                ui.index = 0;
                ui.model.search = name.into();
                ui.focus("search");
            }
            "focus"
                if self
                    .page
                    .as_ref()
                    .is_some_and(|p| p.nodes.iter().any(|n| n.id == name && n.interactive())) =>
            {
                ui.focus(name)
            }
            "next" | "previous" => {
                if let Some(page) = &self.page {
                    ui.step(page, kind == "next");
                }
            }
            "bind" => effect = ui.binding(data[0].as_str().unwrap_or_default(), data[1].clone()),
            "back" => effect = ui.activate("back", None),
            "blur" => {}
            "key-press" if ui.press.is_none() => {
                if let Some(node) = self.page.as_ref().and_then(Page::submit_target) {
                    ui.press = Some(super::press::Press {
                        id: node.id.clone(),
                        inside: true,
                        pointer: None,
                    });
                }
            }
            "key-release" if ui.press.as_ref().is_some_and(|p| p.pointer.is_none()) => {
                let pressed = ui.press.take().unwrap();
                if let Some(node) = self.page.as_ref().and_then(Page::submit_target)
                    && node.id == pressed.id
                {
                    effect = ui.activate_control(node, None);
                }
            }
            "submit" => {
                if let Some(page) = &self.page {
                    if let Some(action) = page.submit_target() {
                        effect = ui.activate_control(action, None);
                    } else {
                        ui.step(page, true);
                    }
                }
            }
            "adjust" => {
                let Some(node) = self
                    .page
                    .as_ref()
                    .and_then(|p| p.nodes.iter().find(|n| n.interactive() && n.id == ui.focus))
                else {
                    return Ok(String::new());
                };
                let Some(range) = node.range.as_ref() else {
                    return Ok(String::new());
                };
                let next = match name {
                    "Home" => 0.,
                    "End" => range.max,
                    "ArrowLeft" | "ArrowDown" => range.value - range.step,
                    "ArrowRight" | "ArrowUp" => range.value + range.step,
                    "PageUp" => range.value + range.step * 5.,
                    "PageDown" => range.value - range.step * 5.,
                    _ => return Ok(String::new()),
                };
                effect = ui.activate(&node.id, Some(next));
            }
            "range" => {
                let Some(change) = self
                    .page
                    .as_ref()
                    .and_then(|page| ui.adjust_volume(page, &data))
                else {
                    return Ok(String::new());
                };
                effect = change;
            }
            "activate" => {
                let id = data[0].as_str().unwrap_or("");
                let Some(node) = self.page.as_ref().and_then(|page| page.control(id)) else {
                    return Ok(String::new());
                };
                effect = ui.activate_control(node, data[1].as_f64());
            }
            _ => return Ok(String::new()),
        }
        if old != ui.screen {
            if old == Screen::Home {
                ui.model.standings.clear();
            }
            ui.model.frame_history.interrupt();
            self.rebuild = true;
            self.pointers = Default::default();
            ui.model.held.clear();
            ui.model.pull = 0.;
        }
        let page = ui.page();
        self.motion.previews.retain_visible(&page.frame);
        ui.index = page.index;
        if old != ui.screen
            || ui.size != size_before
            || matches!(kind, "init" | "search" | "catalog" | "blur")
        {
            self.motion.reset_controls();
        } else {
            self.motion.controls_changed(self.page.as_ref(), &page);
        }
        if ui.screen == Screen::Game
            || (ui.screen != Screen::Loading && ui.size != size_before && kind == "resize")
        {
            self.motion.play(None);
        } else if old != ui.screen || kind == "init" {
            let clip = match ui.screen {
                Screen::Loading => Clip::Loading,
                Screen::Home if old != Screen::Home => Clip::Return,
                _ => Clip::Enter,
            };
            self.motion.play(Some(clip));
        } else if ui.screen != Screen::Loading {
            let tab = super::settings::TABS
                .iter()
                .position(|(id, _)| *id == ui.tab);
            if tab != previous_tab {
                self.motion
                    .play(Some(Clip::Tab(if tab < previous_tab { -1. } else { 1. })));
            } else if previous_index != page.index || previous_filter != ui.ready_only {
                self.motion
                    .play(Some(Clip::Page(if previous_index > page.index {
                        -1.
                    } else {
                        1.
                    })));
            } else if matches!(kind, "search" | "range") {
                self.motion.play(None);
            }
        }
        // Only schedule background tracing on launch or resume. This keeps
        // editing a preset from starting a bake that may never be used.
        let bake = (page.live && old != Screen::Game)
            .then(|| crate::graphics::Graphics::read(&ui.model.settings).indirect);
        let response = json!({"screen":page.name,"nodes":page.nodes,"modal":page.modal,"focus":page.focus,
            "bakeIndirect":bake,
            "effect":effect,"capture":page.capture,"live":page.live,"score":page.score,
            "monitor":ui.model.monitor != MonitorMode::Off,"measureGpu":ui.model.monitor == MonitorMode::Full});
        self.page = Some(page);
        self.dirty = true;
        Ok(response.to_string())
    }
}

impl Interface {
    fn activate_control(&mut self, node: &super::Node, amount: Option<f64>) -> Value {
        match node.role {
            "file" => json!(["pickFiles"]),
            "link" => json!(["openLink", node.value]),
            "search" | "edit" => {
                self.focus(&node.id);
                json!(["editText", node.value])
            }
            _ => self.activate(&node.id, amount),
        }
    }
}

fn size(data: &Value) -> Vec2 {
    Vec2::new(
        data["width"].as_f64().unwrap_or(800.) as f32,
        data["height"].as_f64().unwrap_or(600.) as f32,
    )
    .max(Vec2::splat(1.))
}
