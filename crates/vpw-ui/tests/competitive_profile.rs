use serde_json::{Value, json};
use vpw_ui::interface::Runtime;

fn show(ui: &mut Runtime, competition: Value) {
    ui.dispatch(
        "account",
        json!({
            "stage":"competition", "nickname":"ArcadeAce", "competition":competition
        }),
    )
    .unwrap();
    let page = ui.page.as_ref().unwrap();
    let mut targets = std::collections::HashSet::new();
    for node in page.nodes.iter().filter(|n| n.id.starts_with("account:")) {
        assert!(targets.insert(&node.id), "Duplicate control {}", node.id);
        let bounds = node.bounds();
        assert!(bounds.origin.y + bounds.size.y <= page.frame.size.y);
        assert!(bounds.origin.x + bounds.size.x <= page.frame.size.x);
        assert_eq!(
            page.hit(bounds.origin + bounds.size * 0.5).unwrap().id,
            node.id
        );
    }
}

#[test]
fn public_profile_returns_to_the_original_edition_and_period() {
    let source = "b".repeat(64);
    let target = "c".repeat(64);
    for (width, height) in [(320, 640), (740, 320), (1920, 1080)] {
        let mut ui = Runtime::default();
        ui.dispatch("init", json!({"online":true,"width":width,"height":height}))
            .unwrap();
        ui.dispatch("activate", json!(["online"])).unwrap();
        ui.dispatch(
            "account",
            json!({"stage":"rankings","rankings":{
                "title":"Source table","edition":source,"period":"month",
                "rows":[{"nickname":"Ace_123","place":1,"score":9000,"mine":0}]
            }}),
        )
        .unwrap();
        let id = format!("account:public:Ace_123:0:{source}:month");
        assert!(
            ui.page
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .any(|node| node.id == id)
        );
        let records: Vec<_> = ["a","b","c","d"].iter().map(|key| json!({
            "title":"Test table", "edition":key.repeat(64), "place":14, "score":9876543210_u64
        })).collect();
        ui.dispatch(
            "account",
            json!({"stage":"publicProfile","nickname":"Viewer","publicProfile":{
                "nickname":"Ace_123","sourceEdition":source,"sourcePeriod":"month",
                "page":1,"pages":3,"total":10,"records":records
            }}),
        )
        .unwrap();
        let page = ui.page.as_ref().unwrap();
        assert!(!page.nodes.iter().any(|node| node.label.contains("Viewer")));
        assert_eq!(
            page.nodes
                .iter()
                .filter(|node| node.label.contains("World #14"))
                .count(),
            4
        );
        for id in [
            format!("account:public:Ace_123:0:{source}:month"),
            format!("account:public:Ace_123:2:{source}:month"),
            format!("account:edition:{source}:month"),
            format!("account:edition:{target}"),
        ] {
            let rect = page.nodes.iter().find(|n| n.id == id).unwrap().bounds();
            assert_eq!(page.hit(rect.origin + rect.size * 0.5).unwrap().id, id);
        }
        let back: Value = serde_json::from_str(&ui.dispatch("back", Value::Null).unwrap()).unwrap();
        assert_eq!(
            back["effect"],
            json!(["account", format!("edition:{source}:month")])
        );
    }
}

#[test]
fn competition_keeps_table_and_score_pages_distinct_across_layouts() {
    let identity = "a".repeat(64);
    let edition = "b".repeat(64);
    let table = json!({
        "identity":identity, "edition":edition, "title":"Long table title with edition and author",
        "best":9876543210_u64, "personal":9876543210_u64, "score":123456, "place":27, "pending":false
    });
    for (width, height) in [(320, 640), (740, 320), (1920, 1080)] {
        let mut ui = Runtime::default();
        ui.dispatch("init", json!({"online":true,"width":width,"height":height}))
            .unwrap();
        ui.dispatch("activate", json!(["online"])).unwrap();
        let tables: Vec<_> = ["a", "c", "d", "e"]
            .iter()
            .map(|key| {
                let mut entry = table.clone();
                entry["identity"] = json!(key.repeat(64));
                entry
            })
            .collect();
        show(
            &mut ui,
            json!({"tables":tables,"total":13,"ranked":10,"available":true,"page":2,"pages":4}),
        );
        let id = format!("account:competition:2:{identity}:personal:0");
        let row = ui
            .page
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap();
        assert!(row.label.contains("World #27"));
        assert!(row.label.contains("9,876,543,210"));
        let data: Value =
            serde_json::from_str(&ui.dispatch("activate", json!([id])).unwrap()).unwrap();
        assert_eq!(
            data["effect"],
            json!(["account", format!("competition:2:{identity}:personal:0")])
        );

        let scores = vec![
            json!({"day":"2026-12-31","score":123456,"previous":124000,"priorBest":150000});
            5
        ];
        show(
            &mut ui,
            json!({"table":table,"scores":scores,"mode":"ranked","available":true,
            "listPage":2,"page":1,"pages":3}),
        );
        let nodes = &ui.page.as_ref().unwrap().nodes;
        for id in [
            "account:competition:2".to_string(),
            format!("account:competition:2:{identity}:ranked:0"),
            format!("account:competition:2:{identity}:ranked:2"),
            format!("account:edition:{edition}"),
        ] {
            assert!(nodes.iter().any(|n| n.id == id));
        }
        assert_eq!(nodes.iter().filter(|n| n.label.contains("-544")).count(), 5);
    }
}
