//! Reusable decorations and control states. All dimensions are logical pixels.
mod spinner;
use crate::{Border, Finish, Frame, Quad, Rect, theme::*};
pub use spinner::spinner;
use vpw_math::Vec2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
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
}

pub fn plate(frame: &mut Frame, b: Rect, cut: f32, ink: Ink) {
    frame.fill(b, 0., ink).cut = cut;
}

/// Measure the border perpendicular to the same contour on all eight edges.
pub fn outlined_plate(
    frame: &mut Frame,
    bounds: Rect,
    cut: f32,
    fill: Ink,
    border: Ink,
    width: f32,
) -> &mut Quad {
    let face = frame.fill(bounds, 0., fill);
    face.cut = cut;
    let [red, green, blue, _] = border;
    face.border = Some(Border {
        width,
        rgb: [red, green, blue],
    });
    face
}

pub fn ribbon(frame: &mut Frame, b: Rect) {
    let step = b.size.x / 6.;
    for (i, ink) in SPECTRUM.iter().enumerate() {
        frame
            .fill(
                Rect::new(
                    b.origin.x + step * i as f32,
                    b.origin.y,
                    step * 0.79,
                    b.size.y,
                ),
                0.,
                *ink,
            )
            .slant = 0.34;
    }
}

pub fn title(frame: &mut Frame, text: &str, anchor: Vec2, em: f32, width: f32) {
    let unit = em / 48.;
    for (offset, ink, finish) in [
        (5., CHERRY, Finish::Solid),
        (3., NIGHT, Finish::Solid),
        (0., PAPER, Finish::Chrome),
    ] {
        let first = frame.quads.len();
        frame.text(
            text,
            anchor + Vec2::new(-offset * 0.6, offset) * unit,
            true,
            em,
            width,
            ink,
        );
        for glyph in &mut frame.quads[first..] {
            glyph.slant = 0.20;
            glyph.finish = finish;
        }
    }
}

pub fn cabinet_trim(frame: &mut Frame, b: Rect, cut: f32) {
    let panel = frame.fill(b, 0., PAPER);
    panel.finish = Finish::CabinetTrim;
    panel.cut = cut;
}

pub fn cabinet(frame: &mut Frame, b: Rect, wide: bool) {
    frame.fill(b, 0., PAPER).finish = if wide {
        Finish::WideCabinet
    } else {
        Finish::Cabinet
    };
}

pub fn button(frame: &mut Frame, b: Rect, state: State) {
    let s = (b.size.y / 54.).min(1.);
    let base = match state {
        State::Focused => CHERRY,
        State::Pressed => SUN,
        State::Idle => KEY,
        State::Disabled => PANEL,
    };
    let border = match state {
        State::Focused | State::Pressed => PAPER,
        _ => LINE,
    };
    // Only the corner cut scales down on compact controls.
    let face = outlined_plate(frame, b, CUT * s, base, border, 1.);
    if matches!(state, State::Focused | State::Pressed) {
        face.finish = Finish::Enamel;
    }
}

pub fn switch(frame: &mut Frame, center: Vec2, s: f32, on: bool) {
    let track = Rect::new(center.x - 22. * s, center.y - 11. * s, 44. * s, 22. * s);
    plate(frame, track, 5. * s, NIGHT);
    let x = if on { 2. } else { -19. };
    plate(
        frame,
        Rect::new(center.x + x * s, center.y - 8. * s, 17. * s, 16. * s),
        3. * s,
        if on { MINT } else { MUTED },
    );
}

pub fn meter(frame: &mut Frame, b: Rect, amount: f32) {
    let count = 20;
    let step = b.size.x / count as f32;
    for i in 0..count {
        let ink = if (i as f32) < (amount.clamp(0., 1.) * count as f32).round() {
            SPECTRUM[i * 6 / count]
        } else {
            LINE
        };
        frame
            .fill(
                Rect::new(
                    b.origin.x + i as f32 * step,
                    b.origin.y,
                    step * 0.77,
                    b.size.y,
                ),
                0.,
                ink,
            )
            .slant = 0.2;
    }
}
