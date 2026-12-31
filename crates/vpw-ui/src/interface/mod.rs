//! Portable screen state, navigation, focus and semantic controls. Platform
//! effects are returned to the caller so rendering never performs file I/O.
mod about;
mod account;
mod audio;
mod branding;
mod buttons;
mod cabinet;
mod cabinet_art;
mod export;
pub use cabinet::CabinetAction;
mod gallery;
mod graphics;
mod home;
mod hud;
pub use hud::{BACKGLASS_IMAGE, fit_score, matte_score};
mod library;
mod model;
mod monitor;
mod motion;
mod page;
mod press;
pub use press::PointerResponse;
mod previews;
mod runtime;
mod settings;
pub use model::{Catalog, Model, Review};
pub use page::{Node, Page, RangeInfo};
pub use runtime::Runtime;
use serde_json::{Value, json};
use vpw_math::Vec2;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    #[default]
    Home,
    Account,
    Content,
    Review,
    Export,
    Settings,
    About,
    PauseAudio,
    Graphics {
        paused: bool,
    },
    Loading,
    Game,
    Pause,
}

pub struct Interface {
    pub model: Model,
    pub screen: Screen,
    pub size: Vec2,
    focus: String,
    press: Option<press::Press>,
    volume_drag: Option<audio::VolumeDrag>,
    tab: String,
    index: usize,
    ready_only: bool,
    capture: Option<String>,
    export: export::Export,
}

impl Default for Interface {
    fn default() -> Self {
        Self {
            model: Default::default(),
            screen: Screen::Home,
            size: Vec2::new(800., 600.),
            focus: String::new(),
            press: None,
            volume_drag: None,
            tab: "keys".into(),
            index: 0,
            ready_only: false,
            capture: None,
            export: Default::default(),
        }
    }
}

impl Interface {
    pub fn show(&mut self, screen: Screen) {
        if self.screen == Screen::Account && screen != Screen::Account {
            self.model.account = Default::default();
        }
        self.screen = screen;
        self.press = None;
        self.volume_drag = None;
        self.focus.clear();
        self.index = 0;
        self.capture = None;
        self.ready_only = false;
        if !matches!(screen, Screen::Content | Screen::Export) {
            self.model.search.clear();
        }
        if screen == Screen::Pause {
            self.focus = "resume".into();
        } else {
            self.model.benchmark = None;
            self.model.benchmark_requested = false;
        }
    }
    pub fn page(&self) -> Page {
        use Screen::*;
        let name = match self.screen {
            Home => branding::NAME,
            Account => "Online",
            Content => "Content",
            Review => "Review import",
            Export => "Export as Bundle",
            Settings => "Settings",
            About => "About",
            PauseAudio => "Audio",
            Graphics { .. } => "Graphics",
            Game => "Game",
            Pause => "Paused",
            Loading => "Loading",
        };
        let mut page = Page::new(self.size, &self.focus, name);
        if let Some(press) = &self.press
            && press.inside
        {
            page.pressed.clone_from(&press.id);
        }
        let m = &self.model;
        match self.screen {
            Home if !m.catalog.tables.is_empty() && !m.catalog.unavailable => {
                gallery::draw(&mut page, m, self.index, self.ready_only)
            }
            Home => home::empty(&mut page, m),
            Account => account::draw(&mut page, &m.account),
            Content | Review => library::draw(&mut page, m, self.index),
            Export => export::draw(&mut page, &self.export, self.index),
            Settings => settings::draw(&mut page, self),
            About => about::draw(&mut page),
            Graphics { paused } => graphics::draw(&mut page, m, self.index, paused),
            PauseAudio => audio::paused(&mut page, self),
            Pause => hud::pause(&mut page, m),
            Game => hud::live(&mut page, m),
            Loading => hud::loading(&mut page, m),
        }
        page
    }
    pub fn step(&mut self, page: &Page, forward: bool) {
        let controls: Vec<_> = page.nodes.iter().filter(|n| n.interactive()).collect();
        if controls.is_empty() {
            return;
        }
        let len = controls.len();
        let next = match controls.iter().position(|n| n.id == self.focus) {
            Some(i) if forward => (i + 1) % len,
            Some(i) => (i + len - 1) % len,
            None if forward => 0,
            None => len - 1,
        };
        self.focus = controls[next].id.clone();
    }
    pub fn focus(&mut self, id: &str) {
        self.focus = id.to_owned();
    }
    pub fn binding(&mut self, source: &str, value: Value) -> Value {
        if self.tab == source
            && let Some(key) = self.capture.take()
        {
            settings::bind(&mut self.model.settings, source, &key, value);
            return json!(["settings", self.model.settings]);
        }
        Value::Null
    }
    pub fn activate(&mut self, id: &str, amount: Option<f64>) -> Value {
        use Screen::*;
        if self.capture.is_some() {
            self.capture = None;
            return Value::Null;
        }
        let (kind, arg) = id.split_once(':').unwrap_or((id, ""));
        let index = arg.parse::<usize>().ok();
        match kind {
            "online" if self.model.online && self.screen == Home => {
                self.show(Account);
                return json!(["account", "open"]);
            }
            "account" if self.screen == Account => return json!(["account", arg]),
            "standings" if self.model.online && self.screen == Home => {
                if let Some(table) = index.and_then(|i| self.model.catalog.tables.get(i))
                    && let Some(standing) = self.model.standings.get(&table.id)
                    && let Some(edition) = &standing.edition
                {
                    let action = format!("edition:{edition}");
                    self.show(Account);
                    return json!(["account", action]);
                }
            }
            "ranked" if self.model.online && self.screen == Account => {
                if let Some(t) = self.model.catalog.tables.iter().find(|t| t.id == arg) {
                    self.model.title = t.title().to_owned();
                    self.model.progress = "Starting ranked game".into();
                    self.show(Loading);
                    return json!(["ranked", arg]);
                }
            }
            "home" => self.show(Home),
            "content" => self.show(Content),
            "settings" => self.show(Settings),
            "about" if self.screen == Settings => self.show(About),
            "audio" if self.screen == Pause => self.show(PauseAudio),
            "graphics" if arg.is_empty() => self.show(Graphics {
                paused: self.screen == Pause,
            }),
            "graphics" if matches!(self.screen, Graphics { .. }) => {
                crate::graphics::Graphics::change(&mut self.model.settings, arg);
                return json!(["settings", self.model.settings]);
            }
            "ready" if self.screen == Home => {
                self.ready_only = !self.ready_only;
                self.index = 0;
                self.focus.clear();
            }
            "next" => {
                self.index += 1;
                self.focus.clear();
            }
            "prev" => {
                self.index = self.index.saturating_sub(1);
                self.focus.clear();
            }
            "back" | "cancel" => match self.screen {
                Account => {
                    if let Some(action) = self.model.account.return_board() {
                        return json!(["account", action]);
                    }
                    self.show(Home);
                }
                Export if self.export.editor.open => return self.edit_art("done"),
                Export => return self.close_export(),
                Review => {
                    self.model.review = None;
                    self.show(Content);
                    return json!(["cancel"]);
                }
                PauseAudio => {
                    self.show(Pause);
                    self.focus("audio");
                }
                Graphics { paused } => {
                    self.show(if paused { Pause } else { Settings });
                    self.focus("graphics");
                }
                Content => {
                    self.show(Settings);
                    self.focus("content");
                }
                About => {
                    self.show(Settings);
                    self.focus("about");
                }
                Pause => self.show(Game),
                Game => self.show(Pause),
                Loading => {}
                _ => self.show(Home),
            },
            "tab" if settings::TABS.iter().any(|(id, _)| *id == arg) => {
                self.tab = arg.into();
                self.index = 0;
                self.focus.clear();
            }
            "bind" => self.capture = Some(arg.into()),
            "set" => {
                settings::change(&mut self.model.settings, arg, amount);
                return json!(["settings", self.model.settings]);
            }
            "export" if self.screen == Content => {
                if let Some(row) = index {
                    return self.prepare_export(row);
                }
            }
            "save-bundle" if self.screen == Export => return self.save_export(),
            "art" if self.screen == Export => return self.edit_art(arg),
            "launch" | "drop-table" => {
                if let Some(t) = index.and_then(|i| self.model.catalog.tables.get(i)) {
                    let id = t.id.clone();
                    if kind == "launch" {
                        self.model.title = t.title().to_owned();
                        self.model.progress = "Reading table".into();
                        self.show(Loading);
                    }
                    return json!([kind, id]);
                }
            }
            "drop-pack" => {
                if let Some(pack) = index.and_then(|i| self.model.catalog.packs.get(i)) {
                    return json!(["drop-pack", pack]);
                }
            }
            "drop-rom" => {
                if let Some(set) = index.and_then(|i| self.model.catalog.roms.get(i)) {
                    return json!(["drop-rom", set]);
                }
            }
            "layout" if self.screen == Review => {
                if let Some(pack) = self
                    .model
                    .review
                    .as_mut()
                    .and_then(|plan| plan.packs.get_mut(index?))
                    .filter(|pack| !pack.layouts.is_empty())
                {
                    pack.selected = (pack.selected + 1) % pack.layouts.len();
                }
            }
            "apply" if self.screen == Review => {
                self.model.progress = "Saving files".into();
                self.show(Loading);
                let selections = self
                    .model
                    .review
                    .as_ref()
                    .map(|plan| {
                        plan.packs
                            .iter()
                            .map(|pack| pack.selected)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                return if selections.is_empty() {
                    json!(["apply"])
                } else {
                    json!(["apply", selections])
                };
            }
            "dismiss" => {
                if !self.model.errors.is_empty() {
                    self.model.errors.remove(0);
                }
            }
            "pause" => self.show(Pause),
            "resume" => self.show(Game),
            "benchmark" if self.screen == Pause => {
                self.model.benchmark_requested = true;
                self.model.benchmark =
                    Some(["Comparing shaders".into(), "Keep the table paused".into()]);
            }
            "fullscreen" if self.model.fullscreen.is_some() => return json!(["fullscreen"]),
            "monitor" => {
                self.model.monitor = self.model.monitor.next();
                self.model.settings["monitorMode"] = json!(self.model.monitor);
                return json!(["settings", self.model.settings]);
            }
            "quit" => {
                self.show(Loading);
                self.model.progress = "Saving machine state".into();
                return json!(["quit"]);
            }
            "update" => return json!(["update"]),
            _ => {}
        }
        Value::Null
    }
}
