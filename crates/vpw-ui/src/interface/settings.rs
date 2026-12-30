//! Settings and binding rules shared by desktop, touch and controller navigation.
use super::{Interface, audio, page::Page};
use crate::{GlyphAtlas, Icon, Rect, theme::*, widgets};
use serde_json::{Value, json};
use vpw_math::Vec2;

const CONTROLS: [(&str, &str, &str, u32); 9] = [
    ("leftFlipper", "Left flipper", "KeyZ", 4),
    ("rightFlipper", "Right flipper", "KeyM", 5),
    ("plunger", "Plunger", "Space", 0),
    ("nudgeLeft", "Nudge left", "ArrowLeft", 14),
    ("nudgeRight", "Nudge right", "ArrowRight", 15),
    ("nudgeCenter", "Nudge forward", "ArrowUp", 12),
    ("coin", "Insert coin", "Digit5", 8),
    ("start", "Start", "Digit1", 9),
    ("newBall", "New ball", "Enter", 3),
];

const VIDEO: [(&str, &str, &[&str]); 4] = [
    ("camera", "Camera", &["front", "perspective", "overhead"]),
    ("environment", "Environment", &["table", "bar"]),
    ("scoreSide", "Score side", &["left", "right"]),
    (
        "scoreDock",
        "Phone score dock",
        &["top", "bottom", "hidden"],
    ),
];
pub const TABS: [(&str, &str); 4] = [
    ("keys", "Keys"),
    ("pad", "Gamepad"),
    ("view", "View"),
    ("sound", "Sound"),
];

pub fn bind(settings: &mut Value, group: &str, key: &str, value: Value) {
    let empty = if group == "keys" {
        json!("")
    } else {
        Value::Null
    };
    for (id, _, _, _) in CONTROLS {
        if settings[group][id] == value {
            settings[group][id] = empty.clone();
        }
    }
    settings[group][key] = value;
}

pub fn change(settings: &mut Value, id: &str, value: Option<f64>) {
    if id == "keys" || id == "pad" {
        for (action, _, key, button) in CONTROLS {
            settings[id][action] = if id == "keys" {
                json!(key)
            } else {
                json!(button)
            };
        }
    }
    if let Some((_, _, values)) = VIDEO.iter().find(|(key, _, _)| *key == id) {
        let next = values
            .iter()
            .position(|v| settings[id] == *v)
            .map_or(0, |i| (i + 1) % values.len());
        settings[id] = json!(values[next]);
    }
    if let Some(level) = value.and_then(|level| audio::level(id, level)) {
        settings[id] = json!(level);
    }
}

/// Share one type size across the row. Longer labels can borrow space from
/// shorter ones before the controls need to wrap onto a second row.
fn navigation(p: &mut Page, column: Rect, tab: &str) -> f32 {
    const GAP: f32 = 6.;
    let [keys, gamepad, view, sound] = TABS;
    let items = [keys, gamepad, view, sound, ("graphics", "Graphics")];
    let per_row = if column.size.x < 328. && p.frame.size.y >= 360. {
        3
    } else {
        items.len()
    };
    let mut y = 94.;
    for row in items.chunks(per_row) {
        let count = row.len() as f32;
        let available = column.size.x - (count - 1.) * GAP;
        let units: f32 = row
            .iter()
            .map(|(_, label)| GlyphAtlas::width_in_em(label))
            .sum();
        let em = ((available - count * 15.) / units).min(14.);
        let padding = (available - units * em) / count;
        let mut x = column.origin.x;
        for &(id, label) in row {
            let width = if available / count >= 90. {
                available / count
            } else {
                GlyphAtlas::width_in_em(label) * em + padding
            };
            let rect = Rect::new(x, y, width, 44.);
            let action = if id == "graphics" {
                id.to_owned()
            } else {
                format!("tab:{id}")
            };
            let icon = match id {
                "keys" => Icon::Keyboard,
                "pad" => Icon::Gamepad,
                "view" => Icon::Camera,
                "sound" => Icon::Speaker,
                _ => Icon::Display,
            };
            let state = p.button_state(&action, id == tab);
            let start = p.frame.quads.len();
            widgets::button(&mut p.frame, rect, state);
            if column.size.x < 580. {
                let center = Vec2::new(x + width * 0.5, y + state.travel());
                p.frame
                    .icon(icon, center + Vec2::Y * 13., 21., state.icon_ink());
                p.frame.text(
                    label,
                    center + Vec2::Y * 32.,
                    true,
                    em.min(13.),
                    width - 8.,
                    state.ink(),
                );
            } else {
                widgets::button_label(&mut p.frame, rect, state, Some(icon), label, em);
            }
            p.controls.button(rect, start..p.frame.quads.len());
            p.node(&action, label, "button", rect).checked =
                (id != "graphics").then_some(id == tab);
            if id == tab {
                p.selection_line(Rect::new(x + 7., y + 46., width - 14., 2.));
            }
            x += width + GAP;
        }
        y += 54.;
    }
    y
}

pub fn draw(p: &mut Page, ui: &Interface) {
    let (m, tab, capture, page) = (&ui.model, ui.tab.as_str(), ui.capture.as_deref(), ui.index);
    p.header_action("content", "Content", "Back to the menu");
    let b = p.column();
    let x = b.origin.x;
    let w = b.size.x;
    let start = navigation(p, b, tab);
    p.start_body();
    let bottom = b.size.y - 28.;
    let count = match tab {
        "view" => VIDEO.len(),
        "sound" => audio::CHANNELS.len(),
        _ => CONTROLS.len() + 1,
    };
    // Fit another row when possible without shrinking controls below 44 px
    // or crowding the volume meter. Keep the normal spacing on tall screens.
    let (minimum_step, normal_step) = if tab == "sound" {
        (76., 86.)
    } else {
        (50., 54.)
    };
    let available = bottom - start;
    let rows = ((available / minimum_step) as usize).clamp(1, count);
    let step = (available / rows as f32).clamp(minimum_step, normal_step);
    let columns = if w >= 620. && count > rows { 2 } else { 1 };
    let row_width = (w + 8.) / columns as f32 - 8.;
    let range = p.page_range(page, count, rows * columns);
    for (line, index) in range.enumerate() {
        if line % columns == 0 {
            p.controls.rows.push(p.frame.quads.len());
        }
        let y = start + (line / columns) as f32 * step;
        let x = x + (line % columns) as f32 * (row_width + 8.);
        let w = row_width;
        let row = Rect::new(x, y, w, step - 6.);
        if tab == "sound" {
            audio::control(p, ui, index, row);
            continue;
        }
        if tab != "view" && index == CONTROLS.len() {
            p.button(&format!("set:{tab}"), "Restore defaults", row, false);
            continue;
        }
        let (key, label, value) = if tab == "view" {
            let (id, title, _) = VIDEO[index];
            let text = m.settings[id].as_str().unwrap_or_default().to_uppercase();
            (format!("set:{id}"), title, text)
        } else {
            let (id, label, _, _) = CONTROLS[index];
            let v = &m.settings[tab][id];
            let text = if capture == Some(id) {
                "PRESS INPUT".to_owned()
            } else if let Some(i) = v.as_i64() {
                format!("Pad {i}")
            } else {
                v.as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Unbound")
                    .to_owned()
            };
            (format!("bind:{id}"), label, text)
        };
        p.setting_row(&key, row, false);
        p.frame.line(
            label,
            Rect::new(x + 14., y, w * 0.55 - 14., row.size.y),
            15.,
            PAPER,
        );
        let checked = key
            .strip_prefix("set:")
            .and_then(|k| m.settings[k].as_bool());
        if let Some(on) = checked {
            p.switch(&key, Vec2::new(x + w - 44., y + row.size.y * 0.5), on);
        } else {
            p.frame.label(
                &value,
                Rect::new(x + w * 0.56, y, w * 0.43 - 8., row.size.y),
                14.,
                ICE,
            );
        }
        p.node(&key, &format!("{label} {value}"), "button", row)
            .checked = checked;
    }
    p.controls.rows.push(p.frame.quads.len());
    if tab == "sound" && bottom - (start + step * rows as f32) >= 32. {
        audio::hint(p, start + step * rows as f32);
    }
    p.capture = capture.is_some();
    p.button("about", "About", Rect::new(x, bottom, 88., 42.), false);
    // On narrow screens reserve the left edge for About instead of centering the pager.
    let inset = if w < 380. { 96. } else { 0. };
    p.pager(Rect::new(x + inset, bottom, w - inset, 42.));
}
