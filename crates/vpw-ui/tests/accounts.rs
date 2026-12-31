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
