//! A non-interactive overlay. Use the cabinet inks and the UI's own glyphs,
//! keeping chart and labels in logical pixels even under adaptive resolution.
use super::{Model, Page};
use crate::{Frame, Rect, telemetry::MonitorMode, theme::*, widgets};

const FRAME_BUDGET_MS: f32 = 1000. / 60.;

fn timing_color(ms: f32) -> Ink {
    if ms > 2. * FRAME_BUDGET_MS {
        CHERRY
    } else if ms > FRAME_BUDGET_MS + 0.5 {
        SUN
    } else {
        MINT
    }
}

fn chart(frame: &mut Frame, model: &Model, bounds: Rect) {
    let times = &model.frame_history.times_ms;
    frame.fill(bounds, 2., [3, 5, 18, 220]);
    let base = bounds.origin.y + bounds.size.y;
    let h = bounds.size.y;
    let step = bounds.size.x / 60.;
    // Two frames per column. Retain the slower one so spikes stay visible.
    for (i, &ms) in times.iter().rev().step_by(2).enumerate() {
        let slower = times
            .len()
            .checked_sub(2 * i + 2)
            .map_or(ms, |j| ms.max(times[j]));
        let height = (h * slower / (3. * FRAME_BUDGET_MS)).clamp(1., h);
        let x = bounds.origin.x + (59 - i) as f32 * step;
        frame.fill(
            Rect::new(x, base - height, step - 1., height),
            0.,
            timing_color(slower),
        );
    }
    frame.fill(
        Rect::new(bounds.origin.x, base - h / 3., bounds.size.x, 1.),
        0.,
        [255, 245, 216, 145],
    );
}

fn details(m: &Model) -> Vec<(&'static str, String)> {
    let s = &m.stats;
    let time = |key: &str| {
        s[key]
            .as_f64()
            .map_or_else(|| "--".into(), |v| format!("{v:.2} ms"))
    };
    let count = |key: &str| s[key].as_f64().unwrap_or_default().round() as u64;
    let dimensions = format!("{}x{}", count("sceneWidth"), count("sceneHeight"));
    let profile = s["physicsProfile"].as_str().unwrap_or("--");
    vec![
        ("Physics", time("stepMs")),
        ("GPU", time("gpuMs")),
        ("Sync", time("syncMs")),
        ("Scene", time("gpuSceneMs")),
        ("Submit", time("renderMs")),
        ("Mirror", time("gpuReflectionMs")),
        ("Ticks", format!("{} Hz", count("tps"))),
        ("Post FX", time("gpuPostMs")),
        ("Scene px", dimensions),
        ("MSAA", format!("{}x", count("msaa"))),
        (
            if s["backend"].is_string() {
                "Backend"
            } else {
                "WASM"
            },
            if let Some(backend) = s["backend"].as_str() {
                backend.into()
            } else {
                s["wasmMiB"]
                    .as_f64()
                    .map_or_else(|| "--".into(), |v| format!("{v:.0} MiB"))
            },
        ),
        ("Quality tier", count("qualityTier").to_string()),
        ("Light reuse", count("lightsReused").to_string()),
        ("Probe reuse", count("reflectionReused").to_string()),
        ("Physics VP", profile.to_owned()),
        ("Balls", count("balls").to_string()),
    ]
}

pub(super) fn draw(p: &mut Page, m: &Model, top: f32, bottom: f32, pause: Rect, notice: bool) {
    if m.monitor == MonitorMode::Off {
        return;
    }
    let full = m.monitor == MonitorMode::Full;
    let minimal = m.monitor == MonitorMode::Minimal;
    let screen = p.frame.size.x;
    let right = pause.origin.x > screen * 0.5;
    let summary = m.frame_history.summary();
    let fps = summary
        .as_ref()
        .map_or_else(|| "--".to_owned(), |s| format!("{:.0}", s.fps));
    let color = summary.as_ref().map_or(ICE, |s| timing_color(s.mean_ms));
    let width = if minimal {
        90.
    } else {
        (screen - 24.).min(if full { 314. } else { 252. })
    };
    let requested_height: f32 = if minimal {
        32.
    } else if full {
        254.
    } else {
        83.
    };
    let mut x = if right && !(m.touch && full && screen > p.frame.size.y) {
        screen - width - 12.
    } else {
        12.
    };
    let mut y = top + if notice { 96. } else { 61. };
    // Keep the small counter adjacent to pause when there is space for it.
    if minimal && !m.update {
        let offset = if right {
            pause.origin.x - width - 6.
        } else {
            pause.origin.x + pause.size.x + 6.
        };
        let counter = Rect::new(offset, top + 16., width, 32.);
        if !super::hud::score_bounds(p, m).is_some_and(|score| super::hud::overlaps(score, counter))
        {
            x = offset;
            y = top + 16.;
        }
    }
    let limit = if full && m.touch && screen > p.frame.size.y {
        bottom - 78.
    } else {
        bottom - 6.
    };
    let height = requested_height.min((limit - y).max(1.));
    let b = Rect::new(x, y, width, height);
    let frame = &mut p.frame;
    widgets::plate(frame, b, 6., [8, 12, 32, 236]);
    if minimal {
        frame.fill(Rect::new(x + 5., y + 7., 3., 18.), 0., color);
        frame.line(&fps, Rect::new(x + 13., y, 39., height), 17., PAPER);
        frame.line("FPS", Rect::new(x + 53., y, 33., height), 12., color);
        p.node("stats", "Performance monitor", "monitor", b).value = Some(format!("{fps} FPS"));
        return;
    }
    let scale = height / requested_height;
    let rect = |dx, dy, w, h| Rect::new(x + dx, y + dy * scale, w, h * scale);
    let average = summary
        .as_ref()
        .map_or_else(|| "--".into(), |s| format!("{:.1} ms", s.mean_ms));
    let low = summary
        .as_ref()
        .map_or_else(|| "--".into(), |s| format!("{:.0}", s.low_fps));
    let peak = summary
        .as_ref()
        .map_or_else(|| "--".into(), |s| format!("{:.1} ms", s.peak_ms));
    widgets::ribbon(frame, rect(11., 7., 46., 5.));
    frame.line(&fps, rect(10., 14., 63., 30.), 26. * scale, PAPER);
    frame.line("FPS", rect(75., 19., 32., 21.), 12. * scale, color);
    let step = (width - 116.) / if full { 3. } else { 2. };
    for (i, (label, value)) in [("FRAME", &average), ("1% LOW", &low), ("PEAK", &peak)]
        .into_iter()
        .take(if full { 3 } else { 2 })
        .enumerate()
    {
        let left = 112. + step * i as f32;
        frame.line(label, rect(left, 6., step - 2., 15.), 10. * scale, MUTED);
        frame.line(
            value,
            rect(left, 22., step - 2., 19.),
            12. * scale,
            if i == 1 { SUN } else { ICE },
        );
    }
    chart(frame, m, rect(10., 46., width - 20., 28.));
    let mut text = format!("{fps} FPS  Frame {average}  1% low {low}");
    if full {
        text.push_str(&format!("  Peak {peak}"));
        let column = (width - 26.) * 0.5;
        for (i, (key, value)) in details(m).into_iter().enumerate() {
            let left = 10. + (i % 2) as f32 * (column + 6.);
            let row = 80. + (i / 2) as f32 * 21.;
            if matches!(i, 8 | 12) {
                frame.fill(rect(left, row - 1., column, 1.), 0., LINE);
            }
            frame.line(key, rect(left, row, column * 0.49, 20.), 11. * scale, MUTED);
            frame.label(
                &value,
                rect(left + column * 0.49, row, column * 0.51, 20.),
                12. * scale,
                if i % 2 == 0 { PAPER } else { ICE },
            );
            text.push_str(&format!("  {key} {value}"));
        }
    }
    p.node("stats", "Performance monitor", "monitor", b).value = Some(text);
}
