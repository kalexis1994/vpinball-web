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
        p.table.as_ref().and_then(|t| {
            let pack = t.pin_display().media.borrow().pack.clone();
            if pack.is_empty() {
                t.flex_dmd().project_key()
            } else {
                Some(pack)
            }
        })
    })
    .flatten()
    .unwrap_or_default()
}

#[wasm_bindgen(js_name=pinUpConfigure)]
pub fn configure(csv: &str, playlists: &str, screens: &str, displays: &str, option: &str) {
    with_player(|p| {
        if let Some(t) = &p.table {
            let mut media = t.pin_display().media.borrow_mut();
            media.configure_volume(playlists, screens);
            media.configure(csv);
            media.configure_score(displays, screens, option);
            if media.panels.contains_key(&2) {
                let topper = media.separate_topper();
                // The pack replaces the generated artwork, including its score opening.
                p.interface.state.model.score_window = None;
                p.interface.state.model.backglass_aspect =
                    Some(if topper { 16. / 13.5 } else { 16. / 9. });
                if p.interface.page.as_ref().is_some_and(|page| page.live) {
                    p.interface.page = Some(p.interface.state.page());
                }
            }
        }
    });
}

#[wasm_bindgen(js_name=pinUpScreens)]
pub fn screens() -> String {
    with_player(|p| {
        let media = p.table.as_ref()?.pin_display().media.borrow();
        Some(serde_json::json!(media.panels.keys().collect::<Vec<_>>()).to_string())
    })
    .flatten()
    .unwrap_or_else(|| "[]".into())
}

#[wasm_bindgen(js_name=pinUpClip)]
pub fn clip(screen: u32) -> String {
    with_player(|p| {
        p.table.as_ref().and_then(|t| {
            Some(
                t.pin_display()
                    .media
                    .borrow_mut()
                    .channel(screen)?
                    .descriptor()
                    .to_string(),
            )
        })
    })
    .flatten()
    .unwrap_or_else(|| "null".into())
}

#[wasm_bindgen(js_name=pinUpFinished)]
pub fn finished(generation: u32, screen: u32) {
    with_player(|p| {
        if let Some(t) = &p.table
            && let Some(channel) = t.pin_display().media.borrow_mut().channel(screen)
        {
            channel.finished(generation);
        }
    });
}

#[wasm_bindgen(js_name=pinUpFrame)]
pub fn frame(generation: u32, pixels: &[u8], screen: u32, still: bool) {
    if pixels.len() != 480 * 270 * 4 {
        return;
    }
    with_player(|p| {
        let Some(t) = &p.table else {
            return;
        };
        let mut root = t.pin_display().media.borrow_mut();
        let Some(media) = root.channel(screen) else {
            return;
        };
        if generation != media.generation {
            return;
        }
        let key = if screen == 1 {
            VIDEO.into()
        } else {
            format!("@pup-panel/{screen}")
        };
        p.renderer.ui_image(&key, 480, 270, pixels);
        media.frames += 1;
        media.ready = true;
        if still && p.flex_score.is_some() {
            root.inspect_overlay(screen, pixels);
        }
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
        let images = p.interface.page.as_ref().map(|page| &page.frame.images);
        let bounds = |key: &str| {
            let rect = images?.iter().find(|i| i.key == key)?.bounds;
            Some([rect.origin.x, rect.origin.y, rect.size.x, rect.size.y])
        };
        Some(
            serde_json::json!({"updates":updates,"completed":done,"frames":media.frames,
                "composition":{
                    "cabinet":p.renderer.cabinet_media_stats(),
                    "glass":bounds("@pup-panel/2"), "score":bounds("@score"),
                    "window":p.interface.state.model.pup_score_window,
                    "scoreCount":images.map(|list|list.iter().filter(|i|i.key=="@score").count()),
                    "scoreLast":images.and_then(|list|list.last()).is_some_and(|i|i.key=="@score")
                },
                "panels":media.panels.iter().map(|(id,p)|serde_json::json!({
                    "id":id,"parent":p.parent,"rect":p.rect,"frames":p.channel.frames,
                    "clip":p.channel.descriptor()["path"]
                })).collect::<Vec<_>>(),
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

pub fn compose_panels(frame: &mut Frame, display: &PinDisplay) {
    let media = display.media.borrow();
    if media.panels.is_empty() {
        return;
    }
    frame.images.retain(|i| !i.key.starts_with("@pup-panel/"));
    let Some(glass) = frame
        .images
        .iter()
        .find(|i| i.key == vpw_ui::interface::BACKGLASS_IMAGE)
    else {
        return;
    };
    append_panels(frame, display, glass.bounds);
}

pub fn compose_cabinet(
    renderer: &mut vpw_render::TableRenderer,
    display: &PinDisplay,
    window: Option<[f32; 4]>,
) {
    let media = display.media.borrow();
    if !media.panels.contains_key(&2)
        || !media
            .panels
            .values()
            .any(|panel| panel.parent == 2 && panel.channel.ready)
    {
        return;
    }
    // The pack parser accepts up to eight auxiliary screens in stable order.
    let layers = media.panels.values().fold(0u8, |mask, panel| {
        (mask << 1) | u8::from(panel.channel.ready)
    });
    let Some(size) = renderer.cabinet_media_layout(layers, window) else {
        return;
    };
    let mut frame = Frame::new(size);
    frame.fill(Rect::new(0., 0., size.x, size.y), 0., [0, 0, 0, 255]);
    let aspect = if media.separate_topper() {
        16. / 13.5
    } else {
        16. / 9.
    };
    let [x, y, w, h] = vpw_ui::interface::fit_score([0., 0., size.x, size.y], aspect);
    append_panels(&mut frame, display, Rect::new(x, y, w, h));
    if let Some([left, top, width, height]) = window {
        let aperture = [x + left * w, y + top * h, width * w, height * h];
        let score = vpw_ui::interface::fit_score(aperture, 4.);
        let [sx, sy, sw, sh] = score;
        frame.image("@score", Rect::new(sx, sy, sw, sh));
        vpw_ui::interface::matte_score(&mut frame, aperture, score);
    }
    renderer.set_cabinet_media(frame, layers, window);
}

fn append_panels(frame: &mut Frame, display: &PinDisplay, bounds: Rect) {
    let media = display.media.borrow();
    let separate = media.separate_topper();
    // Fit a separate topper and backglass into the available side column.
    let height = (bounds.size.x * 9. / 16.).min(bounds.size.y / if separate { 1.5 } else { 1. });
    let width = height * 16. / 9.;
    for foreground in [false, true] {
        for (id, panel) in &media.panels {
            if !panel.channel.ready || panel.foreground != foreground {
                continue;
            }
            let h = if panel.parent == 0 {
                height * 0.5
            } else {
                height
            };
            let w = if panel.parent == 0 {
                width * 0.5
            } else {
                width
            };
            let x = bounds.origin.x + (bounds.size.x - w) * 0.5;
            let y =
                bounds.origin.y + bounds.size.y - height - if panel.parent == 0 { h } else { 0. };
            let [left, top, sx, sy] = panel.rect;
            frame.image(
                &format!("@pup-panel/{id}"),
                Rect::new(x + left * w, y + top * h, sx * w, sy * h),
            );
        }
    }
    // Match PUPManager::RenderDisplays after video and artwork composition.
    if let Some(index) = frame.images.iter().position(|image| image.key == "@score") {
        let score = frame.images.remove(index);
        frame.images.push(score);
    }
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
