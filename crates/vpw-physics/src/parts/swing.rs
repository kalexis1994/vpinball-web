//! Finite swinging plates in the frame of their axle (VPX SwingLamina).
//! Local x is along the axle, y is across it and z is relative to the pivot.
use super::PivotAxis;
use crate::{Aabb, ball::Ball};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use vpw_math::{Vec2, Vec3};

const CONTACT_SLACK: f32 = 2.0;

#[derive(Clone, Debug)]
pub(super) struct Plate {
    pub center: Vec2,
    pub tangent: Vec2,
    pub normal: Vec2,
    pub pivot_z: f32,
    pub half_span: f32,
    pub depth: f32,
    pub thickness: f32,
    bottom: f32,
}

pub(super) struct Contact {
    pub angle: f32,
    pub blocked: bool,
    pub normal: Vec3,
}

fn wrap(angle: f32) -> f32 {
    angle - TAU * (angle / TAU).round_ties_even()
}

impl Plate {
    pub fn new(
        axis: PivotAxis,
        half_span: f32,
        depth: f32,
        half_thickness: f32,
        spinner: bool,
    ) -> Self {
        let (sin, cos) = axis.rotation_deg.to_radians().sin_cos();
        Self {
            center: axis.center,
            tangent: Vec2::new(cos, sin),
            normal: Vec2::new(-sin, cos),
            pivot_z: axis.z_low + axis.height,
            half_span: half_span * axis.length,
            depth,
            thickness: half_thickness * axis.length,
            bottom: if spinner { -depth } else { 0.0 },
        }
    }

    pub fn bounds(&self) -> Aabb {
        let margin = self.thickness + CONTACT_SLACK;
        let extent = self.tangent.abs() * (self.half_span + margin)
            + self.normal.abs() * (self.depth + margin);
        let center = self.center.extend(self.pivot_z);
        let extent = extent.extend(self.depth + margin);
        Aabb {
            min: center - extent,
            max: center + extent,
        }
    }

    fn project(&self, v: Vec3) -> Vec3 {
        Vec3::new(
            v.truncate().dot(self.tangent),
            v.truncate().dot(self.normal),
            v.z,
        )
    }

    pub fn local(&self, ball: &Ball) -> Vec3 {
        self.project(ball.pos - self.center.extend(self.pivot_z))
    }

    fn radius(&self, p: Vec3, radius: f32) -> Option<f32> {
        let overhang = (p.x.abs() - self.half_span).max(0.0);
        let squared = (radius + self.thickness).powi(2) - overhang * overhang;
        (squared > 0.0).then(|| squared.sqrt())
    }

    fn separation(&self, p: Vec3, sin: f32, cos: f32) -> (Vec3, f32) {
        let along = p.y * sin - p.z * cos;
        let delta = p.y * cos + p.z * sin;
        let beyond = along - along.clamp(self.bottom, self.depth);
        let side = delta * cos + beyond * sin;
        let height = delta * sin - beyond * cos;
        let axial = p.x - p.x.clamp(-self.half_span, self.half_span);
        let distance = (side * side + height * height + axial * axial).sqrt();
        if distance < 1e-6 {
            return (self.normal.extend(0.0), distance);
        }
        let inverse = distance.recip();
        let normal = self.normal * (side * inverse) + self.tangent * (axial * inverse);
        (normal.extend(height * inverse), distance)
    }

    pub fn overlap(&self, p: Vec3, radius: f32, angle: f32) -> (Vec3, f32) {
        let (sin, cos) = angle.sin_cos();
        let (normal, distance) = self.separation(p, sin, cos);
        (normal, radius + self.thickness - distance)
    }

    pub fn contact(
        &self,
        p: Vec3,
        radius: f32,
        angle: f32,
        sweep: (f32, f32),
    ) -> Option<(Contact, bool)> {
        let margin = radius + self.thickness + CONTACT_SLACK;
        if p.x.abs() > self.half_span + margin
            || p.z.abs() > self.depth + margin
            || p.y < sweep.0 - margin
            || p.y > sweep.1 + margin
        {
            return None;
        }
        let penetration = self.overlap(p, radius, angle).1;
        if penetration < -CONTACT_SLACK {
            return None;
        }
        Some((self.solve(p, radius, angle)?, penetration >= 0.0))
    }

    pub fn sweep(&self, min: f32, max: f32) -> (f32, f32) {
        let a = self.depth * min.sin();
        let b = self.depth * max.sin();
        let contains = |angle| max - min >= TAU || (min <= angle && angle <= max);
        (
            if contains(-FRAC_PI_2) {
                -self.depth
            } else {
                a.min(b)
            },
            if contains(FRAC_PI_2) {
                self.depth
            } else {
                a.max(b)
            },
        )
    }

    /// Rank tangencies by accessibility, penetration and angular travel, in that order.
    pub fn solve(&self, p: Vec3, radius: f32, current: f32) -> Option<Contact> {
        let effective = self.radius(p, radius)?;
        let distance_squared = p.y * p.y + p.z * p.z;
        let distance = distance_squared.sqrt();
        if distance < 1e-6 {
            return None;
        }
        let bearing = p.z.atan2(p.y);
        let inverse = distance.recip();
        let tip = self.depth * current.sin();
        let mut best = None;
        let mut rank = (3, f32::MAX);
        let mut consider = |offset: f32, cos: f32, sin: f32, penetrates: bool| {
            let angle = wrap(bearing + offset);
            let next_sin = (p.z * cos + p.y * sin) * inverse;
            let travel = angle - current;
            let next_tip = self.depth * next_sin;
            let crosses_tip = self.bottom == 0.0 && (next_tip - tip) * (p.y - next_tip) > 0.0;
            let crosses_ball = |end: f32| {
                if end == 0.0 || distance > end.abs() + (radius + self.thickness) {
                    return false;
                }
                let relative = (bearing + FRAC_PI_2.copysign(end) - current).rem_euclid(TAU);
                (travel > 0.0 && relative < travel) || (travel < 0.0 && relative > TAU + travel)
            };
            let blocked = travel != 0.0
                && (crosses_tip || crosses_ball(self.bottom) || crosses_ball(self.depth));
            let candidate = (
                if blocked { 2 } else { i32::from(penetrates) },
                wrap(travel).abs(),
            );
            if candidate < rank {
                rank = candidate;
                best = Some((angle, blocked, next_sin, (p.y * cos - p.z * sin) * inverse));
            }
        };

        if distance >= effective {
            let cos = effective * inverse;
            let offset = cos.clamp(-1.0, 1.0).acos();
            let along = ((distance - effective) * (distance + effective)).sqrt();
            for (angle, cosine) in [(offset, cos), (PI - offset, -cos)] {
                for sign in [1.0, -1.0] {
                    if (self.bottom..=self.depth).contains(&(sign * along)) {
                        consider(sign * angle, cosine, sign * along * inverse, false);
                    }
                }
            }
        }
        for end in [self.bottom, self.depth] {
            if end == 0.0 {
                continue;
            }
            let along = (distance_squared + end * end - effective * effective) / (2.0 * end);
            if along.abs() > distance {
                continue;
            }
            let sin = along * inverse;
            let offset = sin.clamp(-1.0, 1.0).asin();
            let delta = ((distance - along.abs()) * (distance + along.abs()))
                .max(0.0)
                .sqrt();
            let beyond = along - along.clamp(self.bottom, self.depth);
            let penetrates = delta * delta + beyond * beyond < (effective - 0.25).powi(2);
            consider(offset, delta * inverse, sin, penetrates);
            consider(PI - offset, -delta * inverse, sin, penetrates);
        }
        let (angle, blocked, sin, cos) = best?;
        let (normal, length) = self.separation(p, sin, cos);
        (length >= 1e-6).then_some(Contact {
            angle,
            blocked,
            normal,
        })
    }

    /// Sweep against both flat sides and each free rim at the current orientation.
    pub fn first_contact(&self, p: Vec3, ball: &Ball, angle: f32, dt: f32) -> Option<(f32, Vec3)> {
        let radius = self.radius(p, ball.radius)?;
        let v = self.project(ball.vel);
        let (sin, cos) = angle.sin_cos();
        let mut first = f32::INFINITY;
        let speed_squared = v.y * v.y + v.z * v.z;
        if speed_squared > 1e-9 {
            for end in [self.bottom, self.depth] {
                if end == 0.0 {
                    continue;
                }
                let y = p.y - end * sin;
                let z = p.z + end * cos;
                let b = y * v.y + z * v.z;
                let discriminant = b * b - speed_squared * (y * y + z * z - radius * radius);
                if discriminant >= 0.0 {
                    let time = (-b - discriminant.sqrt()) / speed_squared;
                    if time >= 0.0 {
                        first = first.min(time);
                    }
                }
            }
        }
        let speed = v.y * cos + v.z * sin;
        if speed.abs() > 1e-9 {
            let delta = p.y * cos + p.z * sin;
            for side in [radius, -radius] {
                let time = (side - delta) / speed;
                if time >= 0.0 && time < first {
                    let at = p + v * time;
                    if (self.bottom..=self.depth).contains(&(at.y * sin - at.z * cos)) {
                        first = time;
                    }
                }
            }
        }
        (first <= dt).then(|| (first, p + v * first))
    }

    pub fn lever(&self, p: Vec3, angle: f32, normal: Vec3) -> f32 {
        let (sin, cos) = angle.sin_cos();
        let along = (p.y * sin - p.z * cos).clamp(self.bottom, self.depth);
        along * (cos * normal.truncate().dot(self.normal) + sin * normal.z)
    }

    pub fn pushed_speed(&self, ball: &Ball, normal: Vec3, lever: f32, speed: f32) -> Option<f32> {
        let ball_speed = ball.vel.dot(normal);
        // Limit the angular impulse of a glancing touch near the axle.
        (speed * lever > ball_speed)
            .then(|| ball_speed / lever.abs().max(self.depth * 0.25).copysign(lever))
    }
}
