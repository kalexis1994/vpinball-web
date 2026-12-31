//! Only build artwork and request thumbnails for the visible shelf.
use super::{Model, Page, branding, model::Table};
use crate::{
    Finish, Icon, Rect,
    theme::*,
    widgets::{self, State},
};
use vpw_math::Vec2;
mod standing;
pub(super) use standing::CardStanding;

const GAP: f32 = 16.;
const TOP: f32 = 140.;

pub(super) fn draw(page: &mut Page, model: &Model, index: usize, ready_only: bool) {
    let area = page.column_with_limit(1240.);

    let x = area.origin.x;
    let width = area.size.x;
    let size = page.frame.size;
    page.frame
        .fill(Rect::new(0., 0., size.x, size.y), 0., NIGHT);
    widgets::cabinet_trim(&mut page.frame, Rect::new(0., 0., size.x, 74.), 0.);
    let stacked = (model.update || model.online) && width < 492.;
    let reserved = if stacked {
        if model.update && model.online {
            188.
        } else {
            106.
        }
    } else {
        106. + if model.update { 100. } else { 0. } + if model.online { 82. } else { 0. }
    };
    let logo = (width - reserved).min(228.);
    widgets::plate(&mut page.frame, Rect::new(x, 3., logo, 68.), 9., NIGHT);
    if model.update {
        page.button(
            "update",
            "Install update",
            if stacked {
                Rect::new(x + width - 94., 3., 94., 32.)
            } else {
                Rect::new(x + width - 194., 15., 94., 40.)
            },
            true,
        );
    }
    if model.online {
        let bounds = match (stacked, model.update) {
            (true, false) => Rect::new(x + width - 94., 3., 94., 32.),
            (_, true) if !stacked => Rect::new(x + width - 276., 15., 76., 40.),
            _ => Rect::new(x + width - 176., 15., 76., 40.),
        };
        page.button("online", "Online", bounds, false);
    }
    page.button(
        "settings",
        "Settings",
        if stacked {
            Rect::new(x + width - 94., 39., 94., 32.)
        } else {
            Rect::new(x + width - 94., 15., 94., 40.)
        },
        false,
    );
    branding::draw(page, Vec2::new(x + logo * 0.5, 23.), logo - 16., 34., 11.);
    let query = model.search.trim().to_lowercase();
    let catalog = &model.catalog;
    let matches: Vec<_> = catalog
        .tables
        .iter()
        .enumerate()
        .filter(|(_, t)| t.matches(&query) && (!ready_only || catalog.status(&t.rom, None).1))
        .collect();
    let filter_width = if width < 460. { 112. } else { 156. };
    let field = Rect::new(x, 84., width - filter_width - 12., 42.);
    page.search(&model.search, field);
    let filter = Rect::new(x + width - filter_width, 84., filter_width, 42.);
    let label = if ready_only {
        "Ready only"
    } else {
        "All tables"
    };
    page.button(
        "ready",
        &format!("{label}  {}", matches.len()),
        filter,
        ready_only,
    );
    page.nodes.last_mut().unwrap().checked = Some(ready_only);
    if matches.is_empty() {
        page.text(
            if ready_only {
                "No ready tables match"
            } else {
                "No matching files"
            },
            Rect::new(x, TOP, width, 36.),
            PAPER,
        );
        return;
    }
    let columns = (((width + GAP) / 324.).floor().clamp(1., 3.) as usize).min(matches.len());
    let w = ((width + GAP) / columns as f32 - GAP).min(690.);
    let desired = w * 0.55 + 77. + if model.standings.is_empty() { 0. } else { 44. };
    let available = (page.frame.size.y - TOP - 16.).max(110.);
    let capacity =
        |space: f32| (((space + GAP) / (desired * 0.86 + GAP)).floor() as usize).clamp(1, 4);
    let paged = matches.len() > capacity(available) * columns;
    let space = available - if paged { 42. } else { 0. };
    let rows = capacity(space).min(matches.len().div_ceil(columns));
    let h = ((space + GAP) / rows as f32 - GAP).min(desired);
    let w = w.min((h - 60.).max(136.) * 2.);
    let x = x + (width - columns as f32 * (w + GAP) + GAP) / 2.;
    page.start_body();
    let visible = page.page_range(index, matches.len(), columns * rows);
    for (slot, position) in visible.enumerate() {
        let (id, table) = matches[position];
        let b = Rect::new(
            x + (slot % columns) as f32 * (w + GAP),
            TOP + (slot / columns) as f32 * (h + GAP),
            w,
            h,
        );
        let (status, ready) = catalog.status(&table.rom, None);
        let card = Card {
            table,
            id,
            status,
            ready,
            standing: model.standings.get(&table.id),
        };
        page.stagger(|p| card.draw(p, b, slot == 0, matches.len() == 1));
    }
    page.pager(Rect::new(area.origin.x, size.y - 52., width, 44.));
}

struct Card<'a> {
    table: &'a Table,
    id: usize,
    status: String,
    ready: bool,
    standing: Option<&'a CardStanding>,
}

impl Card<'_> {
    fn draw(&self, page: &mut Page, b: Rect, first: bool, single: bool) {
        let action = format!("launch:{}", self.id);
        if first && page.focus.is_empty() {
            page.primary = Some(action.clone());
        }
        let state = page.button_state(&action, page.primary.as_ref() == Some(&action));
        let (accent, art) = cover_style(self.table.title());
        let Rect {
            origin: Vec2 { x, y },
            size: Vec2 { x: w, y: h },
        } = b;
        let strip = if self.standing.is_some() && h >= 103. {
            if h < 165. { 36. } else { 46. }
        } else {
            0.
        };
        let h = h - strip;
        let play = Rect::new(x, y, w, h);
        let compact = h < 206.;
        let foot = if compact { 54. } else { 78. };
        let image_height = (h - foot - 5.).max(12.).min((w - 10.) * 9. / 16.);
        let image_width = image_height * 16. / 9.;
        let image = Rect::new(
            x + (w - image_width) * 0.5,
            y + 5.,
            image_width,
            image_height,
        );
        let frame = &mut page.frame;
        let (border, width) = match state {
            State::Pressed => (SUN, 3.),
            State::Focused => (ICE, 3.),
            State::Selected => (CHERRY, 3.),
            _ => (LINE, 1.),
        };
        widgets::outlined_plate(frame, b, 10., PANEL, border, width);
        // The photo's antialiased edge must resolve against the card enamel,
        // even when the card lands between physical pixels.
        let poster = frame.fill(image.expand(-2.), 0., accent);
        poster.cut = 6.;
        poster.finish = art;
        let size = (image.size.y * 0.38).min(66.);
        let center = image.origin + image.size * 0.5;
        frame
            .fill(
                Rect {
                    origin: center - size * 0.5,
                    size: Vec2::splat(size),
                },
                size * 0.5,
                PAPER,
            )
            .finish = Finish::SteelBall;
        let (name, edition) = cover_text(self.table);
        let left = x + 15.;
        let footer_y = y + h - foot;
        let cta = Rect::new(x + w - 83., footer_y + (foot - 36.) * 0.5, 69., 36.);
        let title = Rect::new(
            left,
            footer_y + 3.,
            w - 112.,
            if compact { 28. } else { 43. },
        );
        draw_title(frame, &name, title);
        let start = frame.quads.len();
        widgets::button(frame, cta, state);
        widgets::button_label(frame, cta, state, Some(Icon::Play), "Play", 14.);
        page.controls.button(play, start..frame.quads.len());
        let status_rect = Rect::new(left + 12., footer_y + foot - 26., w - 123., 20.);
        let ink = if self.ready { MINT } else { SUN };
        frame.fill(Rect::new(left, status_rect.origin.y + 6., 7., 7.), 3.5, ink);
        let variant = self
            .table
            .file_name
            .split_once(" [")
            .and_then(|(_, s)| s.split(']').next())
            .or(self.table.author.as_deref())
            .unwrap_or_default();
        let detail = if edition.is_empty() || variant.is_empty() {
            format!("{edition}{variant}")
        } else {
            format!("{edition}  /  {variant}")
        };
        let subtitle = if self.ready && !detail.is_empty() {
            &detail
        } else {
            &self.status
        };
        frame.line(
            subtitle,
            status_rect,
            12.,
            if self.ready { MUTED } else { SUN },
        );
        frame.image(&self.table.id, image);
        page.node(&self.table.id, self.table.title(), "image", image)
            .value = Some("preview".into());
        page.node("", self.table.title(), "text", title);
        page.node(
            "",
            &self.status,
            if self.ready { "ok" } else { "warn" },
            status_rect,
        );
        let label = if single {
            "Play".into()
        } else {
            format!("Play {}", self.table.title())
        };
        page.node(&action, &label, "button", play);
        if let Some(standing) = self.standing
            && strip > 0.
        {
            standing.draw(
                page,
                self.id,
                self.table.title(),
                Rect::new(x + 7., y + h, w - 14., strip - 5.),
            );
        }
    }
}

// Derive a stable print from the title so sorting and filtering never recolor a table.
fn cover_style(name: &str) -> (Ink, Finish) {
    let seed = name
        .bytes()
        .fold(0u32, |n, c| n.wrapping_mul(31).wrapping_add(c as u32));
    let accent = SPECTRUM[(seed as usize / 3) % SPECTRUM.len()];
    (
        accent,
        [Finish::Orbit, Finish::Prism, Finish::Loop][seed as usize % 3],
    )
}

fn cover_text(table: &Table) -> (String, String) {
    if let Some(machine) = &table.machine {
        let mut detail = machine.origin().to_uppercase();
        if machine.players > 0 {
            if !detail.is_empty() {
                detail.push_str("  /  ");
            }
            detail.push_str(&format!("{}P", machine.players));
        }
        if detail.is_empty() {
            detail = table.version.clone().unwrap_or_default();
        }
        return (machine.name.to_uppercase(), detail);
    }
    let title = table.title();
    let (name, edition) = title.split_once(" (").unwrap_or((title, ""));
    let edition = if edition.is_empty() {
        table.file_name.split_once(" (").map_or("", |(_, s)| s)
    } else {
        edition
    };
    let machine = edition.split(')').next().unwrap_or_default();
    let name = name.split(" [").next().unwrap_or(name);
    let detail = if machine.is_empty() {
        table.version.as_deref().unwrap_or_default()
    } else {
        machine
    };
    (name.trim().to_uppercase(), detail.to_uppercase())
}

fn draw_title(frame: &mut crate::Frame, title: &str, b: Rect) {
    use crate::GlyphAtlas;
    let max_em = (b.size.y * 0.52).clamp(15., 24.);
    let width = GlyphAtlas::width_in_em;
    let full = width(title);
    let split = if full * max_em > b.size.x {
        title
            .match_indices(' ')
            .take(32)
            .map(|(at, _)| (at, width(&title[..at]).max(width(&title[at + 1..]))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    } else {
        None
    };
    let widest = split.map_or(full, |(_, w)| w);
    let em = (b.size.x / widest.max(1.)).clamp(14., max_em);
    let center = b.origin.y + b.size.y / 2.;
    let mut line = |s: &str, mid: f32| {
        let start = frame.quads.len();
        frame.text(s, Vec2::new(b.origin.x, mid), false, em, b.size.x, PAPER);
        for glyph in &mut frame.quads[start..] {
            glyph.slant = 0.14;
        }
    };
    if let Some((at, _)) = split {
        line(&title[..at], center - em * 0.51);
        line(&title[at + 1..], center + em * 0.51);
    } else {
        line(title, center);
    }
}
