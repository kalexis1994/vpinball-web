use vpw_game::Game;
use vpw_render::{TableRenderer, segments::Raster};

#[derive(Default)]
pub struct FlexScore {
    source: Option<Raster>,
    sent: Option<(u32, u32)>,
    pub revision: u64,
}

impl FlexScore {
    pub fn update(&mut self, table: &Game, renderer: &mut TableRenderer) {
        let Some(image) = table.flex_dmd().render(table.pin_display().now_ms()) else {
            return;
        };
        let (width, height) = image.dimensions();
        if self
            .source
            .as_ref()
            .is_some_and(|r| r.width == width && r.height == height && r.rgba == *image.as_raw())
        {
            return;
        }
        self.source = Some(Raster {
            width,
            height,
            rgba: image.into_raw(),
        });
        self.revision += 1;
        self.sent = None;
        let (w, h) = vpw_table::backbox::DISPLAY_PIXELS;
        let frame = self.resize(w, h);
        renderer.set_display(&frame);
        renderer.set_score_window(0, &frame);
        if let Some(window) = renderer.head_windows().first() {
            let (w, h) = window.size;
            renderer.set_head_window(0, &self.resize(w, h));
        }
    }
    fn resize(&self, width: u32, height: u32) -> Raster {
        let source = self.source.as_ref().unwrap();
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            let row = y * source.height / height * source.width;
            for x in 0..width {
                let index = ((row + x * source.width / width) * 4) as usize;
                rgba.extend_from_slice(&source.rgba[index..index + 4]);
            }
        }
        Raster {
            width,
            height,
            rgba,
        }
    }
    pub fn pixels(&mut self, width: u32, height: u32, refresh: bool) -> Vec<u8> {
        if self.source.is_none()
            || (!refresh && self.sent == Some((width, height)))
            || !(1..=4096).contains(&width)
            || !(1..=4096).contains(&height)
        {
            return vec![];
        }
        self.sent = Some((width, height));
        self.resize(width, height).rgba
    }
}
