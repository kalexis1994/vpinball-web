//! Route a scripted DMD to the selected PuP backglass, in normalized coordinates.
use super::{Media, columns, panels};

type Window = [f32; 4];

#[derive(Default)]
pub(super) enum Layout {
    #[default]
    Separate,
    Fixed(Window),
    Detect,
}

fn display_window(entry: &serde_json::Value) -> Option<Window> {
    let target = entry["Target"].as_str().unwrap_or("Backglass");
    let source = entry["Source"].as_str().unwrap_or("");
    if !target.eq_ignore_ascii_case("Backglass")
        || !(source.is_empty() || source.eq_ignore_ascii_case("ctrl://default/display"))
    {
        return None;
    }
    // PUPManager uses output pixels. Our virtual backglass is a 1080p canvas,
    // independent of HUD scale and the decoder's downsampled frame size.
    let origin = |key: &str| entry.get(key).map_or(Some(0), serde_json::Value::as_u64);
    let x = origin("X")? as f32 / 1920.;
    let y = origin("Y")? as f32 / 1080.;
    let w = entry["W"].as_u64()? as f32 / 1920.;
    let h = entry["H"].as_u64()? as f32 / 1080.;
    (w > 0. && h > 0. && x + w <= 1. && y + h <= 1.).then_some([x, y, w, h])
}

fn layout(displays: &str, screens: &str, option: &str) -> Layout {
    if let Ok(doc) = serde_json::from_str::<serde_json::Value>(displays)
        && let Some(entries) = doc.as_array().or_else(|| doc["Displays"].as_array())
    {
        return entries
            .iter()
            .find_map(display_window)
            .map_or(Layout::Separate, Layout::Fixed);
    }
    for row in screens.lines() {
        let fields = columns(row.trim());
        if fields.first().is_some_and(|id| id == "1") {
            return match fields.get(5) {
                Some(mode) if !mode.eq_ignore_ascii_case("off") => {
                    match panels::placement(1, fields.get(7).map_or("", String::as_str)) {
                        Some((2, rect)) => Layout::Fixed(rect),
                        _ => Layout::Separate,
                    }
                }
                _ => Layout::Separate,
            };
        }
    }
    // Legacy installers sometimes encode the destination only in the option name.
    let option = option.to_ascii_lowercase().replace(['_', '-'], " ");
    let glass = option.contains("on bg") || option.contains("on backglass");
    if glass
        && option.split_whitespace().any(|word| word == "dmd")
        && !["no dmd", "dmd separate", "separate dmd", "without dmd"]
            .iter()
            .any(|s| option.contains(s))
    {
        Layout::Detect
    } else {
        Layout::Separate
    }
}

impl Media {
    pub fn configure_score(&mut self, displays: &str, screens: &str, option: &str) {
        self.score_layout = layout(displays, screens, option);
    }

    pub fn separate_topper(&self) -> bool {
        self.panels.values().any(|p| p.parent == 0)
    }

    pub fn score_window(&self) -> Option<Window> {
        self.panels.get(&2)?;
        let [x, y, w, h] = match self.score_layout {
            Layout::Separate => return None,
            Layout::Fixed(rect) => rect,
            Layout::Detect => self.panels.values().find_map(|p| p.channel.aperture)?,
        };
        Some(if self.separate_topper() {
            [x, (1. + 2. * y) / 3., w, h * 2. / 3.]
        } else {
            [x, y, w, h]
        })
    }

    /// Inspect the transparent frame once on upload, never on video playback ticks.
    pub fn inspect_overlay(&mut self, screen: u32, rgba: &[u8]) {
        if !matches!(self.score_layout, Layout::Detect)
            || !self
                .panels
                .get(&screen)
                .is_some_and(|p| p.parent == 2 && p.rect == [0., 0., 1., 1.])
        {
            return;
        }
        let window = aperture(rgba, |cx, cy| {
            self.panels.values().any(|panel| {
                let [x, y, w, h] = panel.rect;
                panel.parent == 2
                    && (w < 1. || h < 1.)
                    && (x..x + w).contains(&cx)
                    && (y..y + h).contains(&cy)
            })
        });
        self.panels.get_mut(&screen).unwrap().channel.aperture = window;
    }
}

/// Find enclosed, mostly rectangular openings. Reject the video window and
/// positions already occupied by other channels, including embedded toppers.
fn aperture(rgba: &[u8], occupied: impl Fn(f32, f32) -> bool) -> Option<Window> {
    const WIDTH: usize = 480;
    const HEIGHT: usize = 270;
    if rgba.len() != WIDTH * HEIGHT * 4 {
        return None;
    }
    let mut open: Vec<_> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3] < 100)
        .collect();
    let mut pending = Vec::new();
    let mut best = None;
    let mut distance = f32::INFINITY;
    for start in 0..open.len() {
        if !std::mem::take(&mut open[start]) {
            continue;
        }
        pending.push(start);
        let (mut left, mut top, mut right, mut bottom) = (WIDTH, HEIGHT, 0, 0);
        let mut area = 0;
        while let Some(index) = pending.pop() {
            let (x, y) = (index % WIDTH, index / WIDTH);
            left = left.min(x);
            right = right.max(x + 1);
            top = top.min(y);
            bottom = bottom.max(y + 1);
            area += 1;
            let mut visit = |i: usize| {
                if std::mem::take(&mut open[i]) {
                    pending.push(i);
                }
            };
            if x > 0 {
                visit(index - 1);
            }
            if x + 1 < WIDTH {
                visit(index + 1);
            }
            if y > 0 {
                visit(index - WIDTH);
            }
            if y + 1 < HEIGHT {
                visit(index + WIDTH);
            }
        }
        let (w, h) = (right - left, bottom - top);
        let aspect = w as f32 / h as f32;
        if left == 0
            || top == 0
            || right == WIDTH
            || bottom == HEIGHT
            || w < WIDTH / 10
            || h < HEIGHT / 25
            || area * 5 < w * h * 4
            || !(2.5..=5.5).contains(&aspect)
            || (aspect - 4.).abs() >= distance
            || occupied(
                (left + right) as f32 / (2 * WIDTH) as f32,
                (top + bottom) as f32 / (2 * HEIGHT) as f32,
            )
        {
            continue;
        }
        distance = (aspect - 4.).abs();
        best = Some([
            left as f32 / WIDTH as f32,
            top as f32 / HEIGHT as f32,
            w as f32 / WIDTH as f32,
            h as f32 / HEIGHT as f32,
        ]);
    }
    best
}

#[cfg(test)]
mod tests;
