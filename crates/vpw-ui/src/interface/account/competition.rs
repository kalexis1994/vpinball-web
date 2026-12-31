//! Private competitive profile and per-edition score history.
use super::{Page, points};
use crate::{GlyphAtlas, Icon, Rect, theme::*, widgets};
use serde::Deserialize;

mod progression;
mod public_profile;
pub(super) use public_profile::PublicProfile;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Competition {
    available: bool,
    total: usize,
    ranked: usize,
    tables: Vec<Table>,
    page: usize,
    pages: usize,
    list_page: usize,
    table: Option<Table>,
    mode: String,
    scores: Vec<progression::Score>,
}

#[derive(Deserialize)]
struct Table {
    identity: String,
    title: String,
    edition: Option<String>,
    best: u64,
    personal: Option<u64>,
    score: Option<u64>,
    place: Option<usize>,
    pending: bool,
}

impl Table {
    fn history(&self, list_page: usize, mode: &str, page: usize) -> String {
        format!(
            "account:competition:{list_page}:{}:{mode}:{page}",
            self.identity
        )
    }

    fn rank(&self, available: bool) -> String {
        match self.place {
            Some(place) => format!("World #{place}"),
            None if self.pending => "Verifying".into(),
            None if !available => "Offline".into(),
            None => "Unranked".into(),
        }
    }
}

#[derive(Clone, Copy)]
struct Layout(Rect);

impl Layout {
    fn new(page: &Page) -> Self {
        let col = page.column_with_limit(620.);
        let height = (page.frame.size.y - 94.).clamp(190., 548.);
        let top = 84. + ((page.frame.size.y - 84. - height) * 0.5).max(0.);
        Self(Rect::new(col.origin.x, top, col.size.x, height))
    }

    fn slot(self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let Rect { origin, size } = self.0;
        Rect::new(
            origin.x + x * size.x,
            origin.y + y * size.y,
            w * size.x,
            h * size.y,
        )
    }
}

fn fitted(text: &str, rect: Rect, size: f32) -> f32 {
    size.min(rect.size.x / GlyphAtlas::width_in_em(text))
        .min(rect.size.y * 0.8)
}

fn caption(page: &mut Page, text: &str, rect: Rect, ink: Ink, size: f32) {
    page.frame.label(text, rect, fitted(text, rect, size), ink);
    page.node("", text, "text", rect);
}

pub(super) fn draw(page: &mut Page, data: &Competition, nickname: &str) {
    let layout = Layout::new(page);
    let height = layout.0.size.y;
    let heading = layout.slot(0., 0., 1., 0.08);
    let title = data
        .table
        .as_ref()
        .map_or("Competitive profile", |t| &t.title);
    page.frame
        .label(title, heading, (height * 0.06).min(21.), PAPER);
    page.node("", title, "heading", heading);
    if let Some(table) = &data.table {
        progression::draw(page, layout, data, table);
    } else {
        let summary = if data.available {
            format!(
                "{nickname}   /   Ranked tables  {} of {}",
                data.ranked, data.total
            )
        } else {
            "Rankings unavailable / Personal scores only".into()
        };
        caption(page, &summary, layout.slot(0., 0.083, 1., 0.07), ICE, 14.);
        if data.tables.is_empty() {
            caption(
                page,
                "No completed scores yet",
                layout.slot(0., 0.4, 1., 0.1),
                MUTED,
                16.,
            );
        }
        for (i, table) in data.tables.iter().take(4).enumerate() {
            let bounds = layout.slot(0., 0.18 + 0.171 * i as f32, 1., 0.155);
            draw_table(page, Layout(bounds), table, data);
        }
    }
    footer(page, layout, data);
}

fn draw_table(page: &mut Page, row: Layout, table: &Table, data: &Competition) {
    let id = table.history(data.page, "personal", 0);
    page.setting_row(&id, row.0, false);
    let rank = table.rank(data.available);
    let best = format!("Best {}", points(table.best));
    let ranked = table
        .score
        .map_or_else(|| "Ranked --".into(), |s| format!("Ranked {}", points(s)));
    let size = (row.0.size.y * 0.32).min(17.);
    page.frame
        .line(&table.title, row.slot(0.035, 0.04, 0.58, 0.46), size, PAPER);
    for (text, bounds, ink, font) in [
        (&rank, row.slot(0.63, 0.04, 0.28, 0.46), ICE, size),
        (&best, row.slot(0.035, 0.5, 0.42, 0.45), SUN, size.min(14.)),
        (
            &ranked,
            row.slot(0.47, 0.5, 0.44, 0.45),
            MUTED,
            size.min(14.),
        ),
    ] {
        page.frame
            .line(text, bounds, fitted(text, bounds, font), ink);
    }
    page.frame
        .icon(Icon::Next, row.slot(0.95, 0.5, 0., 0.).origin, 15., ICE);
    let label = format!(
        "{}  {rank}  Personal {best}  {ranked}  Score history",
        table.title
    );
    page.node(&id, &label, "button", row.0);
}

fn footer(page: &mut Page, layout: Layout, data: &Competition) {
    let slot = |x, w| layout.slot(x, 0.88, w, 0.11);
    let detail = data.table.is_some();
    if detail {
        page.button(
            &format!("account:competition:{}", data.list_page),
            "Tables",
            slot(0., 0.3),
            false,
        );
    } else {
        page.button("account:open", "Profile", slot(0., 0.3), false);
    }
    let action = |i| match &data.table {
        Some(table) => table.history(data.list_page, &data.mode, i),
        None => format!("account:competition:{i}"),
    };
    pager(page, layout, data.page, data.pages, detail, action);
}

fn pager(
    page: &mut Page,
    layout: Layout,
    current: usize,
    pages: usize,
    detail: bool,
    action: impl Fn(usize) -> String,
) {
    if pages <= 1 {
        return;
    }
    let slot = |x, w| layout.slot(x, 0.88, w, 0.11);
    if current > 0 {
        page.button(
            &action(current - 1),
            if detail { "Newer" } else { "Prev" },
            slot(0.32, 0.23),
            false,
        );
    }
    let counter = format!("{} / {}", current + 1, pages);
    caption(page, &counter, slot(0.56, 0.20), PAPER, 13.);
    if current + 1 < pages {
        page.button(
            &action(current + 1),
            if detail { "Older" } else { "Next" },
            slot(0.77, 0.23),
            false,
        );
    }
}
