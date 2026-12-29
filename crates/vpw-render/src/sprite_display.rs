//! JP-style two-line DMD. The last sprite is the background, and the
//! character images use the additive layout of the script's FlexDMD scene.
use crate::segments::Raster;
use image::{
    RgbaImage,
    imageops::{self, FilterType},
};
use std::{collections::HashMap, rc::Rc};
use vpw_table::geometry::Image;

pub const COLUMNS: usize = 20;
pub const CHARACTERS: usize = COLUMNS * 2;

pub struct SpriteDisplay {
    sprites: HashMap<String, Sprite>,
    previous: Vec<Rc<str>>,
    pub frame: Raster,
    pub revision: u64,
}

enum Sprite {
    Source(Image),
    Pixels(RgbaImage),
    Invalid,
}

impl Sprite {
    fn pixels(&mut self) -> Option<&RgbaImage> {
        if let Self::Source(source) = self {
            let decoded = if let Some(rgba) = source.rgba.take() {
                RgbaImage::from_raw(source.width, source.height, rgba)
            } else {
                image::load_from_memory(source.encoded.as_deref()?)
                    .ok()
                    .map(|image| image.into_rgba8())
            };
            *self = decoded.map_or(Self::Invalid, Self::Pixels);
        }
        if let Self::Pixels(pixels) = self {
            Some(pixels)
        } else {
            None
        }
    }
}

impl SpriteDisplay {
    pub fn new<'a>(images: impl Iterator<Item = &'a Image>) -> Self {
        let (width, height) = vpw_table::backbox::DISPLAY_PIXELS;
        Self {
            sprites: images
                .map(|image| {
                    (
                        image.name.to_ascii_lowercase(),
                        Sprite::Source(image.clone()),
                    )
                })
                .collect(),
            previous: Vec::new(),
            revision: 0,
            frame: Raster {
                width,
                height,
                rgba: vec![0; (width * height * 4) as usize],
            },
        }
    }

    pub fn update(&mut self, names: &[Rc<str>]) -> bool {
        if names.len() != CHARACTERS + 1 || names == self.previous {
            return false;
        }
        let (width, height) = (self.frame.width, self.frame.height);
        // Animated backgrounds can change independently of the two text rows.
        let background = names[CHARACTERS].to_ascii_lowercase();
        if let Some(pixels) = self.sprites.get_mut(&background).and_then(Sprite::pixels) {
            self.frame.rgba =
                imageops::resize(pixels, width, height, FilterType::Nearest).into_raw();
        } else {
            self.frame.rgba.fill(0);
        }
        for pixel in self.frame.rgba.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        for (index, name) in names[..CHARACTERS].iter().enumerate() {
            let Some(sprite) = self
                .sprites
                .get_mut(&name.to_ascii_lowercase())
                .and_then(Sprite::pixels)
            else {
                continue;
            };
            let x = 16 + 24 * (index % COLUMNS);
            let y = 12 + 56 * (index / COLUMNS);
            for (row, targets) in self
                .frame
                .rgba
                .chunks_exact_mut(width as usize * 4)
                .skip(y)
                .take(44)
                .enumerate()
            {
                for (column, target) in targets
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .skip(x)
                    .take(24)
                    .enumerate()
                {
                    let source = sprite
                        .get_pixel(
                            column as u32 * sprite.width() / 24,
                            row as u32 * sprite.height() / 44,
                        )
                        .0;
                    for i in 0..3 {
                        let emission = (u16::from(source[i]) * u16::from(source[3]) / 255) as u8;
                        target[i] = target[i].saturating_add(emission);
                    }
                }
            }
        }
        self.previous.clear();
        self.previous.extend_from_slice(names);
        self.revision += 1;
        true
    }

    pub fn resized(&self, width: u32, height: u32) -> Raster {
        let pixels = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
            self.frame.width,
            self.frame.height,
            self.frame.rgba.as_slice(),
        )
        .unwrap();
        Raster {
            width,
            height,
            rgba: imageops::resize(&pixels, width, height, FilterType::Nearest).into_raw(),
        }
    }
}

#[test]
fn transparent_glyphs_preserve_background_and_changed_cells_refresh() {
    let mut display = SpriteDisplay::new(std::iter::empty());
    for (key, rgba) in [
        ("base", [12, 3, 2, 255]),
        ("lit", [250, 8, 1, 255]),
        ("space", [255, 255, 255, 0]),
    ] {
        display.sprites.insert(
            key.into(),
            Sprite::Pixels(RgbaImage::from_pixel(1, 1, image::Rgba(rgba))),
        );
    }
    let mut names = vec![Rc::from("space"); 41];
    names[40] = Rc::from("base");
    assert!(display.update(&names));
    assert!(!display.update(&names));
    names[20] = Rc::from("LIT");
    assert!(display.update(&names));
    let top = (12 * 512 + 16) * 4;
    let bottom = (68 * 512 + 16) * 4;
    assert_eq!(&display.frame.rgba[top..top + 4], &[12, 3, 2, 255]);
    assert_eq!(&display.frame.rgba[bottom..bottom + 4], &[255, 11, 3, 255]);
}
