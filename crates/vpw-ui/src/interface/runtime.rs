//! Device-independent event boundary. Hosts execute returned effects and supply
//! the resulting catalog, settings, telemetry or import metadata.
use super::{Interface, Page, Screen};
use serde_json::{Value, json};
use vpw_math::Vec2;

#[derive(Default)]
pub struct Runtime {
    pub(super) pointers: super::cabinet::Pointers,
    pub state: Interface,
    pub page: Option<Page>,
    pub rebuild: bool,
    pub dirty: bool,
}
impl Runtime {
    pub fn dispatch(&mut self, kind: &str, data: Value) -> Result<String, String> {
        let ui = &mut self.state;
        let mut effect = Value::Null;
        let name = data.as_str().unwrap_or_default();
        let old = ui.screen;
        match kind {
            "init" => {
                ui.model.settings = data["settings"].clone();
                ui.model.touch = data["touch"] == true;
                ui.model.monitor = data["monitor"] == true;
                ui.size = size(&data);
            }
            "resize" => {
                ui.size = size(&data);
                self.rebuild = true;
            }
            "catalog" => {
                ui.model.catalog = serde_json::from_value(data).map_err(|e| e.to_string())?
            }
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
                ui.model.notice.clear();
                ui.model.stats = Value::Null;
                ui.show(Screen::Game);
            }
            "quit" => {
                ui.show(Screen::Home);
                ui.model.held.clear();
            }
            "settings" => ui.model.settings = data,
            "update" => ui.model.update = true,
            "stats" if ui.screen == Screen::Game => {
                if let Some(notice) = data["notice"].as_str() {
                    ui.model.notice = notice.into();
                }
                ui.model.stats = data;
            }

            "notice" => ui.model.notice = name.into(),
            "search" => {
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
            "submit" => {
                if let Some(page) = &self.page {
                    if let Some(action) = page.primary {
                        effect = ui.activate(action, None);
                    } else if let Some(node) = page
                        .nodes
                        .iter()
                        .find(|n| n.id == page.focus && n.interactive() && n.role == "button")
                    {
                        effect = ui.activate(&node.id, None);
                    } else {
                        ui.step(page, true);
                    }
                }
            }
            "activate" => {
                let id = data[0].as_str().unwrap_or("");
                if !self
                    .page
                    .as_ref()
                    .is_some_and(|p| p.nodes.iter().any(|n| n.interactive() && n.id == id))
                {
                    return Ok(String::new());
                }
                effect = ui.activate(id, data[1].as_f64());
            }
            _ => return Ok(String::new()),
        }
        if old != ui.screen {
            self.rebuild = true;
            self.pointers = Default::default();
            ui.model.held.clear();
            ui.model.pull = 0.;
        }
        let page = ui.page();
        ui.index = page.index;
        let response = json!({"screen":page.name,"nodes":page.nodes,"modal":page.modal,"focus":page.focus,
            "effect":effect,"capture":page.capture,"live":page.live,"score":page.score,"monitor":ui.model.monitor});
        self.page = Some(page);
        self.dirty = true;
        Ok(response.to_string())
    }
}

fn size(data: &Value) -> Vec2 {
    Vec2::new(
        data["width"].as_f64().unwrap_or(800.) as f32,
        data["height"].as_f64().unwrap_or(600.) as f32,
    )
    .max(Vec2::splat(1.))
}
