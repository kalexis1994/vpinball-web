//! DirectB2S digits use one-based script addresses and zero-based ROM frames.
use super::xml::Fields;
use crate::segments::{self, Glyph, Row, Style};
use image::{GenericImage, RgbaImage, imageops};
use vpw_table::backglass::{Digit, ScoreWindow, Signals};

pub(super) fn window(fields: &Fields, automatic: u16) -> Option<ScoreWindow> {
    let first = match fields.number("B2SStartDigit") {
        0 => automatic,
        n => n,
    };
    let digits = fields.number("Digits");
    if !(1..=64).contains(&digits) || first.checked_add(digits).is_none() {
        return None;
    }
    let kind = fields.get("ReelType").to_ascii_lowercase();
    let segments = if kind.starts_with("dream7")
        || kind.starts_with("rendered")
        || kind.starts_with("led")
        || kind.starts_with("importedled")
    {
        match kind.rsplit(|c: char| !c.is_ascii_digit()).next()? {
            "7" | "8" => 7,
            "9" | "10" => 10,
            "14" => 14,
            _ => return None,
        }
    } else {
        0
    };
    Some(ScoreWindow {
        id: fields.number("ID"),
        first,
        digits,
        segments,
    })
}

// B2SDataModel::B2SSegmentCharMask, in PinMAME bit order.
fn character(ch: char, count: u8) -> u16 {
    let ch = ch.to_ascii_uppercase();
    if count == 14 {
        const ALPHA: [u16; 36] = [
            0x143f, 0x0406, 0x085b, 0x080f, 0x0866, 0x086d, 0x087d, 7, 0x087f, 0x086f, 0x0877,
            0x280f, 0x39, 0x220f, 0x79, 0x71, 0x083d, 0x0876, 0x2209, 0x1e, 0x4470, 0x38, 0x0536,
            0x4136, 0x3f, 0x0873, 0x403f, 0x4873, 0x086d, 0x2201, 0x3e, 0x1430, 0x5036, 0x5500,
            0x2500, 0x1409,
        ];
        return match ch {
            '-' => 0xc0,
            '_' => 8,
            '=' => 0x48,
            _ => ch.to_digit(36).map_or(0, |n| ALPHA[n as usize]),
        };
    }
    const NUMERIC: [u16; 16] = [
        0x3f, 6, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 7, 0x7f, 0x6f, 0x77, 0x7c, 0x39, 0x5e, 0x79, 0x71,
    ];
    match ch {
        '1' if count == 10 => 0x300,
        '-' => 0x40,
        '_' if count == 7 => 8,
        _ => ch.to_digit(16).map_or(0, |n| NUMERIC[n as usize]),
    }
}

fn color(text: &str, default: [u8; 3]) -> [u8; 3] {
    let mut parts = text.split('.').map(str::parse);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(r)), Some(Ok(g)), Some(Ok(b))) => [r, g, b],
        _ => default,
    }
}

pub(super) struct Display {
    window: ScoreWindow,
    player: u16,
    glyph: Glyph,
    style: Style,
    cells: Vec<[u32; 4]>,
    previous: Vec<Option<u16>>,
}

impl Display {
    pub fn new(
        fields: &Fields,
        window: ScoreWindow,
        scale: f32,
        size: (u32, u32),
        room: &mut u64,
    ) -> Option<Self> {
        let number = |name| f32::from(fields.number(name));
        let count = usize::from(window.digits);
        let gap = number("Spacing") * 0.5;
        let width = (number("Width") - (count - 1) as f32 * gap) / count as f32;
        let w = (width * scale).round() as u32;
        let h = (number("Height") * scale).round() as u32;
        let y = (number("LocY") * scale).round() as u32;
        if w < 2 || h < 2 || y + h > size.1 {
            return None;
        }
        let mut cells = Vec::with_capacity(count);
        for i in 0..count {
            let x = ((number("LocX") - 1. + i as f32 * (width + gap)) * scale).round() as u32;
            if x + w > size.0 {
                return None;
            }
            cells.push([x, y, w, h]);
        }
        *room = room.checked_sub(u64::from(w) * u64::from(h) * count as u64)?;
        let mut style = Style {
            columns: 1,
            lit: color(fields.get("ReelLitColor"), [255; 3]),
            unlit: color(fields.get("ReelDarkColor"), [0; 3]),
            glow: 0.,
            ..Default::default()
        };
        if fields
            .get("ReelType")
            .to_ascii_lowercase()
            .starts_with("dream7")
        {
            style.shear =
                (fields.get("Shear").parse::<f32>().unwrap_or(0.) / 100.).clamp(-0.5, 0.5);
            style.glow = (number("Glow") / 1600.).min(1.5);
            if number("Thickness") > 0. {
                style.thickness = (number("Thickness") * 0.00006).clamp(0.025, 0.15);
            }
        }
        let glyph = match window.segments {
            14 => Glyph::Alphanumeric,
            10 => Glyph::Ten,
            _ => Glyph::Seven,
        };
        Some(Self {
            window,
            player: fields.number("B2SPlayerNo"),
            glyph,
            style,
            cells,
            previous: vec![None; count],
        })
    }

    fn mask(&self, index: u16, signals: &Signals) -> u16 {
        let window = self.window;
        let id = window.first + index;
        let count = window.segments;
        match signals.digits.get(&id) {
            Some(Digit::Character(ch, dot)) => {
                character(*ch, count)
                    | if !dot {
                        0
                    } else if count == 14 {
                        0x8000
                    } else {
                        0x80
                    }
            }
            Some(Digit::Number(value)) => {
                character(value.to_string().chars().next().unwrap_or(' '), count)
            }
            Some(Digit::Mask(bits)) => match count {
                14 => bits | ((bits & 0x80) << 8),
                10 => bits & 0x37f,
                _ => bits & 0xff,
            },
            None => {
                if let Some(score) = signals
                    .displays
                    .get(&window.id)
                    .or_else(|| signals.players.get(&self.player))
                {
                    let power = u32::from(window.digits - index - 1);
                    if let Some(divisor) = 10u32.checked_pow(power)
                        && (*score >= divisor || power == 0)
                    {
                        return character(char::from(b'0' + ((score / divisor) % 10) as u8), count);
                    }
                    return 0;
                }
                signals
                    .segments
                    .get(usize::from(id - 1))
                    .copied()
                    .unwrap_or(0)
            }
        }
    }

    pub fn paint(
        &mut self,
        signals: &Signals,
        surface: &mut RgbaImage,
        background: &RgbaImage,
        redraw: bool,
        dirty: &mut Vec<[u32; 4]>,
    ) {
        for (i, &cell) in self.cells.iter().enumerate() {
            let mask = self.mask(i as u16, signals);
            if !redraw && self.previous[i] == Some(mask) {
                continue;
            }
            self.previous[i] = Some(mask);
            let [x, y, w, h] = cell;
            let raster = segments::draw(
                &[Row {
                    segments: &[mask],
                    glyph: self.glyph,
                }],
                (w, h),
                self.style,
            );
            let image = RgbaImage::from_raw(raster.width, raster.height, raster.rgba).unwrap();
            let mut patch = imageops::crop_imm(background, x, y, w, h).to_image();
            imageops::overlay(&mut patch, &image, 0, 0);
            surface.copy_from(&patch, x, y).unwrap();
            if !redraw {
                dirty.push(cell);
            }
        }
    }
}
