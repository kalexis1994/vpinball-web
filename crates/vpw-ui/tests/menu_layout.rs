use serde_json::json;
use vpw_math::Vec2;
use vpw_ui::{
    Finish, GlyphAtlas,
    interface::{Runtime, Screen},
};

#[test]
fn menu_titles_and_tabs_fit_narrow_phones_without_ellipses() {
    let mut ui = Runtime::default();
    for width in [320., 360., 390., 412., 540.] {
        ui.state.size = Vec2::new(width, 568.);
        for screen in [
            Screen::Settings,
            Screen::Content,
            Screen::Review,
            Screen::Export,
        ] {
            ui.state.show(screen);
            let page = ui.state.page();
            let heading = page
                .nodes
                .iter()
                .find(|n| n.role == "heading")
                .unwrap()
                .bounds();
            let glyphs = page
                .frame
                .quads
                .iter()
                .filter(|q| q.finish == Finish::Chrome)
                .count();
            assert_eq!(glyphs, page.name.chars().count(), "{width} {screen:?}");
            for node in page.nodes.iter().filter(|n| n.interactive()) {
                let bounds = node.bounds();
                if bounds.origin.y < 60. {
                    assert!(
                        bounds.origin.x + bounds.size.x <= heading.origin.x
                            || bounds.origin.x >= heading.origin.x + heading.size.x
                    );
                }
                if node.id.starts_with("tab:") || node.id == "graphics" {
                    let em = (bounds.size.x - 14.) / GlyphAtlas::width_in_em(&node.label);
                    assert!(em >= 11.8 && bounds.size.y >= 44., "{width} {node:?}");
                }
            }
        }
    }
}

#[test]
fn landscape_settings_reach_all_bindings_once_in_two_pages() {
    let mut ui = Runtime::default();
    ui.dispatch("init", json!({"width":740,"height":360}))
        .unwrap();
    ui.dispatch("activate", json!(["settings"])).unwrap();
    let mut controls = Vec::new();
    for index in 0..2 {
        let page = ui.page.as_ref().unwrap();
        assert_eq!((page.index, page.pages), (index, 2));
        for node in page
            .nodes
            .iter()
            .filter(|n| n.id.starts_with("bind:") || n.id == "set:keys")
        {
            let b = node.bounds();
            assert!(b.size.y >= 44. && b.origin.y + b.size.y <= 300.);
            assert_eq!(page.hit(b.origin + b.size * 0.5).unwrap().id, node.id);
            assert!(!controls.contains(&node.id));
            controls.push(node.id.clone());
        }
        if index == 0 {
            ui.dispatch("activate", json!(["next"])).unwrap();
        }
    }
    assert_eq!(controls.len(), 10);
}

#[test]
fn landscape_gallery_centers_the_pager_even_when_cards_shrink() {
    let mut ui = Runtime::default();
    ui.dispatch("init", json!({"width":740,"height":360}))
        .unwrap();
    let tables: Vec<_> = (0..6)
        .map(|i| json!({"id":format!("table{i}"),"fileName":format!("{i}.vpx")}))
        .collect();
    ui.dispatch("catalog", json!({"tables":tables})).unwrap();
    ui.dispatch("activate", json!(["next"])).unwrap();
    let page = ui.page.unwrap();
    let center = |id: &str| {
        let bounds = page.nodes.iter().find(|n| n.id == id).unwrap().bounds();
        assert!(bounds.size.min_element() >= 44.);
        bounds.origin.x + bounds.size.x * 0.5
    };
    assert_eq!(center("prev") + center("next"), page.frame.size.x);
}
