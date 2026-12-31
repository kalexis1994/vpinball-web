use super::{
    model::{Model, bytes},
    page::Page,
};
use crate::{Rect, theme::*, widgets};

struct Row {
    title: String,
    detail: String,
    status: String,
    ok: bool,
    action: String,
    export: Option<usize>,
    thumbnail: Option<String>,
}

fn catalog(m: &Model) -> Vec<Row> {
    let query = m.search.trim().to_lowercase();
    let mut rows = vec![];
    for (index, t) in m.catalog.tables.iter().enumerate() {
        if !t.matches(&query) {
            continue;
        }
        let (status, ok) = m.catalog.status(&t.rom, None);
        let mut details = vec![bytes(t.file_size)];
        if let Some(machine) = &t.machine {
            let origin = machine.origin();
            if !origin.is_empty() {
                details.push(origin);
            }
            details.extend(machine.designers.iter().cloned());
        }
        if let Some(s) = &t.author {
            details.push(s.clone());
        }
        if let Some(s) = &t.version {
            details.push(s.clone());
        }
        rows.push(Row {
            title: t.title().to_owned(),
            detail: details.join(" · "),
            status,
            ok,
            thumbnail: (t.thumb_mime.is_some() || t.machine.is_some()).then(|| t.id.clone()),
            action: format!("drop-table:{index}"),
            export: (!t.file_name.to_ascii_lowercase().ends_with(".vpw")).then_some(index),
        });
    }
    for (index, pack) in m.catalog.packs.iter().enumerate() {
        if pack.to_lowercase().contains(&query) {
            rows.push(Row {
                title: pack.clone(),
                detail: "PinUp media".into(),
                status: "Stored locally".into(),
                ok: true,
                action: format!("drop-pack:{index}"),
                export: None,
                thumbnail: None,
            });
        }
    }
    for (index, rom) in m.catalog.roms.iter().enumerate() {
        if !rom.to_lowercase().contains(&query) {
            continue;
        }
        rows.push(Row {
            title: format!("{rom}.zip"),
            detail: "Firmware".into(),
            status: "Stored locally".into(),
            ok: true,
            action: format!("drop-rom:{index}"),
            export: None,
            thumbnail: None,
        });
    }
    rows
}

fn review(m: &Model) -> Vec<Row> {
    let Some(plan) = &m.review else {
        return vec![];
    };
    let mut rows = vec![];
    let mut add = |title: String, detail: String, status: String, ok: bool| {
        rows.push(Row {
            title,
            detail,
            status,
            ok,
            action: String::new(),
            export: None,
            thumbnail: None,
        })
    };
    for (title, set) in &plan.adopted {
        add(
            title.clone(),
            "Stored table".into(),
            format!("Matched to {set}"),
            true,
        );
    }
    for glass in &plan.backglasses {
        add(
            glass.name.clone(),
            format!("{} · {}", bytes(glass.size), glass.origin),
            "DirectB2S".into(),
            true,
        );
    }
    for item in plan.tables.iter().chain(&plan.roms) {
        let (status, ok) = if let Some(error) = &item.error {
            (error.clone(), false)
        } else if let Some(rom) = &item.rom {
            m.catalog.status(rom, Some(!item.waiting))
        } else if item.unclaimed {
            ("Unmatched ROM".into(), false)
        } else {
            ("ROM set".into(), true)
        };
        let replaces = if item.replaces { "Replaces · " } else { "" };
        add(
            item.name.clone(),
            format!("{replaces}{} · {}", bytes(item.size), item.origin),
            status,
            ok,
        );
    }
    for (set, table, asks) in &plan.alternates {
        add(
            set.clone(),
            table.clone(),
            format!("Different revision · needs {asks}"),
            false,
        );
    }
    for error in &plan.errors {
        add("Import error".into(), String::new(), error.clone(), false);
    }
    for (index, pack) in plan.packs.iter().enumerate().rev() {
        let selectable = pack.layouts.len() > 1;
        rows.insert(
            0,
            Row {
                title: pack.name.clone(),
                detail: format!("PinUp · {} · {}", bytes(pack.size), pack.origin),
                status: pack
                    .layouts
                    .get(pack.selected)
                    .cloned()
                    .unwrap_or_else(|| "PinUp media".into()),
                action: if selectable {
                    format!("layout:{index}")
                } else {
                    String::new()
                },
                export: None,
                ok: true,
                thumbnail: None,
            },
        );
    }
    rows
}

pub(super) fn draw(p: &mut Page, m: &Model, index: usize) {
    let reviewing = m.review.is_some();
    p.modal = reviewing;
    if reviewing {
        p.header();
        p.nodes.iter_mut().find(|n| n.id == "back").unwrap().label = "Back to content".into();
    } else {
        p.header_action("home", "Library", "Back to settings");
    }
    let col = p.column();
    let x = col.origin.x;
    let w = col.size.x;
    let bottom = col.size.y - 31.;
    if m.catalog.unavailable {
        p.text("Local storage unavailable", Rect::new(x, 96., w, 44.), SUN);
        return;
    }
    let rows = if reviewing { review(m) } else { catalog(m) };
    let mut y = 98.;
    if reviewing {
        let plan = m.review.as_ref().unwrap();
        let count = plan.tables.len() + plan.roms.len() + plan.packs.len() + plan.backglasses.len();
        p.button("cancel", "Cancel", Rect::new(x, y, w * 0.36, 42.), false);
        if count > 0 {
            p.button(
                "apply",
                &format!("Add all ({count})"),
                Rect::new(x + w * 0.39, y, w * 0.61, 42.),
                true,
            );
        }
    } else {
        p.search(&m.search, Rect::new(x, y, w - 138., 42.));
        p.button(
            "files",
            if m.catalog.bundles_only {
                "Add VPB"
            } else {
                "Add files"
            },
            Rect::new(x + w - 126., y, 126., 42.),
            true,
        );
        p.nodes.last_mut().unwrap().role = "file";
    }
    y += 52.;
    if let Some(error) = m.errors.first() {
        p.text(error, Rect::new(x, y, w - 88., 36.), SUN);
        p.button(
            "dismiss",
            "Dismiss",
            Rect::new(x + w - 85., y, 85., 36.),
            false,
        );
        y += 42.;
    }
    if !reviewing && bottom - y > 134. {
        let tip = if m.catalog.bundles_only {
            "VPB bundles with embedded ROMs"
        } else if m.catalog.loose_only {
            "VPX, VPB and ROM files only"
        } else {
            "Drop VPX, VPB and ZIP files here"
        };
        let usage = if w > 550. && m.catalog.quota > 0 {
            format!(
                "    /    {} of {}",
                bytes(m.catalog.usage),
                bytes(m.catalog.quota)
            )
        } else {
            String::new()
        };
        p.text(&format!("{tip}{usage}"), Rect::new(x, y, w, 26.), MUTED);
        y += 32.;
    }
    if rows.is_empty() {
        let empty = if !m.search.is_empty() {
            "No matching files"
        } else if reviewing {
            "No importable files"
        } else {
            "Your library is empty"
        };
        p.text(empty, Rect::new(x, y, w, 48.), PAPER);
        return;
    }
    p.start_body();
    let stacked = w < 560. && rows.iter().any(|row| row.export.is_some());
    let step = (if stacked {
        140_f32
    } else if w < 500. {
        110.
    } else {
        96.
    })
    .min((bottom - y).max(70.));
    let range = p.page_range(index, rows.len(), ((bottom - y) / step) as usize);
    for (line, i) in range.enumerate() {
        let row = &rows[i];
        let top = y + line as f32 * step;
        let b = Rect::new(x, top, w, step - 9.);
        widgets::plate(&mut p.frame, b, 8., PANEL);
        let ink = if row.ok { MINT } else { SUN };
        p.frame
            .fill(Rect::new(x + 5., top + 10., 3., b.size.y - 20.), 1., ink);
        let mut left = x + 18.;
        if let Some(id) = &row.thumbnail
            && w > 630.
        {
            p.node(
                id,
                &row.title,
                "image",
                Rect::new(left, top + 6., 92., b.size.y - 12.),
            );
            p.frame
                .image(id, Rect::new(left, top + 6., 92., b.size.y - 12.));
            left += 106.;
        }
        let stacked_actions = stacked && row.export.is_some();
        let available = x + w
            - left
            - if row.action.is_empty() || stacked_actions {
                14.
            } else if row.export.is_some() {
                278.
            } else {
                112.
            };
        p.frame.line(
            &row.title,
            Rect::new(left, top + 7., available, 24.),
            17.,
            PAPER,
        );
        p.frame.line(
            &row.detail,
            Rect::new(left, top + 32., available, 20.),
            12.,
            MUTED,
        );
        let status = Rect::new(
            left,
            top + 54.,
            if w < 500. {
                x + w - left - 12.
            } else {
                available
            },
            28.,
        );
        p.frame.line(&row.status, status, 12., ink);
        p.node(
            "",
            &row.title,
            "text",
            Rect::new(left, top + 6., available, 26.),
        );
        p.node("", &row.status, if row.ok { "ok" } else { "warn" }, status);
        let button_y = if stacked_actions {
            top + step - 58.
        } else {
            top + 11.
        };
        if let Some(table) = row.export {
            let bx = if stacked_actions { left } else { x + w - 266. };
            p.button(
                &format!("export:{table}"),
                "Export as Bundle",
                Rect::new(bx, button_y, x + w - 108. - bx, 42.),
                false,
            );
            p.nodes.last_mut().unwrap().label = format!("Export as Bundle · {}", row.title);
        }
        if !row.action.is_empty() {
            let layout = row.action.starts_with("layout:");
            p.button(
                &row.action,
                if layout { "Next layout" } else { "Remove" },
                Rect::new(x + w - 100., button_y, 86., 42.),
                false,
            );
            p.nodes.last_mut().unwrap().label = if layout {
                format!("Next layout for {} · {}", row.title, row.status)
            } else {
                format!("Remove {}", row.title)
            };
        }
    }
    p.pager(Rect::new(x, bottom + 4., w, 44.));
}
