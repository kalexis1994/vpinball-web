use serde_json::{Value, json};
use vpw_ui::interface::{Runtime, Screen};

fn dispatch(ui: &mut Runtime, event: &str, data: Value) -> Value {
    serde_json::from_str(&ui.dispatch(event, data).unwrap()).unwrap()
}

#[test]
fn world_standings_and_play_have_distinct_targets_after_filtering() {
    for (width, height) in [(320, 640), (740, 320), (1920, 1080)] {
        let mut ui = Runtime::default();
        dispatch(
            &mut ui,
            "init",
            json!({"online":true, "width":width, "height":height}),
        );
        dispatch(
            &mut ui,
            "catalog",
            json!({"tables":[
                {"id":"one","tableName":"One"}, {"id":"two","tableName":"Two"}
            ]}),
        );
        dispatch(
            &mut ui,
            "standings",
            json!({
                "one":{"edition":"first","best":300},
                "two":{"edition":"second","best":9876543210_u64,"place":13}
            }),
        );
        dispatch(&mut ui, "search", json!("Two"));
        let page = ui.page.as_ref().unwrap();
        let rank = page.nodes.iter().find(|n| n.id == "standings:1").unwrap();
        assert!(rank.label.contains("9,876,543,210"));
        assert!(rank.label.contains("World rank #13"));
        let play = page.nodes.iter().find(|n| n.id == "launch:1").unwrap();
        assert!(play.bounds().origin.y + play.bounds().size.y <= rank.bounds().origin.y);
        for target in [play, rank] {
            let bounds = target.bounds();
            assert!(bounds.origin.y + bounds.size.y <= height as f32);
            assert_eq!(
                page.hit(bounds.origin + bounds.size * 0.5).unwrap().id,
                target.id
            );
        }
        let action = dispatch(&mut ui, "activate", json!(["standings:1"]));
        assert_eq!(action["effect"], json!(["account", "edition:second"]));
        assert_eq!(ui.state.screen, Screen::Account);
        assert!(
            ui.dispatch("standings", json!({"two":{"best":123}}))
                .unwrap()
                .is_empty()
        );
        let home = dispatch(&mut ui, "back", Value::Null);
        assert!(!home.to_string().contains("Personal best"));
    }
}

#[test]
fn private_bests_for_unsupported_tables_do_not_offer_ranked_play() {
    let mut ui = Runtime::default();
    dispatch(
        &mut ui,
        "init",
        json!({"online":true, "width":390, "height":844}),
    );
    dispatch(
        &mut ui,
        "catalog",
        json!({"tables":[{"id":"local", "tableName":"Local"}]}),
    );
    let page = dispatch(&mut ui, "standings", json!({"local":{"best":3500}}));
    assert!(page.to_string().contains("Personal best 3,500"));
    assert!(!page.to_string().contains("standings:0"));
    let action = dispatch(&mut ui, "activate", json!(["launch:0"]));
    assert_eq!(action["effect"], json!(["launch", "local"]));
}
