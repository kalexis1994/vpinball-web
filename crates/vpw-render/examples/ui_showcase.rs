//! Produce a reference sheet with the real GPU materials and controls.
use vpw_math::Vec2;
use vpw_render::offscreen::Offscreen;
use vpw_ui::{
    Frame, Rect,
    theme::*,
    widgets::{self, State},
};

fn section(frame: &mut Frame, y: f32, number: &str, name: &str) {
    let tag = Rect::new(60., y, 52., 30.);
    frame.fill(tag, 0., CHERRY).slant = 0.26;
    frame.label(number, tag, 16., NIGHT);
    frame.line(name, Rect::new(130., y, 405., 30.), 20., PAPER);
    frame.fill(Rect::new(540., y + 14., 834., 2.), 0., KEY);
}

fn main() {
    let path = std::env::args_os()
        .nth(1)
        .expect("Expected a PNG output path");
    let mut frame = Frame::new(Vec2::new(1440., 1024.));
    let f = &mut frame;
    f.fill(Rect::new(0., 0., 1440., 1024.), 0., NIGHT);
    widgets::cabinet(f, Rect::new(0., 0., 1440., 350.), true);
    widgets::ribbon(f, Rect::new(335., 28., 190., 12.));
    widgets::title(f, "PINBALL", Vec2::new(430., 94.), 99., 700.);
    f.line(
        "V I S U A L   /   A R C A D E",
        Rect::new(906., 112., 455., 32.),
        18.,
        ICE,
    );
    f.line(
        "Interface kit",
        Rect::new(904., 151., 510., 62.),
        52.,
        PAPER,
    );
    f.line(
        "ORBITRON    /    RUST + WGPU",
        Rect::new(906., 225., 455., 25.),
        15.,
        MUTED,
    );
    section(f, 389., "01", "Spectrum");
    for (i, name) in ["Violet", "Ice", "Mint", "Sun", "Tangerine", "Cherry"]
        .iter()
        .enumerate()
    {
        let x = 58. + i as f32 * 224.;
        let ink = SPECTRUM[i];
        widgets::plate(f, Rect::new(x, 446., 202., 88.), 14., ink);
        f.line(name, Rect::new(x + 16., 454., 175., 34.), 18., NIGHT);
        let [r, g, b, _] = ink;
        f.line(
            &format!("#{r:02X}{g:02X}{b:02X}"),
            Rect::new(x + 16., 489., 175., 31.),
            16.,
            NIGHT,
        );
    }
    section(f, 580., "02", "Button states");
    for (i, (state, name)) in [
        (State::Idle, "Idle"),
        (State::Focused, "Focused"),
        (State::Pressed, "Pressed"),
        (State::Disabled, "Disabled"),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(58. + i as f32 * 336., 636., 314., 72.);
        widgets::button(f, rect, state);
        f.label(name, rect, 20., state.ink());
    }
    section(f, 757., "03", "Controls");
    for (i, label) in ["Machine volume", "Adaptive resolution", "Flat renderer"]
        .iter()
        .enumerate()
    {
        let x = 58. + 448. * i as f32;
        widgets::plate(f, Rect::new(x, 813., 426., 112.), 12., PANEL);
        f.line(label, Rect::new(x + 24., 826., 342., 38.), 18., PAPER);
        if i == 0 {
            f.line("80%", Rect::new(x + 337., 826., 80., 38.), 18., ICE);
            widgets::meter(f, Rect::new(x + 26., 877., 375., 22.), 0.80);
        } else {
            f.line(
                if i == 1 { "ON" } else { "OFF" },
                Rect::new(x + 24., 872., 150., 30.),
                15.,
                if i == 1 { MINT } else { MUTED },
            );
            widgets::switch(f, Vec2::new(x + 368., 885.), 1.4, i == 1);
        }
    }
    for (i, ink) in SPECTRUM.into_iter().enumerate() {
        f.fill(Rect::new(i as f32 * 240., 1014., 240., 10.), 0., ink);
    }
    let target = pollster::block_on(Offscreen::new(1440, 1024)).expect("Native GPU adapter");
    image::save_buffer(
        path,
        &target.render_ui(f),
        1440,
        1024,
        image::ColorType::Rgba8,
    )
    .expect("Save sheet");
}
