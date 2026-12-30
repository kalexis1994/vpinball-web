//! The host only decodes compressed video. Rust owns timing, looping,
//! placement, and which actor may receive each decoded frame.
use super::{
    Error, FlexDmd, Result, Value, arg,
    media::{Clip, Media},
};
use image::{Pixel, RgbaImage};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::{Rc, Weak},
};

pub fn is_video(path: &str) -> bool {
    matches!(
        path.rsplit('.').next(),
        Some("mp4" | "m4v" | "webm" | "ogv" | "mov")
    )
}

struct Stream {
    id: u32,
    bytes: Range<usize>,
    active: Cell<bool>,
    time: Cell<f64>,
    duration: Cell<u64>,
    frame: RefCell<Option<RgbaImage>>,
    looping: Cell<bool>,
    rate: Cell<f64>,
}

#[derive(Default)]
pub struct Streams {
    next: u32,
    actors: Vec<Weak<Stream>>,
    pub frames: u64,
}

impl Streams {
    pub fn begin_frame(&mut self) {
        self.actors.retain(|entry| {
            if let Some(actor) = entry.upgrade() {
                actor.active.set(false);
                true
            } else {
                false
            }
        });
    }
    fn active(&self) -> impl Iterator<Item = Rc<Stream>> + '_ {
        self.actors
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|v| v.active.get())
            .take(4)
    }
    fn open(&mut self, bytes: Range<usize>) -> Rc<Stream> {
        self.next = self.next.wrapping_add(1);
        let stream = Rc::new(Stream {
            id: self.next,
            bytes,
            active: Cell::new(false),
            time: Cell::new(0.),
            duration: Cell::new(0),
            frame: RefCell::new(None),
            looping: Cell::new(true),
            rate: Cell::new(1.),
        });
        self.actors.push(Rc::downgrade(&stream));
        stream
    }
}
impl FlexDmd {
    pub fn has_videos(&self) -> bool {
        self.media.borrow().has_videos
    }
    pub fn video_requests(&self) -> Vec<serde_json::Value> {
        if !self.running() {
            return Vec::new();
        }
        self.streams.borrow().active().map(|v|serde_json::json!({
            "id":v.id, "seconds":v.time.get()/1000., "loop":v.looping.get(), "rate":v.rate.get()
        })).collect()
    }
    pub fn video_bytes(&self, id: u32) -> Option<Vec<u8>> {
        let stream = self.streams.borrow().active().find(|s| s.id == id)?;
        Some(self.media.borrow().bytes(stream.bytes.clone())?.to_owned())
    }
    pub fn video_frame(&self, id: u32, w: u32, h: u32, duration: f64, rgba: Vec<u8>) -> bool {
        if !(1..=512).contains(&w)
            || !(1..=512).contains(&h)
            || rgba.len() != (w * h * 4) as usize
            || !duration.is_finite()
            || duration <= 0.
        {
            return false;
        }
        let mut streams = self.streams.borrow_mut();
        let Some(stream) = streams.active().find(|s| s.id == id) else {
            return false;
        };
        stream.duration.set((duration * 1000.).round() as u64);
        stream.frame.replace(RgbaImage::from_raw(w, h, rgba));
        streams.frames += 1;
        true
    }
}

enum Source {
    Clip(Rc<Clip>),
    Sequence(Vec<Rc<Clip>>, u64),
    Video(Rc<Stream>),
}
pub struct Playback {
    source: Source,
    pub looping: bool,
    pub stretch: i32,
    paused: bool,
    speed: f64,
    time: f64,
    last: Option<u64>,
}
impl Playback {
    pub fn open(display: &FlexDmd, path: &str, fps: u32) -> Option<Self> {
        let mut media = display.media.borrow_mut();
        let source = if path.contains('|') {
            let clips = Self::sequence(&mut media, path)?;
            Source::Sequence(clips, fps.clamp(1, 240) as u64)
        } else if path.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "wmv" | "asf" | "avi" | "mpg" | "mpeg"
            )
        }) {
            // Keep the script's original name when a WebM companion is provided.
            let range = media.range(&format!("{path}.webm"))?;
            Source::Video(display.streams.borrow_mut().open(range))
        } else if is_video(&path.to_ascii_lowercase()) {
            let range = media.range(path)?;
            Source::Video(display.streams.borrow_mut().open(range))
        } else {
            Source::Clip(media.clip(path)?)
        };
        Some(Self {
            source,
            looping: true,
            stretch: 0,
            paused: false,
            speed: 1.,
            time: 0.,
            last: None,
        })
    }
    fn sequence(media: &mut Media, path: &str) -> Option<Vec<Rc<Clip>>> {
        let mut clips = vec![];
        for name in path.split('|').map(str::trim).filter(|p| !p.is_empty()) {
            if clips.len() == 4096 {
                return None;
            }
            clips.push(media.clip(name)?);
        }
        (!clips.is_empty()).then_some(clips)
    }
    pub fn preferred(&self) -> [i32; 2] {
        let clip = match &self.source {
            Source::Clip(clip) => clip,
            Source::Sequence(frames, _) => &frames[0],
            Source::Video(_) => return [128, 32],
        };
        let (w, h) = clip.frame(0).dimensions();
        [w as i32, h as i32]
    }
    fn duration(&self) -> u64 {
        match &self.source {
            Source::Clip(clip) => clip.duration_ms(),
            Source::Sequence(frames, fps) => (frames.len() as u64 * 1000).div_ceil(*fps),
            Source::Video(stream) => stream.duration.get(),
        }
    }
    pub fn get(&mut self, key: &str, args: &[Value]) -> Result<Value> {
        Ok(match key {
            "loop" => Value::Bool(self.looping),
            "paused" => Value::Bool(self.paused),
            "playspeed" => Value::Double(self.speed),
            "length" => Value::Double(self.duration() as f64 / 1000.),
            "seek" => {
                self.time = arg(args, 0)?.to_number()?.max(0.) * 1000.;
                self.last = None;
                Value::Empty
            }
            _ => return Err(Error::no_such_member(key)),
        })
    }
    pub fn set(&mut self, key: &str, value: Value) -> Result<()> {
        match key {
            "loop" => self.looping = value.to_bool()?,
            "paused" => self.paused = value.to_bool()?,
            "playspeed" => self.speed = value.to_number()?.clamp(0., 16.),
            _ => return Err(Error::no_such_member(key)),
        }
        Ok(())
    }
    pub fn draw(&mut self, canvas: &mut RgbaImage, now: u64, bounds: [i32; 4], visible: bool) {
        let previous = self.last.replace(now).unwrap_or(now);
        if !visible {
            return;
        }
        if !self.paused {
            self.time += now.saturating_sub(previous) as f64 * self.speed
        }
        let length = self.duration();
        if length > 0 && self.time >= length as f64 {
            self.time = if self.looping {
                self.time % length as f64
            } else {
                (length - 1) as f64
            }
        }
        let time = self.time as u64;
        let mut paint = |frame: &RgbaImage| blit(canvas, frame, bounds, self.stretch);
        match &self.source {
            Source::Clip(clip) => paint(clip.frame(time)),
            Source::Sequence(frames, fps) => {
                paint(frames[((time * fps / 1000) as usize).min(frames.len() - 1)].frame(0))
            }
            Source::Video(stream) => {
                stream.active.set(true);
                stream.time.set(self.time);
                stream.looping.set(self.looping);
                let ended = !self.looping && length > 0 && time >= length - 1;
                stream
                    .rate
                    .set(if self.paused || ended { 0. } else { self.speed });
                if let Some(image) = stream.frame.borrow().as_ref() {
                    paint(image)
                }
            }
        }
    }
}

// Clip to the actor and screen before scaling, including negative scroll offsets.
pub fn blit(canvas: &mut RgbaImage, frame: &RgbaImage, [x, y, w, h]: [i32; 4], stretch: i32) {
    let (fw, fh) = (frame.width() as i64, frame.height() as i64);
    if w <= 0 || h <= 0 || fw == 0 || fh == 0 {
        return;
    }
    if i64::from(w) == fw && i64::from(h) == fh {
        image::imageops::overlay(canvas, frame, x.into(), y.into());
        return;
    }
    let height = if stretch == 0 {
        h as i64
    } else {
        (fh * w as i64 / fw).max(1)
    };
    let top = (h as i64 - height) * (stretch - 1).clamp(0, 2) as i64 / 2;
    for row in y.max(0)..(y + h).min(canvas.height() as i32) {
        let v = (row - y) as i64 - top;
        if !(0..height).contains(&v) {
            continue;
        }
        for col in x.max(0)..(x + w).min(canvas.width() as i32) {
            let u = (col - x) as i64 * fw / w as i64;
            canvas
                .get_pixel_mut(col as u32, row as u32)
                .blend(frame.get_pixel(u as u32, (v * fh / height) as u32));
        }
    }
}
