use super::{Font, Playback};
use crate::flex_dmd::rgb;
use image::RgbaImage;
use std::rc::Rc;

pub enum Position {
    Center,
    Row(i32),
    Corner(bool, i32),
    Marquee,
    Credits,
}
pub struct Line {
    pub text: String,
    pub font: Rc<Font>,
    pub position: Position,
}
impl Line {
    fn draw(&self, canvas: &mut RgbaImage, elapsed: u64) {
        let [width, height] = self.font.measure(&self.text);
        let (w, h) = (canvas.width() as i32, canvas.height() as i32);
        let (center, middle) = ((w - width) / 2, (h - height) / 2);
        let (x, y) = match self.position {
            Position::Center => (center, middle),
            Position::Row(y) => (center, y),
            Position::Corner(right, y) => (if right { w - width - 1 } else { 1 }, y),
            Position::Marquee => (
                w - ((elapsed.min(10_000_000) * 72 / 1000) as i32).min(w + width),
                middle,
            ),
            Position::Credits => {
                let duration = 3000 + 400 * self.text.lines().count() as u64;
                (
                    center,
                    h - ((h + height) as u64 * elapsed.min(duration) / duration) as i32,
                )
            }
        };
        self.font.draw(canvas, &self.text, [x, y, width, height]);
    }
}

#[derive(Default)]
pub struct Scene {
    pub id: String,
    pub background: Option<Playback>,
    pub lines: Vec<Line>,
    pub timing: [i32; 3],
    pub start: Option<u64>,
    pub elapsed: u64,
}

fn duration(animation: i32, w: u32, h: u32) -> u64 {
    match animation {
        0 | 1 | 4..=7 | 12 | 13 => 500,
        8..=11 => 500 * h as u64 / w as u64,
        _ => 0,
    }
}
impl Scene {
    pub fn finished(&self, now: u64, (w, h): (u32, u32)) -> bool {
        let [enter, pause, exit] = self.timing;
        pause >= 0
            && self.start.is_some_and(|start| {
                now.saturating_sub(start)
                    >= duration(enter, w, h) + pause as u64 + duration(exit, w, h)
            })
    }
    pub fn draw(&mut self, canvas: &mut RgbaImage, now: u64) {
        let (w, h) = canvas.dimensions();
        let time = now.saturating_sub(*self.start.get_or_insert(now));
        self.elapsed = time;
        for pixel in canvas.pixels_mut() {
            *pixel = rgb(0)
        }
        if let Some(background) = &mut self.background {
            background.draw(canvas, now, [0, 0, w as i32, h as i32], true);
        }
        for line in &self.lines {
            line.draw(canvas, time)
        }
        let [enter, pause, exit] = self.timing;
        let intro = duration(enter, w, h);
        if time < intro {
            transition(canvas, enter, time, intro);
        } else if pause >= 0 && time >= intro + pause as u64 {
            let outro = duration(exit, w, h);
            if outro > 0 {
                transition(canvas, exit, time - intro - pause as u64, outro)
            }
        }
    }
}

fn transition(canvas: &mut RgbaImage, animation: i32, time: u64, length: u64) {
    let (w, h) = (canvas.width() as i64, canvas.height() as i64);
    let progress = time.min(length);
    let ratio = if matches!(animation, 1 | 13) {
        length - progress
    } else {
        progress
    };
    if matches!(animation, 0 | 1 | 12 | 13) {
        for pixel in canvas.pixels_mut() {
            for c in &mut pixel.0[..3] {
                let source = if animation >= 12 { 255 } else { u64::from(*c) };
                *c = (source * ratio / length) as u8;
            }
        }
        return;
    }
    let dx = w * progress as i64 / length as i64;
    let dy = h * progress as i64 / length as i64;
    let (x, y) = match animation {
        4 => (-dx, 0),
        5 => (dx, 0),
        6 => (w - dx, 0),
        7 => (dx - w, 0),
        8 => (0, -dy),
        9 => (0, dy),
        10 => (0, h - dy),
        11 => (0, dy - h),
        _ => return,
    };
    let source = canvas.clone();
    for pixel in canvas.pixels_mut() {
        *pixel = rgb(0)
    }
    image::imageops::overlay(canvas, &source, x, y);
}
