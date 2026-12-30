//! Cabinet dimensions in units of one playfield width. The preview and the
//! live renderer share the open body, legs, metal trim and coin door.
mod live;
pub(crate) mod panels;

pub(crate) use live::{GameCabinet, authored_corners};
/// Outside of the metal rails and lock bar, in playfield widths.
pub(crate) const HALF_WIDTH: f32 = 0.56;
pub(crate) const FRONT_OVERHANG: f32 = 0.06;
pub(crate) const RAIL_HEIGHT: f32 = 0.075;
pub(crate) const STEEL: [u8; 3] = [161, 187, 208];
pub(crate) const EDGE: [u8; 3] = [63, 79, 107];
pub(crate) const BLACK: [u8; 3] = [10, 12, 22];
pub(crate) const FRAME: [u8; 3] = [30, 35, 54];

const PAPER_STEEL: [u8; 3] = [235, 245, 255];

pub(crate) fn leg_positions(length: f32) -> [f32; 2] {
    [-0.12, length + 0.028]
}

#[derive(Clone, Copy)]
pub(crate) struct Trim {
    pub left_rail: bool,
    pub right_rail: bool,
    pub lock_bar: bool,
}

impl Trim {
    pub const FULL: Self = Self {
        left_rail: true,
        right_rail: true,
        lock_bar: true,
    };
}

pub(crate) fn body(length: f32, trim: Trim, mut block: impl FnMut([f32; 3], [f32; 3], [u8; 3])) {
    let front = length + 0.05;
    // An open well, not a solid block. The authored side walls sit inside
    // the rails and remain visible wherever the table provides them.
    block([-0.55, -0.17, -0.62], [0.55, front, -0.55], BLACK);
    block([-0.55, -0.17, -0.58], [0.55, 0., 0.], BLACK);
    block([-0.55, length, -0.62], [0.55, front, 0.], FRAME);
    block([-0.56, -0.18, -0.65], [0.56, front + 0.004, -0.61], EDGE);
    if trim.lock_bar {
        block(
            [-HALF_WIDTH, front - 0.04, 0.],
            [HALF_WIDTH, length + FRONT_OVERHANG, 0.055],
            STEEL,
        );
    }
    for (side, rail) in [(-1., trim.left_rail), (1., trim.right_rail)] {
        let x = 0.53 * side;
        block([x - 0.020, -0.15, -0.62], [x + 0.020, length, 0.], FRAME);
        if rail {
            block([x - 0.03, -0.15, 0.], [x + 0.03, length, 0.067], STEEL);
            block(
                [x - 0.02, -0.15, 0.069],
                [x + 0.02, length, RAIL_HEIGHT],
                EDGE,
            );
        }
        for y in leg_positions(length) {
            block(
                [x - 0.036, y - 0.039, -1.57],
                [x + 0.036, y + 0.039, -0.23],
                STEEL,
            );
            block(
                [x - 0.038, y + 0.039, -1.54],
                [x - 0.026, y + 0.042, -0.235],
                PAPER_STEEL,
            );
            for z in [-0.31, -0.51] {
                block(
                    [x - 0.011, y + 0.039, z],
                    [x + 0.011, y + 0.045, z + 0.022],
                    EDGE,
                );
            }
            block(
                [x - 0.043, y - 0.044, -1.61],
                [x + 0.043, y + 0.044, -1.56],
                EDGE,
            );
        }
    }
    // Coin door and return slots.
    block([-0.25, front, -0.57], [0.25, front + 0.024, -0.1], EDGE);
    block(
        [-0.23, front + 0.025, -0.55],
        [0.23, front + 0.03, -0.12],
        BLACK,
    );
    for x in [-0.09, 0.09] {
        block(
            [x - 0.047, front + 0.03, -0.34],
            [x + 0.047, front + 0.06, -0.18],
            [247, 46, 72],
        );
        block(
            [x - 0.026, front + 0.06, -0.26],
            [x + 0.026, front + 0.065, -0.21],
            BLACK,
        );
    }
}
