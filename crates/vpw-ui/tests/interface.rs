use serde_json::{Value, json};
use vpw_math::Vec2;
use vpw_ui::interface::{CabinetAction::*, Runtime, Screen};

fn send(ui: &mut Runtime, kind: &str, args: Value) -> Value {
    let reply = ui.dispatch(kind, args).unwrap();
    serde_json::from_str(&reply).unwrap()
}

fn start() -> Runtime {
    let mut ui = Runtime::default();
    send(
        &mut ui,
        "init",
        json!({"width":390,"height":844,"touch":true,
        "settings":{"camera":"overhead","scoreDock":"top","keys":{"leftFlipper":"KeyZ","rightFlipper":"KeyM"}}}),
    );
    ui
}

fn center(ui: &Runtime, id: &str) -> Vec2 {
    let page = ui.page.as_ref().unwrap();
    let b = page
        .nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .bounds();
    let point = b.origin + b.size * 0.5;
    assert_eq!(page.hit(point).unwrap().id, id);
    point
}

#[test]
fn cabinet_review_changes_only_the_selected_print_for_one_export() {
    for (width, height) in [(320, 640), (844, 390), (1280, 720)] {
        let mut ui = start();
        send(&mut ui, "resize", json!({"width": width, "height": height}));
        send(
            &mut ui,
            "catalog",
            json!({"tables":[{"id":"one","fileName":"One.vpx"}]}),
        );
        send(&mut ui, "activate", json!(["settings"]));
        send(&mut ui, "activate", json!(["content"]));
        send(&mut ui, "activate", json!(["export:0"]));
        let panels = json!({
            "backglass":{"source":{"kind":"directb2s"}},
            "cabinetRight":{"source":{"kind":"vpx","name":"Atlas"},"clockwise":270},
            "cabinetLeft":{"source":{"kind":"asset","id":"panel-cabinetLeft.png"}}
        });
        let review = json!(["review", {"filename":"One.vpb","panels":panels}]);
        send(&mut ui, "bundle", review.clone());
        center(&ui, "art:open");
        let open = send(&mut ui, "activate", json!(["art:open"]));
        assert_eq!(open["effect"][1]["key"], "cabinetRight");
        for id in [
            "art:prev",
            "art:next",
            "art:flipX",
            "art:flipY",
            "art:rotate",
            "art:fit",
            "art:reset",
            "art:done",
        ] {
            center(&ui, id);
        }
        let rotated = send(&mut ui, "activate", json!(["art:rotate"]));
        assert_eq!(rotated["effect"][1]["mapping"]["clockwise"], 0);
        send(&mut ui, "activate", json!(["art:reset"]));
        send(&mut ui, "activate", json!(["art:next"]));
        send(&mut ui, "activate", json!(["art:flipY"]));
        send(&mut ui, "activate", json!(["art:done"]));
        let mut expected = panels.clone();
        expected["cabinetLeft"]["flipY"] = json!(true);
        let save = send(&mut ui, "activate", json!(["save-bundle"]));
        assert_eq!(save["effect"], json!(["save-bundle", expected]));
        send(&mut ui, "activate", json!(["cancel"]));
        send(&mut ui, "activate", json!(["export:0"]));
        send(&mut ui, "bundle", review);
        assert_eq!(
            send(&mut ui, "activate", json!(["save-bundle"]))["effect"],
            json!(["save-bundle"])
        );
    }
}

#[test]
fn launcher_credits_fit_both_home_layouts_with_an_update_pending() {
    for (width, height) in [(320, 640), (390, 844), (844, 390), (1280, 720)] {
        let mut ui = start();
        send(&mut ui, "resize", json!({"width":width, "height":height}));
        send(&mut ui, "update", Value::Null);
        for populated in [false, true] {
            if populated {
                send(
                    &mut ui,
                    "catalog",
                    json!({"tables":[{"id":"one","fileName":"One.vpx"}]}),
                );
            }
            let page = ui.page.as_ref().unwrap();
            assert_eq!(page.name, "VPINBALL");
            assert!(page.nodes.iter().any(|node| node.label == "Based on"));
            let link = page.nodes.iter().find(|node| node.role == "link").unwrap();
            assert_eq!(link.label, "Visual Pinball");
            assert_eq!(
                link.value.as_deref(),
                Some("https://github.com/vpinball/vpinball")
            );
            let [x, y, w, h] = link.rect;
            assert!(x >= 0. && x + w <= width as f32 && y + h <= height as f32);
            for control in page
                .nodes
                .iter()
                .filter(|n| n.interactive() && n.role != "link")
            {
                let [left, top, cw, ch] = control.rect;
                assert!(
                    left >= x + w || top >= y + h || left + cw <= x || top + ch <= y,
                    "{}",
                    control.id
                );
            }
            center(&ui, "upstream");
        }
    }
}

#[test]
fn about_credits_both_projects_and_returns_to_the_selected_settings_tab() {
    for (width, height) in [(320, 568), (720, 320), (1280, 720)] {
        let mut ui = start();
        send(&mut ui, "resize", json!({"width":width,"height":height}));
        send(&mut ui, "activate", json!(["settings"]));
        send(&mut ui, "activate", json!(["tab:pad"]));
        center(&ui, "about");
        send(&mut ui, "activate", json!(["about"]));
        let page = ui.page.as_ref().unwrap();
        assert_eq!(page.name, "About");
        assert!(page.nodes.iter().any(|node| node.label
            == concat!(
                "An unofficial, open-source Rust port of Visual Pinball and PinMAME, ",
                "built for the web using WebAssembly and WebGPU."
            )));
        for (id, label, repository) in [
            (
                "upstream",
                "Visual Pinball",
                "https://github.com/vpinball/vpinball",
            ),
            ("pinmame", "PinMAME", "https://github.com/vpinball/pinmame"),
        ] {
            center(&ui, id);
            let link = page.nodes.iter().find(|node| node.id == id).unwrap();
            assert_eq!(link.role, "link");
            assert_eq!(link.label, label);
            assert_eq!(link.value.as_deref(), Some(repository));
        }
        assert_eq!(send(&mut ui, "back", Value::Null)["focus"], "about");
        assert_eq!(ui.state.screen, Screen::Settings);
        assert!(
            ui.page
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .any(|node| node.id == "tab:pad" && node.checked == Some(true))
        );
    }
}

#[test]
fn bundle_review_requires_valid_files_and_returns_to_the_selected_row() {
    for (width, height) in [(320, 640), (390, 844), (844, 390), (1280, 720)] {
        let mut ui = start();
        send(&mut ui, "resize", json!({"width":width,"height":height}));
        send(
            &mut ui,
            "catalog",
            json!({"tables":[{"id":"one","fileName":"One.vpx"}]}),
        );
        send(&mut ui, "activate", json!(["settings"]));
        send(&mut ui, "activate", json!(["content"]));
        center(&ui, "export:0");
        assert_eq!(
            send(&mut ui, "activate", json!(["export:0"]))["effect"],
            json!(["prepare-bundle", "one"])
        );
        send(
            &mut ui,
            "bundle",
            json!(["review", {"problem":"Missing firmware"}]),
        );
        assert!(
            ui.dispatch("activate", json!(["save-bundle"]))
                .unwrap()
                .is_empty()
        );
        send(
            &mut ui,
            "bundle",
            json!(["review", {"filename":"One.vpb", "files":[["One.vpx",42],["one.zip",10]]}]),
        );
        center(&ui, "save-bundle");
        assert_eq!(
            send(&mut ui, "submit", Value::Null)["effect"],
            json!(["save-bundle"])
        );
        send(&mut ui, "bundle", json!(["progress", 12, 9]));
        center(&ui, "cancel");
        assert_eq!(
            send(&mut ui, "back", Value::Null)["effect"],
            json!(["close-bundle"])
        );
        assert_eq!(ui.state.screen, Screen::Content);
        assert_eq!(ui.page.as_ref().unwrap().focus, "export:0");
    }
}

#[test]
fn bound_keys_do_not_duplicate_and_escape_cancels_capture() {
    let mut ui = start();
    send(&mut ui, "activate", json!(["settings"]));
    assert_eq!(
        send(&mut ui, "activate", json!(["bind:leftFlipper"]))["capture"],
        true
    );
    send(&mut ui, "back", Value::Null);
    assert_eq!(ui.state.screen, Screen::Settings);
    send(&mut ui, "activate", json!(["bind:leftFlipper"]));
    let effect = send(&mut ui, "bind", json!(["keys", "KeyM"]));
    assert_eq!(
        effect["effect"][1]["keys"],
        json!({"leftFlipper":"KeyM","rightFlipper":""})
    );
}

#[test]
fn import_selects_independent_pack_layouts_and_wraps() {
    let mut ui = start();
    send(&mut ui, "activate", json!(["settings"]));
    send(&mut ui, "activate", json!(["content"]));
    send(
        &mut ui,
        "review",
        json!({"packs":[
            {"name":"concert","layouts":["Combined","Separate"]},
            {"name":"other","layouts":["Default"]}
        ]}),
    );
    center(&ui, "layout:0");
    for _ in 0..3 {
        send(&mut ui, "activate", json!(["layout:0"]));
    }
    assert_eq!(
        send(&mut ui, "activate", json!(["apply"]))["effect"],
        json!(["apply", [1, 0]])
    );
}

#[test]
fn import_is_explicit_and_stale_actions_are_ignored() {
    let mut ui = start();
    assert!(
        ui.dispatch("activate", json!(["content"]))
            .unwrap()
            .is_empty()
    );
    send(&mut ui, "activate", json!(["settings"]));
    send(&mut ui, "activate", json!(["content"]));
    let plan = json!({"tables":[{"name":"One","rom":{"status":"none"}}]});
    assert_eq!(send(&mut ui, "review", plan.clone())["modal"], true);
    assert_eq!(
        send(&mut ui, "back", Value::Null)["effect"],
        json!(["cancel"])
    );
    assert!(ui.state.model.review.is_none());
    assert!(
        ui.dispatch("activate", json!(["apply"]))
            .unwrap()
            .is_empty()
    );
    send(&mut ui, "review", plan);
    assert_eq!(
        send(&mut ui, "activate", json!(["apply"]))["effect"],
        json!(["apply"])
    );
    assert_eq!(ui.state.screen, Screen::Loading);
    send(&mut ui, "stored", json!([]));
    assert_eq!(ui.state.screen, Screen::Content);
    send(&mut ui, "back", Value::Null);
    assert_eq!(ui.state.screen, Screen::Settings);
}

#[test]
fn filtering_a_paged_catalog_keeps_original_table_identity() {
    let mut ui = start();
    let items: Vec<_> = (0..100)
        .map(|i| json!({"id":format!("id-{i}"),"fileName":format!("table-{i}.vpx")}))
        .collect();
    send(&mut ui, "catalog", json!({"tables":items}));
    assert_eq!(ui.state.screen, Screen::Home);
    send(&mut ui, "activate", json!(["next"]));
    assert_eq!(ui.page.as_ref().unwrap().index, 1);
    send(&mut ui, "search", json!("TABLE-91"));
    assert_eq!(ui.page.as_ref().unwrap().index, 0);
    center(&ui, "launch:91");
    assert_eq!(
        send(&mut ui, "activate", json!(["launch:91"]))["effect"],
        json!(["launch", "id-91"])
    );
}

#[test]
fn panel_contacts_activate_once_and_request_native_services() {
    let mut ui = start();
    let tap = |ui: &mut Runtime, id: &str| -> Value {
        let point = center(ui, id);
        assert!(ui.pointer("down", 17, point).unwrap().page.is_empty());
        let response = ui.pointer("up", 17, point).unwrap();
        assert!(ui.pointer("up", 17, point).unwrap().page.is_empty());
        serde_json::from_str(&response.page).unwrap()
    };
    let settings = center(&ui, "settings");
    ui.pointer("down", 17, settings).unwrap();
    ui.pointer("up", 8, settings).unwrap();
    ui.pointer("up", 17, Vec2::ZERO).unwrap();
    assert_eq!(ui.state.screen, Screen::Home);
    assert_eq!(
        tap(&mut ui, "upstream")["effect"],
        json!(["openLink", "https://github.com/vpinball/vpinball"])
    );
    tap(&mut ui, "settings");
    tap(&mut ui, "content");
    assert_eq!(tap(&mut ui, "files")["effect"], json!(["pickFiles"]));
    assert_eq!(tap(&mut ui, "search")["effect"][0], "editText");
    assert_eq!(ui.page.as_ref().unwrap().focus, "search");
}

#[test]
fn panel_drag_uses_the_captured_slider_and_native_navigation_steps() {
    let mut ui = start();
    send(&mut ui, "activate", json!(["settings"]));
    send(&mut ui, "activate", json!(["tab:sound"]));
    let machine = center(&ui, "set:volumeMachine");
    let table = center(&ui, "set:volumeTable");
    ui.pointer("down", 31, machine).unwrap();
    ui.pointer("up", 31, table).unwrap();
    assert_eq!(ui.state.model.settings["volumeMachine"], 0.6);
    send(&mut ui, "adjust", json!("ArrowRight"));
    assert_eq!(ui.state.model.settings["volumeMachine"], 0.601);
    send(&mut ui, "adjust", json!("End"));
    assert_eq!(ui.state.model.settings["volumeMachine"], 1.2);
}

#[test]
fn simultaneous_flippers_and_plunger_keep_independent_capture() {
    let mut ui = start();
    send(&mut ui, "game", Value::Null);
    let left = center(&ui, "KeyZ");
    let right = center(&ui, "KeyM");
    let rod = center(&ui, "plunger");
    assert_eq!(
        ui.pointer("down", 1, left).unwrap().cabinet,
        Some(Key("KeyZ".into(), true))
    );
    assert_eq!(ui.pointer("down", 2, left).unwrap().cabinet, None);
    assert_eq!(
        ui.pointer("down", 3, right).unwrap().cabinet,
        Some(Key("KeyM".into(), true))
    );
    assert_eq!(ui.pointer("down", 4, rod).unwrap().cabinet, Some(Pull(0.)));
    assert_eq!(
        ui.pointer("move", 4, rod + Vec2::Y * 48.).unwrap().cabinet,
        Some(Pull(0.5))
    );
    assert_eq!(ui.pointer("up", 1, right).unwrap().cabinet, None);
    assert_eq!(ui.pointer("up", 4, left).unwrap().cabinet, Some(Release));
    assert_eq!(
        ui.pointer("cancel", 2, right).unwrap().cabinet,
        Some(Key("KeyZ".into(), false))
    );
    send(&mut ui, "back", Value::Null);
    assert!(ui.state.model.held.is_empty());
    assert_eq!(ui.pointer("up", 3, right).unwrap().cabinet, None);
}

#[test]
fn shortcuts_toggle_play_and_request_fullscreen_without_changing_screens() {
    let mut ui = start();
    assert!(ui.dispatch("togglePause", Value::Null).unwrap().is_empty());
    assert_eq!(ui.state.screen, Screen::Home);
    assert!(
        ui.dispatch("toggleFullscreen", Value::Null)
            .unwrap()
            .is_empty()
    );
    send(&mut ui, "fullscreen", json!(false));
    send(&mut ui, "game", Value::Null);
    for screen in [Screen::Game, Screen::Pause] {
        let response = send(&mut ui, "toggleFullscreen", Value::Null);
        assert_eq!(response["effect"], json!(["fullscreen"]));
        assert_eq!(ui.state.screen, screen);
        send(&mut ui, "togglePause", Value::Null);
    }
    assert_eq!(ui.state.screen, Screen::Game);
}

#[test]
fn fullscreen_and_camera_actions_follow_host_state_and_persist_only_the_view() {
    let mut ui = start();
    send(&mut ui, "game", Value::Null);
    send(&mut ui, "back", Value::Null);
    assert!(
        ui.dispatch("activate", json!(["fullscreen"]))
            .unwrap()
            .is_empty()
    );
    send(&mut ui, "fullscreen", json!(false));
    assert_eq!(
        send(&mut ui, "activate", json!(["fullscreen"]))["effect"],
        json!(["fullscreen"])
    );
    send(&mut ui, "fullscreen", json!(true));
    assert!(
        ui.page
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .any(|n| n.label == "Exit full screen")
    );
    let settings = send(&mut ui, "activate", json!(["set:camera"]));
    assert_eq!(settings["effect"][1]["camera"], "front");
    assert!(settings["effect"][1].get("fullscreen").is_none());
    send(&mut ui, "activate", json!(["resume"]));
    assert_eq!(
        send(&mut ui, "camera", Value::Null)["effect"][1]["camera"],
        "perspective"
    );
    assert_eq!(
        send(&mut ui, "camera", Value::Null)["effect"][1]["camera"],
        "overhead"
    );
}

#[test]
fn monitor_cycles_through_three_readouts_and_preserves_the_selection() {
    let mut ui = start();
    send(&mut ui, "game", Value::Null);
    for mode in ["minimal", "compact", "full", "off"] {
        send(&mut ui, "back", Value::Null);
        let response = send(&mut ui, "activate", json!(["monitor"]));
        assert_eq!(response["effect"][1]["monitorMode"], mode);
        assert_eq!(response["measureGpu"], mode == "full");
        send(&mut ui, "activate", json!(["resume"]));
        ui.state.model.frame_history.present(100.);
        ui.state.model.frame_history.present(120.);
        let info = send(
            &mut ui,
            "stats",
            json!({"wasmMiB":128,"tps":1000,"physicsProfile":"10.9"}),
        );
        let nodes = info["nodes"].as_array().unwrap();
        let stats = nodes.iter().find(|n| n["id"] == "stats");
        assert_eq!(stats.is_some(), mode != "off");
        if let Some(node) = stats {
            let text = node["value"].as_str().unwrap();
            assert!(text.starts_with("50 FPS"));
            assert_eq!(text.contains("1% low"), mode != "minimal");
            assert_eq!(text.contains("WASM 128 MiB"), mode == "full");
            assert_eq!(text.contains("GPU --"), mode == "full");
        }
    }
}

#[test]
fn pup_score_fits_the_opening_and_returns_to_the_dock_in_portrait() {
    let mut ui = start();
    ui.state.model.settings["scoreSide"] = json!("left");
    ui.state.model.backglass_aspect = Some(16. / 9.);
    ui.state.model.pup_score_window = Some([0.25, 0.5, 0.5, 0.3]);
    send(&mut ui, "game", Value::Null);
    ui.state.model.stats = json!({"playfield":[0.3,0.,0.4,1.]});
    send(&mut ui, "resize", json!({"width":1200,"height":640}));
    let page = ui.page.as_ref().unwrap();
    let glass = page
        .frame
        .images
        .iter()
        .find(|i| i.key == vpw_ui::interface::BACKGLASS_IMAGE)
        .unwrap()
        .bounds;
    let [x, y, w, h] = page.score.unwrap();
    assert!((w - 4. * h).abs() < 0.001);
    assert!((x - glass.origin.x - glass.size.x * 0.25).abs() < 0.001);
    assert!((y + h * 0.5 - glass.origin.y - glass.size.y * 0.65).abs() < 0.001);
    let matte = &page.frame.quads[page.frame.overlay_start.unwrap()..];
    assert_eq!(matte.len(), 2);
    assert!(matte.iter().all(|q| q.rgba == [0, 0, 0, 255]));
    send(&mut ui, "resize", json!({"width":360,"height":800}));
    let page = ui.page.as_ref().unwrap();
    assert_eq!(page.score, Some([0., 0., 360., 90.]));
    assert!(page.frame.overlay_start.is_none());
}

#[test]
fn both_playfield_views_keep_the_floating_backglass_and_score_in_the_selected_gutter() {
    for camera in ["perspective", "overhead"] {
        for side in ["left", "right"] {
            let mut ui = start();
            ui.state.model.settings["camera"] = json!(camera);
            ui.state.model.settings["scoreSide"] = json!(side);
            ui.state.model.backglass_aspect = Some(0.65);
            send(&mut ui, "game", Value::Null);
            ui.state.model.stats = json!({"playfield":[0.3,0.,0.4,1.]});
            send(&mut ui, "resize", json!({"width":1200,"height":640}));
            let page = ui.page.as_ref().unwrap();
            let art = page
                .frame
                .images
                .iter()
                .find(|i| i.key == vpw_ui::interface::BACKGLASS_IMAGE)
                .unwrap()
                .bounds;
            let [x, y, w, h] = page.score.unwrap();
            assert!(page.frame.quads.iter().any(|quad| {
                quad.bounds == vpw_ui::Rect::new(x, y, w, h) && quad.rgba == [0, 0, 0, 255]
            }));
            assert!((art.size.x / art.size.y - 0.65).abs() < 0.001);
            assert!(art.origin.y >= 0. && art.origin.y + art.size.y <= y && y + h <= 640.);
            assert!(art.origin.x >= x && art.origin.x + art.size.x <= x + w + 0.001);
            if side == "left" {
                assert!(x >= 0. && x + w <= 360. - 24.);
            } else {
                assert!(x >= 840. + 24. && x + w <= 1200.);
            }
        }
    }
}

#[test]
fn landscape_score_clears_the_flipper_and_plunger_on_touch_screens() {
    for camera in ["perspective", "overhead"] {
        for (side, control) in [("left", "KeyZ"), ("right", "plunger")] {
            let mut ui = start();
            ui.state.model.settings["camera"] = json!(camera);
            ui.state.model.settings["scoreSide"] = json!(side);
            ui.state.model.backglass_aspect = Some(0.65);
            send(&mut ui, "game", Value::Null);
            ui.state.model.stats = json!({"playfield":[0.36,0.,0.28,1.]});
            send(&mut ui, "resize", json!({"width":915,"height":412}));
            let page = ui.page.as_ref().unwrap();
            let button = page
                .nodes
                .iter()
                .find(|node| node.id == control)
                .unwrap()
                .bounds();
            let [_, y, _, height] = page.score.unwrap();
            assert!(y + height + 12. <= button.origin.y);
            assert!(
                page.frame
                    .images
                    .iter()
                    .any(|image| image.key == vpw_ui::interface::BACKGLASS_IMAGE)
            );
        }
    }
}

#[test]
fn dock_and_pause_preserve_scene_interval() {
    for dock in ["top", "bottom", "hidden"] {
        let mut ui = start();
        ui.state.model.settings["scoreDock"] = json!(dock);
        send(&mut ui, "game", Value::Null);
        let page = ui.page.as_ref().unwrap();
        let scene = page.frame.scene;
        if let Some([_, y, _, h]) = page.score {
            assert!(y + h <= scene[0] * 844. + 0.01 || y >= scene[1] * 844. - 0.01);
        } else {
            assert_eq!(dock, "hidden");
            assert_eq!(scene, [0., 1.]);
        }
        send(&mut ui, "back", Value::Null);
        assert_eq!(ui.page.as_ref().unwrap().frame.scene, scene);
        assert_eq!(send(&mut ui, "next", Value::Null)["focus"], "monitor");
        assert_eq!(
            send(&mut ui, "activate", json!(["monitor"]))["monitor"],
            true
        );
    }
}

#[test]
fn controls_stay_in_bounds_and_reachable_on_small_and_wide_panels() {
    let mut ui = start();
    ui.state.model.update = true;
    ui.state.model.catalog.roms = (0..50).map(|i| format!("rom-{i}")).collect();
    for (w, h) in [
        (320, 568),
        (375, 740),
        (720, 320),
        (844, 390),
        (960, 540),
        (1280, 720),
        (1920, 1080),
    ] {
        ui.state.size = Vec2::new(w as f32, h as f32);
        for screen in [
            Screen::Home,
            Screen::Content,
            Screen::Settings,
            Screen::About,
            Screen::Graphics { paused: false },
            Screen::Game,
            Screen::Pause,
            Screen::PauseAudio,
        ] {
            ui.state.show(screen);
            let page = ui.state.page();
            for node in page.nodes.iter().filter(|n| n.interactive()) {
                let b = node.bounds();
                assert!(
                    b.origin.min_element() >= 0.
                        && (b.origin + b.size).cmple(page.frame.size).all(),
                    "{w}x{h} {screen:?} {node:?}"
                );
                assert_eq!(
                    page.hit(b.origin + b.size * 0.5).unwrap().id,
                    node.id,
                    "{w}x{h} {screen:?}"
                );
            }
        }
    }
}

#[test]
fn benchmark_only_runs_from_pause_and_clears_when_leaving() {
    let mut ui = start();
    send(&mut ui, "game", Value::Null);
    assert_eq!(ui.dispatch("activate", json!(["benchmark"])).unwrap(), "");
    assert!(!ui.state.model.benchmark_requested);
    send(&mut ui, "togglePause", Value::Null);
    let settings = ui.state.model.settings.clone();
    let page = send(&mut ui, "activate", json!(["benchmark"]));
    assert_eq!(page["live"], false);
    assert!(ui.state.model.benchmark_requested);
    assert!(ui.state.model.benchmark.is_some());
    send(&mut ui, "activate", json!(["resume"]));
    assert!(!ui.state.model.benchmark_requested);
    assert!(ui.state.model.benchmark.is_none());
    assert_eq!(ui.state.model.settings, settings);
}

#[test]
fn audio_levels_change_without_leaving_the_paused_game() {
    let mut ui = start();
    send(&mut ui, "game", Value::Null);
    send(&mut ui, "togglePause", Value::Null);
    for back in ["back", "cancel"] {
        let page = send(&mut ui, "activate", json!(["audio"]));
        assert_eq!(ui.state.screen, Screen::PauseAudio);
        assert_eq!(page["live"], false);
        for key in ["volume", "volumeMachine", "volumeTable"] {
            let response = send(&mut ui, "activate", json!([format!("set:{key}"), 0.45]));
            assert_eq!(response["effect"][1][key], 0.45);
            assert_eq!(response["live"], false);
        }
        if back == "back" {
            send(&mut ui, "activate", json!(["back"]));
        } else {
            send(&mut ui, "back", Value::Null);
        }
        assert_eq!(ui.state.screen, Screen::Pause);
        assert_eq!(ui.state.page().focus, "audio");
    }
    assert_eq!(send(&mut ui, "activate", json!(["resume"]))["live"], true);
}

#[test]
fn graphics_changes_restore_the_correct_parent_and_keep_unrelated_settings() {
    use vpw_ui::graphics::Graphics;
    let mut ui = start();
    send(&mut ui, "activate", json!(["settings"]));
    send(&mut ui, "activate", json!(["graphics"]));
    let response = send(&mut ui, "activate", json!(["graphics:Medium"]));
    assert_eq!(response["effect"][0], "settings");
    let saved = &response["effect"][1];
    assert_eq!(Graphics::read(saved), Graphics::MEDIUM);
    assert_eq!(saved["camera"], "overhead");
    send(&mut ui, "back", Value::Null);
    assert_eq!(ui.state.screen, Screen::Settings);
    assert_eq!(send(&mut ui, "game", Value::Null)["bakeIndirect"], true);
    send(&mut ui, "back", Value::Null);
    send(&mut ui, "activate", json!(["graphics"]));
    assert_eq!(ui.state.screen, Screen::Graphics { paused: true });
    send(&mut ui, "activate", json!(["graphics:adaptive"]));
    assert!(!Graphics::read(&ui.state.model.settings).adaptive);
    assert_eq!(ui.state.model.settings["adaptive"], false);
    send(&mut ui, "activate", json!(["graphics:Low"]));
    send(&mut ui, "back", Value::Null);
    assert_eq!(ui.state.screen, Screen::Pause);
    assert_eq!(
        send(&mut ui, "activate", json!(["resume"]))["bakeIndirect"],
        false
    );
}

#[test]
fn unavailable_depth_sampling_preserves_the_preference_for_other_devices() {
    let mut ui = start();
    ui.state.model.occlusion_unavailable = true;
    send(&mut ui, "activate", json!(["settings"]));
    send(&mut ui, "activate", json!(["graphics"]));
    let id = "graphics:occlusion";
    assert!(
        ui.page
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .any(|n| n.id == id && n.disabled)
    );
    assert!(ui.dispatch("activate", json!([id])).unwrap().is_empty());
    assert!(vpw_ui::graphics::Graphics::read(&ui.state.model.settings).occlusion);
}

#[test]
fn graphics_preferences_accept_legacy_saves_and_bound_render_inputs() {
    use vpw_ui::graphics::Graphics;
    let mut settings = json!({"adaptive":false,"graphics":{"exposure":240,"resolution":0}});
    let options = Graphics::read(&settings);
    assert!(!options.adaptive);
    assert_eq!(options.exposure, 150);
    assert_eq!(options.resolution, 40);
    for (name, preset) in Graphics::PRESETS {
        Graphics::change(&mut settings, name);
        assert_eq!(Graphics::read(&settings), preset);
        Graphics::change(&mut settings, "bloom");
        assert_eq!(Graphics::read(&settings).bloom, !preset.bloom);
    }
}
