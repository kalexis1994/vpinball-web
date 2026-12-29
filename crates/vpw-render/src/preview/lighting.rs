//! Soft studio lighting for the launcher only, in cabinet coordinates.
use super::raster::View;
use crate::cabinet::leg_positions;
use image::RgbImage;
use vpw_math::{Vec2, Vec3};

fn bell(distance: f32, spread: f32) -> f32 {
    let t = distance / spread;
    (-t * t).exp()
}

/// Project the footprint and each foot onto the same floor plane. This
/// keeps the contact patches attached even for short or wide cabinets.
pub(super) fn floor(output: &mut RgbImage, view: &View, offset: Vec2, length: f32) {
    let project = |x, y| offset + view.project(Vec3::new(x, y, -1.61)).truncate() * 0.5;
    let [rear, front] = leg_positions(length);
    let feet = [
        project(-0.53, rear),
        project(0.53, rear),
        project(-0.53, front),
        project(0.53, front),
    ];
    let across = feet[1] - feet[0];
    let along = feet[2] - feet[0];
    let area = across.perp_dot(along);
    let scale = across.length() / 130.;
    let min = feet.iter().copied().reduce(Vec2::min).unwrap() - 70.;
    let max = feet.iter().copied().reduce(Vec2::max).unwrap() + 70.;
    for y in min.y as u32..(max.y as u32).min(output.height()) {
        for x in min.x as u32..(max.x as u32).min(output.width()) {
            let pixel = Vec2::new(x as f32, y as f32);
            let p = pixel - feet[0];
            let u = p.perp_dot(along) / area - 0.5;
            let v = across.perp_dot(p) / area - 0.5;
            let mut light = 1. - 0.66 * bell(u, 0.60) * bell(v, 0.54);
            for foot in feet {
                let distance = ((pixel - foot) * Vec2::new(1., 2.5)).length() / scale;
                if distance < 48. {
                    light *= 1. - 0.61 * bell(distance, 8.) - 0.29 * bell(distance, 22.);
                }
            }
            let rgb = output.get_pixel_mut(x, y);
            rgb.0 = rgb.0.map(|value| (value as f32 * light) as u8);
        }
    }
}

pub(super) fn shade(p: Vec3, length: f32, rgb: [u8; 3]) -> [u8; 3] {
    let (x, y, z) = (p.x, p.y, p.z);
    let [rear, front] = leg_positions(length);
    let near_leg =
        (x.abs() - 0.53).abs() < 0.048 && (y - rear).abs().min((y - front).abs()) < 0.047;
    let mut highlight = 0.;
    let light = if near_leg && z < -0.22 {
        let across = (x.abs() - 0.53) * x.signum();
        let strip = bell(across + 0.016, 0.009);
        let reflection = bell(z + 1.19 - 0.14 * y, 0.14) + 0.7 * bell(z + 0.45, 0.09);
        highlight = 70. * strip + 38. * reflection;
        (0.50 + 0.32 * strip + 0.22 * reflection) * (1. - 0.46 * bell(z + 0.65, 0.13))
    } else if z < -0.6 {
        0.42
    } else if z > 0.078 {
        // Gloss along the outer enclosure, independent of the backlit art.
        if x.abs() > 0.61 || y < 0. {
            highlight = 32. * bell(z - 1.34, 0.035) + 10. * bell(y + 0.22, 0.04);
            0.58 + 0.32 * z
        } else if z < 0.31 {
            0.58
        } else {
            1.04
        }
    } else if z >= -0.001 && (x.abs() >= 0.499 || y >= length - 0.001) {
        highlight = 58. * bell(y + 0.32 * x - 0.42 * length, 0.15) + 24. * bell(z - 0.064, 0.006);
        0.69 + 0.21 * bell(y - 0.9 * length, 0.5)
    } else if x.abs() > 0.499 || y >= length - 0.001 {
        // Enamel darkens below the rail and toward the bottom moulding.
        let distance = (z + 0.30).abs();
        highlight = 11. * bell(y + 0.55 * z - 0.36 * length, 0.14);
        (1.04 - 2.7 * distance * distance) * (1. - 0.34 * bell(z, 0.067))
    } else {
        let gap = (0.5 - x.abs()).min(y).min(length - y).max(0.);
        highlight = 12. * bell(y - 0.45 * x - 0.58 * length, 0.13);
        1. - 0.48 * bell(gap, 0.055) - 0.22 * bell(y, 0.28)
    };
    let tint = [0.78, 0.91, 1.];
    std::array::from_fn(|i| (rgb[i] as f32 * light + highlight * tint[i]) as u8)
}
