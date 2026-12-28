//! VPX collision mesh reduction, based on Stan Melax's progressive mesh
//! algorithm in Visual Pinball's third-party/include/progmesh.cpp.
//! The render mesh stays intact. Only adjacent vertices may be collapsed.
use std::cmp::Ordering;
use std::collections::BTreeSet;
use vpw_math::Vec3;

const MIN_VERTICES: usize = 420;

#[derive(Default)]
struct Vertex {
    faces: Vec<usize>,
    neighbors: Vec<usize>,
    slot: usize,
    cost: f32,
    target: Option<usize>,
}

struct Face {
    corners: [usize; 3],
    normal: Vec3,
}

impl Face {
    fn update_normal(&mut self, positions: &[Vec3]) {
        let [a, b, c] = self.corners.map(|i| positions[i]);
        let normal = (b - a).cross(c - b);
        let length = normal.length();
        self.normal = if length > f32::MIN_POSITIVE {
            normal / length
        } else {
            normal
        };
    }
}

// VPX selects the first minimum in a vector using swap removal. Keep that
// tie order while avoiding a scan of the complete mesh per collapse.
#[derive(Clone, Copy)]
struct Candidate(f32, usize);
impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0).then(self.1.cmp(&other.1))
    }
}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Candidate {}

struct Mesh<'a> {
    positions: &'a [Vec3],
    vertices: Vec<Vertex>,
    faces: Vec<Face>,
    active: Vec<usize>,
    queue: BTreeSet<Candidate>,
}

fn remove(list: &mut Vec<usize>, value: usize) {
    if let Some(index) = list.iter().position(|&i| i == value) {
        list.swap_remove(index);
    }
}

impl<'a> Mesh<'a> {
    fn new(positions: &'a [Vec3], indices: &[usize]) -> Self {
        let mut mesh = Self {
            positions,
            vertices: (0..positions.len())
                .map(|slot| Vertex {
                    slot,
                    ..Default::default()
                })
                .collect(),
            faces: Vec::with_capacity(indices.len() / 3),
            active: (0..positions.len()).collect(),
            queue: BTreeSet::new(),
        };
        for &[a, b, c] in indices.as_chunks::<3>().0 {
            if a == b || b == c || a == c || a.max(b).max(c) >= positions.len() {
                continue;
            }
            let corners = [a, b, c];
            for i in corners {
                mesh.vertices[i].faces.push(mesh.faces.len());
            }
            mesh.connect(corners);
            let mut face = Face {
                corners,
                normal: Vec3::ZERO,
            };
            face.update_normal(positions);
            mesh.faces.push(face);
        }
        for i in 0..positions.len() {
            mesh.reprice(i);
        }
        mesh
    }

    fn connect(&mut self, corners: [usize; 3]) {
        for a in corners {
            let neighbors = &mut self.vertices[a].neighbors;
            for b in corners {
                if a != b && !neighbors.contains(&b) {
                    neighbors.push(b);
                }
            }
        }
    }

    fn disconnect_if_unused(&mut self, a: usize, b: usize) {
        if !self.vertices[a]
            .faces
            .iter()
            .any(|&index| self.faces[index].corners.contains(&b))
        {
            remove(&mut self.vertices[a].neighbors, b);
            remove(&mut self.vertices[b].neighbors, a);
        }
    }

    fn remove_face(&mut self, index: usize) {
        let corners = self.faces[index].corners;
        for vertex in corners {
            remove(&mut self.vertices[vertex].faces, index);
        }
        for [a, b] in [
            [corners[0], corners[1]],
            [corners[1], corners[2]],
            [corners[2], corners[0]],
        ] {
            self.disconnect_if_unused(a, b);
        }
    }

    fn reprice(&mut self, index: usize) {
        let vertex = &self.vertices[index];
        self.queue.remove(&Candidate(vertex.cost, vertex.slot));
        let mut cost = f32::INFINITY;
        let mut target = None;
        for &neighbor in &vertex.neighbors {
            // A long edge on a flat surface is cheaper than a sharp crease.
            let sides: Vec<_> = vertex
                .faces
                .iter()
                .copied()
                .filter(|&side| self.faces[side].corners.contains(&neighbor))
                .collect();
            let mut curvature = 0.0f32;
            for &face in &vertex.faces {
                let mut least = 1.0f32;
                for &side in &sides {
                    let dot = self.faces[face].normal.dot(self.faces[side].normal);
                    least = least.min((1.0 - dot) * 0.5);
                }
                curvature = curvature.max(least);
            }
            let price = self.positions[index].distance(self.positions[neighbor]) * curvature;
            if price < cost {
                cost = price;
                target = Some(neighbor);
            }
        }
        let vertex = &mut self.vertices[index];
        vertex.cost = if target.is_none() { -0.01 } else { cost };
        vertex.target = target;
        self.queue.insert(Candidate(vertex.cost, vertex.slot));
    }

    fn collapse(&mut self) -> (usize, Option<usize>) {
        let Candidate(_, slot) = self.queue.pop_first().unwrap();
        let source = self.active.swap_remove(slot);
        if slot < self.active.len() {
            let moved = &mut self.vertices[self.active[slot]];
            self.queue.remove(&Candidate(moved.cost, moved.slot));
            moved.slot = slot;
            self.queue.insert(Candidate(moved.cost, slot));
        }
        let Some(target) = self.vertices[source].target else {
            return (source, None);
        };
        let affected = self.vertices[source].neighbors.clone();
        for i in (0..self.vertices[source].faces.len()).rev() {
            let face = self.vertices[source].faces[i];
            if self.faces[face].corners.contains(&target) {
                self.remove_face(face);
            }
        }
        while let Some(index) = self.vertices[source].faces.pop() {
            let face = &mut self.faces[index];
            for corner in &mut face.corners {
                if *corner == source {
                    *corner = target;
                }
            }
            face.update_normal(self.positions);
            let corners = face.corners;
            self.vertices[target].faces.push(index);
            for vertex in corners {
                self.disconnect_if_unused(source, vertex);
            }
            self.connect(corners);
        }
        for vertex in affected {
            self.reprice(vertex);
        }
        (source, Some(target))
    }
}

pub(super) fn reduce(positions: &mut [Vec3], indices: &mut Vec<usize>, factor: Option<f32>) {
    let Some(factor) = factor.filter(|f| f.is_finite() && *f > 0.0) else {
        return;
    };
    let exponent = ((1.0 - factor).clamp(0.0, 1.0) * 0.25 + 0.75) as f64;
    let count = positions.len();
    let budget = ((count as f64).powf(exponent) as usize).max(MIN_VERTICES);
    if budget >= count || positions.iter().any(|p| !p.is_finite()) {
        return;
    }
    let mut mesh = Mesh::new(positions, indices);
    if mesh.faces.is_empty() {
        return;
    }
    let mut rank = vec![0; count];
    let mut targets = vec![None; count];
    for order in (0..count).rev() {
        let (source, target) = mesh.collapse();
        rank[source] = order;
        targets[order] = target;
    }
    drop(mesh);
    // The original keeps every point collider in permutation order, even
    // though only the first budget vertices can appear in a triangle.
    let mut remap = Vec::with_capacity(count);
    for (i, target) in targets.into_iter().enumerate() {
        let mapped = if i < budget {
            i
        } else {
            target.map_or(0, |id| remap[rank[id]])
        };
        remap.push(mapped);
    }
    let original_positions = positions.to_vec();
    for (i, position) in original_positions.into_iter().enumerate() {
        positions[rank[i]] = position;
    }
    let mut write = 0;
    for read in (0..indices.len() / 3).map(|i| 3 * i) {
        let [a, b, c] = [indices[read], indices[read + 1], indices[read + 2]];
        if a.max(b).max(c) >= count {
            continue;
        }
        let [a, b, c] = [a, b, c].map(|i| remap[rank[i]]);
        if a != b && b != c && a != c {
            indices[write..write + 3].copy_from_slice(&[a, b, c]);
            write += 3;
        }
    }
    indices.truncate(write);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_budget_limits_faces_but_keeps_every_point() {
        let mut positions = Vec::new();
        let mut indices = Vec::new();
        for row in 0..22 {
            for col in 0..22 {
                let i = positions.len();
                positions.push(Vec3::new(col as f32, row as f32, 0.0));
                if row > 0 && col > 0 {
                    indices.extend([i - 23, i - 22, i, i - 23, i, i - 1]);
                }
            }
        }
        let original = (positions.clone(), indices.clone());
        reduce(&mut positions, &mut indices, Some(0.0));
        assert_eq!((&positions, &indices), (&original.0, &original.1));
        reduce(&mut positions, &mut indices, Some(1.0));
        assert!(indices.len() < original.1.len() && !indices.is_empty());
        assert!(indices.iter().all(|&id| id < MIN_VERTICES));
        assert!(
            indices
                .as_chunks::<3>()
                .0
                .iter()
                .all(|[a, b, c]| a != b && a != c && b != c)
        );
        let (mut copy, mut faces) = original;
        reduce(&mut copy, &mut faces, Some(1.0));
        assert_eq!((&positions, &indices), (&copy, &faces));
        positions.sort_by_key(|v| (v.y as usize, v.x as usize));
        assert_eq!(positions.len(), 484);
        for (i, v) in positions.iter().enumerate() {
            assert_eq!(i, v.y as usize * 22 + v.x as usize);
        }
    }
}
