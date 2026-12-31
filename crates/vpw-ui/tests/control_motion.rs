//! The logical state changes immediately, even while a control is in flight.
use serde_json::json;
use vpw_math::Vec2;
use vpw_ui::{Frame, Rect, interface::Runtime, theme::*};

fn settings(width: u32) -> Runtime {
    let mut ui = Runtime::default();
    ui.dispatch("init", json!({"width":width, "height":780, "settings":{}}))
        .unwrap();
    activate(&mut ui, "settings");
    settle(&mut ui, 0.);
    ui
}

fn activate(ui: &mut Runtime, id: &str) {
    assert!(
        !ui.dispatch("activate", json!([id])).unwrap().is_empty(),
        "{id}"
    );
}

fn settle(ui: &mut Runtime, start: f64) {
    ui.frame_at(start);
    let expected = ui.page.as_ref().unwrap().frame.clone();
    assert!(ui.frame_at(start + 700.) == Some(&expected));
    ui.dirty = false;
    ui.rebuild = false;
    assert!(!ui.needs_frame(start + 701.));
}

fn bounds(ui: &Runtime, id: &str) -> Rect {
    ui.page
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .bounds()
}

fn marker(frame: &Frame) -> Rect {
    frame
        .quads
        .iter()
        .find(|q| q.rgba == ICE && q.bounds.size.y == 2.)
        .unwrap()
        .bounds
}

fn knobs(frame: &Frame) -> Vec<(Vec2, Ink)> {
    frame
        .quads
        .iter()
        .filter(|q| q.bounds.size == Vec2::new(17., 16.))
        .map(|q| (q.bounds.origin, q.rgba))
        .collect()
}

#[test]
fn pressing_a_tab_animates_the_keycap_without_moving_its_hit_target() {
    let mut ui = settings(390);
    let rect = bounds(&ui, "tab:sound");
    let point = rect.origin + rect.size * 0.5;
    ui.pointer("down", 3, point).unwrap();
    ui.frame_at(800.);
    let mid = ui.frame_at(821.).unwrap();
    assert!(
        mid.quads
            .iter()
            .any(|q| q.rgba == SUN && q.bounds.size.x < rect.size.x)
    );
    let page = ui.page.as_ref().unwrap();
    assert_eq!(
        page.hit(rect.origin + Vec2::splat(0.2)).unwrap().id,
        "tab:sound"
    );
    assert_eq!(bounds(&ui, "tab:sound"), rect);
    let pressed = page.frame.clone();
    assert!(ui.frame_at(900.) == Some(&pressed));
    ui.pointer("up", 3, point).unwrap();
    let released = ui.page.as_ref().unwrap().frame.clone();
    assert!(ui.frame_at(910.) != Some(&released));
    settle(&mut ui, 920.);
}

#[test]
fn preset_switches_slide_together_and_reverse_from_the_last_visible_position() {
    let mut ui = settings(390);
    activate(&mut ui, "graphics");
    settle(&mut ui, 800.);
    let high = knobs(&ui.page.as_ref().unwrap().frame);
    activate(&mut ui, "graphics:Low");
    let low = knobs(&ui.page.as_ref().unwrap().frame);
    assert_eq!(knobs(ui.frame_at(1600.).unwrap()), high);
    ui.dispatch("focus", json!("graphics:shadows")).unwrap();
    let mid = knobs(ui.frame_at(1675.).unwrap());
    let mut moving = 0;
    for ((start, end), current) in high.iter().zip(&low).zip(&mid) {
        if start == end {
            assert_eq!(start, current);
        } else {
            moving += 1;
            assert_eq!(current.0, (start.0 + end.0) / 2.);
            assert_ne!(current.1, start.1);
            assert_ne!(current.1, end.1);
        }
    }
    assert!(moving >= 4);
    activate(&mut ui, "graphics:High");
    assert_eq!(knobs(ui.frame_at(1680.).unwrap()), mid);
    settle(&mut ui, 1690.);
    assert_eq!(knobs(&ui.page.as_ref().unwrap().frame), high);
}

#[test]
fn interrupted_tabs_keep_the_header_and_footer_still_and_retarget_the_underline() {
    let mut ui = settings(390);
    let start = marker(&ui.page.as_ref().unwrap().frame);
    activate(&mut ui, "tab:sound");
    let target = ui.page.as_ref().unwrap().frame.clone();
    assert_eq!(marker(ui.frame_at(800.).unwrap()), start);
    ui.dispatch("focus", json!("tab:view")).unwrap();
    let frame = ui.frame_at(862.).unwrap();
    let current = marker(frame);
    assert!(start.origin.x < current.origin.x && current.origin.x < marker(&target).origin.x);
    assert_eq!(frame.quads[1], target.quads[1]);
    assert_eq!(frame.quads.last(), target.quads.last());
    activate(&mut ui, "tab:pad");
    let retarget = marker(ui.frame_at(870.).unwrap());
    assert!((current.origin - retarget.origin).length() < 0.001);
    settle(&mut ui, 880.);
}

#[test]
fn wrapped_tabs_change_rows_without_crossing_other_labels() {
    let mut ui = settings(320);
    let old = marker(&ui.page.as_ref().unwrap().frame);
    activate(&mut ui, "tab:sound");
    let next = marker(&ui.page.as_ref().unwrap().frame);
    assert_ne!(old.origin.y, next.origin.y);
    for elapsed in 0..200 {
        let b = marker(ui.frame_at(800. + elapsed as f64).unwrap());
        assert!(b.origin.y == old.origin.y || b.origin.y == next.origin.y);
        assert!(b.size.x > 0.);
    }
}

#[test]
fn turning_motion_off_or_resizing_drops_in_flight_artwork() {
    let mut ui = settings(390);
    activate(&mut ui, "tab:view");
    ui.frame_at(800.);
    assert!(ui.animating());
    ui.dispatch("resize", json!({"width":740, "height":360}))
        .unwrap();
    assert!(!ui.animating());
    activate(&mut ui, "graphics");
    settle(&mut ui, 900.);
    activate(&mut ui, "graphics:Low");
    ui.frame_at(1700.);
    assert!(ui.animating());
    ui.set_motion_enabled(false);
    activate(&mut ui, "graphics:High");
    let expected = ui.page.as_ref().unwrap().frame.clone();
    assert!(ui.frame_at(1701.) == Some(&expected));
    assert!(!ui.animating());
}
