//! Standard display cabinet. Physical dimensions are expressed in playfield
//! widths. Room models and table camera presets never participate in the fit.
use super::raster::View;
use crate::cabinet::panels;
use image::RgbaImage;
use vpw_math::Vec3;
use vpw_table::backbox::corners_of;
use vpw_table::launcher::artwork::{Panels, Surface};

use crate::cabinet::{BLACK, EDGE, FRAME, STEEL, Trim, body};

pub(super) fn photograph(
    length: f32,
    art: Option<&RgbaImage>,
    side_art: Option<&RgbaImage>,
    prints: &Panels,
) -> View {
    let extent = corners_of(
        Vec3::new(-0.65, -0.28, -1.62),
        Vec3::new(0.65, length + 0.1, 1.36),
    );
    let mut view = View::fit(500, 510, Vec3::new(0.74, 1., 0.83), &extent);
    let mut cabinet = Cabinet(&mut view);
    body(length, Trim::FULL, |min, max, color| {
        cabinet.block(min, max, color)
    });
    // Low-detail controls for the thumbnail rasterizer.
    let front = length + 0.05;
    cabinet.block(
        [-0.44, front, -0.22],
        [-0.36, front + 0.025, -0.14],
        [252, 199, 71],
    );
    cabinet.block([0.35, front, -0.2], [0.43, front + 0.09, -0.12], STEEL);
    cabinet.block(
        [0.56, length * 0.8, -0.13],
        [0.59, length * 0.84, -0.064],
        [255, 46, 88],
    );
    // Matching printed side art, set into an enamel surround.
    if let Some(front) = prints.get(&Surface::CabinetFront) {
        cabinet.0.quad(panels::front(length), [255; 3], Some(front));
    }
    if let Some(art) = side_art.or_else(|| prints.get(&Surface::CabinetRight)) {
        cabinet
            .0
            .quad(panels::body_side(length, 1.), [208, 209, 226], Some(art));
    } else {
        for (index, color) in [[236, 57, 100], [244, 154, 64], [48, 197, 197]]
            .into_iter()
            .enumerate()
        {
            let z = -0.13 - index as f32 * 0.074;
            cabinet.0.quad(
                [
                    [0.551, -0.085, z],
                    [0.551, length, z - 0.22],
                    [0.551, length, z - 0.275],
                    [0.551, -0.085, z - 0.055],
                ]
                .map(Vec3::from_array),
                color,
                None,
            );
        }
    }
    cabinet.block([-0.64, -0.27, 0.], [0.64, 0., 1.34], FRAME);
    cabinet.block([-0.64, -0.27, 1.34], [0.64, 0.005, 1.36], EDGE);
    cabinet.block([-0.64, 0.004, 1.345], [0.64, 0.011, 1.36], STEEL);
    cabinet.block([-0.62, 0., 0.04], [0.62, 0.009, 1.32], BLACK);
    if let Some(side) = prints.get(&Surface::BackboxRight) {
        cabinet.0.quad(
            panels::side(0.641, -0.008, -0.263, 1.33, 0.01),
            [208, 209, 226],
            Some(side),
        );
    }
    if let Some(art) = art {
        let aspect = art.width() as f32 / art.height() as f32;
        let w = 1.20_f32.min(aspect * 0.96);
        let h = w / aspect;
        let (l, r, t, b) = (-w / 2., w / 2., 0.82 + h / 2., 0.82 - h / 2.);
        cabinet.0.quad(
            [[l, 0.011, t], [r, 0.011, t], [r, 0.011, b], [l, 0.011, b]].map(Vec3::from_array),
            [255; 3],
            Some(art),
        );
    }
    cabinet.block([-0.59, 0.012, 0.081], [0.59, 0.016, 0.31], FRAME);
    if let Some(panel) = prints.get(&Surface::SpeakerPanel) {
        cabinet.0.quad(
            panels::face(0.0165, 0.59, 0.31, 0.081),
            [255; 3],
            Some(panel),
        );
    }
    cabinet.block([-0.32, 0.017, 0.112], [0.32, 0.019, 0.28], [42, 16, 26]);
    for x in [-0.47, 0.47] {
        for i in 0..6 {
            let z = 0.114 + 0.031 * i as f32;
            cabinet.block([x - 0.08, 0.017, z], [x + 0.08, 0.021, z + 0.016], BLACK);
        }
    }
    view
}

struct Cabinet<'a>(&'a mut View);
impl Cabinet<'_> {
    // Only the three faces visible to the fixed corner camera.
    fn block(&mut self, min: [f32; 3], max: [f32; 3], color: [u8; 3]) {
        let points = corners_of(min.into(), max.into());
        for (indices, light) in [
            ([4, 5, 7, 6], 1.15),
            ([6, 7, 3, 2], 1.),
            ([5, 7, 3, 1], 0.67),
        ] {
            self.0.quad(
                indices.map(|i| points[i]),
                color.map(|v| (v as f32 * light) as u8),
                None,
            );
        }
    }
}
