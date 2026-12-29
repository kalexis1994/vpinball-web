//! A pinball surrounded by a chase of cabinet lamps.
use crate::{Finish, Frame, Rect, theme::*};
use vpw_math::Vec2;

/// Draw a complete indicator in logical pixels, driven by the presentation clock.
pub fn spinner(frame: &mut Frame, center: Vec2, diameter: f32, elapsed_ms: f32, opacity: f32) {
    if diameter < 8. || opacity <= 0. {
        return;
    }
    let radius = diameter * 0.5;
    let circle = |frame: &mut Frame, point: Vec2, r: f32, mut ink: Ink, finish: Finish| {
        ink[3] = (ink[3] as f32 * opacity.clamp(0., 1.)).round() as u8;
        frame
            .fill(
                Rect {
                    origin: point - r,
                    size: Vec2::splat(2. * r),
                },
                r,
                ink,
            )
            .finish = finish;
    };
    circle(frame, center, radius, NIGHT, Finish::Solid);
    circle(frame, center, radius * 0.62, LINE, Finish::Solid);
    circle(frame, center, radius * 0.57, NIGHT, Finish::Solid);
    circle(frame, center, radius * 0.48, PAPER, Finish::SteelBall);

    // A moving white pulse leads the rainbow around the steel ball.
    const BULBS: usize = 24;
    let turns = (elapsed_ms / 1150.).fract();
    let orbit = |turn: f32| {
        let (sine, cosine) = (turn * std::f32::consts::TAU).sin_cos();
        center + Vec2::new(sine, -cosine) * (radius * 0.8)
    };
    for index in 0..BULBS {
        let turn = index as f32 / BULBS as f32;
        let strength = 1. - (turns - turn).rem_euclid(1.);
        let mut colour = SPECTRUM[index * SPECTRUM.len() / BULBS];
        colour[3] = (52. + strength * 203.) as u8;
        circle(
            frame,
            orbit(turn),
            radius * (0.049 + 0.044 * strength),
            colour,
            Finish::Solid,
        );
    }
    let leading = orbit(turns);
    circle(
        frame,
        leading,
        radius * 0.19,
        [255, 227, 156, 84],
        Finish::Solid,
    );
    circle(frame, leading, radius * 0.105, PAPER, Finish::Solid);
}
