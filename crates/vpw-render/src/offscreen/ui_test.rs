use super::{FORMAT, Offscreen};
use crate::ui::UiRenderer;
use vpw_math::Vec2;
use vpw_ui::{Input, PauseMenu};

#[test]
#[ignore = "Requires a native wgpu adapter"]
fn pause_panel_matches_logical_focus_on_a_scaled_texture() {
    let target = pollster::block_on(Offscreen::new(1024, 896)).unwrap();
    let size = Vec2::new(512.0, 448.0);
    let mut painter = UiRenderer::new(&target.device, &target.queue, FORMAT);
    let view = target.color.create_view(&Default::default());
    let mut menu = PauseMenu::new("Native panel", true);
    for selected in 0..menu.controls(size).len() {
        let mut encoder = target.device.create_command_encoder(&Default::default());
        painter.draw(
            &target.device,
            &target.queue,
            &mut encoder,
            &view,
            &menu.paint(size),
        );
        target.queue.submit(Some(encoder.finish()));
        let pixels = target.read_back();
        for (index, button) in menu.controls(size).iter().enumerate() {
            let center = button.bounds.origin + button.bounds.size * 0.5;
            // Sample the top inset, clear of mode badges and label glyphs.
            let sample = Vec2::new(center.x, button.bounds.origin.y + 5.);
            let offset = 4 * ((sample.y * 2.0) as usize * 1024 + (sample.x * 2.0) as usize);
            let [red, green, blue, alpha] = pixels[offset..offset + 4] else {
                unreachable!()
            };
            assert_eq!(alpha, 255);
            assert_eq!(red > 215 && green < 100 && blue > 100, index == selected);
        }
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|c| c[0] > 230 && c[1] > 230 && c[2] > 230)
                .count()
                > 100
        );
        menu.handle(size, Input::Next);
    }
}
