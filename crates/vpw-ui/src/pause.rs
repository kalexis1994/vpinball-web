//! The game screen owns its actions and semantics. Hosts own persistence and audio.
use crate::{Control, Frame, Input, Interaction, Rect, telemetry::MonitorMode};
use vpw_math::Vec2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseAction {
    Resume,
    Monitor,
    Benchmark,
    Graphics,
    Audio,
    Camera,
    Fullscreen,
    Quit,
}

use crate::{
    theme::*,
    widgets::{self, State},
};

pub struct PauseMenu {
    title: String,
    pub interaction: Interaction<PauseAction>,
    pub monitor: MonitorMode,
    pub camera: String,
    pub fullscreen: Option<bool>,
    pub benchmark: Option<[String; 2]>,
}

impl PauseMenu {
    pub fn new(title: &str, monitor: impl Into<MonitorMode>) -> Self {
        Self {
            title: title.trim().to_uppercase(),
            interaction: Interaction::new(PauseAction::Resume),
            monitor: monitor.into(),
            camera: "Front".into(),
            fullscreen: Some(false),
            benchmark: None,
        }
    }
    pub fn handle(&mut self, size: Vec2, event: Input<PauseAction>) -> Option<PauseAction> {
        self.interaction.handle(&self.controls(size), event)
    }
    fn layout(&self, size: Vec2) -> (Rect, f32, usize) {
        let columns = if size.y < 480. && size.x >= 540. {
            2
        } else {
            1
        };
        let count = 7 + usize::from(self.fullscreen.is_some());
        let height = 168. + count.div_ceil(columns) as f32 * 60.;
        let scale = (size.x / (columns as f32 * 340.))
            .min(size.y / (height + 16.))
            .min(1.);
        let extent = Vec2::new(
            (size.x - 28. * scale).min(436. * scale * columns as f32),
            height * scale,
        );
        (
            Rect {
                origin: (size - extent) / 2.,
                size: extent,
            },
            scale,
            columns,
        )
    }

    pub fn controls(&self, size: Vec2) -> Vec<Control<PauseAction>> {
        use PauseAction::*;
        let (panel, s, columns) = self.layout(size);
        let step = (panel.size.x - 38. * s) / columns as f32;
        [
            (Resume, "Resume", None),
            (
                Monitor,
                "Performance monitor",
                Some(self.monitor != MonitorMode::Off),
            ),
            (Benchmark, "GPU benchmark", None),
            (Graphics, "Graphics", None),
            (Audio, "Audio", None),
            (Camera, "Camera", None),
            (
                Fullscreen,
                if self.fullscreen == Some(true) {
                    "Exit full screen"
                } else {
                    "Full screen"
                },
                None,
            ),
            (Quit, "Quit", None),
        ]
        .into_iter()
        .filter(|(action, _, _)| *action != Fullscreen || self.fullscreen.is_some())
        .enumerate()
        .map(|(i, (action, label, checked))| Control {
            action,
            label,
            checked,
            bounds: Rect::new(
                panel.origin.x + 24. * s + (i % columns) as f32 * step,
                panel.origin.y + (118. + (i / columns) as f32 * 60.) * s,
                step - 10. * s,
                50. * s,
            ),
        })
        .collect()
    }

    pub fn paint(&self, size: Vec2) -> Frame {
        self.paint_controls(size, |_, _| {})
    }

    pub(crate) fn paint_controls(
        &self,
        size: Vec2,
        mut record: impl FnMut(Rect, std::ops::Range<usize>),
    ) -> Frame {
        let mut frame = Frame::new(size);
        let (panel, s, _) = self.layout(size);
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
        widgets::outlined_plate(
            &mut frame,
            panel.expand(2. * s),
            CUT * s,
            NIGHT,
            ICE,
            2. * s,
        );
        widgets::cabinet_trim(
            &mut frame,
            Rect {
                origin: panel.origin,
                size: Vec2::new(panel.size.x, 82. * s),
            },
            CUT * s,
        );
        widgets::title(&mut frame, "PAUSED", at(35.), 40. * s, width);
        frame.text(
            &self.title,
            at(98.),
            true,
            15. * s,
            width.min(420. * s),
            PAPER,
        );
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
            let mid = b.origin.y + b.size.y / 2. + state.travel() * s;
            let left = b.origin.x + 16. * s;
            let start = frame.quads.len();
            widgets::button(&mut frame, b, state);
            let mut available = b.size.x - 58. * s;
            if matches!(action, PauseAction::Monitor | PauseAction::Camera) {
                available -= 86. * s;
                let badge = Rect::new(
                    b.origin.x + b.size.x - 96. * s,
                    mid - 15. * s,
                    84. * s,
                    30. * s,
                );
                widgets::plate(&mut frame, badge, 4. * s, NIGHT);
                let (value, ink) = if action == PauseAction::Camera {
                    (self.camera.as_str(), ICE)
                } else {
                    (
                        self.monitor.label(),
                        if control.checked == Some(true) {
                            MINT
                        } else {
                            MUTED
                        },
                    )
                };
                frame.label(value, badge, 13. * s, ink);
            }
            use crate::Icon;
            let icon = match action {
                PauseAction::Resume => Icon::Play,
                PauseAction::Monitor => Icon::Monitor,
                PauseAction::Benchmark => Icon::Play,
                PauseAction::Graphics => Icon::Display,
                PauseAction::Audio => Icon::Speaker,
                PauseAction::Camera => Icon::Camera,
                PauseAction::Fullscreen if self.fullscreen == Some(true) => Icon::ExitFullscreen,
                PauseAction::Fullscreen => Icon::Fullscreen,
                PauseAction::Quit => Icon::Quit,
            };
            frame.icon(
                icon,
                Vec2::new(left + 7. * s, mid),
                24. * s,
                state.icon_ink(),
            );
            frame.text(
                control.label,
                Vec2::new(left + 30. * s, mid),
                false,
                BODY * s,
                available,
                state.ink(),
            );
            record(b, start..frame.quads.len());
        }
        let footer = panel.size.y / s - 26.;
        if let Some(lines) = &self.benchmark {
            for (line, offset, ink) in [(&lines[0], -9., ICE), (&lines[1], 9., PAPER)] {
                frame.text(line, at(footer + offset), true, 14. * s, width, ink);
            }
            return frame;
        }
        widgets::ribbon(
            &mut frame,
            Rect::new(center - width / 2., at(footer - 5.).y, 50. * s, 9. * s),
        );
        frame.text(
            if self.fullscreen.is_some() {
                "P / Esc  Resume     F  Full screen"
            } else {
                "P / Esc  Resume"
            },
            at(footer),
            true,
            SMALL * s,
            width - 104. * s,
            MUTED,
        );
        frame
    }
}
