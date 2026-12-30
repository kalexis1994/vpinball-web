//! A calibrated fader. The cursor and the input mapping use the same rail.
use super::{outlined_plate, plate};
use crate::{Finish, Frame, Rect, theme::*};

pub struct VolumeScale {
    left: f32,
    width: f32,
    center_y: f32,
    maximum: f64,
}

impl VolumeScale {
    pub const STEP: f64 = 0.001;
    pub const HANDLE_WIDTH: f32 = 18.;

    pub fn new(target: Rect, maximum: f64) -> Self {
        let inset = 18.;
        Self {
            left: target.origin.x + inset,
            width: (target.size.x - 2. * inset).max(1.),
            center_y: target.origin.y + target.size.y * 0.5,
            maximum,
        }
    }

    pub fn position(&self, level: f64) -> f32 {
        self.left + self.width * (level / self.maximum).clamp(0., 1.) as f32
    }

    pub fn level_at(&self, x: f32) -> f64 {
        ((x - self.left) / self.width).clamp(0., 1.) as f64 * self.maximum
    }

    pub fn draw(&self, frame: &mut Frame, level: f64, held: bool) {
        let y = self.center_y;
        let cursor = self.position(level);
        let track = Rect::new(self.left - 6., y - 10., self.width + 12., 20.);
        plate(frame, track, 4., NIGHT);

        // Each segment represents five percentage points, including the boost range.
        let count = (self.maximum * 20.).round() as usize;
        let step = self.width / count as f32;
        for i in 0..count {
            let x = self.left + i as f32 * step;
            let gap = 3_f32.min(step * 0.35);
            let segment = Rect::new(x + gap / 2., y - 6., step - gap, 12.);
            let lit = (cursor - segment.origin.x).clamp(0., segment.size.x);
            if lit < segment.size.x {
                frame.fill(segment, 0., LINE).slant = 0.2;
            }
            if lit > 0. {
                let mut active = segment;
                active.size.x = lit;
                frame
                    .fill(active, 0., SPECTRUM[i * SPECTRUM.len() / count])
                    .slant = 0.2;
            }
        }

        // Mark unity independently of the maximum on boosted channels.
        for tick in 0..=count / 2 {
            let x = self.position(tick as f64 / 10.);
            let (length, ink) = match tick {
                10 => (6., SUN),
                _ if tick % 5 == 0 || tick == count / 2 => (5., MUTED),
                _ => (3., LINE),
            };
            frame.fill(Rect::new(x - 1., y + 12., 2., length), 0., ink);
        }

        let width = Self::HANDLE_WIDTH;
        let handle = Rect::new(cursor - width / 2., y - 15., width, 30.);
        plate(frame, handle.expand(2.), 5., NIGHT);
        outlined_plate(
            frame,
            handle,
            4.,
            PAPER,
            if held { SUN } else { PAPER },
            1.5,
        )
        .finish = Finish::Chrome;
        plate(frame, Rect::new(cursor - 3., y - 11., 6., 22.), 2., NIGHT);
        frame.fill(
            Rect::new(cursor - 1., y - 9., 2., 18.),
            0.,
            if held { SUN } else { ICE },
        );
    }
}
