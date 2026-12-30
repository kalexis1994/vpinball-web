//! FlexDMD dispatch and software display. Only mounted actors advance on the
//! simulation clock, so pausing the game also freezes display animations.
mod actions;
mod actor;
#[cfg(test)]
mod compatibility_tests;
mod font;
mod media;
mod resources;
mod script_environment;
#[cfg(test)]
mod tests;
mod ultra;
mod video;

use actor::{Actor, Kind};
use font::Font;
use image::{Rgba, RgbaImage};
use media::Media;
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use vpw_vbscript::{Error, Object, Result, Value};

fn arg(args: &[Value], index: usize) -> Result<&Value> {
    args.get(index).ok_or_else(Error::invalid_call)
}
fn number(args: &[Value], index: usize) -> Result<i32> {
    Ok(arg(args, index)?
        .to_number()?
        .round()
        .clamp(-65536., 65536.) as i32)
}
fn object<T: Any>(args: &[Value], index: usize) -> Result<Rc<T>> {
    let value: Rc<dyn Any> = arg(args, index)?.to_object()?;
    value.downcast().map_err(|_| Error::type_mismatch())
}
fn label_text(value: &Value) -> Result<String> {
    Ok(value
        .to_str()?
        .chars()
        .take(4096)
        .collect::<String>()
        .replace("\r\n", "\n"))
}
fn rgb(value: i32) -> Rgba<u8> {
    Rgba([value as u8, (value >> 8) as u8, (value >> 16) as u8, 255])
}

type FontKey = (String, i32, i32, i32);

pub struct FlexDmd {
    this: std::rc::Weak<Self>,
    ultra: RefCell<ultra::Queue>,
    streams: RefCell<video::Streams>,
    stage: Rc<Actor>,
    media: RefCell<Media>,
    fonts: RefCell<HashMap<FontKey, Rc<Font>>>,
    running: Cell<bool>,
    shown: Cell<bool>,
    clear: Cell<bool>,
    color: Cell<i32>,
    preferences: RefCell<HashMap<String, Rc<str>>>,
    mode: Cell<i32>,
    width: Cell<u32>,
    height: Cell<u32>,
    locks: Cell<u32>,
    surface: RefCell<RgbaImage>,
    missing_fonts: Cell<u32>,
}
impl FlexDmd {
    pub fn project_key(&self) -> Option<String> {
        let media = self.media.borrow();
        let folder = media
            .folder
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()?
            .to_ascii_lowercase();
        folder
            .strip_suffix(".ultradmd")
            .or_else(|| folder.strip_suffix(".flexdmd"))
            .map(str::to_owned)
    }
    pub fn new() -> Rc<Self> {
        let stage = Actor::new("Stage".into(), Kind::Group);
        stage.set_size(128, 32);
        Rc::new_cyclic(|this| Self {
            this: this.clone(),
            ultra: Default::default(),
            streams: Default::default(),
            stage,
            media: Default::default(),
            fonts: Default::default(),
            running: Cell::new(false),
            shown: Cell::new(true),
            clear: Cell::new(true),
            color: Cell::new(0x0058ff),
            preferences: Default::default(),
            mode: Cell::new(1),
            width: Cell::new(128),
            height: Cell::new(32),
            locks: Cell::new(0),
            surface: Default::default(),
            missing_fonts: Cell::new(0),
        })
    }
}
impl FlexDmd {
    pub fn load_media(&self, blob: Vec<u8>) -> bool {
        let Some(media) = Media::parse(blob) else {
            return false;
        };
        self.media.replace(media);
        self.fonts.borrow_mut().clear();
        true
    }
    pub fn running(&self) -> bool {
        self.running.get()
    }
    pub fn stats(&self) -> serde_json::Value {
        let mut labels = Vec::new();
        self.stage.visible_text(&mut labels);
        let queue = self.ultra.borrow();
        let scene = queue.describe(&mut labels).or_else(|| self.stage.scene());
        serde_json::json!({
            "running": self.running(), "scene": scene, "labels": labels,
            "videoFrames": self.streams.borrow().frames,
            "clips": self.media.borrow().loaded, "fonts": self.fonts.borrow().len(),
            "missingFonts": self.missing_fonts.get()
        })
    }
    pub fn render(&self, now: u64) -> Option<RgbaImage> {
        if !self.running() || self.locks.get() != 0 {
            return None;
        }
        let mut canvas = self.surface.borrow_mut();
        let (w, h) = (self.width.get(), self.height.get());
        if canvas.dimensions() != (w, h) {
            *canvas = RgbaImage::new(w, h)
        }
        if self.clear.get() {
            for pixel in canvas.pixels_mut() {
                *pixel = rgb(0)
            }
        }
        self.streams.borrow_mut().begin_frame();
        self.stage.draw(&mut canvas, now, [0, 0], true);
        self.ultra.borrow_mut().draw(&mut canvas, now);
        let mut output = canvas.clone();
        let color = rgb(self.color.get());
        let mode = self.mode.get();
        if mode == 0 || mode == 1 {
            let shift = if mode == 0 { 6 } else { 4 };
            for p in output.pixels_mut() {
                let lum = (2126 * u32::from(p[0]) + 7152 * u32::from(p[1]) + 722 * u32::from(p[2]))
                    / 10000;
                let level = lum >> shift;
                for i in 0..3 {
                    p[i] = (level * u32::from(color[i]) / (255 >> shift)) as u8
                }
                p[3] = 255;
            }
        }
        Some(output)
    }
    fn font(&self, args: &[Value]) -> Result<Value> {
        let key = (
            arg(args, 0)?.to_str()?.to_string(),
            arg(args, 1)?.to_number()? as i32,
            arg(args, 2)?.to_number()? as i32,
            number(args, 3)?,
        );
        Ok(self
            .resolve_font(key)
            .map_or(Value::Nothing, |font| Value::Object(font)))
    }
    fn resolve_font(&self, key: FontKey) -> Option<Rc<Font>> {
        let mut fonts = self.fonts.borrow_mut();
        if let Some(font) = fonts.get(&key) {
            return Some(font.clone());
        }
        let Some(font) = Font::load(&mut self.media.borrow_mut(), &key.0, key.1, key.2, key.3)
        else {
            log::warn!("Missing FlexDMD font {}", key.0);
            self.missing_fonts.set(self.missing_fonts.get() + 1);
            return None;
        };
        let font = Rc::new(font);
        if fonts.len() < 256 {
            fonts.insert(key, font.clone());
        }
        Some(font)
    }
}
impl Object for FlexDmd {
    fn type_name(&self) -> &'static str {
        "FlexDMD"
    }
    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        let key = name.to_ascii_lowercase();
        let kind = match key.as_str() {
            "newultradmd" => return self.ultra_object(),
            "stage" => return Ok(Value::Object(self.stage.clone())),
            "run" => return Ok(Value::Bool(self.running())),
            "show" => return Ok(Value::Bool(self.shown.get())),
            "width" => return Ok(Value::Long(self.width.get() as i32)),
            "height" => return Ok(Value::Long(self.height.get() as i32)),
            "color" => return Ok(Value::Long(self.color.get())),
            "rendermode" => return Ok(Value::Long(self.mode.get())),
            "lockrenderthread" => {
                self.locks.set(self.locks.get().saturating_add(1));
                return Ok(Value::Empty);
            }
            "unlockrenderthread" => {
                self.locks.set(self.locks.get().saturating_sub(1));
                return Ok(Value::Empty);
            }
            "newfont" => return self.font(args),
            "newgroup" => Kind::Group,
            "newframe" => Kind::Frame,
            "newlabel" => Kind::Label(object(args, 1)?, label_text(arg(args, 2)?)?),
            "newvideo" => {
                let Some(playback) = video::Playback::open(self, &arg(args, 1)?.to_str()?, 30)
                else {
                    return Ok(Value::Nothing);
                };
                Kind::Video(playback)
            }
            "newimage" => {
                let path = arg(args, 1)?.to_str()?;
                let Some(clip) = self.media.borrow_mut().clip(&path) else {
                    return Ok(Value::Nothing);
                };
                Kind::Picture(clip)
            }
            _ => return Err(Error::no_such_member(name)),
        };
        Ok(Value::Object(Actor::new(
            arg(args, 0)?.to_str()?.to_string(),
            kind,
        )))
    }
    fn set(&self, name: &str, _: &[Value], value: Value, _: bool) -> Result<()> {
        match name.to_ascii_lowercase().as_str() {
            "projectfolder" => {
                let path = value.to_str()?;
                self.media.borrow_mut().folder = path.to_string();
                self.fonts.borrow_mut().clear()
            }
            "gamename" | "tablefile" => (), // Only needed by the desktop output device and VPX asset resolver.
            "run" => self.running.set(value.to_bool()?),
            "clear" => self.clear.set(value.to_bool()?),
            "show" => self.shown.set(value.to_bool()?),
            "color" => self.color.set(value.to_number()? as i32),
            "rendermode" => self.mode.set(value.to_number()? as i32),
            "width" | "height" => {
                let size = value.to_number()? as u32;
                if name.eq_ignore_ascii_case("width") {
                    self.width.set(size.clamp(1, 1024));
                } else {
                    self.height.set(size.clamp(1, 512));
                }
                self.stage.set_size(self.width.get(), self.height.get());
            }
            _ => return Err(Error::no_such_member(name)),
        }
        Ok(())
    }
}
