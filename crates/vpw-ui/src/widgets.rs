//! Reusable decorations and control states. All dimensions are logical pixels.
use crate::{Finish, Frame, Rect, theme::*};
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

pub fn horizon(frame: &mut Frame, b: Rect, cut: f32) {
    draw_horizon(frame, b, cut, Finish::Horizon);
}

pub fn wide_horizon(frame: &mut Frame, b: Rect) {
    draw_horizon(frame, b, 0., Finish::WideHorizon);
}

fn draw_horizon(frame: &mut Frame, b: Rect, cut: f32, finish: Finish) {
    let sky = frame.fill(b, 0., PAPER);
    sky.finish = finish;
    sky.cut = cut;
    for (u, v, k) in [
        (0.11, 0.32, 0.24),
        (0.85, 0.22, 0.33),
        (0.29, 0.16, 0.16),
        (0.94, 0.54, 0.17),
    ] {
        let d = b.size.y * k;
        let center = b.origin + b.size * Vec2::new(u, v);
        frame
            .fill(
                Rect {
                    origin: center - d * 0.5,
                    size: Vec2::splat(d),
                },
                0.,
                PAPER,
            )
            .finish = Finish::Star;
    }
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
    plate(frame, b, CUT * s, border);
    let face = frame.fill(b.expand(-s), 0., base);
    face.cut = (CUT - 1.) * s;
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
