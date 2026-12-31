//! Scale only the 3D scene. Text, touch targets and the final composite stay
//! on the physical surface, including when Android changes orientation.
use vpw_render::TableRenderer;
use vpw_ui::graphics::Graphics;

const SCALES: [f32; 5] = [1., 0.85, 0.70, 0.55, 0.40];

#[derive(Default)]
pub(super) struct Resolution {
    pub tier: usize,
    stable_seconds: u32,
    window_start: Option<u64>,
    frames: u32,
    previous_fps: Option<f64>,
    cooldown: u32,
}

pub(crate) fn initial_scale(graphics: Graphics, density: f32) -> f32 {
    let density_limit = if graphics.adaptive {
        (2. / density.max(1.)).min(1.)
    } else {
        1.
    };
    density_limit * (f32::from(graphics.resolution) / 100.)
}

impl Resolution {
    pub fn interrupt(&mut self) {
        self.window_start = None;
        self.frames = 0;
        self.stable_seconds = 0;
        self.previous_fps = None;
    }

    pub fn apply(&self, renderer: &mut TableRenderer, logical_width: f32) {
        let graphics = renderer.graphics();
        let density = renderer.size().0 as f32 / logical_width.max(1.);
        let scale = initial_scale(graphics, density);
        let rung = self.tier.saturating_sub(usize::from(graphics.reflections));
        renderer.set_reflection_enabled(self.tier == 0);
        let minimum = initial_scale(
            Graphics {
                resolution: 40,
                ..graphics
            },
            density,
        );
        renderer.set_render_scale((scale * SCALES[rung]).max(minimum));
    }

    // Measure delivered frames, including skipped Choreographer callbacks.
    // Submission time includes the FIFO wait and is not a GPU timer.
    pub fn present(&mut self, now: u64, graphics: Graphics) -> bool {
        if !graphics.adaptive {
            return false;
        }
        let Some(start) = self.window_start else {
            self.window_start = Some(now);
            return false;
        };
        self.frames += 1;
        let elapsed = now.saturating_sub(start);
        if elapsed < 1000 {
            return false;
        }
        let fps = self.frames as f64 * 1000. / elapsed as f64;
        self.frames = 0;
        self.window_start = Some(now);
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return false;
        }
        // A fixed display cap or CPU bottleneck can mask the benefit of
        // reducing pixels. Restore detail if the last reduction did not help.
        if let Some(before) = self.previous_fps.take()
            && fps < before + 2.
            && self.tier > 0
        {
            self.tier -= 1;
            self.cooldown = 10;
            return true;
        }
        let lowest = SCALES.len() - 1 + usize::from(graphics.reflections);
        if fps < 50. && self.tier < lowest {
            self.tier += 1;
            self.stable_seconds = 0;
            self.previous_fps = Some(fps);
            return true;
        }
        if fps >= 57. && self.tier > 0 {
            self.stable_seconds += 1;
            if self.stable_seconds >= 10 {
                self.stable_seconds = 0;
                self.tier -= 1;
                return true;
            }
        } else {
            self.stable_seconds = 0;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_dense_surfaces_only_when_adaptive() {
        for density in [2., 3., 4.] {
            let scale = initial_scale(Graphics::MEDIUM, density);
            assert_eq!((360. * density * scale).round(), 612.);
        }
        let fixed = Graphics {
            adaptive: false,
            ..Graphics::MEDIUM
        };
        assert_eq!(initial_scale(fixed, 4.), 0.85);
    }

    fn second(resolution: &mut Resolution, start: u64, hz: u64) {
        for i in 1..=hz {
            resolution.present(start + i * 1000 / hz, Graphics::MEDIUM);
        }
    }

    #[test]
    fn slows_down_quickly_and_recovers_after_sustained_headroom() {
        let mut resolution = Resolution::default();
        resolution.present(0, Graphics::MEDIUM);
        second(&mut resolution, 0, 35);
        assert_eq!(resolution.tier, 1);
        for i in 1..=9 {
            second(&mut resolution, i * 1000, 60);
        }
        assert_eq!(resolution.tier, 1);
        second(&mut resolution, 10000, 60);
        assert_eq!(resolution.tier, 0);
    }

    #[test]
    fn a_fixed_refresh_cap_does_not_strip_detail() {
        let mut resolution = Resolution::default();
        resolution.present(0, Graphics::MEDIUM);
        for i in 0..6 {
            second(&mut resolution, i * 1000, 30);
        }
        assert_eq!(resolution.tier, 0);
        resolution.interrupt();
        assert!(!resolution.present(60_000, Graphics::MEDIUM));
    }
}
