//! Common action artwork, visual priority and accessible button targets.
use super::Page;
use crate::{
    Icon, Rect,
    widgets::{self, State},
};
use vpw_math::Vec2;

fn symbol(id: &str) -> Option<Icon> {
    use Icon::*;
    Some(match id {
        "back" => Back,
        "prev" | "art:prev" => Previous,
        "next" | "art:next" => Next,
        "settings" => Settings,
        "home" => Library,
        "content" => Folder,
        "files" => Add,
        "about" => Info,
        "ready" => Filter,
        "upstream" | "pinmame" => External,
        "set:keys" | "set:pad" | "art:reset" => Reset,
        "apply" | "save-bundle" | "art:done" => Check,
        "cancel" | "dismiss" => Close,
        _ if id.starts_with("export:") => Export,
        _ if id.starts_with("drop-") => Remove,
        _ => return None,
    })
}

impl Page {
    pub(super) fn button_state(&self, id: &str, selected: bool) -> State {
        if self.pressed == id {
            State::Pressed
        } else if self.focus == id {
            State::Focused
        } else if selected {
            State::Selected
        } else {
            State::Idle
        }
    }

    pub fn button(&mut self, id: &str, label: &str, bounds: Rect, accent: bool) {
        self.button_face(id, label, bounds, accent);
        self.node(id, label, "button", bounds);
    }

    pub(super) fn button_face(&mut self, id: &str, label: &str, bounds: Rect, accent: bool) {
        let state = self.button_state(
            id,
            accent && (self.focus.is_empty() || id.starts_with("graphics:")),
        );
        let start = self.frame.quads.len();
        widgets::button(&mut self.frame, bounds, state);
        widgets::button_label(&mut self.frame, bounds, state, symbol(id), label, 14.);
        self.controls.button(bounds, start..self.frame.quads.len());
    }

    pub(super) fn arrow(&mut self, id: &str, label: &str, bounds: Rect) {
        self.button_face(id, "", bounds, false);
        self.node(id, label, "button", bounds);
    }

    pub(super) fn setting_row(&mut self, id: &str, bounds: Rect, disabled: bool) -> State {
        use crate::theme::*;
        let state = if disabled {
            State::Disabled
        } else {
            self.button_state(id, false)
        };
        let active = matches!(state, State::Pressed | State::Focused);
        widgets::plate(
            &mut self.frame,
            bounds,
            7.,
            if active { KEY } else { PANEL },
        );
        if active {
            let start = bounds.origin + Vec2::new(3., 6.);
            let ink = if state == State::Pressed { SUN } else { ICE };
            self.frame.fill(
                Rect::new(start.x, start.y, 3., bounds.size.y - 12.),
                0.,
                ink,
            );
            if state == State::Pressed {
                self.frame.fill(
                    Rect::new(start.x + 5., start.y, 2., bounds.size.y - 12.),
                    0.,
                    ink,
                );
            }
        }
        state
    }
}
