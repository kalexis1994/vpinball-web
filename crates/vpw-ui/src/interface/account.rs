//! Web hosts opt into this screen. Only display strings cross the engine boundary.
use super::Page;
use crate::{Rect, theme::*, widgets};
use serde::Deserialize;
mod competition;
mod profile;
mod rankings;
mod statistics;
pub(super) use statistics::points;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Account {
    stage: Stage,
    google: bool,
    nickname: String,
    badge: String,
    joined: String,
    statistics: statistics::Statistics,
    rankings: rankings::Rankings,
    competition: competition::Competition,
    #[serde(rename = "publicProfile")]
    public_profile: competition::PublicProfile,
    pub input: String,
    pub error: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Stage {
    #[default]
    Loading,
    Email,
    Code,
    Nickname,
    Player,
    Statistics,
    Rankings,
    Competition,
    PublicProfile,
    Unavailable,
}

impl Account {
    pub(super) fn return_board(&self) -> Option<String> {
        matches!(self.stage, Stage::PublicProfile).then(|| self.public_profile.return_board())
    }
}

pub(super) fn draw(page: &mut Page, account: &Account) {
    if matches!(account.stage, Stage::PublicProfile) {
        page.header_with_back(page.column(), "Back to rankings");
    } else {
        page.header();
    }
    page.start_body();
    let column = page.column_with_limit(480.);
    let limit = if matches!(account.stage, Stage::Player) {
        400.
    } else {
        330.
    };
    let height = (page.frame.size.y - 94.).clamp(176., limit);
    let top = 84. + ((page.frame.size.y - 84. - height) * 0.5).max(0.);
    let panel = Rect::new(column.origin.x, top, column.size.x, height);
    let left = panel.origin.x + 16.;
    let width = panel.size.x - 32.;
    let row = |pos: f32, size: f32| Rect::new(left, top + height * pos, width, height * size);
    let (title, hint, field, primary, secondary) = match account.stage {
        Stage::Loading => ("One moment", "Contacting the server", "", None, None),
        Stage::Email => (
            "Player account",
            "Use your email to sign in or join",
            "email",
            Some(("send", "Send code")),
            account.google.then_some(("google", "Continue with Google")),
        ),
        Stage::Code => (
            "Check your inbox",
            "Your code expires in 5 minutes",
            "code",
            Some(("verify", "Verify code")),
            Some(("email", "Use another email or resend")),
        ),
        Stage::Nickname => (
            "Choose a nickname",
            "3-20 letters, numbers or underscores",
            "nickname",
            Some(("claim", "Save public nickname")),
            Some(("logout", "Sign out")),
        ),
        Stage::Player => {
            widgets::outlined_plate(&mut page.frame, panel, 12., PANEL, LINE, 1.5);
            return profile::draw(page, panel, account);
        }
        Stage::Statistics => return statistics::draw(page, &account.statistics),
        Stage::Rankings => return rankings::draw(page, &account.rankings),
        Stage::Competition => {
            return competition::draw(page, &account.competition, &account.nickname);
        }
        Stage::PublicProfile => return account.public_profile.draw(page, &account.error),
        Stage::Unavailable => (
            "Server unavailable",
            "You can still play offline",
            "",
            Some(("open", "Try again")),
            None,
        ),
    };
    widgets::outlined_plate(&mut page.frame, panel, 12., PANEL, LINE, 1.5);
    page.frame.label(title, row(0.03, 0.13), 20., PAPER);
    page.node("", title, "heading", row(0.03, 0.13));
    page.frame.label(hint, row(0.16, 0.10), 13., MUTED);
    page.node("", hint, "text", row(0.16, 0.10));
    if !field.is_empty() {
        let label = match field {
            "email" => "Email address",
            "code" => "8-digit code",
            _ => "Nickname",
        };
        let bounds = row(0.30, 0.16);
        let focused = page.focus == field;
        widgets::outlined_plate(
            &mut page.frame,
            bounds,
            6.,
            NIGHT,
            if focused { ICE } else { LINE },
            1.5,
        );
        let value = if account.input.is_empty() {
            label
        } else {
            &account.input
        };
        page.frame.label(
            value,
            bounds,
            15.,
            if account.input.is_empty() {
                MUTED
            } else {
                PAPER
            },
        );
        page.node(field, label, "edit", bounds);
    }
    if !account.error.is_empty() {
        page.frame
            .label(&account.error, row(0.46, 0.11), 13., PAPER);
        page.node("", &account.error, "text", row(0.46, 0.11));
    }
    if let Some((action, label)) = primary {
        let id = format!("account:{action}");
        page.button(&id, label, row(0.58, 0.17), true);
        page.primary = Some(id);
    }
    if let Some((action, label)) = secondary {
        page.button(&format!("account:{action}"), label, row(0.79, 0.17), false);
    }
}
