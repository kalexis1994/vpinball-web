//! The game screen owns its actions and semantics. Hosts own persistence and audio.
use crate::{Control, Frame, Input, Interaction, Rect};
use vpw_math::Vec2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseAction {
    Resume,
    Monitor,
    Graphics,
    Quit,
}

use crate::{
    theme::*,
    widgets::{self, State},
};

pub struct PauseMenu {
    title: String,
    pub interaction: Interaction<PauseAction>,
    pub monitor: bool,
}

impl PauseMenu {
    pub fn new(title: &str, monitor: bool) -> Self {
        Self {
            title: title.trim().to_uppercase(),
            interaction: Interaction::new(PauseAction::Resume),
            monitor,
        }
    }
    pub fn handle(&mut self, size: Vec2, event: Input<PauseAction>) -> Option<PauseAction> {
        self.interaction.handle(&self.controls(size), event)
    }
    fn layout(size: Vec2) -> (Rect, f32) {
        let scale = (size.x / 348.0).min(size.y / 450.0).clamp(0.0, 1.0);
        let extent = Vec2::new((size.x - 32.0 * scale).min(436.0 * scale), 416.0 * scale);
        (
            Rect {
                origin: (size - extent) * 0.5,
                size: extent,
            },
            scale,
        )
    }
    pub fn controls(&self, size: Vec2) -> [Control<PauseAction>; 4] {
        let (panel, s) = Self::layout(size);
        let row = |y| {
            Rect::new(
                panel.origin.x + 24.0 * s,
                panel.origin.y + y * s,
                panel.size.x - 48.0 * s,
                54.0 * s,
            )
        };
        [
            Control {
                action: PauseAction::Resume,
                label: "Resume",
                bounds: row(118.0),
                checked: None,
            },
            Control {
                action: PauseAction::Monitor,
                label: "Performance monitor",
                bounds: row(184.0),
                checked: Some(self.monitor),
            },
            Control {
                action: PauseAction::Graphics,
                label: "Graphics",
                bounds: row(250.0),
                checked: None,
            },
            Control {
                action: PauseAction::Quit,
                label: "Quit",
                bounds: row(316.0),
                checked: None,
            },
        ]
    }
    pub fn paint(&self, size: Vec2) -> Frame {
        let mut frame = Frame::new(size);
        let (panel, s) = Self::layout(size);
        let center = size.x / 2.;
        let at = |y| Vec2::new(center, panel.origin.y + y * s);
        let width = panel.size.x - 48. * s;
        frame.fill(
            Rect {
                origin: Vec2::ZERO,
                size,
            },
            0.,
            [4, 4, 18, 210],
        );
        widgets::plate(&mut frame, panel.expand(2. * s), CUT * s, ICE);
        widgets::plate(&mut frame, panel, CUT * s, NIGHT);
        widgets::cabinet_trim(
            &mut frame,
            Rect {
                origin: panel.origin,
                size: Vec2::new(panel.size.x, 82. * s),
            },
            CUT * s,
        );
        widgets::title(&mut frame, "PAUSED", at(35.), 40. * s, width);
        frame.text(&self.title, at(98.), true, 15. * s, width, PAPER);
        for control in self.controls(size) {
            let action = control.action;
            let state = if self.interaction.pressed(action) {
                State::Pressed
            } else if self.interaction.focus == action {
                State::Focused
            } else {
                State::Idle
            };
            let b = control.bounds;
            let mid = b.origin.y + b.size.y / 2.;
            let left = b.origin.x + 16. * s;
            widgets::button(&mut frame, b, state);
            let mut available = width - 68. * s;
            if let Some(on) = control.checked {
                available -= 48. * s;
                widgets::switch(
                    &mut frame,
                    Vec2::new(center + width / 2. - 34. * s, mid),
                    s,
                    on,
                );
                for (i, h) in [8., 15., 11., 18.].into_iter().enumerate() {
                    frame.fill(
                        Rect::new(left + i as f32 * 4. * s, mid + (9. - h) * s, 2.5 * s, h * s),
                        s,
                        state.ink(),
                    );
                }
            } else if action == PauseAction::Resume {
                frame
                    .fill(
                        Rect::new(left, mid - 8. * s, 13. * s, 16. * s),
                        0.,
                        state.ink(),
                    )
                    .finish = crate::Finish::Triangle;
            } else {
                frame.text(
                    "<",
                    Vec2::new(left + 6. * s, mid),
                    true,
                    20. * s,
                    16. * s,
                    state.ink(),
                );
            }
            frame.text(
                control.label,
                Vec2::new(left + 27. * s, mid),
                false,
                BODY * s,
                available,
                state.ink(),
            );
        }
        widgets::ribbon(
            &mut frame,
            Rect::new(center - width / 2., at(389.).y, 50. * s, 9. * s),
        );
        frame.text(
            "Esc   /   Resume",
            at(394.),
            true,
            SMALL * s,
            width - 104. * s,
            MUTED,
        );
        frame
    }
}
