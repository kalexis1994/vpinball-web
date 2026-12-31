use super::{Page, statistics::points};
use crate::{Icon, Rect, theme::*, widgets};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Rankings {
    title: String,
    index: usize,
    count: usize,
    local_id: String,
    latest: String,
    period: String,
    personal: Option<PersonalRank>,
    rows: Vec<Standing>,
}

#[derive(Deserialize)]
struct PersonalRank {
    place: usize,
    score: u64,
    gap: Option<u64>,
}

#[derive(Deserialize)]
struct Standing {
    place: usize,
    nickname: String,
    score: u64,
    mine: u8,
}

pub(super) fn draw(page: &mut Page, board: &Rankings) {
    let col = page.column_with_limit(620.);
    let height = (page.frame.size.y - 94.).clamp(190., 560.);
    let top = 84. + ((page.frame.size.y - 84. - height) * 0.5).max(0.);
    let slot = |x: f32, y: f32, w: f32, h: f32| {
        Rect::new(
            col.origin.x + x * col.size.x,
            top + y * height,
            w * col.size.x,
            h * height,
        )
    };
    let count = board.count.max(1);
    let period = match board.period.as_str() {
        "month" => "month",
        "week" => "week",
        _ => "all",
    };
    let action = |index| {
        let base = format!("account:rankings:{}", index % count);
        if period == "all" {
            base
        } else {
            format!("{base}:{period}")
        }
    };
    let heading = slot(0., 0., 1., 0.08);
    page.frame.label(&board.title, heading, 17., ICE);
    page.node("", &board.title, "heading", heading);
    let margin = if count > 1 { 0.145 } else { 0. };
    if count > 1 {
        for (index, x, icon, label) in [
            (
                board.index + count - 1,
                0.,
                Icon::Previous,
                "Previous table",
            ),
            (board.index + 1, 0.87, Icon::Next, "Next table"),
        ] {
            let bounds = slot(x, 0.085, 0.13, 0.095);
            let mut id = action(index);
            if count == 2 && x == 0. {
                id.push_str(":prev");
            }
            let state = page.button_state(&id, false);
            let start = page.frame.quads.len();
            widgets::button(&mut page.frame, bounds, state);
            widgets::button_label(&mut page.frame, bounds, state, Some(icon), "", 14.);
            page.controls.button(bounds, start..page.frame.quads.len());
            page.node(&id, label, "button", bounds);
        }
    }
    let tab_width = (1. - margin * 2. + 0.012) / 3.;
    for (i, (key, label)) in [("all", "All time"), ("month", "Month"), ("week", "Week")]
        .iter()
        .enumerate()
    {
        let bounds = slot(
            margin + i as f32 * tab_width,
            0.085,
            tab_width - 0.012,
            0.095,
        );
        let id = format!("account:period:{}:{key}", board.index);
        let active = period == *key;
        let state = page.button_state(&id, active);
        let start = page.frame.quads.len();
        widgets::button(&mut page.frame, bounds, state);
        let font = ((bounds.size.x - 15.) / crate::GlyphAtlas::width_in_em(label)).min(14.);
        widgets::button_label(&mut page.frame, bounds, state, None, label, font);
        page.controls.button(bounds, start..page.frame.quads.len());
        page.node(&id, label, "button", bounds).checked = Some(active);
    }
    if board.rows.is_empty() {
        let empty = slot(0., 0.4, 1., 0.1);
        page.frame
            .label("No verified scores yet", empty, 16., MUTED);
        page.node("", "No verified scores yet", "text", empty);
    }
    let stride = if board.personal.is_some() {
        0.047
    } else {
        0.055
    };
    let row_height = stride - 0.004;
    for (i, entry) in board.rows.iter().take(10).enumerate() {
        let y = 0.196 + i as f32 * stride;
        let bounds = slot(0., y, 1., row_height);
        widgets::plate(
            &mut page.frame,
            bounds,
            4.,
            if entry.mine == 1 { KEY } else { PANEL },
        );
        let size = (height * 0.036).clamp(8., 16.);
        let score = points(entry.score);
        let name = format!("#{}   {}", entry.place, entry.nickname);
        page.frame.line(
            &name,
            slot(0.025, y, 0.55, row_height),
            size,
            if entry.mine == 1 { ICE } else { PAPER },
        );
        page.frame
            .label(&score, slot(0.59, y, 0.4, row_height), size, SUN);
        page.node("", &format!("{name}   {score}"), "text", bounds);
    }
    if let Some(personal) = &board.personal {
        let bounds = slot(0., 0.669, 1., 0.078);
        let rank = format!(
            "World #{}   /   Ranked best {}",
            personal.place,
            points(personal.score)
        );
        let font = (bounds.size.x / crate::GlyphAtlas::width_in_em(&rank)).min(15.);
        page.frame.label(&rank, bounds, font, SUN);
        page.node("", &rank, "text", bounds);
    }
    let gap = board.personal.as_ref().map(|personal| match personal.gap {
        Some(gap) => format!("{} points to tie the next score", points(gap)),
        None => "World leader".into(),
    });
    let status = match board.latest.as_str() {
        "verified" => "Last replay verified",
        "verifying" => "Verifying replay...",
        "review" => "Replay under review / Score held",
        "unavailable" => "Replay verification failed",
        "rejected" => "Last replay rejected",
        _ => gap.as_deref().unwrap_or("Only verified scores are ranked"),
    };
    let hint = if board.local_id.is_empty() {
        "Import the matching VPB to compete"
    } else {
        "Public nickname and score / No bots / First game / 15 min"
    };
    let mut line = |text: &str, rect: Rect, ink| {
        let font = (rect.size.x / crate::GlyphAtlas::width_in_em(text)).min(13.);
        page.frame.label(text, rect, font, ink);
        page.node("", text, "text", rect);
    };
    if let Some(gap) = gap.as_ref().filter(|_| board.latest == "verified") {
        line(status, slot(0., 0.75, 0.36, 0.06), ICE);
        line(gap, slot(0.38, 0.75, 0.62, 0.06), ICE);
    } else {
        line(status, slot(0., 0.75, 1., 0.06), ICE);
    }
    line(hint, slot(0., 0.81, 1., 0.06), MUTED);
    page.button("account:open", "Profile", slot(0., 0.88, 0.26, 0.11), false);
    page.button(
        &action(board.index),
        "Refresh",
        slot(0.28, 0.88, 0.28, 0.11),
        false,
    );
    if !board.local_id.is_empty() {
        page.button(
            &format!("ranked:{}", board.local_id),
            "Play ranked",
            slot(0.58, 0.88, 0.42, 0.11),
            true,
        );
    }
}
