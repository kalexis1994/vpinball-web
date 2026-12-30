//! Bounded, temporary source crops for the cabinet review screen.
//! Opening review decodes only the requested atlases. Interactive changes
//! operate on reduced copies. Export continues to use the original mapping.
use super::{Mapping, Source, Surface, texture};
use image::{ImageFormat, RgbaImage, imageops};
use std::{
    collections::BTreeMap,
    io::{self, Cursor},
};

#[derive(Default)]
pub struct Proofs(BTreeMap<Surface, RgbaImage>);

impl Proofs {
    pub fn from_vpx(bytes: &[u8], panels: &str) -> io::Result<Self> {
        let mappings: BTreeMap<Surface, Mapping> = serde_json::from_str(panels)?;
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        let table = vpin::vpx::from_bytes(bytes)?;
        let images = crate::geometry::images(table.images.into_iter().filter(|image| {
            mappings.values().any(|map| matches!(&map.source, Source::Vpx { name } if name.eq_ignore_ascii_case(&image.name)))
        }));
        let mut proofs = Self::default();
        for image in images {
            let Some(atlas) = texture(std::slice::from_ref(&image), &image.name) else {
                continue;
            };
            for (&surface, mapping) in &mappings {
                let Source::Vpx { name } = &mapping.source else {
                    continue;
                };
                if !name.eq_ignore_ascii_case(&image.name) {
                    continue;
                }
                let mut raw = mapping.clone();
                raw.flip_x = false;
                raw.flip_y = false;
                raw.clockwise = 0;
                if let Some(picture) = raw.resolve(Surface::Backglass, &atlas) {
                    proofs.0.insert(surface, reduced(picture));
                }
            }
        }
        Ok(proofs)
    }

    // Only the already resolved, local donor PNGs produced by the exporter
    // are passed here. Arbitrary bundle imports bypass the editor.
    pub fn add_print(&mut self, surface: &str, png: &[u8]) -> io::Result<()> {
        let picture = image::load_from_memory_with_format(png, ImageFormat::Png)
            .map_err(io::Error::other)?
            .into_rgba8();
        self.0
            .insert(serde_json::from_str(surface)?, reduced(picture));
        Ok(())
    }

    pub fn render(&self, surface: &str, mapping: &str) -> io::Result<Vec<u8>> {
        let surface: Surface = serde_json::from_str(surface)?;
        let mut mapping: Mapping = serde_json::from_str(mapping)?;
        mapping.crop = None;
        let picture = self
            .0
            .get(&surface)
            .and_then(|src| mapping.resolve(surface, src))
            .ok_or_else(|| io::Error::other("Missing source pixels"))?;
        let mut bytes = Cursor::new(Vec::new());
        picture
            .write_to(&mut bytes, ImageFormat::Png)
            .map_err(io::Error::other)?;
        Ok(bytes.into_inner())
    }
}

fn reduced(image: RgbaImage) -> RgbaImage {
    let (w, h) = image.dimensions();
    let largest = w.max(h);
    if largest <= 768 {
        return image;
    }
    imageops::thumbnail(
        &image,
        (w * 768 / largest).max(1),
        (h * 768 / largest).max(1),
    )
}
