use super::{FORMAT, Offscreen};
use crate::ui::UiRenderer;
use vpw_math::Vec2;
use vpw_ui::{Input, PauseMenu};

#[test]
#[ignore = "Requires a native wgpu adapter"]
fn thin_button_borders_keep_their_width_at_chamfers() {
    use vpw_ui::{Frame, Rect, theme, widgets};
    let target = pollster::block_on(Offscreen::new(256, 128)).unwrap();
    let linear_red = |red: u8| ((red as f32 / 255. + 0.055) / 1.055).powf(2.4);
    let base = linear_red(theme::KEY[0]);
    let contrast = linear_red(theme::LINE[0]) - base;
    for scale in [1., 1.5, 2.] {
        let size = Vec2::new(256., 128.) / scale;
        let mut frame = Frame::new(size);
        // Match the background to the face so only the border contributes.
        frame.fill(Rect::new(0., 0., size.x, size.y), 0., theme::KEY);
        for x in [4., 64.75] {
            widgets::button(&mut frame, Rect::new(x, 4., 54., 36.), widgets::State::Idle);
        }
        let pixels = target.render_ui(&frame);
        for x in [4., 64.75] {
            let width_at = |y: usize| {
                let start = ((x - 1.) * scale) as usize;
                let end = ((x + 9.) * scale) as usize;
                (start..end)
                    .map(|i| {
                        let red = pixels[4 * (y * 256 + i)];
                        (linear_red(red) - base) / contrast
                    })
                    .sum::<f32>()
                    / scale
            };
            let side = width_at((16. * scale) as usize);
            // A horizontal scan of a 45-degree stroke is sqrt(2) times wider.
            let diagonal = width_at((6. * scale) as usize) / std::f32::consts::SQRT_2;
            assert!(
                (side - 1.).abs() < 0.08 && (diagonal - 1.).abs() < 0.08,
                "scale={scale}, x={x}, side={side}, diagonal={diagonal}"
            );
        }
    }
}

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
            assert_eq!(red < 160 && green > 205 && blue > 225, index == selected);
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
