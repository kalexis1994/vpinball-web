//! Shared Rust UI and game loop. Only system services cross the JNI boundary.
mod loading;
pub(crate) mod resolution;
#[cfg(all(test, windows))]
mod tests;
use crate::{library::Library, session::Session};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Error},
    path::PathBuf,
};
use vpw_math::Vec2;
use vpw_physics::FixedStep;
use vpw_render::{TableRenderer, camera::View};
use vpw_ui::{
    graphics::Graphics,
    interface::{Runtime, Screen},
};

pub const SAMPLES_PER_MS: usize = 96;
pub const MAX_TICKS: usize = 50;

pub struct Application {
    pub renderer: TableRenderer,
    ui: Runtime,
    library: Library,
    root: PathBuf,
    session: Option<Session>,
    pending: Option<Value>,
    loading: Option<loading::Loading>,
    export: Option<String>,
    last_ms: Option<u64>,
    clock: FixedStep,
    resolution: resolution::Resolution,
    stats_ms: u64,
    ticks: usize,
    submit_ms: f64,
    monitoring_gpu: bool,
    bar_environment: bool,
}

impl Application {
    pub fn new(
        renderer: TableRenderer,
        root: PathBuf,
        width: f32,
        height: f32,
    ) -> io::Result<Self> {
        let library = Library::new(root.clone())?;
        let settings = fs::read(root.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| {
                json!({"volume":0.7,"volumeMachine":1.,"volumeTable":1.,"camera":"perspective",
                "scoreDock":"top","scoreSide":"left","graphics":Graphics::MEDIUM})
            });
        let mut ui = Runtime::default();
        ui.state.model.occlusion_unavailable = !renderer.supports_ambient_occlusion();
        ui.dispatch(
            "init",
            json!({"width":width,"height":height,"settings":settings,"touch":true}),
        )
        .map_err(Error::other)?;
        let mut app = Self {
            renderer,
            ui,
            root,
            library,
            session: None,
            pending: None,
            loading: None,
            export: None,
            last_ms: None,
            clock: FixedStep::default(),
            resolution: resolution::Resolution::default(),
            stats_ms: 0,
            ticks: 0,
            submit_ms: 0.,
            monitoring_gpu: false,
            bar_environment: false,
        };
        app.settings();
        app.refresh()?;
        Ok(app)
    }

    fn refresh(&mut self) -> io::Result<()> {
        let catalog = self.library.catalog(|key, bytes| {
            self.renderer.ui_thumbnail(key, bytes);
        })?;
        self.ui.dispatch("catalog", catalog).map_err(Error::other)?;
        Ok(())
    }

    fn settings(&mut self) {
        let settings = &self.ui.state.model.settings;
        let monitor = self.ui.state.model.monitor == vpw_ui::telemetry::MonitorMode::Full;
        if monitor != self.monitoring_gpu {
            self.renderer.set_performance_monitor(monitor);
            self.monitoring_gpu = monitor;
        }
        let bar = settings["environment"] == "bar";
        if bar != self.bar_environment {
            self.renderer.set_environment(
                bar.then_some(include_bytes!("../../../web/public/env/bar.hdr").as_slice()),
            );
            self.bar_environment = bar;
        }
        self.renderer.set_view(match settings["camera"].as_str() {
            Some("overhead") => View::Overhead,
            Some("front") => View::Front,
            _ => View::Perspective,
        });
        let graphics = Graphics::read(settings);
        if graphics != self.renderer.graphics()
            || self.renderer.flat_enabled() != (settings["flat"] == true)
        {
            self.resolution = resolution::Resolution::default();
        }
        self.renderer.set_graphics(graphics);
        self.resolution
            .apply(&mut self.renderer, self.ui.state.size.x);
        self.renderer.set_flat(settings["flat"] == true);
        if let Some(session) = &mut self.session {
            let volume = |key: &str| settings[key].as_f64().unwrap_or(1.) as f32;
            session.game.set_volume(volume("volume"));
            session.game.set_machine_volume(volume("volumeMachine"));
            session.game.set_table_volume(volume("volumeTable"));
        }
    }

    pub fn resize(&mut self, width: f32, height: f32) -> io::Result<()> {
        self.ui
            .dispatch("resize", json!({"width":width,"height":height}))
            .map_err(Error::other)?;
        self.last_ms = None;
        self.resolution.apply(&mut self.renderer, width);
        Ok(())
    }

    pub fn report(&mut self, message: String) {
        self.pending = None;
        self.loading = None;
        self.session = None;
        self.renderer.unload();
        let _ = self.ui.dispatch("error", json!(message));
    }

    pub fn event(&mut self, kind: &str, data: Value) -> io::Result<Value> {
        let held = self.ui.state.model.held.clone();
        let page = match kind {
            "pointer" => {
                let point = Vec2::new(
                    data[2].as_f64().unwrap_or_default() as f32,
                    data[3].as_f64().unwrap_or_default() as f32,
                );
                let response = self
                    .ui
                    .pointer(
                        data[0].as_str().unwrap_or_default(),
                        data[1].as_i64().unwrap_or_default() as i32,
                        point,
                    )
                    .map_err(Error::other)?;
                if let (Some(action), Some(session)) = (response.cabinet, &mut self.session) {
                    session.touch.apply(&mut session.game, action);
                }
                response.page
            }
            "incoming" => {
                let review = self
                    .library
                    .review(data.as_str().unwrap_or_default())
                    .inspect_err(|_| {
                        let _ = fs::remove_file(self.root.join("incoming.tmp"));
                    })?;
                self.ui.dispatch("review", review)
            }
            .map_err(Error::other)?,
            "back" if self.ui.state.screen == Screen::Home => return Ok(json!(["exit"])),
            "suspend" => {
                self.last_ms = None;
                if let Some(session) = &self.session {
                    session.save()?;
                }
                self.ui
                    .dispatch(
                        if self.ui.state.screen == Screen::Game {
                            "togglePause"
                        } else {
                            "blur"
                        },
                        Value::Null,
                    )
                    .map_err(Error::other)?
            }
            _ => self.ui.dispatch(kind, data).map_err(Error::other)?,
        };
        if self.ui.state.screen != Screen::Game
            && let Some(session) = &mut self.session
        {
            for key in held {
                session.game.key(&key, false);
            }
            session.touch.cancel(&mut session.game);
            self.last_ms = None;
        }
        if self.ui.state.model.benchmark_requested {
            self.ui.state.model.benchmark_requested = false;
            self.ui.state.model.benchmark = Some([
                "Shader benchmark".into(),
                "Unavailable in this preview".into(),
            ]);
            self.ui
                .dispatch("blur", Value::Null)
                .map_err(Error::other)?;
        }
        if page.is_empty() {
            return Ok(Value::Null);
        }
        let mut response: Value = serde_json::from_str(&page)?;
        let effect = response["effect"].take();
        let name = effect[1].as_str().unwrap_or_default();
        match effect[0].as_str().unwrap_or_default() {
            "launch" | "apply" => self.pending = Some(effect),
            "cancel" => self.library.finish(false)?,
            "drop-table" => {
                fs::remove_file(self.library.path(name)?)?;
                self.refresh()?;
            }
            "prepare-bundle" => {
                self.ui
                    .dispatch("bundle", self.library.export_plan(name)?)
                    .map_err(Error::other)?;
                self.export = Some(name.into());
            }
            "save-bundle" => return Ok(json!(["save", self.export])),
            "close-bundle" => self.export = None,
            "quit" => {
                if let Some(session) = &self.session {
                    session.save()?;
                }
                self.session = None;
                self.renderer.unload();
                self.ui
                    .dispatch("quit", Value::Null)
                    .map_err(Error::other)?;
            }
            "settings" => {
                self.settings();
                fs::write(
                    self.root.join("settings.json"),
                    serde_json::to_vec(&self.ui.state.model.settings)?,
                )?;
            }
            "pickFiles" | "openLink" | "editText" => return Ok(effect),
            _ => {}
        }
        Ok(Value::Null)
    }

    fn load(&mut self, effect: Value) -> io::Result<()> {
        if effect[0] == "apply" {
            self.library.finish(true)?;
            self.refresh()?;
            self.ui
                .dispatch("stored", json!([]))
                .map_err(Error::other)?;
        } else {
            let path = self.library.path(effect[1].as_str().unwrap_or_default())?;
            self.begin_loading(path)?;
        }
        Ok(())
    }

    /// The fixed-step clock never catches up time spent suspended or loading.
    pub fn frame(&mut self, now: u64, audio: &mut [f32]) -> io::Result<usize> {
        self.poll_loading()?;
        let screen = self.ui.state.screen;
        let mut samples = 0;
        if screen == Screen::Game
            && let Some(session) = &mut self.session
        {
            let ticks = match self.last_ms.replace(now) {
                Some(previous) => {
                    // One tick per millisecond. Converting 9 ms to seconds and
                    // back can leave a negative remainder on 120 Hz displays.
                    let elapsed = u32::try_from(now.saturating_sub(previous)).unwrap_or(u32::MAX);
                    self.clock.advance_ticks_bounded(elapsed, MAX_TICKS as u32) as usize
                }
                None => {
                    // Discard outstanding catch-up work on pause, resize or table change.
                    self.clock = FixedStep::default();
                    self.resolution.interrupt();
                    self.ticks = 0;
                    self.stats_ms = now;
                    0
                }
            };
            samples = ticks * SAMPLES_PER_MS;
            let start = std::time::Instant::now();
            session.advance(ticks, &mut audio[..samples]);
            let step_ms = start.elapsed().as_secs_f64() * 1000.;
            let elapsed = now.saturating_sub(self.stats_ms);
            let refresh = elapsed >= 100 || ticks == 0;
            session.paint(&mut self.renderer, ticks, refresh);
            self.ticks += ticks;
            if refresh {
                let sync_ms = start.elapsed().as_secs_f64() * 1000. - step_ms;
                let gpu = self.renderer.gpu_times();
                let (width, height) = self.renderer.scene_size();
                let engine = session.game.engine.borrow();
                let stats = json!({
                    "backend":"Vulkan",
                    "qualityTier":self.resolution.tier,
                    "romRunning":session.game.machine().is_running(),
                    "tilt":engine.is_tilted(), "balls":engine.balls.len(),
                    "tps":self.ticks as f64*1000./elapsed.max(1) as f64,
                    "stepMs":step_ms,"syncMs":sync_ms,"renderMs":self.submit_ms,
                    "gpuMs":gpu.map(|g|g.total_ms),"gpuSceneMs":gpu.map(|g|g.scene_ms),
                    "gpuPostMs":gpu.map(|g|g.post_ms),"gpuReflectionMs":gpu.map(|g|g.reflection_ms),
                    "sceneWidth":width,"sceneHeight":height,"msaa":self.renderer.samples(),
                    "backbox":self.renderer.backbox_screen_rect().is_some(),
                    "backboxRect":self.renderer.backbox_screen_rect(),
                    "playfield":self.renderer.playfield_screen_rect()
                });
                self.ui.dispatch("stats", stats).map_err(Error::other)?;
                self.ticks = 0;
                self.stats_ms = now;
            }
        } else if !self.ui.needs_frame(now as f64) {
            return Ok(0);
        }
        let rebuild = self.ui.rebuild;
        if let Some(frame) = self.ui.frame_at(now as f64) {
            let start = std::time::Instant::now();
            let presented = match screen {
                Screen::Game => self.renderer.render_frame(Some(frame)),
                Screen::Pause => self.renderer.present_ui(frame, rebuild),
                _ => self.renderer.present_screen(frame),
            }
            .map_err(|e| Error::other(format!("{e:?}")))?;
            if presented {
                if screen == Screen::Game {
                    self.submit_ms = start.elapsed().as_secs_f64() * 1000.;
                    self.ui.state.model.frame_history.present(now as f64);
                    if !self.renderer.flat_enabled()
                        && self.resolution.present(now, self.renderer.graphics())
                    {
                        self.resolution
                            .apply(&mut self.renderer, self.ui.state.size.x);
                    }
                }
                self.ui.dirty = false;
                self.ui.rebuild = false;
                if let Some(effect) = self.pending.take() {
                    self.load(effect)?;
                }
            }
        }
        Ok(samples)
    }
}
