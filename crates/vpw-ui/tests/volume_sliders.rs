use serde_json::{Value, json};
use vpw_math::Vec2;
use vpw_ui::{
    Frame, Rect,
    interface::{Runtime, Screen},
    theme::ICE,
    widgets::VolumeScale,
};

fn mixer(paused: bool) -> Runtime {
    let mut ui = Runtime::default();
    ui.dispatch(
        "init",
        json!({
            "width": 468, "height": 780,
            "settings": {"volume": 0.7, "volumeMachine": 1., "volumeTable": 1.}
        }),
    )
    .unwrap();
    if paused {
        ui.dispatch("game", Value::Null).unwrap();
        ui.dispatch("togglePause", Value::Null).unwrap();
        ui.dispatch("activate", json!(["audio"])).unwrap();
    } else {
        ui.dispatch("activate", json!(["settings"])).unwrap();
        ui.dispatch("activate", json!(["tab:sound"])).unwrap();
    }
    ui
}

fn center(ui: &Runtime, id: &str) -> Vec2 {
    let node = ui
        .page
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap();
    let bounds = node.bounds();
    assert!(bounds.size.y >= 44.);
    bounds.origin + bounds.size * 0.5
}

fn pointer(ui: &mut Runtime, id: &str, phase: &str, pointer: i32, point: Vec2) -> Value {
    let reply = ui
        .dispatch("range", json!([id, phase, pointer, point.x, point.y]))
        .unwrap();
    if reply.is_empty() {
        return Value::Null;
    }
    serde_json::from_str::<Value>(&reply).unwrap()["effect"][1].clone()
}

#[test]
fn painted_cursor_tracks_sub_segment_steps_on_both_scales() {
    for width in [288., 436., 900.] {
        for maximum in [1., 1.2] {
            let scale = VolumeScale::new(Rect::new(0., 0., width, 44.), maximum);
            let mut previous = -1.;
            for step in 0..=(maximum * 1000.) as usize {
                let level = step as f64 / 1000.;
                let mut frame = Frame::new(Vec2::new(width, 44.));
                scale.draw(&mut frame, level, false);
                let marker = frame.quads.last().unwrap();
                assert_eq!(marker.rgba, ICE);
                let x = marker.bounds.origin.x + marker.bounds.size.x * 0.5;
                assert!(x > previous && x < width);
                assert!((scale.level_at(x) - level).abs() < 0.00001);
                previous = x;
            }
        }
    }
}

#[test]
fn drag_in_settings_and_pause_uses_the_same_gain_limits() {
    for paused in [true, false] {
        let mut ui = mixer(paused);
        for (key, max) in [("volume", 1.), ("volumeMachine", 1.2), ("volumeTable", 1.2)] {
            let id = format!("set:{key}");
            let mid = center(&ui, &id);
            assert_eq!(pointer(&mut ui, &id, "down", 1, mid)[key], max / 2.);
            assert_eq!(
                pointer(&mut ui, &id, "move", 1, mid - Vec2::X * 240.)[key],
                0.
            );
            assert_eq!(
                pointer(&mut ui, &id, "up", 1, mid + Vec2::X * 240.)[key],
                max
            );
        }
        assert_eq!(
            ui.state.screen,
            if paused {
                Screen::PauseAudio
            } else {
                Screen::Settings
            }
        );
    }
}

#[test]
fn grabbing_the_handle_preserves_offset_and_fine_movement_accumulates() {
    let mut ui = mixer(false);
    let id = "set:volume";
    // A 400 px rail, 70% volume, grabbing 6 px to the right of the center line.
    let grab = center(&ui, id) + Vec2::X * 86.;
    assert_eq!(pointer(&mut ui, id, "down", 7, grab), Value::Null);
    let fine = grab + Vec2::Y * 60.;
    for dx in 0..=4 {
        pointer(&mut ui, id, "move", 7, fine + Vec2::X * dx as f32);
    }
    assert_eq!(ui.state.model.settings["volume"], 0.701);
    pointer(&mut ui, id, "move", 7, grab + Vec2::X * 4.);
    assert_eq!(
        pointer(&mut ui, id, "up", 7, grab + Vec2::X * 8.)["volume"],
        0.711
    );
}

#[test]
fn unrelated_contacts_and_stale_moves_cannot_change_the_mixer() {
    let id = "set:volume";
    for interrupt in ["blur", "resize", "cancel", "back"] {
        let mut ui = mixer(false);
        let mid = center(&ui, id);
        pointer(&mut ui, id, "down", 7, mid);
        let other = center(&ui, "set:volumeMachine");
        pointer(&mut ui, "set:volumeMachine", "down", 8, other);
        pointer(&mut ui, id, "move", 8, mid + Vec2::X * 100.);
        if interrupt == "cancel" {
            pointer(&mut ui, id, interrupt, 7, Vec2::ZERO);
        } else {
            ui.dispatch(interrupt, json!({"width": 700, "height": 600}))
                .unwrap();
        }
        pointer(&mut ui, id, "move", 7, mid + Vec2::X * 150.);
        assert_eq!(ui.state.model.settings["volume"], 0.5);
        assert_eq!(ui.state.model.settings["volumeMachine"], 1.);
    }
}
