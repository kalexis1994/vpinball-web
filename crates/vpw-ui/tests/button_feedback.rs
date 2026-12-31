use serde_json::{Value, json};
use vpw_math::Vec2;
use vpw_ui::{
    GlyphAtlas, Rect,
    interface::{Runtime, Screen},
    theme::*,
};

fn settings() -> Runtime {
    let mut ui = Runtime::default();
    ui.dispatch("init", json!({"width":390,"height":844}))
        .unwrap();
    ui.dispatch("activate", json!(["settings"])).unwrap();
    ui
}

fn bounds(ui: &Runtime, id: &str) -> Rect {
    ui.page
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap()
        .bounds()
}

fn face(ui: &Runtime, id: &str) -> Ink {
    let rect = bounds(ui, id);
    ui.page
        .as_ref()
        .unwrap()
        .frame
        .quads
        .iter()
        .find(|q| q.bounds == rect)
        .unwrap()
        .rgba
}

#[test]
fn the_owner_can_drag_out_and_cancel_without_changing_the_active_tab() {
    let mut ui = settings();
    let rect = bounds(&ui, "tab:pad");
    let point = rect.origin + rect.size * 0.5;
    assert_eq!(face(&ui, "tab:keys"), CHERRY);
    assert_eq!(face(&ui, "tab:pad"), KEY);
    ui.dispatch("focus", json!("tab:pad")).unwrap();
    assert_eq!(face(&ui, "tab:pad"), ICE);
    ui.pointer("down", 5, point).unwrap();
    ui.pointer("up", 8, point).unwrap();
    assert_eq!(face(&ui, "tab:pad"), SUN);
    assert_eq!(bounds(&ui, "tab:pad"), rect);
    ui.pointer("move", 5, Vec2::ZERO).unwrap();
    assert_eq!(face(&ui, "tab:pad"), ICE);
    ui.pointer("move", 5, point).unwrap();
    assert_eq!(face(&ui, "tab:pad"), SUN);
    ui.pointer("cancel", 5, point).unwrap();
    assert_eq!(face(&ui, "tab:pad"), ICE);
    assert_eq!(face(&ui, "tab:keys"), CHERRY);
}

#[test]
fn releasing_space_only_activates_the_original_button_if_still_focused() {
    let mut ui = settings();
    ui.dispatch("focus", json!("about")).unwrap();
    ui.dispatch("key-press", Value::Null).unwrap();
    assert_eq!(face(&ui, "about"), SUN);
    ui.dispatch("blur", Value::Null).unwrap();
    ui.dispatch("key-release", Value::Null).unwrap();
    assert_eq!(face(&ui, "about"), ICE);
    ui.dispatch("key-press", Value::Null).unwrap();
    ui.dispatch("next", Value::Null).unwrap();
    ui.dispatch("key-release", Value::Null).unwrap();
    assert_eq!(ui.state.screen, Screen::Settings);
    ui.dispatch("focus", json!("about")).unwrap();
    ui.dispatch("key-press", Value::Null).unwrap();
    ui.dispatch("key-release", Value::Null).unwrap();
    assert_eq!(ui.state.screen, Screen::About);
}

#[test]
fn unavailable_graphics_actions_ignore_press_and_show_a_lock() {
    let mut ui = settings();
    ui.state.model.occlusion_unavailable = true;
    ui.dispatch("activate", json!(["graphics"])).unwrap();
    let rect = bounds(&ui, "graphics:occlusion");
    let before = ui.page.as_ref().unwrap().frame.clone();
    ui.pointer("down", 1, rect.origin + rect.size * 0.5)
        .unwrap();
    assert_eq!(before.quads, ui.page.as_ref().unwrap().frame.quads);
    let mut reference = vpw_ui::Frame::new(before.size);
    reference.icon(vpw_ui::Icon::Lock, Vec2::ZERO, 19., MUTED);
    assert!(
        before
            .quads
            .iter()
            .any(|q| q.uv == reference.quads[0].uv && rect.contains(q.bounds.origin))
    );
}

#[test]
fn icon_tiles_have_ink_and_clear_gutters_for_texture_filtering() {
    let width = GlyphAtlas::WIDTH as usize;
    let tile = GlyphAtlas::ICONS.len() / width;
    for index in 0..=vpw_ui::Icon::Close as usize {
        let mut visible = false;
        for (y, row) in GlyphAtlas::ICONS.chunks_exact(width).enumerate() {
            let pixels = &row[index * tile..(index + 1) * tile];
            visible |= pixels.contains(&255);
            assert_eq!((pixels[0], pixels[tile - 1]), (0, 0), "tile {index}");
            if y == 0 || y == tile - 1 {
                assert!(pixels.iter().all(|value| *value == 0), "tile {index}");
            }
        }
        assert!(visible, "tile {index}");
    }
}
