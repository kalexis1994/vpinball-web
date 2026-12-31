use super::*;

// Drive actual HUD contacts, including captured plunger and concurrent flippers.
fn contact(app: &mut Application, id: &str, finger: i32, phase: &str, travel: f32) {
    let node = app
        .ui
        .page
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap();
    let [x, y, w, h] = node.rect;
    app.event(
        "pointer",
        json!([phase, finger, x + w / 2., y + h / 2. + travel]),
    )
    .unwrap();
}

pub(super) fn start(app: &mut Application, audio: &mut [f32], hz: u64) {
    // Fast-forward only the pre-game interval, preserving the frame cadence
    // for script timers, audio and ROM input scans.
    let mut previous_ms = 0;
    for frame in 0..14 * hz {
        match frame * 60 / hz {
            660 | 690 if frame.is_multiple_of(hz / 60) => {
                tap(app, "coin");
            }
            756 if frame.is_multiple_of(hz / 60) => contact(app, "Digit1", 1, "down", 0.),
            771 if frame.is_multiple_of(hz / 60) => contact(app, "Digit1", 1, "up", 0.),
            _ => {}
        }
        let now_ms = (frame + 1) * 1000 / hz;
        let ticks = (now_ms - previous_ms) as usize;
        app.session
            .as_mut()
            .unwrap()
            .advance(ticks, &mut audio[..ticks * SAMPLES_PER_MS]);
        previous_ms = now_ms;
    }
    app.session.as_mut().unwrap().game.take_profile();
    app.last_ms = Some(15200);
}

pub(super) fn controls(app: &mut Application, frame: u64, hz: u64, served: bool) {
    if !frame.is_multiple_of(hz / 60) {
        return;
    }
    let phase = frame * 60 / hz;
    // Some firmware ignores credits until the end of its power-on tests.
    // Repeat only while waiting for the first serve.
    if !served {
        match phase {
            360 | 390 | 840 | 870 => {
                tap(app, "coin");
            }
            468 | 948 => contact(app, "Digit1", 1, "down", 0.),
            489 | 969 => contact(app, "Digit1", 1, "up", 0.),
            _ => {}
        }
    }
    match phase % 150 {
        4 => contact(app, "plunger", 3, "down", 0.),
        5 => contact(app, "plunger", 3, "move", 96.),
        62 => contact(app, "plunger", 3, "up", 96.),
        _ => {}
    }
    for (key, id, offset) in [("KeyZ", 1, 0), ("KeyM", 2, 23)] {
        match (phase + offset) % 42 {
            0 => contact(app, key, id, "down", 0.),
            8 => contact(app, key, id, "up", 0.),
            _ => {}
        }
    }
}

pub(super) fn diagnostic(session: &Session) -> Value {
    let game = &session.game;
    let machine = game.machine();
    let set = machine.game_name().unwrap_or_default();
    let fields: Value =
        serde_json::from_str(include_str!("../../../../../../tools/game_state_maps.json")).unwrap();
    let read = |key: &str| {
        fields["sets"][&set][key]["bytes"][0]
            .as_u64()
            .and_then(|offset| machine.ram_byte(offset as usize))
    };
    let engine = game.engine.borrow();
    let positions: Vec<_> = engine.balls.iter().map(|b| b.pos.to_array()).collect();
    json!({"set":set,"currentBallRaw":read("current_ball"),"gameOverRaw":read("game_over"),"positions":positions})
}

pub(super) fn active(session: &Session, field: [f32; 4]) -> bool {
    let [left, top, right, bottom] = field;
    session.game.engine.borrow().balls.iter().any(|ball| {
        assert!(ball.pos.is_finite() && ball.vel.is_finite());
        let x = (ball.pos.x - left) / (right - left);
        let y = (ball.pos.y - top) / (bottom - top);
        !ball.locked
            && ball.vel.length_squared() > 1.
            && (0.02..0.91).contains(&x)
            && (0.01..0.89).contains(&y)
    })
}
