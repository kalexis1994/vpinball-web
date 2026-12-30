//! Points run clockwise from the top left as viewed from outside the machine.
use vpw_math::Vec3;
use vpw_table::launcher::artwork::Surface;

pub(crate) fn side(x: f32, front: f32, rear: f32, top: f32, bottom: f32) -> [Vec3; 4] {
    let (a, b) = if x > 0. { (front, rear) } else { (rear, front) };
    [[x, a, top], [x, b, top], [x, b, bottom], [x, a, bottom]].map(Vec3::from_array)
}

pub(crate) fn face(y: f32, half_width: f32, top: f32, bottom: f32) -> [Vec3; 4] {
    [
        [-half_width, y, top],
        [half_width, y, top],
        [half_width, y, bottom],
        [-half_width, y, bottom],
    ]
    .map(Vec3::from_array)
}

pub(crate) fn body_side(length: f32, sign: f32) -> [Vec3; 4] {
    side(sign * 0.551, length, -0.085, -0.05, -0.58)
}

pub(crate) fn front(length: f32) -> [Vec3; 4] {
    face(length + 0.051, 0.545, -0.046, -0.605)
}

// Keep a gutter between prints, separate from the enamel swatches in row zero.
pub(super) fn origin(surface: Surface) -> Option<(u32, u32)> {
    Some(match surface {
        Surface::CabinetLeft => (4, 8),
        Surface::CabinetRight => (4, 208),
        Surface::CabinetFront => (4, 408),
        Surface::SpeakerPanel => (4, 608),
        Surface::BackboxLeft => (784, 8),
        Surface::BackboxRight => (784, 504),
        Surface::Backglass => return None,
    })
}

pub(super) fn uv(surface: Surface) -> [[f32; 2]; 4] {
    let (x, y) = origin(surface).unwrap();
    let (w, h) = surface.dimensions().unwrap();
    [
        [x, y],
        [x + w - 1, y],
        [x + w - 1, y + h - 1],
        [x, y + h - 1],
    ]
    .map(|p| p.map(|value| (value as f32 + 0.5) / 1024.))
}
