//! VPX 10.9 gate stops, crossing switches and spinner motion.
use super::swing::Plate;
use super::{Ball, CollisionEvent, Gate, LineSeg, Material, Spinner};
use crate::{Aabb, PhysicsProfile, constants::C_LOWNORMVEL, engine::Event};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug)]
pub enum GateStyle {
    Wire,
    Rectangle,
    Plate,
    LongPlate,
}

impl GateStyle {
    pub fn dimensions(self) -> (f32, f32, f32) {
        // Half span, hanging depth and half thickness as fractions of length.
        match self {
            Self::Wire => (0.240, 0.352, 0.006),
            Self::Rectangle => (0.216, 0.341, 0.005),
            Self::Plate => (0.236, 0.350, 0.005),
            Self::LongPlate => (0.161, 0.490, 0.005),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct GateMotion {
    plate: Plate,
    axis_half_span: f32,
    sides: Vec<Option<(u32, bool)>>,
    at_limit: bool,
}

impl Gate {
    pub fn configure_leaf(&mut self, style: GateStyle, depth: Option<f32>, material: Material) {
        self.leaf_depth = depth;
        let axis = self.axis;
        let (width, reference, thickness) = style.dimensions();
        let depth = depth
            .filter(|d| d.is_finite() && *d >= 0.0)
            .unwrap_or(reference * axis.length);
        let plate = Plate::new(axis, width, depth, thickness, false);
        let center = plate.center - plate.normal * (depth * self.limit_min.sin());
        let tip = plate.tangent * plate.half_span;
        self.seg = LineSeg::new(
            center + tip,
            center - tip,
            plate.pivot_z - depth * self.limit_min.cos() - plate.thickness,
            plate.pivot_z + plate.thickness,
            material,
        )
        .with_ball_tolerance();
        self.motion = Some(Box::new(GateMotion {
            plate,
            axis_half_span: axis.length * 0.5,
            sides: Vec::new(),
            at_limit: false,
        }));
    }

    pub(crate) fn set_profile(&mut self, profile: PhysicsProfile) {
        if profile == PhysicsProfile::V10_9 {
            if self.motion.is_none() {
                self.configure_leaf(GateStyle::Wire, None, self.seg.material);
            }
        } else if self.motion.take().is_some() {
            self.seg = super::pivot_segment(&self.axis);
        }
    }

    pub(crate) fn bounds(&self) -> Aabb {
        self.motion
            .as_ref()
            .map_or_else(|| self.seg.bbox(), |m| m.plate.bounds())
    }

    fn sign(&self) -> f32 {
        if self.two_way { 1.0 } else { -1.0 }
    }
    fn clamp_applied(&self, angle: f32) -> f32 {
        if self.two_way {
            let angle = angle.clamp(-self.angle_max, self.angle_max);
            if angle.abs() < self.angle_min {
                if angle >= 0.0 {
                    self.angle_min
                } else {
                    -self.angle_min
                }
            } else {
                angle
            }
        } else {
            angle.clamp(-self.angle_max, -self.angle_min)
        }
    }
    fn can_move(&self, current: f32, direction: f32) -> bool {
        let sign = direction.signum();
        (self.clamp_applied(current + sign * 0.001) - current) * sign > 0.0
    }
    fn sweep(&self, plate: &Plate) -> (f32, f32) {
        plate.sweep(
            -self.angle_max,
            if self.two_way {
                self.angle_max
            } else {
                -self.angle_min
            },
        )
    }

    pub(super) fn test_stops(
        &self,
        motion: &GateMotion,
        ball: &Ball,
        dt: f32,
    ) -> Option<CollisionEvent> {
        if ball.locked {
            return None;
        }
        let blocker = if !self.two_way && !self.open && self.angle <= self.angle_min + 0.0001 {
            self.seg.hit_test(ball, dt)
        } else {
            None
        };
        let leaf = self.test_leaf(&motion.plate, ball, dt);
        match (blocker, leaf) {
            (Some(stop), Some(contact)) if contact.hit_time < stop.hit_time => Some(contact),
            (stop, contact) => stop.or(contact),
        }
    }

    fn test_leaf(&self, plate: &Plate, ball: &Ball, dt: f32) -> Option<CollisionEvent> {
        let current = self.sign() * self.angle;
        let p = plate.local(ball);
        if let Some((contact, _)) = plate.contact(p, ball.radius, current, self.sweep(plate)) {
            let limit = self.clamp_applied(contact.angle);
            if contact.blocked || limit == contact.angle || (!self.two_way && contact.angle > limit)
            {
                return None;
            }
            let (normal, penetration) = plate.overlap(p, ball.radius, limit);
            return (penetration >= 0.0 && ball.vel.dot(normal) <= C_LOWNORMVEL).then_some(
                CollisionEvent {
                    hit_normal: normal,
                    hit_distance: -penetration,
                    hit_time: 0.0,
                    ..Default::default()
                },
            );
        }
        let (time, at) = plate.first_contact(p, ball, current, dt)?;
        let contact = plate.solve(at, ball.radius, current)?;
        let lever = plate.lever(at, current, contact.normal);
        if contact.blocked
            || lever.abs() < 0.001
            || self.can_move(current, -lever)
            || (!self.two_way && lever < 0.0)
        {
            return None;
        }
        Some(CollisionEvent {
            hit_time: time,
            hit_normal: contact.normal,
            ..Default::default()
        })
    }

    pub(crate) fn advance(
        &mut self,
        dt: f32,
        balls: &mut [Ball],
        shape: usize,
        report: bool,
        events: &mut Vec<Event>,
    ) {
        if self.motion.is_none() {
            self.update_displacements(dt);
            return;
        }
        if self.enabled && !self.forced_move && dt > 0.0 {
            self.track_crossings(balls, shape, report, events);
            self.follow_balls(balls);
        } else {
            self.motion.as_mut().unwrap().sides.clear();
        }
        let angle = if self.two_way {
            self.angle.abs()
        } else if self.hit_direction {
            -self.angle
        } else {
            self.angle
        };
        let motion = self.motion.as_mut().unwrap();
        let end = angle > self.angle_max;
        if (end && !motion.at_limit) || (!self.two_way && angle < self.angle_min) {
            events.push(Event::Limit {
                shape,
                end,
                speed: self.angle_speed.abs().to_degrees(),
            });
        }
        if end {
            motion.at_limit = true;
        }
        if self.angle.abs() < self.angle_max {
            motion.at_limit = false;
        }
        self.update_displacements(dt);
    }

    fn track_crossings(
        &mut self,
        balls: &mut [Ball],
        shape: usize,
        report: bool,
        events: &mut Vec<Event>,
    ) {
        let motion = self.motion.as_mut().unwrap();
        let plate = &motion.plate;
        motion.sides.resize(balls.len(), None);
        for (index, ball) in balls.iter_mut().enumerate() {
            let p = plate.local(ball);
            let previous = motion.sides[index].take();
            if ball.locked
                || p.x.abs() > motion.axis_half_span + ball.radius
                || p.z + ball.radius < -plate.depth
                || p.z > ball.radius
            {
                continue;
            }
            let positive = p.y > 0.0;
            motion.sides[index] = Some((ball.id, positive));
            if report
                && previous == Some((ball.id, !positive))
                && (self.two_way || !positive)
                && ball.fires_event()
            {
                events.push(Event::Hit {
                    shape,
                    ball: index,
                    speed: ball.vel.truncate().dot(plate.normal).abs(),
                });
            }
        }
    }

    pub(crate) fn forget_ball(&mut self, index: usize) {
        if let Some(motion) = &mut self.motion
            && index < motion.sides.len()
        {
            motion.sides.remove(index);
        }
    }

    fn follow_balls(&mut self, balls: &[Ball]) {
        if !self.two_way && self.hit_direction {
            return;
        }
        let plate = &self.motion.as_ref().unwrap().plate;
        let sign = self.sign();
        let sweep = self.sweep(plate);
        for ball in balls.iter().filter(|b| !b.locked) {
            let current = sign * self.angle;
            let p = plate.local(ball);
            let Some((contact, overlap)) = plate.contact(p, ball.radius, current, sweep) else {
                continue;
            };
            let lever = plate.lever(p, current, contact.normal);
            if lever.abs() < 0.001 {
                continue;
            }
            if let Some(speed) =
                plate.pushed_speed(ball, contact.normal, lever, sign * self.angle_speed)
            {
                self.angle_speed = if self.can_move(current, speed) {
                    sign * speed
                } else {
                    0.0
                };
            }
            if overlap && !contact.blocked {
                let delta = self.clamp_applied(contact.angle) - current;
                if delta * lever < 0.0 {
                    self.angle += sign * delta;
                }
            }
        }
    }
}

impl Spinner {
    /// Changes to a limited vane stay inside the file's original travel.
    pub fn set_limit(&mut self, upper: bool, angle: f32) {
        let min = self.axis.angle_min.min(self.axis.angle_max);
        let max = self.axis.angle_min.max(self.axis.angle_max);
        if min == max {
            return;
        }
        let angle = angle.clamp(min, max);
        if (upper && self.angle_min < angle) || (!upper && self.angle_max <= angle) {
            self.angle_max = angle;
        } else {
            self.angle_min = angle;
        }
    }
    pub fn set_profile(&mut self, profile: PhysicsProfile) {
        let axis = self.axis;
        if profile != PhysicsProfile::V10_9 {
            self.plate = None;
            self.seg = super::pivot_segment(&axis);
            return;
        }
        let plate = Plate::new(axis, 0.3625, 0.2813 * axis.length, 0.0275, true);
        let tip = plate.tangent * (axis.length * 0.5);
        let reach = (0.2813 + 0.0275) * axis.length;
        self.seg = LineSeg::new(
            axis.center - tip,
            axis.center + tip,
            plate.pivot_z - reach,
            plate.pivot_z + reach,
            self.seg.material,
        )
        .with_ball_tolerance();
        self.plate = Some(plate);
    }

    pub(crate) fn advance(
        &mut self,
        dt: f32,
        balls: &[Ball],
        shape: usize,
        events: &mut Vec<Event>,
    ) {
        let Some(plate) = &self.plate else {
            self.update_displacements(dt);
            return;
        };
        if dt > 0.0 && self.enabled {
            for ball in balls.iter().filter(|b| !b.locked) {
                let p = plate.local(ball);
                let current = -self.angle;
                let Some((contact, overlap)) =
                    plate.contact(p, ball.radius, current, (-plate.depth, plate.depth))
                else {
                    continue;
                };
                let lever = plate.lever(p, current, contact.normal);
                if lever.abs() < 0.001 {
                    continue;
                }
                if let Some(speed) =
                    plate.pushed_speed(ball, contact.normal, lever, -self.angle_speed)
                {
                    self.angle_speed = -speed;
                }
                if overlap && !contact.blocked {
                    let delta = contact.angle - current;
                    let delta = delta - TAU * (delta / TAU + 0.5).floor();
                    if delta * lever < 0.0 {
                        self.angle -= delta;
                    }
                }
            }
        }
        let next = self.angle + self.angle_speed * dt;
        if self.angle_min != self.angle_max {
            if next > self.angle_max || next < self.angle_min {
                events.push(Event::Limit {
                    shape,
                    end: next > self.angle_max,
                    speed: self.angle_speed.abs().to_degrees(),
                });
            }
        } else {
            // A switch closes when the vane passes the inverted position.
            let forward = self.angle_speed > 0.0;
            let target = match (forward, self.angle < PI) {
                (true, false) => 3.0 * PI,
                (false, true) => -PI,
                _ => PI,
            };
            if (forward && next > target) || (!forward && next < target) {
                events.push(Event::Spin { shape });
            }
        }
        self.update_displacements(dt);
    }
}
