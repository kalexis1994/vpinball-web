//! DirectB2S backglass artwork, score windows and ROM illumination.
//! Coordinates and lamp groups follow Visual Pinball plugins/b2s.
mod led;
mod lighting;
mod panel;
mod reels;
#[cfg(test)]
mod tests;
mod xml;

use image::{RgbaImage, imageops};
use lighting::{Animation, Bulb};
use reels::Reel;
use vpw_table::{
    backbox::Backbox,
    backglass::{BACKGLASS_IMAGE, BackglassLayout, Signals},
    geometry::Scene,
};

pub struct Backglass {
    pub layout: BackglassLayout,
    leds: Vec<led::Display>,
    illuminated: Option<RgbaImage>,
    base: RgbaImage,
    surface: RgbaImage,
    bulbs: Vec<Bulb>,
    animations: Vec<Animation>,
    reels: Vec<Reel>,
    lights: Vec<bool>,
    previous: Vec<bool>,
    dirty: Vec<[u32; 4]>,
}

impl Backglass {
    pub fn has_score(&self) -> bool {
        !self.leds.is_empty() || !self.reels.is_empty()
    }

    pub fn bind(scene: &mut Scene, xml: Option<&[u8]>, mechanical: bool) -> Option<Self> {
        if xml.is_none() && !mechanical {
            return None;
        }
        let external = xml.and_then(|bytes| {
            let result = Self::external(bytes);
            if result.is_none() {
                log::warn!("Invalid DirectB2S artwork, using the table backglass");
            }
            result
        });
        let index = scene.images.iter().position(|i| i.name == BACKGLASS_IMAGE);
        let glass = if let Some(glass) = external {
            log::info!(
                "DirectB2S loaded: {} reels, {} bulbs, {} LED displays",
                glass.reels.len(),
                glass.bulbs.len(),
                glass.leds.len()
            );
            glass
        } else if mechanical {
            let image = &mut scene.images[index?];
            let source = RgbaImage::from_raw(image.width, image.height, image.rgba.take()?)?;
            let height = (960. * source.height() as f32 / source.width().max(1) as f32)
                .round()
                .clamp(320., 1600.) as u32;
            let mut base = imageops::resize(&source, 960, height, imageops::FilterType::Triangle);
            let (reels, bulbs) = panel::generate(&mut base);
            log::info!("Mechanical backglass loaded: {} reels", reels.len());
            Self::new(base, bulbs, vec![], reels)
        } else {
            return None;
        };
        let image = vpw_table::geometry::Image {
            name: BACKGLASS_IMAGE.into(),
            width: glass.base.width(),
            height: glass.base.height(),
            rgba: Some(glass.base.as_raw().clone()),
            encoded: None,
            alpha_test: -1.,
            redrawn: true,
            has_alpha: false,
        };
        let aspect = image.width as f32 / image.height as f32;
        if let Some(index) = index {
            scene.images[index] = image;
        } else {
            // VR tables can supply the entire 3D head. Leave its authored
            // meshes intact and provide the companion to the floating HUD.
            scene.images.push(image);
            return Some(glass);
        }
        let head = Backbox::for_scene(scene).with_aspect(aspect);
        if let Some(mesh) = scene.meshes.iter_mut().find(|m| m.image == BACKGLASS_IMAGE) {
            mesh.vertices = head.mesh().vertices;
        }
        Some(glass)
    }

    fn external(bytes: &[u8]) -> Option<Self> {
        let mut doc = xml::parse(bytes)?;
        let (width, height) = doc.background.dimensions();
        if !(0.2..=5.).contains(&(width as f32 / height as f32)) {
            return None;
        }
        let scale = (1024. / width.max(height) as f32).min(1.);
        let base = imageops::resize(
            &doc.background,
            (width as f32 * scale).round() as u32,
            (height as f32 * scale).round() as u32,
            imageops::FilterType::Triangle,
        );
        doc.background = RgbaImage::default();
        let mut room = 8_000_000u64;
        let mut reels = vec![];
        let mut leds = vec![];
        let mut layout = BackglassLayout::default();
        let mut automatic = 1u16;
        for fields in &doc.scores {
            let window = led::window(fields, automatic);
            automatic = automatic.saturating_add(fields.number("Digits"));
            let Some(window) = window else { continue };
            layout.windows.push(window);
            if fields.get("Parent") == "DMD" {
                continue;
            }
            if window.segments == 0 {
                reels.extend(reels::group(
                    &doc,
                    fields,
                    window.first,
                    scale,
                    base.dimensions(),
                    &mut room,
                ));
            } else if let Some(display) =
                led::Display::new(fields, window, scale, base.dimensions(), &mut room)
            {
                leds.push(display);
            }
        }
        let mut bulbs: Vec<_> = doc
            .bulbs
            .into_iter()
            .filter_map(|(fields, picture)| Bulb::from_image(fields, picture, scale, &mut room))
            .collect();
        bulbs.sort_by_key(|b| b.order);
        layout.outputs.extend(bulbs.iter().filter_map(|b| b.output));
        layout.outputs.sort_unstable();
        layout.outputs.dedup();
        let animations = doc
            .animations
            .iter()
            .take(32)
            .filter_map(|(fields, steps)| Animation::compile(fields, steps, &bulbs))
            .collect();
        let mut glass = Self::new(base, bulbs, animations, reels);
        glass.layout = layout;
        glass.leds = leds;
        Some(glass)
    }

    fn new(
        mut base: RgbaImage,
        bulbs: Vec<Bulb>,
        animations: Vec<Animation>,
        reels: Vec<Reel>,
    ) -> Self {
        for pixel in base.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            for c in &mut pixel.0[..3] {
                *c = (u16::from(*c) * alpha / 255) as u8;
            }
            pixel[3] = 255;
        }
        Self {
            layout: Default::default(),
            leds: vec![],
            illuminated: None,
            surface: base.clone(),
            base,
            bulbs,
            animations,
            reels,
            lights: vec![],
            previous: vec![],
            dirty: vec![],
        }
    }

    pub fn update(&mut self, state: &Signals, elapsed_ms: u64) -> bool {
        self.dirty.clear();
        self.lights.clear();
        self.lights
            .extend(self.bulbs.iter().map(|b| b.active(state)));
        for animation in &self.animations {
            animation.apply(elapsed_ms, &mut self.lights);
        }
        let changed = self.lights != self.previous;
        if changed {
            self.surface.as_mut().copy_from_slice(self.base.as_raw());
            for (bulb, &on) in self.bulbs.iter().zip(&self.lights) {
                if on {
                    imageops::overlay(&mut self.surface, &bulb.lit, bulb.x.into(), bulb.y.into());
                }
            }
            self.previous.clone_from(&self.lights);
            if !self.leds.is_empty() {
                self.illuminated
                    .get_or_insert_with(|| self.base.clone())
                    .as_mut()
                    .copy_from_slice(self.surface.as_raw());
            }
            self.dirty
                .push([0, 0, self.surface.width(), self.surface.height()]);
        }
        for reel in &mut self.reels {
            let position = reel.read(state);
            if changed || reel.last != Some(position) {
                reel.paint(&mut self.surface, position);
                reel.last = Some(position);
                if !changed {
                    let (w, h) = reel.faces[0].dimensions();
                    self.dirty.push([reel.x, reel.y, w, h]);
                }
            }
        }
        for display in &mut self.leds {
            display.paint(
                state,
                &mut self.surface,
                self.illuminated.as_ref().unwrap_or(&self.base),
                changed,
                &mut self.dirty,
            );
        }
        !self.dirty.is_empty()
    }
    pub fn image(&self) -> &RgbaImage {
        &self.surface
    }
    pub(super) fn dirty(&self) -> &[[u32; 4]] {
        &self.dirty
    }
}
