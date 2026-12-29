//! Keep authored walls, ramps and primitives together inside the display case.
use vpw_math::Vec3;
use vpw_table::geometry::Mesh;

/// VR cabinets can include a second exterior shell and a front lock bar.
/// Keep internal blades and wall meshes, including those spanning both sides.
pub(super) fn outside_cabinet(mesh: &Mesh, origin: Vec3, width: f32, length: f32) -> bool {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = -min;
    for vertex in &mesh.vertices {
        let p = (mesh.transform.transform_point3(vertex.pos.into()) - origin) / width;
        min = min.min(p);
        max = max.max(p);
    }
    let span = max - min;
    let shell = span.x > 1.02 && (span.z > 0.9 || span.y > length + 0.3);
    let lock_bar = min.y >= length - 0.035 && max.y > length + 0.02 && span.x > 0.94;
    shell || lock_bar
}

pub(super) struct PlayfieldFit {
    origin: Vec3,
    width: f32,
    field_length: f32,
    half_width: f32,
    rear: f32,
    front: f32,
}

impl PlayfieldFit {
    pub fn measure<'a>(
        origin: Vec3,
        width: f32,
        length: f32,
        meshes: impl Iterator<Item = &'a Mesh>,
    ) -> Self {
        let mut fit = Self {
            origin,
            width,
            field_length: length,
            half_width: 0.5,
            rear: 0.,
            front: length,
        };
        // Authored side panels often extend beyond the nominal playfield.
        // Measure rendered geometry, independent of the author's object names.
        for mesh in meshes {
            for vertex in &mesh.vertices {
                fit.include(fit.normalize(mesh.transform.transform_point3(vertex.pos.into())));
            }
        }
        fit
    }

    pub fn normalize(&self, world: Vec3) -> Vec3 {
        (world - self.origin) / self.width - Vec3::X * 0.5
    }

    pub fn contains(&self, p: Vec3) -> bool {
        p.x.abs() <= 0.58
            && p.y >= -0.08
            && p.y <= self.field_length + 0.08
            && (-0.15..=0.38).contains(&p.z)
    }

    fn include(&mut self, p: Vec3) {
        if self.contains(p) {
            self.half_width = self.half_width.max(p.x.abs());
            self.rear = self.rear.min(p.y);
            self.front = self.front.max(p.y);
        }
    }

    pub fn length(&self) -> f32 {
        (self.front - self.rear) * self.scale() + 0.02
    }

    fn scale(&self) -> f32 {
        0.495 / self.half_width
    }

    pub fn mount(&self, p: Vec3) -> Vec3 {
        // Anchor the deck, not the tallest prop. The glass has more clearance
        // at the back. Keep the lower playfield at uniform scale and ease
        // the tops of tall walls and toys under the glass in this view.
        let mut mounted = (p - Vec3::Y * self.rear) * self.scale() + Vec3::Y * 0.01;
        let front_fraction = mounted.y / self.length();
        let depth = 0.128 - 0.046 * front_fraction;
        let knee = 0.07;
        if mounted.z > knee {
            let clearance = depth + 0.04 - knee;
            mounted.z = knee + clearance * (1. - (-(mounted.z - knee) / clearance).exp());
        }
        mounted.z -= depth;
        mounted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tall_walls_stay_under_the_rails_without_sinking_the_deck() {
        let mut fit = PlayfieldFit::measure(Vec3::ZERO, 1., 2., std::iter::empty());
        let wall = Vec3::new(-0.54, -0.04, 0.314);
        fit.include(wall);
        fit.include(Vec3::new(0.52, 2.04, 0.16));
        fit.include(Vec3::new(4., 3., 2.));
        let edge = fit.mount(wall);
        assert!(edge.x > -0.5 && edge.y > 0. && edge.z < 0.05);
        assert!((-0.13..-0.12).contains(&fit.mount(Vec3::ZERO).z));
        assert!((-0.09..-0.08).contains(&fit.mount(Vec3::new(0., 2., 0.)).z));
        assert!(fit.mount(Vec3::new(0.52, 2.04, 0.)).y < fit.length());
        let origin = fit.mount(Vec3::ZERO);
        assert!(
            (fit.mount(Vec3::X * 0.05).x - (fit.mount(Vec3::Z * 0.05).z - origin.z)).abs() < 0.0001
        );
    }

    #[test]
    fn short_blades_and_high_ramps_keep_the_same_playfield_height() {
        let mut fit = PlayfieldFit::measure(Vec3::ZERO, 1., 2., std::iter::empty());
        let field = Vec3::new(0., 1., 0.);
        fit.include(Vec3::new(-0.50, 0., 0.10));
        let shallow = fit.mount(field);
        assert!(shallow.z < -0.09);
        fit.include(Vec3::new(0., 0.1, 0.37));
        assert_eq!(fit.mount(field), shallow);
        assert!(fit.mount(field + Vec3::Z * 0.37).z < 0.04);
    }
}
