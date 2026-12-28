//! HitFlipper::HitTest, HitTestFlipperFace and HitTestFlipperEnd.
//! A moving tip follows an arc. Both the contact normal and the relative
//! velocity must be evaluated at impact, including at a mechanical stop.

use super::Flipper;
use crate::ball::Ball;
use crate::collision::CollisionEvent;
use crate::constants::{
    C_CONTACTVEL, C_INTERATIONS, C_LOWNORMVEL, C_PRECISION, C_TOL_ENDPNTS, PHYS_TOUCH,
};
use crate::shapes::HitCircle;
use vpw_math::Vec2;

struct Sample {
    angle: f32,
    distance: f32,
    offset: Vec2,
    normal: Vec2,
}

/// Modified false position, shared by the two faces and the moving end.
fn impact_time(
    duration: f32,
    ball_radius: f32,
    tip_radius: f32,
    sample: impl Fn(f32) -> Sample,
) -> Option<(f32, Sample)> {
    let first = sample(0.0);
    if first.distance < -(ball_radius + tip_radius) {
        return None;
    }
    if first.distance <= PHYS_TOUCH {
        return Some((0.0, first));
    }
    let mut hit = sample(duration);
    if hit.distance.abs() <= C_PRECISION {
        return Some((duration, hit));
    }
    if hit.distance > 0.0 {
        return None;
    }
    let (mut low, mut high) = (0.0, duration);
    let (mut left, mut right) = (first.distance, hit.distance);
    let mut previous = right;
    let mut time = duration;
    for _ in 2..C_INTERATIONS {
        time = low - left * (high - low) / (right - left);
        if !(0.0..=duration).contains(&time) {
            return None;
        }
        hit = sample(time);
        if hit.distance.abs() <= C_PRECISION {
            return Some((time, hit));
        }
        // Halve the stationary endpoint's weight on consecutive updates
        // to the opposite one. This avoids stalling near a curved surface.
        if hit.distance <= 0.0 {
            high = time;
            right = hit.distance;
            if previous < 0.0 {
                left *= 0.5;
            }
        } else {
            low = time;
            left = hit.distance;
            if previous > 0.0 {
                right *= 0.5;
            }
        }
        previous = hit.distance;
    }
    (hit.distance.abs() <= ball_radius * 0.25).then_some((time, hit))
}

#[derive(Clone, Copy)]
enum Surface {
    Face { left: bool },
    Tip,
}

impl Flipper {
    pub fn hit_test(&self, ball: &Ball, dtime: f32) -> Option<CollisionEvent> {
        if ball.locked {
            return None;
        }
        // Visual Pinball gives the finite faces precedence at the seams.
        self.sweep(ball, dtime, Surface::Face { left: true })
            .or_else(|| self.sweep(ball, dtime, Surface::Face { left: false }))
            .or_else(|| self.sweep(ball, dtime, Surface::Tip))
            .or_else(|| {
                HitCircle {
                    center: self.center,
                    radius: self.base_radius,
                    z_low: self.z_low,
                    z_high: self.z_high,
                    material: self.material,
                }
                .hit_test(ball, dtime)
            })
    }

    fn sweep(&self, ball: &Ball, dtime: f32, surface: Surface) -> Option<CollisionEvent> {
        let (min, max) = self.range();
        let position = ball.pos.truncate();
        let velocity = ball.vel.truncate();
        let (time, hit) = impact_time(dtime, ball.radius, self.end_radius, |time| {
            let angle = (self.angle_cur + self.angle_speed * time).clamp(min, max);
            let (sin, cos) = angle.sin_cos();
            let projected = position + velocity * time;
            match surface {
                Surface::Face { left } => {
                    let x = if left {
                        -self.zero_ang_norm.x
                    } else {
                        self.zero_ang_norm.x
                    };
                    let y = self.zero_ang_norm.y;
                    let normal = Vec2::new(x * cos - y * sin, y * cos + x * sin);
                    let (bx, by) = (self.base_radius * x, self.base_radius * y);
                    let start = self.center + Vec2::new(bx * cos - by * sin, by * cos + bx * sin);
                    let offset = projected - start;
                    Sample {
                        angle,
                        distance: offset.dot(normal) - ball.radius,
                        offset,
                        normal,
                    }
                }
                Surface::Tip => {
                    let tip = self.center + Vec2::new(sin, -cos) * self.flipper_radius;
                    let offset = projected - tip;
                    let distance = offset.length() - (self.end_radius + ball.radius);
                    Sample {
                        angle,
                        distance,
                        offset,
                        normal: Vec2::ZERO,
                    }
                }
            }
        })?;
        let normal = match surface {
            Surface::Face { left } => {
                let tangent = if left {
                    hit.normal.perp()
                } else {
                    -hit.normal.perp()
                };
                let along = hit.offset.dot(tangent);
                let length = self.flipper_radius * self.zero_ang_norm.x;
                if along < -C_TOL_ENDPNTS || along > length + C_TOL_ENDPNTS {
                    return None;
                }
                hit.normal
            }
            Surface::Tip => hit.offset.try_normalize()?,
        };
        let z = ball.pos.z + ball.vel.z * time;
        if z + ball.radius * 0.5 < self.z_low || z - ball.radius * 0.5 > self.z_high {
            return None;
        }
        let arm = position + velocity * time - ball.radius * normal - self.center;
        let omega = if (hit.angle >= max && self.angle_speed > 0.0)
            || (hit.angle <= min && self.angle_speed < 0.0)
        {
            0.0
        } else {
            self.angle_speed
        };
        let speed = (velocity - arm.perp() * omega).dot(normal);
        let contact = speed.abs() <= C_CONTACTVEL && hit.distance <= PHYS_TOUCH;
        match surface {
            Surface::Tip if speed >= 0.0 => return None,
            Surface::Face { .. } if !contact && speed > C_LOWNORMVEL => return None,
            _ => {}
        }
        Some(CollisionEvent {
            hit_time: time,
            hit_normal: normal.extend(0.0),
            hit_distance: hit.distance,
            is_contact: contact,
            hit_flag: false,
            hit_org_normal_velocity: if contact { speed } else { 0.0 },
            hit_vel: arm.perp().normalize_or_zero(),
        })
    }
}
