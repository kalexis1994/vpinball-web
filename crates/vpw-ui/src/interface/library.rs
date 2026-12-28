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
    thumbnail: Option<String>,
}

fn catalog(m: &Model, play: bool) -> Vec<Row> {
    let query = m.search.to_lowercase();
    let mut rows = vec![];
    for (index, t) in m.catalog.tables.iter().enumerate() {
        if !query.is_empty()
            && !format!(
                "{} {} {}",
                t.title(),
                t.file_name,
                t.author.as_deref().unwrap_or_default()
            )
            .to_lowercase()
            .contains(&query)
        {
            continue;
        }
        let (status, ok) = m.catalog.status(&t.rom, None);
        let mut details = vec![bytes(t.file_size)];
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
            thumbnail: t.thumb_mime.as_ref().map(|_| t.id.clone()),
            action: format!("{}:{index}", if play { "launch" } else { "drop-table" }),
        });
    }
    if !play {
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
                thumbnail: None,
            });
        }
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
    rows
}

pub(super) fn draw(p: &mut Page, m: &Model, index: usize, play: bool) {
    let reviewing = m.review.is_some();
    p.modal = reviewing;
    p.header();
    let col = p.column();
    let x = col.origin.x;
    let w = col.size.x;
    let bottom = col.size.y - 31.;
    if m.catalog.unavailable {
        p.text("Local storage unavailable", Rect::new(x, 96., w, 44.), SUN);
        return;
    }
    let rows = if reviewing {
        review(m)
    } else {
        catalog(m, play)
    };
    let mut y = 98.;
    if reviewing {
        let plan = m.review.as_ref().unwrap();
        let count = plan.tables.len() + plan.roms.len();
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
        let add = !play || m.catalog.tables.is_empty();
        let b = Rect::new(x, y, w - if add { 138. } else { 0. }, 42.);
        widgets::plate(
            &mut p.frame,
            b,
            6.,
            if p.focus == "search" { ICE } else { LINE },
        );
        widgets::plate(&mut p.frame, b.expand(-1.), 5., PANEL);
        p.frame.line(
            if m.search.is_empty() {
                "Search"
            } else {
                &m.search
            },
            b.expand(-10.),
            14.,
            PAPER,
        );
        p.node("search", "Search tables", "search", b).value = Some(m.search.clone());
        if add {
            let b = Rect::new(x + w - 126., y, 126., 42.);
            p.button(
                if play { "content" } else { "files" },
                if play { "Go to Content" } else { "Add files" },
                b,
                true,
            );
            if !play {
                p.nodes.last_mut().unwrap().role = "file";
            }
        }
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
    if !play && !reviewing && bottom - y > 134. {
        let tip = if m.catalog.loose_only {
            "Loose VPX and ROM files only"
        } else {
            "Drop VPX tables and ZIP files here"
        };
        let usage = if w > 550. {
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
    let step = (if w < 500. { 110_f32 } else { 96. }).min((bottom - y).max(70.));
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
            && w > 530.
        {
            p.node(
                id,
                &row.title,
                "image",
                Rect::new(left, top + 6., 92., b.size.y - 12.),
            );
            p.frame
                .images
                .push((id.clone(), Rect::new(left, top + 6., 92., b.size.y - 12.)));
            left += 106.;
        }
        let available = x + w - left - if row.action.is_empty() { 14. } else { 112. };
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
        if !row.action.is_empty() {
            p.button(
                &row.action,
                if play { "Play" } else { "Remove" },
                Rect::new(x + w - 100., top + 11., 86., 42.),
                play && line == 0,
            );
            if !play {
                p.nodes.last_mut().unwrap().label = format!("Remove {}", row.title);
            }
        }
    }
    p.pager(Rect::new(x, bottom + 4., w, 36.));
}
