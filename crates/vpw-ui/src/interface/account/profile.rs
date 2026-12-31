//! A player card with a small set of built-in, palette-matched arcade badges.
use super::{Account, Page};
use crate::{Frame, Rect, theme::*, widgets};

struct Badge {
    key: &'static str,
    label: &'static str,
    ink: Ink,
    rows: [u8; 8],
}

const BADGES: [Badge; 4] = [
    Badge {
        key: "bolt",
        label: "Lightning badge",
        ink: SUN,
        rows: [0x0c, 0x18, 0x38, 0x7e, 0x1c, 0x18, 0x30, 0x20],
    },
    Badge {
        key: "robot",
        label: "Robot badge",
        ink: ICE,
        rows: [0x18, 0x18, 0x7e, 0xff, 0xa5, 0x7e, 0x42, 0x7e],
    },
    Badge {
        key: "heart",
        label: "Heart badge",
        ink: CHERRY,
        rows: [0x00, 0x66, 0xff, 0xff, 0x7e, 0x3c, 0x18, 0x00],
    },
    Badge {
        key: "ship",
        label: "Starship badge",
        ink: MINT,
        rows: [0x18, 0x18, 0x3c, 0xbd, 0xff, 0xe7, 0x99, 0x18],
    },
];

impl Badge {
    fn paint(&self, frame: &mut Frame, bounds: Rect) {
        let pixel = (bounds.size.x.min(bounds.size.y) / 12.).floor().max(1.);
        let center = bounds.origin + bounds.size * 0.5;
        for (y, row) in self.rows.iter().enumerate() {
            for x in 0..8 {
                if row & (0x80 >> x) == 0 {
                    continue;
                }
                let left = center.x.round() + (x as f32 - 4.) * pixel;
                let top = center.y.round() + (y as f32 - 4.) * pixel;
                frame.fill(Rect::new(left, top, pixel, pixel), 0., self.ink);
            }
        }
    }
}

pub(super) fn draw(page: &mut Page, panel: Rect, account: &Account) {
    let current = BADGES
        .iter()
        .find(|b| b.key == account.badge)
        .unwrap_or(&BADGES[0]);
    let left = panel.origin.x + 16.;
    let width = panel.size.x - 32.;
    let height = panel.size.y;
    let row = |y: f32, h: f32| Rect::new(left, panel.origin.y + height * y, width, height * h);
    let heading = row(0.025, 0.09);
    page.frame.line("PLAYER PROFILE", heading, 13., PAPER);
    page.node("", "Player profile", "heading", heading);
    let card = row(0.13, 0.245);
    widgets::outlined_plate(&mut page.frame, card, 8., NIGHT, current.ink, 1.5);
    let size = card.size.y.min(width * 0.27);
    current.paint(
        &mut page.frame,
        Rect::new(left, card.origin.y, size, card.size.y),
    );
    let details = |y: f32, h: f32| {
        Rect::new(
            left + size,
            panel.origin.y + height * y,
            width - size - 10.,
            height * h,
        )
    };
    let name = details(0.14, 0.12);
    page.frame.line(&account.nickname, name, 23., current.ink);
    page.node("", &account.nickname, "text", name);
    let date = details(0.26, 0.10);
    let joined = format!("Joined {}", account.joined);
    page.frame.line(&joined, date, 12., MUTED);
    page.node("", &joined, "text", date);

    let hint = row(0.38, 0.085);
    let message = if account.error.is_empty() {
        "Choose your badge"
    } else {
        &account.error
    };
    page.frame.line(message, hint, 13., MUTED);
    page.node("", message, "text", hint);
    let stride = (width + 8.) / BADGES.len() as f32;
    for (i, badge) in BADGES.iter().enumerate() {
        let id = format!("account:badge:{}", badge.key);
        let selected = badge.key == current.key;
        let mut bounds = row(0.47, 0.16);
        bounds.origin.x += stride * i as f32;
        bounds.size.x = stride - 8.;
        let edge = if page.focus == id {
            PAPER
        } else if selected {
            badge.ink
        } else {
            LINE
        };
        let fill = if page.pressed == id || selected {
            KEY
        } else {
            NIGHT
        };
        widgets::outlined_plate(
            &mut page.frame,
            bounds,
            7.,
            fill,
            edge,
            if selected { 2.5 } else { 1.5 },
        );
        badge.paint(&mut page.frame, bounds);
        page.node(&id, badge.label, "button", bounds).checked = Some(selected);
    }
    page.button(
        "account:competition:0",
        "Competitive profile",
        row(0.665, 0.135),
        true,
    );
    let mut action = row(0.83, 0.135);
    action.size.x = (width - 16.) / 3.;
    page.button("account:games:history:0", "Statistics", action, false);
    action.origin.x += action.size.x + 8.;
    page.button("account:rankings:0", "Rankings", action, false);
    action.origin.x += action.size.x + 8.;
    page.button("account:logout", "Sign out", action, false);
}
