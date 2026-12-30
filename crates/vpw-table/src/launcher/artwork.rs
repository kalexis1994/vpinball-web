//! One exterior coordinate convention for launcher and live cabinet prints.
mod proofs;
use crate::geometry::Image;
use image::{RgbaImage, imageops};
pub use proofs::Proofs;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{Read, Seek},
};
use vpw_package::Package;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Surface {
    CabinetLeft,
    CabinetRight,
    CabinetFront,
    BackboxLeft,
    BackboxRight,
    SpeakerPanel,
    Backglass,
}

impl Surface {
    /// Canonical raster resolution independent of the playfield's aspect.
    pub fn dimensions(self) -> Option<(u32, u32)> {
        match self {
            Self::CabinetLeft | Self::CabinetRight => Some((768, 192)),
            Self::CabinetFront => Some((384, 192)),
            Self::BackboxLeft | Self::BackboxRight => Some((224, 480)),
            Self::SpeakerPanel => Some((512, 100)),
            Self::Backglass => None, // The glass sizes the head, including live score windows.
        }
    }
}

pub type Panels = BTreeMap<Surface, RgbaImage>;

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(super) enum Source {
    Vpx { name: String },
    Asset { id: String },
    DirectB2s,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Fit {
    #[default]
    Contain,
    Cover,
    Stretch,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Mapping {
    pub(super) source: Source,
    #[serde(default)]
    crop: Option<[f64; 4]>,
    #[serde(default)]
    clockwise: u16,
    #[serde(default)]
    flip_x: bool,
    #[serde(default)]
    flip_y: bool,
    #[serde(default)]
    fit: Fit,
}

impl Mapping {
    pub(super) fn embedded(id: String) -> Self {
        Self {
            source: Source::Asset { id },
            crop: None,
            clockwise: 0,
            flip_x: false,
            flip_y: false,
            fit: Fit::Stretch,
        }
    }

    pub(super) fn resolve(&self, surface: Surface, src: &RgbaImage) -> Option<RgbaImage> {
        let [x, y, w, h] = self.crop.unwrap_or([0., 0., 1., 1.]);
        if ![x, y, w, h].iter().all(|v| (0.0..=1.0).contains(v))
            || x + w > 1. + 1e-12
            || y + h > 1. + 1e-12
        {
            return None;
        }
        // Round each component down separately as in legacy integer percentages.
        let px = |v: f64, extent: u32| (v * f64::from(extent) + 1e-9).floor() as u32;
        let (width, height) = src.dimensions();
        let (x, y, w, h) = (px(x, width), px(y, height), px(w, width), px(h, height));
        if w == 0 || h == 0 || x + w > width || y + h > height {
            return None;
        }
        let crop = imageops::crop_imm(src, x, y, w, h);
        let mut image = match self.clockwise {
            0 => crop.to_image(),
            90 => imageops::rotate90(&*crop),
            180 => imageops::rotate180(&*crop),
            270 => imageops::rotate270(&*crop),
            _ => return None,
        };
        if self.flip_x {
            imageops::flip_horizontal_in_place(&mut image);
        }
        if self.flip_y {
            imageops::flip_vertical_in_place(&mut image);
        }
        let Some((tw, th)) = surface.dimensions() else {
            return Some(image);
        };
        if image.dimensions() == (tw, th) {
            return Some(image);
        }
        Some(match self.fit {
            Fit::Stretch => imageops::thumbnail(&image, tw, th),
            Fit::Contain => {
                let scale =
                    (tw as f64 / image.width() as f64).min(th as f64 / image.height() as f64);
                let w = (image.width() as f64 * scale).round().max(1.) as u32;
                let h = (image.height() as f64 * scale).round().max(1.) as u32;
                let mut sheet = RgbaImage::from_pixel(tw, th, image::Rgba([30, 35, 54, 255]));
                imageops::overlay(
                    &mut sheet,
                    &imageops::thumbnail(&image, w, h),
                    ((tw - w) / 2).into(),
                    ((th - h) / 2).into(),
                );
                sheet
            }
            Fit::Cover => {
                let (w, h) = image.dimensions();
                let cw = w.min((h * tw / th).max(1));
                let ch = h.min((w * th / tw).max(1));
                imageops::thumbnail(
                    &*imageops::crop_imm(&image, (w - cw) / 2, (h - ch) / 2, cw, ch),
                    tw,
                    th,
                )
            }
        })
    }
}

#[derive(Default)]
pub(crate) struct Artwork {
    pub(crate) panels: BTreeMap<Surface, Mapping>,
    pub(super) assets: BTreeMap<String, Vec<u8>>,
}

pub(super) fn texture(images: &[Image], name: &str) -> Option<RgbaImage> {
    let src = images
        .iter()
        .find(|i| !name.is_empty() && i.name.eq_ignore_ascii_case(name))?;
    let (rgba, w, h) = crate::backdrop::decoded(src)?;
    RgbaImage::from_raw(w, h, rgba)
}

impl Artwork {
    pub(crate) fn resolve(self, images: &[Image]) -> Panels {
        let mut result = Panels::new();
        let mut last: Option<(&str, RgbaImage)> = None;
        for (&surface, mapping) in &self.panels {
            let pixels = match &mapping.source {
                Source::Vpx { name } => {
                    if last.as_ref().is_none_or(|(key, _)| *key != name) {
                        last = texture(images, name).map(|image| (name.as_str(), image));
                    }
                    last.as_ref()
                        .and_then(|(_, src)| mapping.resolve(surface, src))
                }
                Source::Asset { id } => self.assets.get(id).and_then(|data| {
                    let mut reader = image::ImageReader::with_format(
                        std::io::Cursor::new(data),
                        image::ImageFormat::Png,
                    );
                    let mut limits = image::Limits::default();
                    limits.max_image_width = Some(4096);
                    limits.max_image_height = Some(4096);
                    limits.max_alloc = Some(64 << 20);
                    reader.limits(limits);
                    mapping.resolve(surface, &reader.decode().ok()?.into_rgba8())
                }),
                Source::DirectB2s => None, // Composited by the display controller.
            };
            if let Some(image) = pixels {
                result.insert(surface, image);
            }
        }
        result
    }
}

fn legacy(textures: &serde_json::Value) -> Artwork {
    let mut art = Artwork::default();
    for (surface, key) in [
        (Surface::Backglass, "backglass"),
        (Surface::CabinetRight, "cabinetSide"),
        (Surface::CabinetLeft, "cabinetSide"),
    ] {
        let texture = &textures[key];
        if texture["source"] != "vpx" {
            continue;
        }
        let Some(name) = texture["name"].as_str() else {
            continue;
        };
        let crop = if let Some(percent) = texture.get("cropPercent") {
            let Ok(rect) = serde_json::from_value::<[u32; 4]>(percent.clone()) else {
                continue;
            };
            Some(rect.map(|p| f64::from(p) / 100.))
        } else {
            None
        };
        let Ok(clockwise) = u16::try_from(texture["clockwise"].as_u64().unwrap_or(0)) else {
            continue;
        };
        art.panels.insert(
            surface,
            Mapping {
                source: Source::Vpx { name: name.into() },
                crop,
                clockwise,
                flip_x: false,
                flip_y: false,
                fit: Fit::Stretch,
            },
        );
    }
    art
}

pub(crate) fn read(package: &mut Package<impl Read + Seek>) -> Option<Artwork> {
    let files = &package.manifest().files;
    let index = files.iter().position(|f| {
        f.name.eq_ignore_ascii_case("launcher.json")
            && f.original_size <= 65536
            && f.compressed_size <= 65536
    })?;
    let profile: serde_json::Value =
        serde_json::from_slice(&package.read_entry(index).ok()?).ok()?;
    if profile["tableSha256"] != package.manifest().files.first()?.sha256 {
        return None;
    }
    match profile["schema"].as_u64()? {
        1 => Some(legacy(&profile["textures"])),
        2 => {
            let mut art = Artwork {
                panels: serde_json::from_value(profile["panels"].clone()).ok()?,
                ..Default::default()
            };
            let mut budget = 32u64 << 20;
            for mapping in art.panels.values() {
                let Source::Asset { id } = &mapping.source else {
                    continue;
                };
                if art.assets.contains_key(id) || !id.starts_with("panel-") || !id.ends_with(".png")
                {
                    continue;
                }
                if let Some(index) = package.manifest().files.iter().position(|f| {
                    f.name == *id
                        && f.original_size <= budget.min(16 << 20)
                        && f.compressed_size <= 16 << 20
                }) && let Ok(bytes) = package.read_entry(index)
                {
                    budget -= bytes.len() as u64;
                    art.assets.insert(id.clone(), bytes);
                }
            }
            Some(art)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
