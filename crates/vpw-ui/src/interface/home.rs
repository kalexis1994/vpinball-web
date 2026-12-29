use super::{model::Model, page::Page};
use crate::{Rect, theme::*, widgets};
use vpw_math::Vec2;

pub(super) fn empty(p: &mut Page, m: &Model) {
    let size = p.frame.size;
    let wide = size.x >= 560. && size.x > 1.24 * size.y;
    let scale = if wide {
        (size.y / 448.).min(1.25)
    } else {
        (size.y / 620.).min(1.18)
    }
    .min(size.x / 342.);
    let hero = if wide {
        size.y
    } else {
        (size.y * 0.46).min(430.)
    };
    p.frame.fill(
        Rect {
            origin: Vec2::ZERO,
            size,
        },
        0.,
        NIGHT,
    );
    widgets::cabinet(&mut p.frame, Rect::new(0., 0., size.x, hero), wide);
    let center = if wide { size.x * 0.30 } else { size.x / 2. };
    let logo_width = if wide { size.x * 0.48 } else { size.x * 0.90 };
    let logo_y = hero * if wide { 0.244 } else { 0.215 };
    let em = (logo_width / 5.5).min(116. * scale).min(hero * 0.22);
    let mark = Rect::new(
        center - 60. * scale,
        logo_y - em * 0.77,
        120. * scale,
        10. * scale,
    );
    widgets::ribbon(&mut p.frame, mark);
    widgets::title(
        &mut p.frame,
        "PINBALL",
        Vec2::new(center, logo_y),
        em,
        logo_width,
    );
    let sub = Rect::new(
        center - 95. * scale,
        logo_y + em * 0.53,
        190. * scale,
        27. * scale,
    );
    p.frame.fill(sub, 0., CHERRY).slant = 0.28;
    p.frame
        .label("V I S U A L   /   A R C A D E", sub, 11. * scale, NIGHT);
    p.node(
        "",
        "Pinball",
        "heading",
        Rect::new(center - logo_width / 2., logo_y - em / 2., logo_width, em),
    );
    let w = if wide {
        (size.x * 0.38).min(510. * scale)
    } else {
        (size.x - 36.).min(480. * scale)
    };
    let x = if wide {
        size.x * 0.78 - w / 2.
    } else {
        (size.x - w) / 2.
    };
    let y = if wide {
        size.y * 0.5
    } else {
        hero + (size.y - hero) * 0.4
    };
    let height = 60. * scale;
    let center = x + w / 2.;
    p.frame.text(
        "No tables yet",
        Vec2::new(center, y - height * 1.4),
        true,
        24. * scale,
        w,
        PAPER,
    );
    let hint = if m.catalog.unavailable {
        "Local storage unavailable"
    } else {
        "Add tables in Settings / Content"
    };
    p.frame.text(
        hint,
        Vec2::new(center, y - height * 0.8),
        true,
        15. * scale,
        w,
        MUTED,
    );
    p.node("", hint, "text", Rect::new(x, y - height, w, height * 0.5));
    p.button("settings", "Settings", Rect::new(x, y, w, height), true);
    p.primary = Some("settings".into());
    if m.update {
        p.button(
            "update",
            "Install update",
            Rect::new(x, y + height + 10., w, 36.),
            false,
        );
    }
}
