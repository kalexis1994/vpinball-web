//! Opaque score panels shared by the cabinet, desktop backdrop and HUD.
use crate::segments::{Raster, bloom};

/// Draw a physical dot matrix. A powered-off dot and the space between
/// cells both expose the black panel, never the artwork behind it.
pub fn draw(dots: &[u8], width: usize, height: usize, size: (u32, u32)) -> Raster {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let mut rgba = vec![[0u8, 0, 0, 255]; w * h].into_flattened();
    if width == 0 || height == 0 || width.saturating_mul(height) > dots.len() {
        return Raster {
            width: size.0,
            height: size.1,
            rgba,
        };
    }

    // Keep dots square even on windows wider than the machine's display.
    let cell = (w / width).min(h / height).max(1);
    let top = (h.saturating_sub(height * cell)) / 2;
    let left = (w.saturating_sub(width * cell)) / 2;
    // A dot fills most of its cell, so the grid between them stays visible.
    let dot = (cell * 4 / 5).max(1);
    let inset = (cell - dot) / 2;

    for y in 0..height {
        for x in 0..width {
            let level = dots[y * width + x];
            if level == 0 {
                continue;
            }
            // 0 is dark, 255 is full, and everything between is the board's
            // own flicker averaged the way an eye averages it — see
            // `vpw_ws::dmd::Pwm`. Not four steps: a game animates by moving a
            // dot between the two frames, and four steps of that strobe.
            let scale = f32::from(level) / 255.0;
            let colour = [
                (255.0 * scale) as u8,
                (150.0 * scale) as u8,
                (30.0 * scale) as u8,
                255,
            ];
            for dy in 0..dot {
                let py = top + y * cell + inset + dy;
                if py >= h {
                    continue;
                }
                for dx in 0..dot {
                    let px = left + x * cell + inset + dx;
                    if px >= w {
                        continue;
                    }
                    let at = (py * w + px) * 4;
                    rgba[at..at + 4].copy_from_slice(&colour);
                }
            }
        }
    }

    // The same phosphor halo the segment display gets: a dot matrix is the
    // same gas behind the same glass, and the dots are round for the same
    // reason. See `crate::segments::bloom`.
    bloom(&mut rgba, size.0, size.1, 0.5, [255, 150, 30]);

    Raster {
        width: size.0,
        height: size.1,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_and_incomplete_frames_keep_the_black_panel() {
        for frame in [&[0u8, 0][..], &[255][..]] {
            let panel = draw(frame, 2, 1, (12, 4));
            assert!(
                panel
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [0, 0, 0, 255])
            );
        }
    }

    #[test]
    fn gaps_margins_and_dim_dots_are_opaque() {
        let panel = draw(&[255, 0, 64], 3, 1, (18, 4));
        assert!(panel.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        assert_eq!(panel.rgba[3 * 4], 255);
        // Bloom can lift the dim dot slightly above its input intensity.
        assert!((64..80).contains(&panel.rgba[11 * 4]));
    }
}
