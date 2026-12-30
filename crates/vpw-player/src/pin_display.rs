//! Browser decoder bridge. Script state and all display composition live in Rust.
use super::with_player;
use vpw_game::pin_display::PinDisplay;
use vpw_math::Vec2;
use vpw_ui::{Frame, GlyphAtlas, Rect};
use wasm_bindgen::prelude::*;

const VIDEO: &str = "@pinup";
const IMAGE_PREFIX: &str = "@pinup/";

#[wasm_bindgen(js_name=pinUpImages)]
pub fn images() -> String {
    with_player(|p| {
        let display = p.table.as_ref()?.pin_display();
        let screen = display.screen(1)?;
        let active = screen
            .labels
            .iter()
            .filter_map(|label| {
                let path = label.image.as_ref()?;
                if label.image_percent.contains(&0.) {
                    return None;
                }
                label.layout(
                    screen.page,
                    display.now_ms(),
                    [100.; 2],
                    label.image_percent,
                )?;
                Some(serde_json::json!({"path":path,"interval":label.interval_ms}))
            })
            .collect::<Vec<_>>();
        Some(serde_json::Value::Array(active).to_string())
    })
    .flatten()
    .unwrap_or_else(|| "[]".into())
}

#[wasm_bindgen(js_name=pinUpImageFrame)]
pub fn image_frame(path: &str, width: u32, height: u32, pixels: &[u8]) {
    with_player(|p| {
        let Some(table) = &p.table else {
            return;
        };
        let Some(screen) = table.pin_display().screen(1) else {
            return;
        };
        if screen
            .labels
            .iter()
            .any(|label| label.image.as_deref() == Some(path))
        {
            p.renderer
                .ui_image(&format!("{IMAGE_PREFIX}{path}"), width, height, pixels);
            table.pin_display().media.borrow_mut().image_frames += 1;
        }
    });
}

#[wasm_bindgen(js_name=pinUpPack)]
pub fn pack() -> String {
    with_player(|p| {
        p.table
            .as_ref()
            .map(|t| t.pin_display().media.borrow().pack.clone())
    })
    .flatten()
    .unwrap_or_default()
}

#[wasm_bindgen(js_name=pinUpConfigure)]
pub fn configure(csv: &str, playlists: &str, screens: &str) {
    with_player(|p| {
        if let Some(t) = &p.table {
            let mut media = t.pin_display().media.borrow_mut();
            media.configure_volume(playlists, screens);
            media.configure(csv);
        }
    });
}

#[wasm_bindgen(js_name=pinUpClip)]
pub fn clip() -> String {
    with_player(|p| {
        p.table
            .as_ref()
            .map(|t| t.pin_display().media.borrow().descriptor().to_string())
    })
    .flatten()
    .unwrap_or_else(|| "null".into())
}

#[wasm_bindgen(js_name=pinUpFinished)]
pub fn finished(generation: u32) {
    with_player(|p| {
        if let Some(t) = &p.table {
            t.pin_display().media.borrow_mut().finished(generation)
        }
    });
}

#[wasm_bindgen(js_name=pinUpFrame)]
pub fn frame(generation: u32, pixels: &[u8]) {
    if pixels.len() != 480 * 270 * 4 {
        return;
    }
    with_player(|p| {
        let Some(t) = &p.table else {
            return;
        };
        let mut media = t.pin_display().media.borrow_mut();
        if generation != media.generation {
            return;
        }
        p.renderer.ui_image(VIDEO, 480, 270, pixels);
        media.frames += 1;
        media.ready = true;
    });
}

#[wasm_bindgen(js_name=scriptDisplayStats)]
pub fn stats() -> String {
    with_player(|p| {
        let t = p.table.as_ref()?;
        let (updates, done) = t.sequence_counts();
        let display = t.pin_display();
        let media = display.media.borrow();
        let screen = display.screen(1);
        Some(
            serde_json::json!({"updates":updates,"completed":done,"frames":media.frames,
                "clip":media.descriptor()["path"],"page":screen.as_ref().map(|s|s.page),
                "labels":screen.as_ref().map(|s|s.labels.len()),
                "captions":screentext(p),"imageFrames":media.image_frames,
                "spriteFrames":p.scripted_score.as_ref().map(|s|s.display.revision),
                "flex":t.flex_dmd().stats(),
                "flexFrames":p.flex_score.as_ref().map(|s|s.revision)
            })
            .to_string(),
        )
    })
    .flatten()
    .unwrap_or_default()
}

fn screentext(p: &super::Player) -> usize {
    p.interface
        .page
        .as_ref()
        .and_then(|p| p.frame.overlay_start.map(|i| p.frame.quads.len() - i))
        .unwrap_or(0)
}

pub fn compose(frame: &mut Frame, [x, y, w, h]: [f32; 4], display: &PinDisplay) {
    if let Some(index) = frame.overlay_start.take() {
        frame.quads.truncate(index);
    }
    frame.images.retain(|image| {
        image.key != VIDEO && image.key != "@score" && !image.key.starts_with(IMAGE_PREFIX)
    });
    let media = display.media.borrow();
    if media.ready {
        frame.image(VIDEO, Rect::new(x, y, w, h));
    }
    if media.hide_labels() {
        return;
    }
    let Some(screen) = display.screen(1) else {
        return;
    };
    let start = frame.quads.len();
    frame.overlay_start = Some(start);
    for label in &screen.labels {
        if label.text.is_empty() || (label.page >= 0 && label.page != screen.page) {
            continue;
        }
        if let Some(path) = &label.image {
            let [iw, ih] = [
                w * label.image_percent[0] / 100.,
                h * label.image_percent[1] / 100.,
            ];
            if iw > 0.
                && ih > 0.
                && let Some(([left, top], _)) =
                    label.layout(screen.page, display.now_ms(), [w, h], [iw, ih])
            {
                frame.image(
                    &format!("{IMAGE_PREFIX}{path}"),
                    Rect::new(
                        x + left.clamp(0., (w - iw).max(0.)),
                        y + top.clamp(0., (h - ih).max(0.)),
                        iw,
                        ih,
                    ),
                );
            }
            continue;
        }
        let width = GlyphAtlas::width_in_em(&label.text);
        if width <= 0. {
            continue;
        }
        let em = (label.size * 0.01 * h).min(w / width);
        if em <= 0. {
            continue;
        }
        let Some(([left, top], color)) =
            label.layout(screen.page, display.now_ms(), [w, h], [width * em, em])
        else {
            continue;
        };
        let [r, g, b, _] = color.to_le_bytes();
        let anchor = Vec2::new(x + left, y + top + em * 0.5);
        frame.text(
            &label.text,
            anchor + Vec2::splat(1.),
            false,
            em,
            w,
            [0, 0, 0, 235],
        );
        frame.text(&label.text, anchor, false, em, w, [r, g, b, 255]);
    }
    // Scroll transitions may cross the display edge. Clip glyphs and their atlas UVs together.
    for quad in &mut frame.quads[start..] {
        let Some(uv) = &mut quad.uv else {
            continue;
        };
        let bounds = &mut quad.bounds;
        let from = bounds.origin.max(Vec2::new(x, y));
        let to = (bounds.origin + bounds.size).min(Vec2::new(x + w, y + h));
        if (to - from).min_element() <= 0. {
            quad.rgba[3] = 0;
            continue;
        }
        uv.origin += (from - bounds.origin) / bounds.size * uv.size;
        uv.size *= (to - from) / bounds.size;
        bounds.origin = from;
        bounds.size = to - from;
    }
}
