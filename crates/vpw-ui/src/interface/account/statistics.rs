use super::Page;
use crate::{Rect, theme::*, widgets};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Statistics {
    duration_ms: u64,
    entries: usize,
    records: usize,
    view: String,
    page: usize,
    page_size: usize,
    rows: Vec<Row>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Row {
    title: String,
    day: String,
    duration_ms: u64,
    score: Option<u64>,
    outcome: String,
}

fn play_time(ms: u64) -> String {
    let seconds = ms / 1000;
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

pub(in crate::interface) fn points(value: u64) -> String {
    let digits = value.to_string();
    let mut result = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            result.push(',');
        }
        result.push(digit);
    }
    result
}

pub(super) fn draw(page: &mut Page, stats: &Statistics) {
    let col = page.column_with_limit(620.);
    let width = col.size.x;
    let left = col.origin.x;
    let height = (page.frame.size.y - 94.).clamp(190., 526.);
    let top = 84. + ((page.frame.size.y - 84. - height) * 0.5).max(0.);
    let row = |y: f32, h: f32| Rect::new(left, top + y * height, width, h * height);
    let records = stats.view == "records";
    let total = format!(
        "Play time  {}    /    {} entries",
        play_time(stats.duration_ms),
        stats.entries
    );
    let heading = row(0., 0.085);
    page.frame.label(&total, heading, 16., ICE);
    page.node("", &total, "heading", heading);
    let mut tab = row(0.095, 0.105);
    tab.size.x = (width - 8.) / 2.;
    for (key, label, active) in [
        ("history", "History", !records),
        ("records", "Personal bests", records),
    ] {
        page.button(&format!("account:games:{key}:0"), label, tab, active);
        page.nodes.last_mut().unwrap().checked = Some(active);
        tab.origin.x += tab.size.x + 8.;
    }
    if stats.rows.is_empty() {
        let hint = if records {
            "No completed scores yet"
        } else {
            "No games recorded yet"
        };
        let bounds = row(0.42, 0.15);
        page.frame.label(hint, bounds, 15., MUTED);
        page.node("", hint, "text", bounds);
    }
    for (index, entry) in stats.rows.iter().take(5).enumerate() {
        let bounds = row(0.22 + index as f32 * 0.129, 0.12);
        widgets::plate(&mut page.frame, bounds, 6., PANEL);
        let line = |x: f32, y: f32, w: f32| {
            Rect::new(
                left + 8. + x * (width - 16.),
                bounds.origin.y + y * bounds.size.y,
                w * (width - 16.),
                bounds.size.y * 0.5,
            )
        };
        let status = match entry.outcome.as_str() {
            "quit" => "Left early",
            "session" => "Session",
            _ => "Finished",
        };
        let details = if records {
            entry.day.clone()
        } else {
            format!(
                "{}   {}   {status}",
                entry.day,
                play_time(entry.duration_ms)
            )
        };
        let score = entry.score.map_or_else(|| "No score".to_owned(), points);
        let font = (bounds.size.y * 0.38).clamp(10., 15.);
        page.frame
            .line(&entry.title, line(0., 0., 0.63), font, PAPER);
        page.frame.label(
            &score,
            line(0.64, 0., 0.36),
            font,
            if entry.score.is_some() { SUN } else { MUTED },
        );
        page.frame
            .line(&details, line(0., 0.5, 1.), font.min(12.), MUTED);
        page.node(
            "",
            &format!("{}  {score}  {details}", entry.title),
            "text",
            bounds,
        );
    }
    let count = if records {
        stats.records
    } else {
        stats.entries
    };
    let pages = count.div_ceil(stats.page_size.max(1)).max(1);
    let mut footer = row(0.88, 0.11);
    footer.size.x = width * 0.34;
    page.button("account:open", "Profile", footer, false);
    let mut slot = footer;
    slot.size.x = width * 0.19;
    slot.origin.x = left + width * 0.38;
    let action = |i| format!("account:games:{}:{i}", stats.view);
    if stats.page > 0 {
        page.button(&action(stats.page - 1), "Prev", slot, false);
    }
    slot.origin.x = left + width * 0.595;
    let counter = format!("{} / {pages}", stats.page + 1);
    page.frame.label(&counter, slot, 13., PAPER);
    page.node("", &counter, "text", slot);
    slot.origin.x = left + width * 0.81;
    if stats.page + 1 < pages {
        page.button(&action(stats.page + 1), "Next", slot, false);
    }
}
