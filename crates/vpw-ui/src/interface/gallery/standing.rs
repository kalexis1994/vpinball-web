use super::super::{Page, account::points};
use crate::{GlyphAtlas, Icon, Rect, theme::*, widgets};
use serde::Deserialize;
use vpw_math::Vec2;

#[derive(Deserialize)]
pub(in crate::interface) struct CardStanding {
    pub(in crate::interface) edition: Option<String>,
    best: Option<u64>,
    place: Option<u64>,
    #[serde(default)]
    pending: bool,
}

impl CardStanding {
    pub(super) fn draw(&self, page: &mut Page, index: usize, title: &str, bounds: Rect) {
        let id = format!("standings:{index}");
        let linked = self.edition.is_some();
        let best = self.best.map(points).unwrap_or_else(|| "--".to_owned());
        let rank = match (linked, self.place, self.pending) {
            (false, _, _) => "Local only".to_owned(),
            (_, Some(place), _) => format!("#{place}"),
            (_, _, true) => "Verifying".to_owned(),
            _ => "Unranked".to_owned(),
        };
        let frame = &mut page.frame;
        let start = frame.quads.len();
        let focused = page.focus == id || page.pressed == id;
        widgets::outlined_plate(
            frame,
            bounds,
            6.,
            if focused { KEY } else { NIGHT },
            if focused { ICE } else { LINE },
            1.,
        );
        let Rect {
            origin: Vec2 { x, y },
            size: Vec2 { x: w, y: h },
        } = bounds;
        let split = w * 0.56;
        frame.fill(Rect::new(x + split, y + 6., 1., h - 12.), 0., LINE);
        for (left, width, caption, value, color) in [
            (x + 6., split - 12., "PERSONAL BEST", &best, SUN),
            (x + split + 6., w - split - 26., "WORLD RANK", &rank, ICE),
        ] {
            let caption_em = (width / GlyphAtlas::width_in_em(caption)).min(10.);
            let score_em = (width / GlyphAtlas::width_in_em(value)).min((h * 0.42).min(17.));
            frame.label(
                caption,
                Rect::new(left, y + 1., width, h * 0.4),
                caption_em,
                MUTED,
            );
            frame.label(
                value,
                Rect::new(left, y + h * 0.38, width, h * 0.56),
                score_em,
                color,
            );
        }
        let label = format!("{title}  Personal best {best}  World rank {rank}");
        if linked {
            frame.icon(Icon::Next, Vec2::new(x + w - 13., y + h * 0.5), 14., ICE);
            page.controls.button(bounds, start..frame.quads.len());
            page.node(&id, &label, "button", bounds);
        } else {
            page.node("", &label, "text", bounds);
        }
    }
}
