use super::{
    Object,
    media::{Clip, Media},
    rgb,
};
use image::{Pixel, Rgba, RgbaImage};
use std::{collections::HashMap, rc::Rc};

struct Glyph {
    source: [i32; 4],
    offset: [i32; 2],
    advance: i32,
}
pub struct Font {
    page: Rc<Clip>,
    glyphs: HashMap<char, Glyph>,
    line_height: i32,
    scale: [f32; 2],
    tint: Rgba<u8>,
    outline: Rgba<u8>,
    border: i32,
}
impl Object for Font {
    fn type_name(&self) -> &'static str {
        "Object"
    }
}

fn metric(line: &str, key: &str) -> Option<i32> {
    line.split_ascii_whitespace()
        .find_map(|field| field.strip_prefix(key)?.parse().ok())
}

impl Font {
    pub fn load(
        media: &mut Media,
        name: &str,
        tint: i32,
        outline: i32,
        border: i32,
    ) -> Option<Self> {
        // Bundled FlexDMD fonts are external to VPX. Use a project-supplied
        // alphabet at the requested pixel size when the stock face is absent.
        let lower = name.to_ascii_lowercase();
        let mut scale = [1., 1.];
        let mut path = lower.strip_prefix("flexdmd.resources.").unwrap_or(&lower);
        if path != lower && media.data(path).is_none() {
            let (width, height) = path
                .strip_prefix("udmd-f")
                .and_then(|s| s.strip_suffix(".fnt"))
                .and_then(|s| s.split_once("by"))
                .and_then(|(x, y)| Some((x.parse::<u16>().ok()?, y.parse::<u16>().ok()?)))
                .unwrap_or((3, 5));
            let (face, w, h) = match height {
                0..=5 => ("tiny3by5.fnt", 3., 5.),
                6..=8 => ("udmd-f6by8.fnt", 6., 8.),
                _ => ("udmd-f7by10.fnt", 7., 10.),
            };
            path = face;
            scale = [width.min(64) as f32 / w, height.min(64) as f32 / h];
        }
        let descriptor = std::str::from_utf8(media.data(path)?).ok()?;
        let mut glyphs = HashMap::new();
        let mut line_height = 0;
        let mut file = None;
        for line in descriptor.lines() {
            if line.starts_with("common ") {
                line_height = metric(line, "lineHeight=")?.clamp(1, 256)
            }
            if line.starts_with("page id=0 ") {
                file = Some(line.split_once("file=")?.1.trim_matches('"').to_string())
            }
            if !line.starts_with("char ") {
                continue;
            }
            let key = char::from_u32(metric(line, "id=")? as u32)?;
            glyphs.insert(
                key,
                Glyph {
                    source: [
                        metric(line, "x=")?,
                        metric(line, "y=")?,
                        metric(line, "width=")?.clamp(0, 256),
                        metric(line, "height=")?.clamp(0, 256),
                    ],
                    offset: [
                        metric(line, "xoffset=")?.clamp(-256, 256),
                        metric(line, "yoffset=")?.clamp(-256, 256),
                    ],
                    advance: metric(line, "xadvance=")?.clamp(0, 256),
                },
            );
        }
        let directory = path.rsplit_once(['/', '\\']).map_or("", |(dir, _)| dir);
        let page = media.clip(&format!("{directory}/{}", file?))?;
        Some(Self {
            page,
            glyphs,
            line_height,
            scale,
            tint: rgb(tint),
            outline: rgb(outline),
            border: border.clamp(0, 2),
        })
    }
    fn glyph(&self, c: char) -> Option<&Glyph> {
        self.glyphs
            .get(&c)
            .or_else(|| self.glyphs.get(&c.to_ascii_uppercase()))
    }
    fn width(&self, line: &str) -> i32 {
        let units: i32 = line
            .chars()
            .map(|c| self.glyph(c).map_or(3, |g| g.advance))
            .sum();
        (units as f32 * self.scale[0]).round() as i32
    }
    fn step(&self) -> i32 {
        (self.line_height as f32 * self.scale[1]).round() as i32
    }
    pub fn measure(&self, text: &str) -> [i32; 2] {
        [
            text.lines().map(|s| self.width(s)).max().unwrap_or(0),
            self.step() * text.lines().count() as i32,
        ]
    }
    pub fn draw(&self, target: &mut RgbaImage, text: &str, [left, top, w, h]: [i32; 4]) {
        let mut y = top + (h - self.measure(text)[1]) / 2;
        let atlas = self.page.frame(0);
        for line in text.lines() {
            let start = left + (w - self.width(line)) / 2;
            let mut pen = 0;
            for c in line.chars() {
                let Some(g) = self.glyph(c) else {
                    pen += 3;
                    continue;
                };
                let [sx, sy, gw, gh] = g.source;
                let [ax, ay] = self.scale;
                let x = start + ((pen + g.offset[0]) as f32 * ax).round() as i32;
                let gy = y + (g.offset[1] as f32 * ay).round() as i32;
                pen += g.advance;
                let width = (gw as f32 * ax).round() as i32;
                let height = (gh as f32 * ay).round() as i32;
                for row in (-gy).max(0)..height.min(target.height() as i32 - gy) {
                    for col in (-x).max(0)..width.min(target.width() as i32 - x) {
                        let Some(&pixel) = atlas.get_pixel_checked(
                            sx.saturating_add(col * gw / width) as u32,
                            sy.saturating_add(row * gh / height) as u32,
                        ) else {
                            continue;
                        };
                        if pixel[3] == 0 {
                            continue;
                        }
                        let (px, py) = (x + col, gy + row);
                        if self.border > 0 {
                            for dy in -self.border..=self.border {
                                for dx in -self.border..=self.border {
                                    if let Some(dest) = target
                                        .get_pixel_mut_checked((px + dx) as u32, (py + dy) as u32)
                                    {
                                        // Outline only the outside of a glyph.
                                        let (u, v) = (col + dx, row + dy);
                                        if !(0..width).contains(&u)
                                            || !(0..height).contains(&v)
                                            || atlas
                                                .get_pixel_checked(
                                                    sx.saturating_add(u * gw / width) as u32,
                                                    sy.saturating_add(v * gh / height) as u32,
                                                )
                                                .is_none_or(|p| p[3] == 0)
                                        {
                                            *dest = self.outline;
                                        }
                                    }
                                }
                            }
                        }
                        let mut color = pixel;
                        for i in 0..3 {
                            color[i] = (pixel[i] as u16 * self.tint[i] as u16 / 255) as u8
                        }
                        target.get_pixel_mut(px as u32, py as u32).blend(&color);
                    }
                }
            }
            y += self.step();
        }
    }
}
