//! A live table uses millisecond physics ticks independently of display refresh.
use std::{
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
};
use vpw_game::{Game, LibraryDir, Resources, controller::RomSource};
use vpw_playback::{draw_display, segment_raster, sync, touch_switches::TouchSwitches};
use vpw_render::{TableRenderer, direct_b2s::Backglass};
use vpw_table::{EmbeddedRom, ParsedTable, Scene};

struct BundledRom(EmbeddedRom, Option<PathBuf>);
impl RomSource for BundledRom {
    fn read(&self, set: &str) -> Option<Vec<u8>> {
        self.0.read(set)
    }
    fn cmos(&self, set: &str) -> Option<Vec<u8>> {
        if !self.0.set.eq_ignore_ascii_case(set) {
            return None;
        }
        fs::read(self.1.as_ref()?.join("nvram")).ok()
    }
}

pub struct Session {
    pub game: Game,
    pub touch: TouchSwitches,
    glass: Option<Backglass>,
    segments: Vec<u16>,
    save_dir: Option<PathBuf>,
}

/// CPU data that can be prepared away from the thread owning the VBScript VM.
pub(crate) struct PreparedTable {
    vpx: vpin::vpx::VPX,
    scene: Scene,
    rom: Option<EmbeddedRom>,
    glass: Option<Backglass>,
    save_dir: Option<PathBuf>,
}

impl PreparedTable {
    pub fn read(path: &Path, root: Option<&Path>) -> Result<Self, String> {
        let save_dir = if let Some(root) = root {
            let key = crate::library::table_hash(path).map_err(|e| e.to_string())?;
            let directory = root.join("state").join(key);
            fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
            Some(directory)
        } else {
            None
        };
        let mut table = ParsedTable::from_path(path).map_err(|e| e.to_string())?;
        let rom = table.embedded_rom.take();
        let (vpx, mut scene, _) = table.into_player_scene();
        let bytes = crate::library::backglass(path).map_err(|e| e.to_string())?;
        let glass = Backglass::bind(&mut scene, bytes.as_deref(), false);
        Ok(Self {
            vpx,
            scene,
            rom,
            glass,
            save_dir,
        })
    }
}

impl Session {
    pub fn load(path: &Path, scripts: &Path) -> Result<(Self, Scene), String> {
        Self::open(PreparedTable::read(path, None)?, scripts)
    }

    pub(crate) fn open(prepared: PreparedTable, scripts: &Path) -> Result<(Self, Scene), String> {
        let PreparedTable {
            vpx,
            mut scene,
            rom,
            glass,
            save_dir,
        } = prepared;
        let mut resources = Resources::new(Rc::new(LibraryDir(scripts.to_owned())));
        let expects_rom = rom.is_some();
        if let Some(rom) = rom {
            resources = resources.with_roms(Rc::new(BundledRom(rom, save_dir.clone())));
        }
        resources.backglass = glass.as_ref().map(|glass| glass.layout.clone());
        let mut game = Game::load(&vpx, &mut scene, resources).map_err(|e| e.to_string())?;
        let scripted = vpw_table::rom::script_serves_balls(&vpx.gamedata.code.string);
        drop(vpx);
        if let Some(dir) = &save_dir
            && let Ok(bytes) = fs::read(dir.join("values.json"))
            && let Ok(pairs) = serde_json::from_slice::<Vec<String>>(&bytes)
        {
            game.restore_table_values(&pairs);
        }
        let init = game.start();
        if expects_rom && !game.machine().is_running() {
            return Err(init.err().map_or_else(
                || "The embedded ROM did not start".into(),
                |e| e.to_string(),
            ));
        }
        game.apply_material_changes(&mut scene);
        game.apply_visibility_changes(&mut scene);
        if !game.machine().is_running() && !scripted && game.engine.borrow().balls.is_empty() {
            game.new_ball();
        }
        let mechanical = game
            .backglass_signals()
            .is_some_and(|s| s.reel_steps.is_some());
        let glass = glass.or_else(|| Backglass::bind(&mut scene, None, mechanical));
        Ok((
            Self {
                game,
                touch: Default::default(),
                glass,
                segments: vec![],
                save_dir,
            },
            scene,
        ))
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(dir) = &self.save_dir else {
            return Ok(());
        };
        let nvram = self.game.machine().cmos();
        if !nvram.is_empty() {
            fs::write(dir.join("nvram.tmp"), nvram)?;
            fs::rename(dir.join("nvram.tmp"), dir.join("nvram"))?;
        }
        fs::write(
            dir.join("values.tmp"),
            serde_json::to_vec(&self.game.table_values())?,
        )?;
        fs::rename(dir.join("values.tmp"), dir.join("values.json"))
    }

    pub fn integrated_score(&self) -> bool {
        self.glass.as_ref().is_some_and(|g| g.has_score())
    }

    pub fn advance(&mut self, ticks: usize, audio: &mut [f32]) {
        let game = &mut self.game;
        for _ in 0..ticks {
            game.step();
            self.touch.tick(game);
        }
        game.game_sync();
        game.controls.check_tilt(&mut game.engine.borrow_mut());
        let powered = game.machine().flippers_enabled();
        game.controls
            .set_flippers_powered(&mut game.engine.borrow_mut(), powered);
        game.new_frame();
        game.render_audio(audio);
    }

    pub fn paint(&mut self, renderer: &mut TableRenderer, ticks: usize, refresh_score: bool) {
        sync(&mut self.game, renderer, ticks as f32);
        if let Some(glass) = &mut self.glass
            && glass.update(
                &self.game.backglass_signals().unwrap_or_default(),
                self.game.pin_display().now_ms(),
            )
        {
            renderer.update_backglass(glass);
        }
        draw_display(&self.game, renderer, &mut self.segments);
        if !refresh_score {
            return;
        }
        let machine = self.game.machine();
        let (dots, width, height) = machine.dmd();
        let raster = if !dots.is_empty() {
            vpw_render::dot_matrix::draw(&dots, width, height, (512, 128))
        } else {
            let segments = machine.segments();
            if segments.is_empty() {
                return;
            }
            segment_raster(&segments, (512, 128))
        };
        renderer.ui_image("@score", 512, 128, &raster.rgba);
    }
}
