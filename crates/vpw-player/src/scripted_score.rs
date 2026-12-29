//! Route an off-table JP flasher DMD to the same surfaces as a ROM display.
//! Keep ShowDT and the table's VBScript character and animation logic intact.
use std::{collections::HashSet, rc::Rc};
use vpw_game::{Game, items::Item};
use vpw_render::{
    TableRenderer,
    sprite_display::{CHARACTERS, SpriteDisplay},
};
use vpw_table::geometry::Scene;

pub struct ScriptedScore {
    items: Vec<Rc<Item>>,
    names: Vec<Rc<str>>,
    pub display: SpriteDisplay,
    sent: Option<(u64, u32, u32)>,
}

pub fn generated_window(scene: &Scene) -> Option<[f32; 4]> {
    use vpw_table::{backbox, backdrop, backglass};
    let art = scene.image(backglass::BACKGLASS_IMAGE)?;
    // Authored artwork uses its own apertures. Only the generated 5:4 glass
    // has the same inset as Backbox::display_mesh.
    if !scene.built_head
        || !scene.head_windows.is_empty()
        || (art.width, art.height) != backglass::BACKGLASS_PIXELS
    {
        return None;
    }
    Some(backdrop::contain(
        backbox::DISPLAY_AREA,
        art.width as f32 / art.height as f32,
        4.,
    ))
}

impl ScriptedScore {
    pub fn bind(table: &Game, scene: &mut Scene) -> Option<Self> {
        if table.machine().is_running() || table.pin_display().screen(1).is_some() {
            return None;
        }
        let digits = table.script().get_global("Digits")?.to_array().ok()?;
        let digits = digits.try_borrow().ok()?;
        if digits.bounds != [CHARACTERS as i32] || !table.script().get_global("Chars")?.is_array() {
            return None;
        }
        let mut items = Vec::with_capacity(CHARACTERS + 1);
        let mut names = HashSet::new();
        for value in &digits.items {
            let obj = value.to_object().ok()?;
            if obj.type_name() != "Flasher" {
                return None;
            }
            let name = obj.get("Name", &[]).ok()?.to_str().ok()?;
            let item = table.items().get(&name)?;
            let state = item.flasher_state();
            if !state.visible
                || (scene.playfield.min.x..=scene.playfield.max.x).contains(&state.x)
                || !names.insert(name.to_ascii_lowercase())
            {
                return None;
            }
            items.push(item);
        }
        // Table artwork uses a shared namespace for glyphs and splash pictures.
        let blank = scene
            .flashers
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(&items[0].name))?;
        let (prefix, _) = blank.state.image_a.split_once('_')?;
        let prefix = format!("{}_", prefix.to_ascii_lowercase());
        let background = items[CHARACTERS].flasher_state();
        let art = scene.images.iter().filter(|i| {
            i.name
                .get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(&prefix))
        });
        if art.clone().count() < 10 {
            return None;
        }
        let display = SpriteDisplay::new(art);
        // Leave the objects alive for ImageA writes, but omit their world draws.
        scene.flashers.retain(|f| {
            let grid = f.name.eq_ignore_ascii_case("digitgrid")
                && (f.state.x - background.x).abs() < 1.
                && (f.state.y - background.y).abs() < 1.;
            !grid && !names.contains(&f.name.to_ascii_lowercase())
        });
        Some(Self {
            items,
            names: Vec::new(),
            display,
            sent: None,
        })
    }

    pub fn update(&mut self, renderer: &mut TableRenderer) {
        self.names.clear();
        self.names
            .extend(self.items.iter().map(|item| item.flasher_image()));
        if self.display.update(&self.names) {
            renderer.set_display(&self.display.frame);
            renderer.set_score_window(0, &self.display.frame);
            if let Some(window) = renderer.head_windows().first() {
                let (width, height) = window.size;
                renderer.set_head_window(0, &self.display.resized(width, height));
            }
        }
    }

    pub fn pixels(&mut self, width: u32, height: u32, refresh: bool) -> Vec<u8> {
        let key = (self.display.revision, width, height);
        if (!refresh && self.sent == Some(key))
            || width == 0
            || height == 0
            || width > 4096
            || height > 4096
        {
            return Vec::new();
        }
        self.sent = Some(key);
        if (width, height) == vpw_table::backbox::DISPLAY_PIXELS {
            self.display.frame.rgba.clone()
        } else {
            self.display.resized(width, height).rgba
        }
    }
}
