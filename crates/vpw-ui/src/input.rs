use vpw_math::{Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub origin: Vec2,
    pub size: Vec2,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            origin: Vec2::new(x, y),
            size: Vec2::new(width, height),
        }
    }
    pub fn contains(self, point: Vec2) -> bool {
        point.cmpge(self.origin).all() && point.cmplt(self.origin + self.size).all()
    }
    pub fn expand(self, margin: f32) -> Self {
        Self {
            origin: self.origin - margin,
            size: self.size + 2.0 * margin,
        }
    }
}

/// A planar UI texture centered at local (0,0,0), +Y up, +Z facing the user.
/// Hosts transform the controller ray into panel space before calling this.
pub struct Panel {
    pub extent_m: Vec2,
    pub logical_size: Vec2,
}

impl Panel {
    pub fn project_ray(&self, origin: Vec3, direction: Vec3) -> Option<Vec2> {
        if !self.extent_m.is_finite()
            || self.extent_m.min_element() <= 0.0
            || !self.logical_size.is_finite()
            || self.logical_size.min_element() <= 0.0
            || !direction.is_finite()
            || direction.z >= -1e-6
            || origin.z < 0.0
        {
            return None;
        }
        let hit = origin - direction * (origin.z / direction.z);
        let uv = Vec2::new(hit.x, -hit.y) / self.extent_m + 0.5;
        (uv.cmpge(Vec2::ZERO).all() && uv.cmplt(Vec2::ONE).all()).then_some(uv * self.logical_size)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Control<A> {
    pub action: A,
    pub label: &'static str,
    pub bounds: Rect,
    pub checked: Option<bool>,
}

#[derive(Clone, Copy, Debug)]
pub enum Input<A> {
    Next,
    Previous,
    Activate,
    Focus(A),
    Move(u32, Vec2),
    Down(u32, Vec2),
    Up(u32, Vec2),
    Cancel(u32),
}

/// A single focus ring shared by the keyboard, gamepad and pointing devices.
/// Capture belongs to the pointer that pressed a control, including in VR.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interaction<A> {
    pub focus: A,
    capture: Option<(u32, A)>,
    inside: bool,
}

impl<A: Copy + Eq> Interaction<A> {
    pub fn new(focus: A) -> Self {
        Self {
            focus,
            capture: None,
            inside: false,
        }
    }
    pub fn pressed(&self, action: A) -> bool {
        self.inside && self.capture.is_some_and(|(_, a)| a == action)
    }

    pub fn handle(&mut self, controls: &[Control<A>], event: Input<A>) -> Option<A> {
        let target = |point| {
            controls
                .iter()
                .find(|c| c.bounds.contains(point))
                .map(|c| c.action)
        };
        match event {
            Input::Move(id, point) => match self.capture {
                Some((owner, action)) if owner == id => self.inside = target(point) == Some(action),
                None => {
                    if let Some(a) = target(point) {
                        self.focus = a;
                    }
                }
                _ => {}
            },
            Input::Down(id, point) if self.capture.is_none() => {
                let a = target(point)?;
                self.focus = a;
                self.capture = Some((id, a));
                self.inside = true;
            }
            Input::Up(id, point) => {
                let (owner, action) = self.capture?;
                if owner == id {
                    self.capture = None;
                    self.inside = false;
                    return (target(point) == Some(action)).then_some(action);
                }
            }
            Input::Cancel(id) if self.capture.is_some_and(|(owner, _)| owner == id) => {
                self.capture = None;
                self.inside = false;
            }
            _ if self.capture.is_some() => {}
            Input::Next | Input::Previous if !controls.is_empty() => {
                let index = controls
                    .iter()
                    .position(|c| c.action == self.focus)
                    .unwrap_or(0);
                let shift = if matches!(event, Input::Next) {
                    1
                } else {
                    controls.len() - 1
                };
                self.focus = controls[(index + shift) % controls.len()].action;
            }
            Input::Focus(a) if controls.iter().any(|c| c.action == a) => self.focus = a,
            Input::Activate => {
                return controls
                    .iter()
                    .find(|c| c.action == self.focus)
                    .map(|c| c.action);
            }
            _ => {}
        }
        None
    }
}
