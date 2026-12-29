//! Generate the install and tab icons using the same inks as the Rust HUD.
//! cargo run --release -p vpw-render --example icons -- web/public

use image::{Rgba, RgbaImage, imageops};
use std::path::PathBuf;
use vpw_ui::theme::{CHERRY, ICE, Ink, NIGHT, PANEL, PAPER};

fn main() {
    let output = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .unwrap_or_else(|| "web/public".into()),
    );
    std::fs::create_dir_all(&output).expect("create icon directory");
    for (file, size, scale) in [
        ("favicon-32.png", 32, 1.06),
        ("apple-touch-icon.png", 180, 1.0),
        ("icon-192.png", 192, 1.0),
        ("icon-512.png", 512, 1.0),
        // Keep the entire flipper silhouette within Android's safe circle.
        ("icon-maskable-512.png", 512, 0.82),
    ] {
        draw(size, scale)
            .save(output.join(file))
            .expect("save icon");
    }
}

fn draw(size: u32, scale: f32) -> RgbaImage {
    let samples = size * 4;
    let art = RgbaImage::from_fn(samples, samples, |column, row| {
        let coordinate = |pixel| ((pixel as f32 + 0.5) * 2.0 / samples as f32 - 1.0) / scale;
        Rgba(emblem(coordinate(column), coordinate(row), size <= 32))
    });
    imageops::resize(&art, size, size, imageops::FilterType::Lanczos3)
}

fn blend(a: Ink, b: Ink, amount: f32) -> Ink {
    std::array::from_fn(|i| {
        let start = f32::from(a[i]);
        (start + (f32::from(b[i]) - start) * amount.clamp(0., 1.)).round() as u8
    })
}

const WHITE: Ink = [255; 4];

fn emblem(x: f32, y: f32, compact: bool) -> Ink {
    let radius = x.hypot(y + 0.18);
    let mut ink = blend(NIGHT, PANEL, 1.35 - radius);
    if radius < 0.495 {
        ink = NIGHT;
    }
    if radius < 0.45 {
        ink = chrome(x / 0.45, (y + 0.18) / 0.45);
    }
    if !compact {
        for (cx, cy, size) in [
            (-0.33, -0.49, 0.20),
            (-0.68, -0.22, 0.071),
            (0.59, -0.05, 0.10),
        ] {
            let (dx, dy) = ((x - cx).abs() / size, (y - cy).abs() / size);
            if (dx * 1.36).sqrt() + dy.sqrt() < 1. {
                ink = WHITE;
            }
        }
    }
    flipper(x.abs(), y, compact).unwrap_or(ink)
}

// The chrome reflects the pale marquee, dark horizon and cherry rubber.
fn chrome(x: f32, y: f32) -> Ink {
    let radius = x.hypot(y);
    let horizon = y + 0.12 - 0.14 * x * x - 0.08 * x;
    let steel = [46, 75, 124, 255];
    let mut ink = if horizon < 0. {
        blend(steel, [212, 246, 255, 255], 1.18 + horizon * 1.55)
    } else {
        let lower = blend([36, 23, 68, 255], CHERRY, horizon * 1.55 - 0.24);
        blend(lower, PAPER, horizon * 2.4 - 1.42)
    };
    ink = blend(ink, NIGHT, (radius - 0.69) * 2.65);
    ink = blend(ink, ICE, (radius - 0.89) * 12.);
    let glint = (x + 0.42).hypot(y + 0.50);
    let strip = (x - 0.54 + 0.22 * y - 0.25 * y * y).abs();
    let reflection = (1. - strip * 11.) * (1.1 - (y + 0.04).abs() * 1.75).max(0.);
    ink = blend(ink, WHITE, (1.55 - glint * 4.6).max(reflection));
    if radius > 0.968 { WHITE } else { ink }
}

fn flipper(x: f32, y: f32, compact: bool) -> Option<Ink> {
    let dx = x - 0.662;
    let dy = y - 0.302;
    let along = (-0.845 * dx + 0.535 * dy).clamp(0., 0.573);
    let distance =
        |offset| (dx + 0.845 * along).hypot(dy - 0.535 * along - offset) - (0.199 - 0.143 * along);
    let edge = distance(0.);
    if edge > 0. && distance(0.065) > 0. {
        return None;
    }
    let pin = dx.hypot(dy);
    Some(if edge > 0. {
        [145, 24, 91, 255]
    } else if edge > -0.05 || compact {
        CHERRY
    } else if pin < 0.046 {
        NIGHT
    } else if pin < 0.073 {
        CHERRY
    } else {
        PAPER
    })
}
