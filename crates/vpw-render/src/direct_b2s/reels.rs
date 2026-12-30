use super::xml::{Document, Fields};
use image::{RgbaImage, imageops};
use vpw_table::backglass::Signals;

pub(super) struct Reel {
    pub x: u32,
    pub y: u32,
    pub faces: Vec<RgbaImage>,
    pub source: Source,
    pub last: Option<(usize, u32)>,
}

pub(super) enum Source {
    Score {
        digit: u16,
        display: u16,
        player: u16,
        places: u32,
    },
    Credits,
    Ball,
}

impl Reel {
    pub fn read(&self, state: &Signals) -> (usize, u32) {
        let (value, motor, steps) = match self.source {
            Source::Ball => (state.value(32).max(0) as u32, None, 1),
            Source::Credits => (state.value(29).max(0) as u32, Some(4), 10),
            Source::Score {
                digit,
                display,
                player,
                places,
            } => {
                let value = state
                    .displays
                    .get(&display)
                    .or_else(|| state.players.get(&player))
                    .copied()
                    .unwrap_or_default();
                let motor = (display == 1 || player == 1)
                    .then(|| 3usize.checked_sub(places as usize))
                    .flatten();
                let number = match state.digits.get(&digit) {
                    Some(vpw_table::backglass::Digit::Number(n)) => (*n).max(0) as u32,
                    _ => value / 10_u32.pow(places) % 10,
                };
                (number, motor, 20)
            }
        };
        let position = match (state.reel_steps, motor) {
            (Some(positions), Some(index)) => u32::from(positions[index]),
            _ => value * steps,
        };
        let height = self.faces[0].height();
        (
            (position / steps) as usize % self.faces.len(),
            (position % steps) * height / steps,
        )
    }

    pub fn paint(&self, surface: &mut RgbaImage, (digit, offset): (usize, u32)) {
        let current = &self.faces[digit];
        let next = &self.faces[(digit + 1) % self.faces.len()];
        let (w, h) = current.dimensions();
        for y in 0..h {
            let row = y + offset;
            let face = if row < h { current } else { next };
            let start = ((self.y + y) * surface.width() + self.x) as usize * 4;
            let src = ((row % h) * w) as usize * 4;
            let len = w as usize * 4;
            surface.as_mut()[start..start + len].copy_from_slice(&face.as_raw()[src..src + len]);
        }
    }
}

// Visual Pinball B2SRenderer::RenderScores uses half of Spacing as the gap.
pub(super) fn group(
    doc: &Document,
    fields: &Fields,
    first: u16,
    scale: f32,
    target: (u32, u32),
    room: &mut u64,
) -> Vec<Reel> {
    let count = fields.number("Digits");
    let gap = f32::from(fields.number("Spacing")) * 0.5;
    if !(1..=9).contains(&count) {
        return vec![];
    }
    let width = (f32::from(fields.number("Width")) - f32::from(count - 1) * gap) / f32::from(count);
    let w = (width * scale).round() as u32;
    let h = (f32::from(fields.number("Height")) * scale).round() as u32;
    let y = (f32::from(fields.number("LocY")) * scale).round() as u32;
    if w == 0
        || h == 0
        || w > target.0
        || y.saturating_add(h) > target.1
        || u64::from(w) * u64::from(h) > 65536
    {
        return vec![];
    }
    let kind = fields.get("ReelType");
    let Some((prefix, suffix)) = kind.rsplit_once('_') else {
        return vec![];
    };
    let credits = fields.number("B2SScoreType") == 2 || fields.number("B2SStartDigit") == 29;
    let digits = if suffix == "00" { 2 } else { 1 };
    let mut reels = vec![];
    for i in 0..count {
        let x = ((f32::from(fields.number("LocX")) + f32::from(i) * (width + gap)) * scale).round()
            as u32;
        if x.saturating_add(w) > target.0 {
            continue;
        }
        let mut faces = vec![];
        for n in 0..if credits && digits == 2 { 20 } else { 10 } {
            let name = format!("{prefix}_{n:0digits$}");
            let Some(image) = doc.images.get(&name) else {
                break;
            };
            let Some(left) = room.checked_sub(u64::from(w) * u64::from(h)) else {
                return reels;
            };
            *room = left;
            faces.push(imageops::resize(
                image,
                w,
                h,
                imageops::FilterType::Triangle,
            ));
        }
        if faces.len() < 10 {
            continue;
        }
        let source = if credits {
            Source::Credits
        } else {
            Source::Score {
                digit: first + i,
                display: fields.number("ID"),
                player: fields.number("B2SPlayerNo"),
                places: u32::from(count - 1 - i),
            }
        };
        reels.push(Reel {
            x,
            y,
            faces,
            source,
            last: None,
        });
    }
    reels
}
