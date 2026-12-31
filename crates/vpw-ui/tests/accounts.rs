use serde_json::{Value, json};
use vpw_ui::interface::{Runtime, Screen};

fn dispatch(ui: &mut Runtime, event: &str, data: Value) -> Value {
    serde_json::from_str(&ui.dispatch(event, data).unwrap()).unwrap()
}

#[test]
fn accounts_require_an_explicit_platform_capability() {
    let mut ui = Runtime::default();
    dispatch(&mut ui, "init", json!({}));
    assert!(
        !ui.page
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .any(|node| node.id == "online")
    );
    assert!(
        ui.dispatch("activate", json!(["online"]))
            .unwrap()
            .is_empty()
    );
    assert_eq!(ui.state.screen, Screen::Home);
}

#[test]
fn player_badges_are_selectable_and_profile_data_is_cleared_on_exit() {
    for (width, height) in [(320, 640), (740, 320), (1920, 1080)] {
        let mut ui = Runtime::default();
        dispatch(
            &mut ui,
            "init",
            json!({"online":true, "width":width, "height":height}),
        );
        dispatch(&mut ui, "activate", json!(["online"]));
        dispatch(
            &mut ui,
            "account",
            json!({
                "stage":"player", "nickname":"ArcadePlayer", "badge":"robot", "joined":"2026-12-31"
            }),
        );
        let page = ui.page.as_ref().unwrap();
        for badge in ["bolt", "robot", "heart", "ship"] {
            let id = format!("account:badge:{badge}");
            let node = page.nodes.iter().find(|n| n.id == id).unwrap();
            assert_eq!(node.checked, Some(badge == "robot"));
            let bounds = node.bounds();
            assert_eq!(page.hit(bounds.origin + bounds.size * 0.5).unwrap().id, id);
            assert!(bounds.origin.y + bounds.size.y <= page.frame.size.y);
        }
        let action = dispatch(&mut ui, "activate", json!(["account:badge:heart"]));
        assert_eq!(action["effect"], json!(["account", "badge:heart"]));
        dispatch(&mut ui, "back", Value::Null);
        let reopened = dispatch(&mut ui, "activate", json!(["online"]));
        assert!(!reopened.to_string().contains("ArcadePlayer"));
    }
}

#[test]
fn history_pages_fit_small_screens_and_keep_scores_above_u32() {
    for (width, height) in [(320, 640), (740, 320), (1920, 1080)] {
        let mut ui = Runtime::default();
        dispatch(
            &mut ui,
            "init",
            json!({"online":true, "width":width, "height":height}),
        );
        dispatch(&mut ui, "activate", json!(["online"]));
        let row = json!({
            "title":"Example table", "score": 9_876_543_210_u64,
            "durationMs":12345, "day":"2026-12-31", "outcome":"finished"
        });
        dispatch(
            &mut ui,
            "account",
            json!({
                "stage":"statistics",
                "statistics":{"view":"history", "page":1, "pageSize":5, "entries":11,
                    "durationMs":90_061_000, "rows":vec![row; 5]}
            }),
        );
        let page = ui.page.as_ref().unwrap();
        assert!(
            page.nodes
                .iter()
                .any(|node| node.label.contains("25:01:01"))
        );
        assert_eq!(
            page.nodes
                .iter()
                .filter(|node| node.label.contains("9,876,543,210"))
                .count(),
            5
        );
        for node in page
            .nodes
            .iter()
            .filter(|node| node.id.starts_with("account:"))
        {
            let bounds = node.bounds();
            assert!(bounds.origin.y + bounds.size.y <= page.frame.size.y);
            assert_eq!(
                page.hit(bounds.origin + bounds.size * 0.5).unwrap().id,
                node.id
            );
        }
        let next = dispatch(&mut ui, "activate", json!(["account:games:history:2"]));
        assert_eq!(next["effect"], json!(["account", "games:history:2"]));
    }
}

#[test]
fn ranked_scores_and_actions_fit_phone_and_desktop_layouts() {
    for (width, height) in [(320, 640), (740, 320), (1920, 1080)] {
        let mut ui = Runtime::default();
        dispatch(
            &mut ui,
            "init",
            json!({"online":true, "width":width, "height":height}),
        );
        dispatch(&mut ui, "activate", json!(["online"]));
        let rows: Vec<_> = (1..=10)
            .map(|place| {
                json!({
                    "place":place, "nickname":format!("TopPlayer{place}"), "score":9876543210_u64, "mine": u8::from(place == 1)
                })
            })
            .collect();
        let data = dispatch(
            &mut ui,
            "account",
            json!({"stage":"rankings", "rankings":{
                "title":"Test edition", "edition":"a".repeat(64), "index":0, "count":3,
                "latest":"verified", "localId":"bundle", "rows":rows,
                "personal":{"place":1,"score":9876543210_u64}
            }}),
        );
        assert!(data.to_string().contains("9,876,543,210"));
        let page = ui.page.as_ref().unwrap();
        let players: Vec<_> = page
            .nodes
            .iter()
            .filter(|n| n.id.starts_with("account:public:"))
            .collect();
        assert_eq!(players.len(), 10);
        for player in players {
            let rect = player.bounds();
            assert_eq!(
                page.hit(rect.origin + rect.size * 0.5).unwrap().id,
                player.id
            );
        }
        for id in [
            "account:rankings:2",
            "account:rankings:1",
            "account:rankings:0",
            "account:period:0:week",
            "account:period:0:month",
            "ranked:bundle",
        ] {
            let rect = page.nodes.iter().find(|n| n.id == id).unwrap().bounds();
            assert!(rect.origin.y + rect.size.y <= page.frame.size.y);
            assert_eq!(page.hit(rect.origin + rect.size * 0.5).unwrap().id, id);
        }
        let held = dispatch(
            &mut ui,
            "account",
            json!({"stage":"rankings", "rankings":{"title":"Missing", "latest":"review"}}),
        );
        assert!(held.to_string().contains("Score held"));
        assert!(
            !ui.page
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .any(|node| node.id.starts_with("ranked:"))
        );
    }
}

#[test]
fn authentication_events_do_not_change_the_library_after_leaving() {
    let mut ui = Runtime::default();
    dispatch(
        &mut ui,
        "init",
        json!({"online":true, "width":360, "height":780}),
    );
    let open = dispatch(&mut ui, "activate", json!(["online"]));
    assert_eq!(open["effect"], json!(["account", "open"]));
    dispatch(&mut ui, "account", json!({"stage":"email", "google":true}));
    let page = ui.page.as_ref().unwrap();
    for id in ["email", "account:send", "account:google"] {
        let target = page
            .nodes
            .iter()
            .find(|node| node.id == id)
            .unwrap()
            .bounds();
        assert_eq!(page.hit(target.origin + target.size * 0.5).unwrap().id, id);
    }
    dispatch(&mut ui, "accountText", json!("test@example.com"));
    assert!(ui.state.model.search.is_empty());
    dispatch(&mut ui, "back", Value::Null);
    assert!(
        ui.dispatch("account", json!({"stage":"nickname"}))
            .unwrap()
            .is_empty()
    );
    assert_eq!(ui.state.screen, Screen::Home);
}
