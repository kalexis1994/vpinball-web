use vpw_math::{Vec2, Vec3};
use vpw_ui::{Input, Panel, PauseAction, PauseMenu};

const SIZE: Vec2 = Vec2::new(1024.0, 768.0);

#[test]
fn navigation_wraps_and_uses_the_same_actions_as_touch() {
    let mut menu = PauseMenu::new("Test", false);
    assert_eq!(
        menu.handle(SIZE, Input::Activate),
        Some(PauseAction::Resume)
    );
    menu.handle(SIZE, Input::Previous);
    assert_eq!(menu.handle(SIZE, Input::Activate), Some(PauseAction::Quit));
    menu.handle(SIZE, Input::Next);
    menu.handle(SIZE, Input::Next);
    assert_eq!(
        menu.handle(SIZE, Input::Activate),
        Some(PauseAction::Monitor)
    );
    for button in menu.controls(SIZE) {
        let center = button.bounds.origin + 0.5 * button.bounds.size;
        assert_eq!(menu.handle(SIZE, Input::Down(5, center)), None);
        assert!(menu.interaction.pressed(button.action));
        assert_eq!(menu.handle(SIZE, Input::Up(5, center)), Some(button.action));
    }
}

#[test]
fn two_hands_cannot_activate_each_others_capture() {
    let mut menu = PauseMenu::new("Test", false);
    let buttons = menu.controls(SIZE);
    let resume = buttons[0].bounds.origin + Vec2::splat(12.);
    let quit = buttons.last().unwrap().bounds.origin + Vec2::splat(12.);
    menu.handle(SIZE, Input::Down(1, quit));
    menu.handle(SIZE, Input::Down(2, resume));
    assert_eq!(menu.handle(SIZE, Input::Up(2, quit)), None);
    assert_eq!(menu.handle(SIZE, Input::Activate), None);
    menu.handle(SIZE, Input::Move(1, resume));
    assert!(!menu.interaction.pressed(PauseAction::Quit));
    assert_eq!(menu.handle(SIZE, Input::Up(1, resume)), None);
    menu.handle(SIZE, Input::Down(3, quit));
    menu.handle(SIZE, Input::Cancel(3));
    assert_eq!(menu.handle(SIZE, Input::Up(3, quit)), None);
}

#[test]
fn spatial_panel_maps_controller_rays_into_the_same_buttons() {
    let panel = Panel {
        extent_m: Vec2::new(0.8, 0.6),
        logical_size: SIZE,
    };
    let mut menu = PauseMenu::new("Test", true);
    for button in menu.controls(SIZE) {
        let center = button.bounds.origin + button.bounds.size * 0.5;
        let offset = (center / SIZE - 0.5) * panel.extent_m;
        let ray = Vec3::new(offset.x, -offset.y, -1.0);
        let hit = panel.project_ray(Vec3::Z, ray).unwrap();
        assert!(center.distance(hit) < 0.001);
        menu.handle(SIZE, Input::Down(7, hit));
        assert_eq!(menu.handle(SIZE, Input::Up(7, hit)), Some(button.action));
    }
    for ray in [Vec3::X, Vec3::Z, Vec3::new(1.0, 0.0, -1.0), Vec3::NAN] {
        assert_eq!(panel.project_ray(Vec3::Z, ray), None);
    }
    assert_eq!(panel.project_ray(-Vec3::Z, Vec3::Z), None);
}

#[test]
fn controls_fit_resized_surfaces_and_paint_has_valid_glyphs() {
    let menu = PauseMenu::new(&"Íñigo 🎱  ".repeat(100), true);
    for size in [
        Vec2::new(320.0, 560.0),
        Vec2::new(740.0, 280.0),
        SIZE,
        Vec2::new(2048.0, 2048.0),
    ] {
        let controls = menu.controls(size);
        assert_eq!(controls[1].checked, Some(true));
        for (i, c) in controls.iter().enumerate() {
            assert!(c.bounds.origin.min_element() >= 0.);
            let end = c.bounds.origin + c.bounds.size;
            assert!(end.cmple(size).all());
            for other in &controls[..i] {
                let other_end = other.bounds.origin + other.bounds.size;
                assert!(
                    end.cmple(other.bounds.origin).any() || other_end.cmple(c.bounds.origin).any()
                );
            }
        }
        let frame = menu.paint(size);
        assert!(
            frame.quads.len() < 260,
            "{} quads at {size:?}",
            frame.quads.len()
        );
        for q in frame.quads {
            assert!(q.bounds.origin.is_finite() && q.bounds.size.min_element() > 0.0);
            if let Some(uv) = q.uv {
                assert!(
                    uv.origin.min_element() >= 0.0
                        && (uv.origin + uv.size).max_element() <= 1.00001
                );
            }
        }
    }
}
