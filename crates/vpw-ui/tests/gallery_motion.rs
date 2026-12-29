use serde_json::{Value, json};
use vpw_ui::Finish;
use vpw_ui::interface::{Runtime, Screen};

fn gallery(count: usize) -> Runtime {
    let mut runtime = Runtime::default();
    runtime
        .dispatch("init", json!({"width":1280,"height":790}))
        .unwrap();
    let tables: Vec<_> = (0..count)
        .map(|i| {
            json!({
                "id":format!("file-{i}"),"fileName":format!("Machine {i} (Studio 1987).vpx"),
                "thumbMime":if i%2==0{Some("image/png")}else{None},
                "rom":{"status":"required","name":format!("set_{i}")}
            })
        })
        .collect();
    runtime
        .dispatch("catalog", json!({"tables":tables,"roms":["set_1","set_4"]}))
        .unwrap();
    runtime
}

#[test]
fn search_uses_machine_credits_even_when_the_file_was_renamed() {
    let mut runtime = gallery(0);
    runtime
        .dispatch(
            "catalog",
            json!({"tables":[{"id":"orbit", "fileName":"game.vpw",
        "machine":{"name":"Orbit","manufacturer":"Studio","year":1985,"players":4,
          "designers":["Lunar Team"]}}]}),
        )
        .unwrap();
    for query in ["1985", "lunar", "studio", "orbit"] {
        runtime.dispatch("search", json!(query)).unwrap();
        assert_eq!(runtime.page.as_ref().unwrap().frame.images.len(), 1);
    }
}

#[test]
fn cabinet_motion_settles_and_page_turns_keep_the_toolbar_still() {
    let mut runtime = gallery(16);
    runtime.dispatch("activate", json!(["next"])).unwrap();
    let first = runtime.frame_at(100.).unwrap().clone();
    let settled = runtime.frame_at(500.).unwrap();
    assert_eq!(first.quads[1], settled.quads[1]);
    assert_eq!(settled.quads[1].finish, Finish::CabinetTrim);
    assert_ne!(first.images, settled.images);
    runtime.dispatch("catalog", json!({"tables":[]})).unwrap();
    runtime.dispatch("activate", json!(["settings"])).unwrap();
    runtime.dispatch("back", Value::Null).unwrap();
    assert_eq!(runtime.frame_at(600.).unwrap().cabinet_progress, 0.);
    let mid = runtime.frame_at(850.).unwrap();
    assert!((0.4..0.6).contains(&mid.cabinet_progress));
    assert!(mid.quads.iter().any(|q| q.finish == Finish::WideCabinet));
    assert_eq!(runtime.frame_at(1300.).unwrap().cabinet_progress, 1.);
    assert!(!runtime.animating());
}

#[test]
fn only_visible_tiles_request_images_and_filters_preserve_identity() {
    let mut runtime = gallery(1000);
    let first = runtime.page.as_ref().unwrap();
    assert_eq!(first.pages, 167);
    assert_eq!(first.frame.images.len(), 6);
    assert_eq!(
        first
            .frame
            .quads
            .iter()
            .filter(|q| q.finish == Finish::SteelBall)
            .count(),
        6
    );
    runtime.dispatch("activate", json!(["next"])).unwrap();
    assert_eq!(runtime.page.as_ref().unwrap().frame.images[0].0, "file-6");
    runtime.dispatch("activate", json!(["ready"])).unwrap();
    let filtered = runtime.page.as_ref().unwrap();
    assert_eq!(filtered.pages, 1);
    assert_eq!(filtered.frame.images[0].0, "file-1");
    assert!(
        runtime
            .dispatch("activate", json!(["launch:6"]))
            .unwrap()
            .is_empty()
    );
    let response = runtime.dispatch("submit", Value::Null).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&response).unwrap()["effect"],
        json!(["launch", "file-1"])
    );
}

#[test]
fn motion_is_time_based_and_ends_on_the_exact_layout() {
    let mut a = gallery(20);
    let mut b = gallery(20);
    let base = a.page.as_ref().unwrap().frame.clone();
    assert_ne!(a.frame_at(50.).unwrap().images, base.images);
    b.frame_at(0.);
    for i in 1..7 {
        b.frame_at(i as f64 * 10.);
    }
    assert!(a.frame_at(125.) == b.frame_at(75.));
    assert!(a.frame_at(500.) == Some(&base));
    a.dirty = false;
    a.rebuild = false;
    assert!(!a.needs_frame(501.));
    a.dispatch("focus", json!("launch:2")).unwrap();
    a.frame_at(550.);
    assert!(a.animating());
    a.set_motion_enabled(false);
    a.dispatch("activate", json!(["next"])).unwrap();
    assert!(!a.animating());
}

#[test]
fn loading_is_throttled_and_resume_interrupts_the_pause_transition() {
    let mut runtime = gallery(1);
    runtime.dispatch("submit", Value::Null).unwrap();
    assert_eq!(runtime.state.screen, Screen::Loading);
    runtime.frame_at(100.);
    runtime.dirty = false;
    runtime.rebuild = false;
    assert!(!runtime.needs_frame(116.));
    assert!(runtime.needs_frame(186.));
    runtime.dispatch("game", Value::Null).unwrap();
    assert!(!runtime.animating());
    runtime.dispatch("back", Value::Null).unwrap();
    runtime.frame_at(200.);
    assert_eq!(runtime.state.screen, Screen::Pause);
    runtime.dispatch("submit", Value::Null).unwrap();
    assert_eq!(runtime.state.screen, Screen::Game);
    assert!(!runtime.animating());
}

#[test]
fn every_visible_card_is_reachable_after_resize_and_search() {
    let mut runtime = gallery(12);
    for (w, h) in [
        (320, 568),
        (390, 844),
        (720, 320),
        (844, 390),
        (1024, 768),
        (1920, 1080),
    ] {
        runtime
            .dispatch("resize", json!({"width":w,"height":h}))
            .unwrap();
        let page = runtime.page.as_ref().unwrap();
        for node in page.nodes.iter().filter(|n| n.interactive()) {
            let bounds = node.bounds();
            assert!(
                bounds.origin.min_element() >= 0.
                    && (bounds.origin + bounds.size).cmple(page.frame.size).all()
            );
            assert_eq!(
                page.hit(bounds.origin + bounds.size / 2.).unwrap().id,
                node.id
            );
        }
    }
    runtime.dispatch("search", json!("SET_11")).unwrap();
    assert!(
        runtime
            .page
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .any(|n| n.id == "launch:11")
    );
}
