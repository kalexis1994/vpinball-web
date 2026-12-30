//! The same graphics panel is available before launch and during pause.
use super::{model::Model, page::Page};
use crate::{Icon, Rect, graphics::Graphics, theme::*, widgets};
use vpw_math::Vec2;

pub(super) fn draw(p: &mut Page, m: &Model, page: usize, paused: bool) {
    p.header();
    p.nodes.iter_mut().find(|n| n.id == "back").unwrap().label = if paused {
        "Back to pause"
    } else {
        "Back to settings"
    }
    .into();
    let column = p.column();
    let (x, w) = (column.origin.x, column.size.x);
    let graphics = Graphics::read(&m.settings);
    let flat = m.settings["flat"].as_bool().unwrap_or(false);
    let mut custom = true;
    let width = (w - 12.) / 3.;
    for (i, (name, preset)) in Graphics::PRESETS.into_iter().enumerate() {
        let selected = !flat && graphics == preset;
        custom &= !selected;
        let rect = Rect::new(x + (width + 6.) * i as f32, 94., width, 44.);
        p.button(&format!("graphics:{name}"), name, rect, selected);
        p.nodes.last_mut().unwrap().checked = Some(selected);
        if selected {
            p.frame.fill(
                Rect::new(rect.origin.x + 6., 141., width - 12., 3.),
                0.,
                ICE,
            );
        }
    }
    let note = if flat {
        "CUSTOM  /  View changes rebuild flat mode"
    } else if custom && graphics.adaptive && graphics.reflections {
        "CUSTOM  /  Auto resolution and reflections"
    } else if custom && graphics.adaptive {
        "CUSTOM  /  Auto resolution"
    } else if custom {
        "CUSTOM  /  Saved automatically"
    } else if graphics.adaptive && graphics.reflections {
        "AUTO  /  Resolution and reflections may drop"
    } else if graphics.adaptive {
        "AUTO  /  Resolution may drop"
    } else {
        "Saved automatically"
    };
    p.text(note, Rect::new(x + 4., 149., w - 8., 22.), MUTED);
    let rows = [
        ("resolution", "Render resolution", None),
        ("adaptive", "Adaptive resolution", Some(graphics.adaptive)),
        ("shadows", "Dynamic shadows", Some(graphics.shadows)),
        ("occlusion", "Ambient occlusion", Some(graphics.occlusion)),
        (
            "reflections",
            "Playfield reflections",
            Some(graphics.reflections),
        ),
        ("indirect", "Indirect lighting", Some(graphics.indirect)),
        ("bloom", "Bloom", Some(graphics.bloom)),
        ("tone", "Tone mapping", None),
        ("exposure", "HDR exposure", None),
        ("flat", "Flat renderer", Some(flat)),
    ];
    p.start_body();
    let bottom = column.size.y - 24.;
    let start = 178.;
    let columns = if w >= 620. { 2 } else { 1 };
    let available = column.size.y + 6. - start;
    let per_column = (available / 46.).floor() as usize;
    let pages = per_column * columns < rows.len();
    let height = if pages { bottom - start } else { available };
    let capacity = ((height / 46.).floor() as usize).max(1);
    let step = (height / capacity.min(rows.len().div_ceil(columns)) as f32).clamp(42., 58.);
    let width = (w + 8.) / columns as f32 - 8.;
    let range = p.page_range(page, rows.len(), capacity * columns);
    for (i, index) in range.enumerate() {
        let (id, label, checked) = rows[index];
        let key = format!("graphics:{id}");
        let left = x + (i % columns) as f32 * (width + 8.);
        let top = start + (i / columns) as f32 * step;
        let rect = Rect::new(left, top, width, step - 5.);
        let disabled = id == "occlusion" && m.occlusion_unavailable;
        p.setting_row(&key, rect, disabled);
        let inset = if disabled { 34. } else { 13. };
        p.frame.line(
            label,
            Rect::new(left + inset, top, width - inset - 93., rect.size.y),
            15.,
            if disabled { MUTED } else { PAPER },
        );
        let mut description = label.to_owned();
        if disabled {
            p.frame.icon(
                Icon::Lock,
                Vec2::new(left + 18., top + rect.size.y * 0.5),
                19.,
                MUTED,
            );
            p.frame.label(
                "Unavailable",
                Rect::new(left + width - 96., top, 90., rect.size.y),
                13.,
                MUTED,
            );
            p.node(&key, "Ambient occlusion unavailable", "button", rect)
                .disabled = true;
            continue;
        }
        if let Some(on) = checked {
            widgets::switch(
                &mut p.frame,
                Vec2::new(left + width - 42., top + rect.size.y * 0.5),
                1.,
                on,
            );
        } else {
            let value = match id {
                "resolution" => format!("{}%", graphics.resolution),
                "exposure" => format!("{}%", graphics.exposure),
                _ => format!("{:?}", graphics.tone_curve),
            };
            p.frame.label(
                &value,
                Rect::new(left + width - 96., top, 90., rect.size.y),
                14.,
                ICE,
            );
            description.push_str(&format!(" {value}"));
        }
        p.node(&key, &description, "button", rect).checked = checked;
    }
    p.pager(Rect::new(x, bottom, w, 44.));
}
