//! Render a deterministic preview of the menu actions through the real UI pipeline.
//! Run with cargo run -p vpw-render --example ui_motion -- path/to/preview.gif
use image::{
    Delay, Frame, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
};
use serde_json::json;
use std::{fs::File, io::BufWriter};
use vpw_render::offscreen::Offscreen;
use vpw_ui::interface::Runtime;

const WIDTH: u32 = 390;
const HEIGHT: u32 = 780;
const STEP_MS: u32 = 40;

fn main() {
    let path = std::env::args_os()
        .nth(1)
        .expect("Expected a GIF output path");
    let mut output = GifEncoder::new_with_speed(BufWriter::new(File::create(path).unwrap()), 12);
    output.set_repeat(Repeat::Infinite).unwrap();
    let target = pollster::block_on(Offscreen::new(WIDTH, HEIGHT)).expect("Native GPU adapter");
    let mut ui = Runtime::default();
    ui.dispatch(
        "init",
        json!({"width": WIDTH, "height": HEIGHT, "touch":true,
        "settings":{"volume":0.75, "volumeMachine":1., "volumeTable":0.9}}),
    )
    .unwrap();
    ui.state.activate("set:keys", None);
    ui.state.activate("set:pad", None);
    ui.dispatch("activate", json!(["settings"])).unwrap();
    ui.frame_at(0.);

    let actions = [
        (440, "tab:pad"),
        (1120, "tab:sound"),
        (1840, "graphics"),
        (2680, "graphics:Low"),
        (3480, "graphics:High"),
        (4280, "graphics:shadows"),
        (4840, "graphics:shadows"),
        (5480, "back"),
        (6160, "tab:keys"),
    ];
    for ms in (0..6920).step_by(STEP_MS as usize) {
        for (start, id) in actions {
            if ms == start {
                ui.dispatch("focus", json!(id)).unwrap();
            } else if ms == start + 160 || ms == start + 280 {
                let bounds = ui
                    .page
                    .as_ref()
                    .unwrap()
                    .nodes
                    .iter()
                    .find(|node| node.id == id)
                    .unwrap()
                    .bounds();
                let point = bounds.origin + bounds.size * 0.5;
                if ms == start + 160 {
                    ui.pointer("down", 1, point);
                } else {
                    ui.pointer("up", 1, point);
                    ui.dispatch("activate", json!([id])).unwrap();
                }
            }
        }
        let pixels = target.render_ui(ui.frame_at(400. + ms as f64).unwrap());
        let image = RgbaImage::from_raw(WIDTH, HEIGHT, pixels).unwrap();
        let delay = Delay::from_numer_denom_ms(STEP_MS, 1);
        output
            .encode_frame(Frame::from_parts(image, 0, 0, delay))
            .unwrap();
    }
}
