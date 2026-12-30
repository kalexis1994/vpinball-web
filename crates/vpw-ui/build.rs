//! Bake the small menu symbols once, including on WASM builds. No rasterizer
//! runs on the player's device. Coordinates use a 24-unit design grid.
#[path = "build/icon_art.rs"]
mod art;
#[path = "src/icon.rs"]
mod icon;

use icon::{Icon, STRIP_WIDTH, TILE};
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build/icon_art.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let mut strip = [0u8; STRIP_WIDTH * TILE];
    art::draw(&mut |icon, paint| {
        let left = icon as usize * TILE;
        assert!(left + TILE <= STRIP_WIDTH);
        let mut tile = Tile::default();
        paint(&mut tile);
        for y in 0..TILE {
            for x in 0..TILE {
                let mut samples = 0;
                for dy in 0..4 {
                    for dx in 0..4 {
                        let px = (x * 4 + dx) as f32 + 0.5;
                        let py = (y * 4 + dy) as f32 + 0.5;
                        let scale = 24. / (4 * TILE) as f32;
                        samples += u16::from(tile.contains(px * scale, py * scale));
                    }
                }
                strip[y * STRIP_WIDTH + left + x] = ((samples * 255 + 8) / 16) as u8;
            }
        }
    });
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("menu-icons.bin"), strip).unwrap();
}

type Point = (f32, f32);

#[derive(Default)]
struct Tile {
    segments: Vec<(Point, Point, f32)>,
    rings: Vec<(Point, f32, f32)>,
}

impl Tile {
    fn path(&mut self, points: &[(i8, i8)]) {
        self.stroke(2.4, points);
    }

    fn stroke(&mut self, width: f32, points: &[(i8, i8)]) {
        for pair in points.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|(x, y)| (x as f32, y as f32));
            self.segments.push((a, b, width * 0.5));
        }
    }

    fn ring(&mut self, x: f32, y: f32, radius: f32) {
        self.rings.push(((x, y), radius, 1.2));
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        self.segments.iter().any(|&((ax, ay), (bx, by), radius)| {
            let (dx, dy) = (bx - ax, by - ay);
            let fraction = ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy);
            let t = fraction.clamp(0., 1.);
            (x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2) <= radius * radius
        }) || self.rings.iter().any(|&((cx, cy), radius, half_width)| {
            ((x - cx).hypot(y - cy) - radius).abs() <= half_width
        })
    }
}
