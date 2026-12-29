//! Standard display cabinet. Physical dimensions are expressed in playfield
//! widths. Room models and table camera presets never participate in the fit.
use super::raster::View;
use image::RgbaImage;
use vpw_math::Vec3;
use vpw_table::backbox::corners_of;

const STEEL: [u8; 3] = [161, 187, 208];
const EDGE: [u8; 3] = [63, 79, 107];
const BLACK: [u8; 3] = [10, 12, 22];
const FRAME: [u8; 3] = [30, 35, 54];

pub(super) fn photograph(
    length: f32,
    art: Option<&RgbaImage>,
    side_art: Option<&RgbaImage>,
) -> View {
    let extent = corners_of(
        Vec3::new(-0.65, -0.28, -1.62),
        Vec3::new(0.65, length + 0.1, 1.36),
    );
    let mut view = View::fit(500, 510, Vec3::new(0.74, 1., 0.83), &extent);
    let mut cabinet = Cabinet(&mut view);
    let front = length + 0.05;
    // An open well, not a solid block. The authored side walls sit inside
    // the rails and remain visible wherever the table provides them.
    cabinet.block([-0.55, -0.17, -0.62], [0.55, front, -0.55], BLACK);
    cabinet.block([-0.55, -0.17, -0.58], [0.55, 0., 0.], BLACK);
    cabinet.block([-0.55, length, -0.62], [0.55, front, 0.], FRAME);
    cabinet.block([-0.56, -0.18, -0.65], [0.56, front + 0.004, -0.61], EDGE);
    cabinet.block(
        [-0.56, front - 0.04, 0.],
        [0.56, front + 0.01, 0.055],
        STEEL,
    );
    for side in [-1., 1.] {
        let x = 0.53 * side;
        cabinet.block([x - 0.020, -0.15, -0.62], [x + 0.020, length, 0.], FRAME);
        cabinet.block([x - 0.03, -0.15, 0.], [x + 0.03, length, 0.067], STEEL);
        cabinet.block([x - 0.02, -0.15, 0.069], [x + 0.02, length, 0.075], EDGE);
        for y in leg_positions(length) {
            cabinet.block(
                [x - 0.036, y - 0.039, -1.57],
                [x + 0.036, y + 0.039, -0.23],
                STEEL,
            );
            cabinet.block(
                [x - 0.038, y + 0.039, -1.54],
                [x - 0.026, y + 0.042, -0.235],
                PAPER_STEEL,
            );
            for z in [-0.31, -0.51] {
                cabinet.block(
                    [x - 0.011, y + 0.039, z],
                    [x + 0.011, y + 0.045, z + 0.022],
                    EDGE,
                );
            }
            cabinet.block(
                [x - 0.043, y - 0.044, -1.61],
                [x + 0.043, y + 0.044, -1.56],
                EDGE,
            );
        }
    }
    // Coin door, return slots, start button and plunger.
    cabinet.block([-0.25, front, -0.57], [0.25, front + 0.024, -0.1], EDGE);
    cabinet.block(
        [-0.23, front + 0.025, -0.55],
        [0.23, front + 0.03, -0.12],
        BLACK,
    );
    for x in [-0.09, 0.09] {
        cabinet.block(
            [x - 0.047, front + 0.03, -0.34],
            [x + 0.047, front + 0.06, -0.18],
            [247, 46, 72],
        );
        cabinet.block(
            [x - 0.026, front + 0.06, -0.26],
            [x + 0.026, front + 0.065, -0.21],
            BLACK,
        );
    }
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
    if let Some(art) = side_art {
        cabinet.0.quad(
            [
                [0.551, length, -0.05],
                [0.551, -0.085, -0.05],
                [0.551, -0.085, -0.58],
                [0.551, length, -0.58],
            ]
            .map(Vec3::from_array),
            [208, 209, 226],
            Some(art),
        );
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
const PAPER_STEEL: [u8; 3] = [235, 245, 255];

pub(super) fn leg_positions(length: f32) -> [f32; 2] {
    [-0.12, length + 0.028]
}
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
