use super::{model::Model, page::Page};
use crate::{Icon, Input, PauseMenu, Rect, theme::*, widgets};
use vpw_math::Vec2;

pub const BACKGLASS_IMAGE: &str = "@backglass";

pub(super) fn pause(p: &mut Page, m: &Model) {
    let mut menu = PauseMenu::new(&m.title, m.monitor);
    menu.camera = m.settings["camera"]
        .as_str()
        .unwrap_or("front")
        .to_uppercase();
    menu.fullscreen = m.fullscreen;
    menu.benchmark.clone_from(&m.benchmark);
    let size = p.frame.size;
    for control in menu.controls(size) {
        use crate::PauseAction::*;
        let id = match control.action {
            Resume => "resume",
            Monitor => "monitor",
            Benchmark => "benchmark",
            Graphics => "graphics",
            Audio => "audio",
            Camera => "set:camera",
            Fullscreen => "fullscreen",
            Quit => "quit",
        };
        if p.focus == id {
            menu.handle(size, Input::Focus(control.action));
        }
        if p.pressed == id {
            menu.handle(
                size,
                Input::Down(0, control.bounds.origin + control.bounds.size * 0.5),
            );
        }
        let node = p.node(id, control.label, "button", control.bounds);
        node.checked = control.checked;
        if id == "monitor" {
            node.value = Some(format!("{} {}", control.label, m.monitor.label()));
        } else if control.action == Camera {
            node.value = Some(format!("Camera {}", menu.camera));
        }
    }
    p.frame = menu.paint_controls(size, |bounds, quads| p.controls.button(bounds, quads));
    p.frame.scene = scene_interval(size, m);
    p.modal = true;
}

fn separate_backglass(m: &Model) -> bool {
    matches!(
        m.settings["camera"].as_str(),
        Some("perspective" | "overhead")
    )
}

/// Room measured from the screen edge to the outside of the projected rail.
fn side_space(width: f32, m: &Model) -> Option<f32> {
    let field = &m.stats["playfield"];
    let start = field[0].as_f64()? as f32;
    let end = start + field[2].as_f64()? as f32;
    let fraction = if m.settings["scoreSide"] == "left" {
        start
    } else {
        1. - end
    };
    let room = width * fraction.clamp(0., 0.5);
    (room >= 152.).then_some(room)
}

fn score_aspect(m: &Model) -> f32 {
    if m.stats["fullDmd"] == true {
        16. / 9.
    } else {
        4.
    }
}

// FullDMD can coexist with LED windows (for example TNA). Only suppress
// the generic duplicate of the same segment display.
fn score_on_glass(integrated_score: bool, full_dmd: bool) -> bool {
    integrated_score && !full_dmd
}

#[test]
fn full_dmd_remains_visible_below_led_windows() {
    assert!(!score_on_glass(true, true));
    assert!(score_on_glass(true, false));
    assert!(!score_on_glass(false, false));
}

fn scene_interval(size: Vec2, m: &Model) -> [f32; 2] {
    if !separate_backglass(m) || side_space(size.x, m).is_some() {
        return [0., 1.];
    }
    let fraction = (size.x / score_aspect(m) / size.y).min(0.13);
    match m.settings["scoreDock"].as_str().unwrap_or("top") {
        "hidden" => [0., 1.],
        "bottom" => [0., 1. - fraction],
        _ => [fraction, 1.],
    }
}

pub(super) fn live(p: &mut Page, m: &Model) {
    p.live = true;
    let size = p.frame.size;
    let width = size.x;
    let short = size.y.min(width);
    let s = (short / 380.).clamp(0.66, 1.22);
    let separate = separate_backglass(m);
    let aspect = score_aspect(m);
    let room = side_space(width, m);
    let dock = m.settings["scoreDock"].as_str().unwrap_or("top");
    let left = m.settings["scoreSide"] == "left";
    p.frame.scene = scene_interval(size, m);
    let [top, bottom] = p.frame.scene.map(|v| v * size.y);
    let key = 54. * s;
    let flipper_y = bottom - key - 13.;
    let plunger_y = flipper_y - 2.1 * key;
    let mut aperture = None;
    if room.is_none() && separate && dock != "hidden" {
        let height = (width / aspect).min(size.y * 0.13);

        p.score = Some([
            (width - height * aspect) / 2.,
            if top > 0. { 0. } else { bottom },
            height * aspect,
            height,
        ]);
    } else if let Some(room) = room.filter(|_| separate) {
        let w = (room - 56.).min(640.).min(size.y);
        let cx = if left { room * 0.5 } else { width - room * 0.5 };
        let score_height = w / aspect;
        // The score and artwork share a column with the selected side's controls.
        let panel_bottom = if m.touch {
            if left { flipper_y } else { plunger_y }
        } else {
            bottom
        };
        let mut y = (panel_bottom - score_height) * 0.5;
        let mut integrated = false;
        if let Some(aspect) = m.backglass_aspect.filter(|ratio| *ratio > 0.) {
            let use_glass = score_on_glass(m.integrated_score, m.stats["fullDmd"] == true);
            let window = m.pup_score_window.or(m.score_window);
            let extra = if window.is_some() || use_glass {
                0.
            } else {
                score_height + 8.
            };
            let available = (panel_bottom - extra - 48.).max(0.);
            let height = (w / aspect).min(available);
            if height >= 64. {
                let art_width = height * aspect;
                y = (panel_bottom - height - extra) * 0.5;
                p.frame.image(
                    BACKGLASS_IMAGE,
                    Rect::new(cx - art_width * 0.5, y, art_width, height),
                );
                integrated = use_glass;
                if let Some([left, top, width, fraction]) = window {
                    p.score = Some([
                        cx + (left - 0.5) * art_width,
                        y + top * height,
                        width * art_width,
                        fraction * height,
                    ]);
                    if m.pup_score_window.is_some() {
                        aperture = p.score;
                    }
                }
                y += height + 8.;
            }
        }
        if !integrated {
            p.score.get_or_insert([cx - w * 0.5, y, w, score_height]);
        }
    } else if !separate && (m.stats["backbox"] != true || m.stats["fullDmd"] == true) {
        let w = (width * 0.29).min(324.);
        p.score = Some([if left { 12. } else { width - w - 12. }, 12., w, w / aspect]);
    }
    if let Some(window) = aperture {
        p.score = Some(fit_score(window, aspect));
    }
    if let Some([x, y, w, h]) = p.score {
        // Segment artwork has transparent gaps for physical backglass windows.
        // A standalone display needs its own opaque backing, even between digits.
        let panel = Rect::new(x, y, w, h);
        p.frame.fill(panel, 0., [0, 0, 0, 255]);
        if m.stats["fullDmd"] != true {
            p.frame.image("@score", panel);
        }
    }
    let mut pause_x = if left { width - 60. } else { 12. };
    if let Some(score) = score_bounds(p, m)
        && overlaps(score, Rect::new(pause_x, top + 10., 48., 44.))
    {
        pause_x = width - pause_x - 48.;
    }
    let pause = Rect::new(pause_x, top + 10., 48., 44.);
    let state = p.button_state("pause", false);
    if state == widgets::State::Idle {
        widgets::plate(&mut p.frame, pause, 7., [12, 12, 35, 225]);
    } else {
        widgets::button(&mut p.frame, pause, state);
    }
    p.frame.icon(
        Icon::Pause,
        pause.origin + Vec2::new(24., 22. + state.travel()),
        28.,
        state.ink(),
    );
    p.node("pause", &format!("Pause {}", m.title), "button", pause);
    if m.touch {
        let middle = width / 2.;
        for (id, label, symbol, cx, ink) in [
            ("KeyZ", "Left flipper", "L", key * 0.75, ICE),
            ("KeyM", "Right flipper", "R", width - key * 0.75, ICE),
            ("coin", "Insert coin", "5", middle - key * 0.6, SUN),
            ("Digit1", "Start", "1", middle + key * 0.6, MINT),
        ] {
            let bounds = Rect::new(cx - key / 2., flipper_y, key, key);
            let held = m.held.iter().any(|value| value == id);
            p.frame.fill(bounds, key / 2., ink);
            if !held {
                p.frame
                    .fill(bounds.expand(-2.), key / 2. - 2., [9, 12, 30, 235]);
            }
            p.frame
                .label(symbol, bounds, 20. * s, if held { NIGHT } else { ink });
            p.node(id, label, "hold", bounds);
        }
        let rod = Rect::new(width - key * 1.25, plunger_y, key, 1.92 * key);
        widgets::plate(&mut p.frame, rod, 8., [8, 9, 24, 191]);
        let knob = Rect::new(
            rod.origin.x + 4.,
            rod.origin.y + 4. + m.pull * (rod.size.y - key),
            key - 8.,
            key - 8.,
        );
        widgets::plate(&mut p.frame, knob, 5., CHERRY);
        p.frame.label("V", knob, 18. * s, NIGHT);
        p.node("plunger", "Plunger: pull down and release", "plunger", rod);
    }
    let message = if m.stats["tilt"] == true {
        "TILT"
    } else if m.stats["romRunning"] == false && m.stats["needsRom"] == true {
        "ROM not running"
    } else {
        &m.notice
    };
    super::monitor::draw(p, m, top, bottom, pause, !message.is_empty());
    if !message.is_empty() {
        let b = Rect::new(68., top + 61., width - 136., 29.);
        widgets::plate(&mut p.frame, b, 5., NIGHT);
        p.frame.label(message, b, 12., SUN);
    }
    if m.update {
        p.button(
            "update",
            "Install update",
            Rect::new(width / 2. - 74., top + 12., 148., 36.),
            false,
        );
    }
    if let (Some(window), Some(score)) = (aperture, p.score) {
        matte_score(&mut p.frame, window, score);
    }
}

pub fn fit_score([x, y, w, h]: [f32; 4], aspect: f32) -> [f32; 4] {
    let height = h.min(w / aspect);
    let width = height * aspect;
    [x + (w - width) * 0.5, y + (h - height) * 0.5, width, height]
}

/// Matte the unused part of the aperture above the moving PuP video.
pub fn matte_score(frame: &mut crate::Frame, [x, y, w, h]: [f32; 4], [sx, sy, sw, sh]: [f32; 4]) {
    frame.overlay_start = Some(frame.quads.len());
    if sy > y {
        frame.fill(Rect::new(x, y, w, sy - y), 0., [0, 0, 0, 255]);
        frame.fill(Rect::new(x, sy + sh, w, sy - y), 0., [0, 0, 0, 255]);
    } else if sx > x {
        frame.fill(Rect::new(x, y, sx - x, h), 0., [0, 0, 0, 255]);
        frame.fill(Rect::new(sx + sw, y, sx - x, h), 0., [0, 0, 0, 255]);
    }
}

pub(super) fn overlaps(a: Rect, b: Rect) -> bool {
    a.origin.cmplt(b.origin + b.size).all() && b.origin.cmplt(a.origin + a.size).all()
}

pub(super) fn score_bounds(p: &Page, m: &Model) -> Option<Rect> {
    if let Some([x, y, w, h]) = p.score {
        return Some(Rect::new(x, y, w, h));
    }
    let rect = &m.stats["backboxRect"];
    let size = p.frame.size;
    let w = rect[2].as_f64()? as f32;
    // A projected 3D head includes the entire cabinet. Only reserve
    // individual score windows here.
    if w > 0.6 {
        return None;
    }
    Some(Rect::new(
        rect[0].as_f64()? as f32 * size.x,
        rect[1].as_f64()? as f32 * size.y,
        w * size.x,
        rect[3].as_f64()? as f32 * size.y,
    ))
}

pub(super) fn loading(p: &mut Page, m: &Model) {
    let size = p.frame.size;
    let center = size / 2.;
    let w = (size.x - 40.).min(480.);
    widgets::cabinet_trim(
        &mut p.frame,
        Rect {
            origin: Vec2::ZERO,
            size,
        },
        0.,
    );
    let b = Rect::new(center.x - w / 2., center.y - 116., w, 232.);
    widgets::plate(&mut p.frame, b, 12., NIGHT);
    widgets::title(
        &mut p.frame,
        "LOADING",
        center + Vec2::Y * 12.,
        32.,
        w - 30.,
    );
    p.frame
        .text(&m.title, center + Vec2::Y * 54., true, 17., w - 30., PAPER);
    p.frame
        .text(&m.progress, center + Vec2::Y * 86., true, 13., w - 30., ICE);
    p.node("", &m.progress, "text", b);
}
