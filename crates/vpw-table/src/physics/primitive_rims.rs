//! Collision-only refinement of faceted, nearly circular openings in imported meshes.
//!
//! The chords of a polygon can be closer to the center than any authored
//! vertex. A ball that fits the intended opening then contacts opposite
//! edges at once. Refine the affected faces together with their edges so
//! the old chord cannot keep blocking the ball.

use std::collections::HashMap;
use vpw_math::{Vec2, Vec3};
use vpw_physics::constants::PHYS_TOUCH;

type Edge = (usize, usize);

fn edge(a: usize, b: usize) -> Edge {
    (a.min(b), a.max(b))
}

/// VPX stores separate copies of a position at texture and normal seams.
/// Weld for topology only, keeping the original render and physics indices.
fn position_ids(vertices: &[Vec3]) -> Vec<usize> {
    let mut positions = HashMap::new();
    vertices
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let key = v.to_array().map(|x| if x == 0.0 { 0 } else { x.to_bits() });
            *positions.entry(key).or_insert(i)
        })
        .collect()
}

fn boundary_edges(indices: &[usize], ids: &[usize]) -> HashMap<Edge, Option<usize>> {
    let mut edges = HashMap::new();
    for tri in indices.as_chunks::<3>().0 {
        if tri.iter().any(|&i| i >= ids.len()) {
            continue;
        }
        let (a, b, c) = (ids[tri[0]], ids[tri[1]], ids[tri[2]]);
        if a == b || b == c || a == c {
            continue;
        }
        for (u, v, other) in [(a, b, c), (b, c, a), (c, a, b)] {
            edges
                .entry(edge(u, v))
                .and_modify(|face| *face = None)
                .or_insert(Some(other));
        }
    }
    edges
}

fn walk_loop(start: usize, neighbors: &[Vec<usize>], seen: &mut [bool]) -> Option<Vec<usize>> {
    let mut ring = Vec::new();
    let mut current = start;
    while !seen[current] {
        seen[current] = true;
        let &[a, b] = neighbors[current].as_slice() else {
            return None;
        };
        let next = if ring.last() == Some(&a) { b } else { a };
        ring.push(current);
        current = next;
    }
    (current == start && ring.len() >= 12).then_some(ring)
}

/// Require a shallow, convex opening with a complete turn around the center.
/// The solid side of every incident triangle must lie outside the loop.
/// This excludes outer outlines, caps, slots and branching boundaries.
fn round_opening(
    ring: &[usize],
    vertices: &[Vec3],
    edges: &HashMap<Edge, Option<usize>>,
) -> Option<Vec2> {
    let mut low = vertices[ring[0]];
    let mut high = low;
    for &index in ring {
        low = low.min(vertices[index]);
        high = high.max(vertices[index]);
    }
    let center = ((low + high) * 0.5).truncate();
    let radius = (high.x - low.x) * 0.5;
    if radius <= PHYS_TOUCH || high.z - low.z > 0.25 * radius {
        return None;
    }
    let offset = |index: usize| vertices[index].truncate() - center;
    let mut turn = 0.0;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        let third = edges[&edge(a, b)]?;
        let (u, v) = (offset(a), offset(b));
        let chord = v - u;
        let angle = u.perp_dot(v).atan2(u.dot(v));
        if (u.length() - radius).abs() > 2.0 * PHYS_TOUCH
            || angle.abs() > std::f32::consts::FRAC_PI_6 + 1e-5
            || angle * turn < 0.0
            || chord.perp_dot(-u) * chord.perp_dot(offset(third) - u) >= 0.0
        {
            return None;
        }
        turn += angle;
    }
    ((turn.abs() - std::f32::consts::TAU).abs() < 0.001).then_some(center)
}

pub(super) fn refine_openings(vertices: &mut Vec<Vec3>, indices: &mut Vec<usize>) {
    if vertices.len() < 12 {
        return;
    }
    let ids = position_ids(vertices);
    let edges = boundary_edges(indices, &ids);
    let mut neighbors = vec![Vec::new(); vertices.len()];
    for (&(a, b), other) in &edges {
        if other.is_some() {
            neighbors[a].push(b);
            neighbors[b].push(a);
        }
    }
    let mut seen = vec![false; vertices.len()];
    let mut centers = HashMap::new();
    for start in 0..vertices.len() {
        if seen[start] || neighbors[start].len() != 2 {
            continue;
        }
        let Some(ring) = walk_loop(start, &neighbors, &mut seen) else {
            continue;
        };
        if let Some(center) = round_opening(&ring, vertices, &edges) {
            for i in 0..ring.len() {
                centers.insert(edge(ring[i], ring[(i + 1) % ring.len()]), center);
            }
        }
    }
    if centers.is_empty() {
        return;
    }
    let mut refined = Vec::with_capacity(indices.len());
    for tri in indices.as_chunks::<3>().0 {
        if tri.iter().any(|&i| i >= ids.len()) {
            continue;
        }
        let opening = (0..3).find_map(|i| {
            let (&a, &b) = (ids.get(tri[i])?, ids.get(tri[(i + 1) % 3])?);
            centers.get(&edge(a, b)).map(|&center| (i, center))
        });
        let Some((i, center)) = opening else {
            refined.extend_from_slice(tri);
            continue;
        };
        let (a, b, other) = (tri[i], tri[(i + 1) % 3], tri[(i + 2) % 3]);
        let (start, end) = (vertices[a], vertices[b]);
        let (u, v) = (start.truncate() - center, end.truncate() - center);
        let angle = u.perp_dot(v).atan2(u.dot(v));
        let radius = u.length().max(v.length());
        // Bound the sagitta by a fraction of one physics contact tolerance.
        let mut pieces = 1;
        while pieces < 16
            && radius * (1.0 - (angle / (2 * pieces) as f32).cos()) > PHYS_TOUCH * 0.25
        {
            pieces *= 2;
        }
        if pieces == 1 {
            refined.extend_from_slice(tri);
            continue;
        }
        let mut previous = a;
        for j in 1..pieces {
            let t = j as f32 / pieces as f32;
            let length = u.length() + (v.length() - u.length()) * t;
            let xy = center + Vec2::from_angle(angle * t).rotate(u.normalize()) * length;
            let index = vertices.len();
            vertices.push(xy.extend(start.z + (end.z - start.z) * t));
            refined.extend([previous, index, other]);
            previous = index;
        }
        refined.extend([previous, b, other]);
    }
    *indices = refined;
}

#[cfg(test)]
mod tests {
    use super::super::push_mesh;
    use super::*;
    use vpw_physics::{PhysicsProfile, ball::Ball, collision::Material, engine::Shape};

    fn annulus(radius: f32) -> (Vec<Vec3>, Vec<usize>) {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for i in 0..32 {
            let unit = Vec2::from_angle(i as f32 * std::f32::consts::TAU / 32.0).extend(0.0);
            vertices.extend([unit * radius, unit * 36.0]);
            let (a, b) = (2 * i, (2 * i + 2) % 64);
            indices.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
        (vertices, indices)
    }

    #[test]
    fn modern_thin_face_keeps_its_directed_edges_and_points() {
        let vertices = [Vec3::ZERO, Vec3::X * 10.0, Vec3::Y * 0.01];
        for profile in [PhysicsProfile::V10_8, PhysicsProfile::V10_9] {
            let mut shapes = Vec::new();
            push_mesh(
                &vertices,
                &[1, 0, 2],
                &Material::default(),
                profile,
                &mut shapes,
            );
            assert_eq!(
                shapes
                    .iter()
                    .filter(|s| matches!(s, Shape::Triangle(_)))
                    .count(),
                usize::from(profile == PhysicsProfile::V10_8)
            );
            assert_eq!(
                shapes
                    .iter()
                    .filter(|s| matches!(s, Shape::Point(_)))
                    .count(),
                3
            );
            let edges: Vec<_> = shapes
                .iter()
                .filter_map(|s| {
                    if let Shape::Line3D(line) = s {
                        Some(line.endpoints())
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(edges.len(), 3);
            let start = if profile == PhysicsProfile::V10_9 {
                vertices[1]
            } else {
                vertices[0]
            };
            assert!(
                edges[0].0.distance(start) < 0.001,
                "{profile:?} {:?}",
                edges[0]
            );
        }
    }

    fn blocked(vertices: &[Vec3], indices: &[usize]) -> bool {
        let mut shapes = Vec::new();
        push_mesh(
            vertices,
            indices,
            &Material::default(),
            PhysicsProfile::V10_9,
            &mut shapes,
        );
        let mut ball = Ball::new(Vec3::Z * 30.0, 25.0);
        ball.vel = -Vec3::Z * 60.0;
        ball.physics_profile = PhysicsProfile::V10_9;
        shapes.iter().any(|s| s.hit_test(&ball, 1.0).is_some())
    }

    #[test]
    fn only_inner_chords_are_refined_and_small_openings_still_stop_the_ball() {
        for radius in [25.08, 24.9] {
            let (mut vertices, mut indices) = annulus(radius);
            assert!(blocked(&vertices, &indices));
            refine_openings(&mut vertices, &mut indices);
            assert!(vertices.len() > 64);
            assert!(
                vertices[64..]
                    .iter()
                    .all(|v| (v.length() - radius).abs() < 0.001)
            );
            assert_eq!(blocked(&vertices, &indices), radius < 25.0);
        }
    }

    #[test]
    fn an_open_arc_or_non_round_slot_keeps_its_authored_edges() {
        for slot in [true, false] {
            let (mut vertices, mut indices) = annulus(25.08);
            if slot {
                vertices[0].x -= 1.0;
            } else {
                indices.truncate(indices.len() - 6);
            }
            let original = (vertices.clone(), indices.clone());
            refine_openings(&mut vertices, &mut indices);
            assert_eq!((vertices, indices), original);
        }
    }
}
