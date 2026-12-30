//! Enamel keycaps. The content moves when pressed, the hit rectangle stays put.
use super::outlined_plate;
use crate::{Finish, Frame, GlyphAtlas, Icon, Rect, theme::*};
use vpw_math::Vec2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
    Selected,
    Focused,
    Pressed,
    Disabled,
}

impl State {
    pub fn ink(self) -> Ink {
        match self {
            Self::Idle => PAPER,
            Self::Disabled => MUTED,
            _ => NIGHT,
        }
    }

    pub fn icon_ink(self) -> Ink {
        if self == Self::Idle { ICE } else { self.ink() }
    }

    pub fn travel(self) -> f32 {
        if self == Self::Pressed { 2. } else { 0. }
    }
}

pub fn button(frame: &mut Frame, b: Rect, state: State) {
    let (base, edge, width) = match state {
        State::Idle => (KEY, LINE, 1.),
        State::Selected => (CHERRY, PAPER, 1.),
        State::Focused => (ICE, PAPER, 2.),
        State::Pressed => (SUN, TANGERINE, 2.),
        State::Disabled => (PANEL, LINE, 1.),
    };
    let cut = CUT * (b.size.y / 54.).min(1.);
    let face = outlined_plate(frame, b, cut, base, edge, width);
    if matches!(state, State::Selected | State::Focused) {
        face.finish = Finish::Enamel;
    }
}

pub fn button_label(
    frame: &mut Frame,
    bounds: Rect,
    state: State,
    icon: Option<Icon>,
    label: &str,
    em: f32,
) {
    let center = bounds.origin + bounds.size * 0.5 + Vec2::Y * state.travel();
    let available = bounds.size.x - 14.;
    if let Some(icon) = icon {
        let size = (bounds.size.y * 0.52).min(23.);
        if label.is_empty() {
            frame.icon(icon, center, size + 2., state.icon_ink());
            return;
        }
        let units = GlyphAtlas::width_in_em(label);
        let size = size.min((available - units * em * 0.82 - 5.).max(16.));
        let space = size + 5.;
        let font = em.min((available - space) / units);
        // On cramped actions preserve the full label before adding decoration.
        if font >= em * 0.80 {
            let text_width = units * font;
            frame.icon(
                icon,
                center - Vec2::X * ((text_width + 5.) * 0.5),
                size,
                state.icon_ink(),
            );
            frame.text(
                label,
                center + Vec2::X * (space * 0.5),
                true,
                font,
                text_width + 1.,
                state.ink(),
            );
            return;
        }
    }
    frame.text(label, center, true, em, available, state.ink());
}
