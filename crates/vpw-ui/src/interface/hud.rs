use super::{model::Model, page::Page};
use crate::{Input, PauseMenu, Rect, theme::*, widgets};
use vpw_math::Vec2;

pub(super) fn pause(p: &mut Page, m: &Model) {
    let mut menu = PauseMenu::new(&m.title, m.monitor);
    let size = p.frame.size;
    for (control, id) in menu
        .controls(size)
        .into_iter()
        .zip(["resume", "monitor", "graphics", "quit"])
    {
        if p.focus == id {
            menu.handle(size, Input::Focus(control.action));
        }
        p.node(id, control.label, "button", control.bounds).checked = control.checked;
    }
    p.frame = menu.paint(size);
    p.frame.scene = scene_interval(size, m);
    p.modal = true;
}

fn scene_interval(size: Vec2, m: &Model) -> [f32; 2] {
    if size.x >= 720. || m.settings["camera"] != "overhead" {
        return [0., 1.];
    }
    let fraction = (size.x * 0.25 / size.y).min(0.13);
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
    let narrow = width < 720.;
    let overhead = m.settings["camera"] == "overhead";
    let dock = m.settings["scoreDock"].as_str().unwrap_or("top");
    let left = m.settings["scoreSide"] == "left";
    p.frame.scene = scene_interval(size, m);
    let [top, bottom] = p.frame.scene.map(|v| v * size.y);
    if narrow && overhead && dock != "hidden" {
        let height = (width * 0.25).min(size.y * 0.13);

        p.score = Some([
            (width - height * 4.) / 2.,
            if top > 0. { 0. } else { bottom },
            height * 4.,
            height,
        ]);
    } else if !(narrow && overhead) && m.stats["backbox"] != true {
        let field = &m.stats["playfield"];
        let start = field[0].as_f64().unwrap_or_default() as f32;
        let end = start + field[2].as_f64().unwrap_or(1.) as f32;
        let room = width * (if left { start } else { 1. - end }).clamp(0., 0.5);
        if overhead && room >= 220. {
            let w = (room - 48.).min(640.).min(size.y);
            let cx = if left { room * 0.5 } else { width - room * 0.5 };
            p.score = Some([cx - w * 0.5, (size.y - w * 0.25) * 0.5, w, w * 0.25]);
        } else {
            let w = (width * 0.29).min(324.);
            p.score = Some([if left { 12. } else { width - w - 12. }, 12., w, w * 0.25]);
        }
    }
    if let Some([x, y, w, h]) = p.score {
        p.frame
            .images
            .push(("@score".into(), Rect::new(x, y, w, h)));
    }
    let pause_x = if left { width - 60. } else { 12. };
    let pause = Rect::new(pause_x, top + 10., 48., 44.);
    widgets::plate(&mut p.frame, pause, 7., [12, 12, 35, 225]);
    for x in [16., 26.] {
        p.frame
            .fill(Rect::new(pause_x + x, top + 22., 6., 20.), 1., PAPER);
    }
    p.node("pause", &format!("Pause {}", m.title), "button", pause);
    if m.touch {
        let key = 54. * s;
        let y = bottom - key - 13.;
        let middle = width / 2.;
        for (id, label, symbol, cx, cy, ink) in [
            ("KeyZ", "Left flipper", "L", key * 0.75, y, ICE),
            ("KeyM", "Right flipper", "R", width - key * 0.75, y, ICE),
            ("coin", "Insert coin", "5", middle - key * 0.6, y, SUN),
            ("Digit1", "Start", "1", middle + key * 0.6, y, MINT),
        ] {
            let bounds = Rect::new(cx - key / 2., cy, key, key);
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
        let rod = Rect::new(width - key * 1.25, y - 2.1 * key, key, 1.92 * key);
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
    if m.monitor {
        let value = |k: &str| m.stats[k].as_f64().unwrap_or_default();
        let timing = |field: &str| {
            m.stats[field]
                .as_f64()
                .map_or_else(|| "--".to_owned(), |v| format!("{v:.2}"))
        };
        let rows = [
            format!(
                "{:.0} FPS  /  {:.0} Hz physics {}",
                value("fps"),
                value("tps"),
                m.stats["physicsProfile"].as_str().unwrap_or("")
            ),
            format!(
                "CPU {:.2} ms   GPU {} ms",
                value("stepMs") + value("syncMs"),
                timing("gpuMs")
            ),
            format!(
                "Submit {:.2} ms   {}x{}  x{}",
                value("renderMs"),
                value("sceneWidth"),
                value("sceneHeight"),
                value("msaa")
            ),
            format!(
                "Scene {}   Mirror {}   Post {}",
                timing("gpuSceneMs"),
                timing("gpuReflectionMs"),
                timing("gpuPostMs")
            ),
            format!(
                "Lights {}   Mirror reuse {}",
                value("lightsReused"),
                value("reflectionReused")
            ),
        ];
        let width = (width - 24.).min(322.);
        let bounds = Rect::new(12., top + 96., width, 118.);
        widgets::plate(&mut p.frame, bounds, 8., [6, 10, 28, 228]);
        for (i, line) in rows.iter().enumerate() {
            p.frame.line(
                line,
                Rect::new(23., bounds.origin.y + 5. + i as f32 * 21., width - 20., 21.),
                12.,
                if i == 0 { ICE } else { PAPER },
            );
        }
        p.node("stats", "Performance monitor", "monitor", bounds)
            .value = Some(rows.join(" "));
    }
    let message = if m.stats["tilt"] == true {
        "TILT"
    } else if m.stats["romRunning"] == false && m.stats["needsRom"] == true {
        "ROM not running"
    } else {
        &m.notice
    };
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
    let b = Rect::new(center.x - w / 2., center.y - 82., w, 164.);
    widgets::plate(&mut p.frame, b, 12., NIGHT);
    widgets::title(
        &mut p.frame,
        "LOADING",
        center - Vec2::Y * 42.,
        32.,
        w - 30.,
    );
    p.frame.text(&m.title, center, true, 17., w - 30., PAPER);
    p.frame
        .text(&m.progress, center + Vec2::Y * 36., true, 13., w - 30., ICE);
    p.node("", &m.progress, "text", b);
}
