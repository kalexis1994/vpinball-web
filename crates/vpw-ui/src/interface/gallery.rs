//! Only build artwork and request thumbnails for the visible shelf.
use super::{Model, Page, model::Table};
use crate::{
    Finish, Rect,
    theme::*,
    widgets::{self, State},
};
use vpw_math::Vec2;

const GAP: f32 = 16.;
const TOP: f32 = 156.;

pub(super) fn draw(page: &mut Page, model: &Model, index: usize, ready_only: bool) {
    let area = page.column_with_limit(1240.);
    page.header_in(area);
    let x = area.origin.x;
    let width = area.size.x;
    let query = model.search.trim().to_lowercase();
    let catalog = &model.catalog;
    let matches: Vec<_> = catalog
        .tables
        .iter()
        .enumerate()
        .filter(|(_, t)| t.matches(&query) && (!ready_only || catalog.status(&t.rom, None).1))
        .collect();
    let filter_width = if width < 460. { 112. } else { 156. };
    let field = Rect::new(x, 98., width - filter_width - 12., 42.);
    page.search(&model.search, field);
    let filter = Rect::new(x + width - filter_width, 98., filter_width, 42.);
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
    let columns = ((width + GAP) / 324.).floor().clamp(1., 3.) as usize;
    let available = (page.frame.size.y - TOP - 16.).max(110.);
    let rows = (((available + GAP) / (190. + GAP)).floor() as usize).clamp(1, 4);
    let paged = matches.len() > rows * columns;
    let reserve = if paged { 50. } else { 0. };
    let rows = (((available - reserve + GAP) / (190. + GAP)).floor() as usize).clamp(1, rows);
    let w = (width + GAP) / columns as f32 - GAP;
    let h = ((available - reserve + GAP) / rows as f32 - GAP).min(282.);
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
        };
        page.stagger(|p| card.draw(p, b, slot == 0, matches.len() == 1));
    }
    page.pager(Rect::new(x, page.frame.size.y - 48., width, 36.));
}

struct Card<'a> {
    table: &'a Table,
    id: usize,
    status: String,
    ready: bool,
}

impl Card<'_> {
    fn draw(&self, page: &mut Page, b: Rect, first: bool, single: bool) {
        let action = format!("launch:{}", self.id);
        if first && page.focus.is_empty() {
            page.primary = Some(action.clone());
        }
        let selected = page.focus == action || page.primary.as_ref() == Some(&action);
        let (accent, art) = cover_style(self.table.title());
        let Rect {
            origin: Vec2 { x, y },
            size: Vec2 { x: w, y: h },
        } = b;
        let compact = h < 160.;
        let foot = if compact { 40. } else { 53. };
        let cover = Rect::new(x + 3., y + 3., w - 6., h - foot - 3.);
        let frame = &mut page.frame;
        widgets::plate(frame, b, 12., if selected { CHERRY } else { LINE });
        widgets::plate(
            frame,
            b.expand(if selected { -3. } else { -1. }),
            10.,
            PANEL,
        );
        let poster = frame.fill(cover, 0., accent);
        poster.cut = 9.;
        poster.finish = art;
        let has_image = self.table.thumb_mime.is_some();
        let image = Rect::new(x + w * 0.68, y + 10., w * 0.29, h - foot - 17.);
        let ball_size = (image.size.min_element() * 0.74).min(99.);
        let center = image.origin + image.size * 0.5;
        if !has_image {
            frame
                .fill(
                    Rect {
                        origin: center - ball_size / 2.,
                        size: Vec2::splat(ball_size),
                    },
                    ball_size / 2.,
                    PAPER,
                )
                .finish = Finish::SteelBall;
            let star = ball_size * 0.54;
            frame
                .fill(
                    Rect {
                        origin: center - Vec2::new(0.55, 0.59) * ball_size,
                        size: Vec2::splat(star),
                    },
                    0.,
                    PAPER,
                )
                .finish = Finish::Star;
        }
        let left = x + 17.;
        let text_width = w * 0.66 - 17.;
        let (name, edition) = cover_text(self.table);
        let height = cover.size.y;
        if !compact {
            let number = Rect::new(left, y + 16., 44., 20.);
            frame.fill(number, 0., accent).slant = 0.24;
            frame.label(&format!("{:02}", self.id + 1), number, 12., NIGHT);
            frame.line(
                &edition,
                Rect::new(left + 55., y + 15., text_width - 54., 22.),
                12.,
                PAPER,
            );
        }
        let title = Rect::new(
            left,
            y + if compact { 5. } else { 40. },
            text_width,
            if compact { height - 5. } else { height - 68. },
        );
        draw_title(frame, &name, title);
        if !compact {
            let credit = self
                .table
                .author
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    self.table
                        .file_name
                        .split_once(" [")
                        .map(|(_, tag)| tag.split(']').next().unwrap_or_default())
                })
                .or(self.table.version.as_deref().filter(|v| *v != edition))
                .unwrap_or("");
            frame.line(
                credit,
                Rect::new(left, y + height - 24., text_width, 19.),
                12.,
                MUTED,
            );
        }
        let footer_y = y + h - foot;
        let cta = Rect::new(x + w - 87., footer_y + 7., 76., foot - 16.);
        let state = if selected {
            State::Focused
        } else {
            State::Idle
        };
        widgets::button(frame, cta, state);
        frame.label("Play", cta, 14., state.ink());
        let status_rect = Rect::new(left + 13., footer_y + 2., w - 130., foot - 6.);
        let ink = if self.ready { MINT } else { SUN };
        frame.fill(
            Rect::new(left, footer_y + foot * 0.5 - 5., 7., 7.),
            3.5,
            ink,
        );
        frame.line(&self.status, status_rect, 12., ink);
        if has_image {
            page.frame.images.push((self.table.id.clone(), image));
            page.node(&self.table.id, self.table.title(), "image", image);
        }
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
        page.node(&action, &label, "button", b);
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
    let max_em = (b.size.y * 0.45).clamp(16., 32.);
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
