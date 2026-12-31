use super::{Page, statistics::points};
use crate::{Rect, theme::*, widgets};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Rankings {
    title: String,
    index: usize,
    count: usize,
    local_id: String,
    latest: String,
    rows: Vec<Standing>,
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
    let action = |index| format!("account:rankings:{}", index % count);
    let heading = slot(0., 0., 1., 0.08);
    page.frame.label(&board.title, heading, 17., ICE);
    page.node("", &board.title, "heading", heading);
    if count > 1 {
        page.button(
            &action(board.index + count - 1),
            "Prev",
            slot(0., 0.085, 0.23, 0.095),
            false,
        );
        page.button(
            &action(board.index + 1),
            "Next",
            slot(0.77, 0.085, 0.23, 0.095),
            false,
        );
    }
    let caption = format!("TOP 10    /    {} of {count}", board.index + 1);
    page.frame
        .label(&caption, slot(0.24, 0.085, 0.52, 0.095), 14., PAPER);
    if board.rows.is_empty() {
        let empty = slot(0., 0.4, 1., 0.1);
        page.frame
            .label("No verified scores yet", empty, 16., MUTED);
        page.node("", "No verified scores yet", "text", empty);
    }
    for (i, entry) in board.rows.iter().take(10).enumerate() {
        let y = 0.196 + i as f32 * 0.055;
        let bounds = slot(0., y, 1., 0.051);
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
            slot(0.025, y, 0.55, 0.051),
            size,
            if entry.mine == 1 { ICE } else { PAPER },
        );
        page.frame
            .label(&score, slot(0.59, y, 0.4, 0.051), size, SUN);
        page.node("", &format!("{name}   {score}"), "text", bounds);
    }
    let status = match board.latest.as_str() {
        "verified" => "Last replay verified",
        "verifying" => "Verifying replay...",
        "review" => "Replay under review / Score held",
        "unavailable" => "Replay verification failed",
        "rejected" => "Last replay rejected",
        _ => "Only verified scores are ranked",
    };
    let hint = if board.local_id.is_empty() {
        "Import the matching VPB to compete"
    } else {
        "Public nickname and score / No bots / First game / 15 min"
    };
    for (y, text, ink) in [(0.75, status, ICE), (0.81, hint, MUTED)] {
        let rect = slot(0., y, 1., 0.06);
        page.frame.label(text, rect, 13., ink);
        page.node("", text, "text", rect);
    }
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
