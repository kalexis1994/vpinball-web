use super::{model::Model, page::Page};
use crate::{
    Finish, Rect,
    theme::*,
    widgets::{self, State},
};
use vpw_math::Vec2;

pub(super) fn draw(p: &mut Page, m: &Model) {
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
    let h = 72. * scale;
    let preferred_y = if wide {
        size.y / 2. - 1.68 * h
    } else {
        hero + (size.y - hero - 3.36 * h) * 0.38
    };
    let y = if m.update {
        preferred_y.min(size.y - 3.42 * h - 38.)
    } else {
        preferred_y
    };
    let count = m.catalog.tables.len();
    let roms = m.catalog.roms.len();
    let hint = if count == 0 {
        "Add tables in Content".into()
    } else {
        format!(
            "{} table{} in library",
            count,
            if count == 1 { "" } else { "s" }
        )
    };
    let entries = [
        ("play", "Play", hint),
        (
            "content",
            "Content",
            format!("{roms} ROM sets  /  Import files"),
        ),
        ("settings", "Settings", "Controls, picture and sound".into()),
    ];
    for (i, (id, title, detail)) in entries.into_iter().enumerate() {
        p.stagger(|p| {
            let b = Rect::new(x, y + i as f32 * (h + 12. * scale), w, h);
            let hover = if p.focus.is_empty() {
                if count == 0 { "content" } else { "play" }
            } else {
                &p.focus
            };
            if hover == id && p.focus.is_empty() {
                p.primary = Some(id.into());
            }
            let state = if hover == id {
                State::Focused
            } else {
                State::Idle
            };
            widgets::button(&mut p.frame, b, state);
            let mid = b.origin.y + h / 2.;
            let accent = if state == State::Focused {
                NIGHT
            } else {
                [ICE, SUN, MINT][i]
            };
            p.frame.text(
                &format!("0{}", i + 1),
                Vec2::new(x + 29. * scale, mid),
                true,
                15. * scale,
                38. * scale,
                accent,
            );
            p.frame.fill(
                Rect::new(x + 54. * scale, mid - 16. * scale, 1.5 * scale, 32. * scale),
                0.,
                accent,
            );
            let left = x + 71. * scale;
            let available = w - 112. * scale;
            p.frame.text(
                title,
                Vec2::new(left, mid - 10. * scale),
                false,
                21. * scale,
                available,
                state.ink(),
            );
            p.frame.text(
                &detail,
                Vec2::new(left, mid + 13. * scale),
                false,
                12. * scale,
                available,
                if state == State::Focused {
                    NIGHT
                } else {
                    MUTED
                },
            );
            p.frame
                .fill(
                    Rect::new(
                        x + w - 31. * scale,
                        mid - 7. * scale,
                        11. * scale,
                        14. * scale,
                    ),
                    0.,
                    accent,
                )
                .finish = Finish::Triangle;
            p.node(id, &format!("{title} · {detail}"), "button", b);
        });
    }
    if m.update {
        p.button(
            "update",
            "Install update",
            Rect::new(x, y + 3.42 * h, w, 32.),
            false,
        );
    }
}
