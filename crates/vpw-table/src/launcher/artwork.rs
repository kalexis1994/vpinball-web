//! Optional VPW art direction. References are names inside this VPX only.
use crate::geometry::Image;
use image::{RgbaImage, imageops};
use serde::Deserialize;
use std::io::{Read, Seek};
use vpw_package::Package;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Artwork {
    pub backglass: Option<Texture>,
    pub cabinet_side: Option<Texture>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Texture {
    name: String,
    source: String,
    crop_percent: Option<[u32; 4]>,
    #[serde(default)]
    clockwise: u16,
}

pub(crate) fn read(package: &mut Package<impl Read + Seek>) -> Option<Artwork> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Profile {
        schema: u8,
        table_sha256: String,
        textures: Artwork,
    }
    let index = package.manifest().files.iter().position(|entry| {
        entry.name.eq_ignore_ascii_case("launcher.json")
            && entry.original_size <= 65536
            && entry.compressed_size <= 65536
    })?;
    let profile: Profile = serde_json::from_slice(&package.read_entry(index).ok()?).ok()?;
    (profile.schema == 1 && profile.table_sha256 == package.manifest().files.first()?.sha256)
        .then_some(profile.textures)
}

impl Texture {
    pub fn pixels(&self, images: &[Image]) -> Option<RgbaImage> {
        if self.source != "vpx" || self.name.is_empty() {
            return None;
        }
        let source = images
            .iter()
            .find(|image| image.name.eq_ignore_ascii_case(&self.name))?;
        let (rgba, w, h) = crate::backdrop::decoded(source)?;
        let mut image = RgbaImage::from_raw(w, h, rgba)?;
        if let Some([x, y, width, height]) = self.crop_percent {
            if x >= 100 || y >= 100 || width > 100 - x || height > 100 - y {
                return None;
            }
            let px =
                |percent: u32, extent: u32| (u64::from(percent) * u64::from(extent) / 100) as u32;
            image = imageops::crop_imm(&image, px(x, w), px(y, h), px(width, w), px(height, h))
                .to_image();
        }
        if image.width() == 0 || image.height() == 0 {
            return None;
        }
        Some(match self.clockwise {
            0 => image,
            90 => imageops::rotate90(&image),
            180 => imageops::rotate180(&image),
            270 => imageops::rotate270(&image),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_only_and_crop_before_rotation() {
        let images = [Image {
            name: "Cab".into(),
            width: 10,
            height: 20,
            encoded: None,
            rgba: Some(vec![255; 800]),
            has_alpha: false,
            alpha_test: -1.,
            redrawn: false,
        }];
        let mut texture: Texture = serde_json::from_str(
            r#"{"source":"vpx","name":"cab","cropPercent":[10,10,30,50],"clockwise":270}"#,
        )
        .unwrap();
        assert_eq!(texture.pixels(&images).unwrap().dimensions(), (10, 3));
        texture.source = "localDonor".into();
        assert!(texture.pixels(&images).is_none());
        texture.source = "vpx".into();
        texture.crop_percent = Some([30, 0, 80, 100]);
        assert!(texture.pixels(&images).is_none());
    }
}
