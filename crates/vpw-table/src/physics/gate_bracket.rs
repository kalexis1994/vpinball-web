//! Collision geometry for the plates holding a visible gate's axle.
use super::{
    HitLine3D, HitLineZ, HitPoint, HitTriangle, PhysMaterial, PhysicsProfile, Shape, Vec2,
};

pub(super) fn add_bracket(
    gate: &vpin::vpx::gameitem::gate::Gate,
    base_z: f32,
    material: PhysMaterial,
    out: &mut Vec<Shape>,
) {
    let (sin, cos) = gate.rotation.to_radians().sin_cos();
    let tangent = Vec2::new(cos, sin);
    let normal = Vec2::new(-sin, cos);
    let length = gate.length;
    let pivot = base_z + gate.height;
    let z_low = pivot - 0.050 * length;
    let z_high = pivot + 0.088 * length;
    for side in [-1.0, 1.0] {
        for (offset, direction) in [(0.335, -side), (0.349, side)] {
            let center =
                Vec2::new(gate.center.x, gate.center.y) + tangent * (side * offset * length);
            let front = center - normal * (0.069 * length);
            let back = center + normal * (0.111 * length);
            let corners = [
                front.extend(z_low),
                back.extend(z_low),
                back.extend(z_high),
                front.extend(z_high),
            ];
            for mut triangle in [
                [corners[0], corners[1], corners[2]],
                [corners[0], corners[2], corners[3]],
            ] {
                // VPX uses the reversed cross product. The inner face looks toward the center.
                if direction > 0.0 {
                    triangle.swap(1, 2);
                }
                if let Some(face) =
                    HitTriangle::for_profile(triangle, material, PhysicsProfile::V10_9)
                {
                    out.push(Shape::Triangle(face));
                }
            }
            for (index, p) in corners.into_iter().enumerate() {
                out.push(Shape::Point(HitPoint { p, material }));
                if index % 2 == 0
                    && let Some(edge) = HitLine3D::new(p, corners[index + 1], material)
                {
                    out.push(Shape::Line3D(edge));
                }
            }
            for xy in [front, back] {
                out.push(Shape::LineZ(HitLineZ {
                    xy,
                    z_low,
                    z_high,
                    material,
                }));
            }
        }
    }
}
