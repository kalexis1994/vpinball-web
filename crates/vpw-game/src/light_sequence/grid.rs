//! Sparse equivalent of VP's 20-unit sequencer grid. Last part in a cell wins.
use crate::items::Item;
use std::{collections::HashMap, rc::Rc};
use vpin::vpx::{VPX, gameitem::GameItemEnum as Part};

pub(super) struct Grid {
    members: Vec<Rc<Item>>,
    cells: HashMap<(i32, i32), usize>,
    width: i32,
    height: i32,
    cx: i32,
    cy: i32,
    radius: u32,
    random: u32,
}

impl Grid {
    pub fn new(vpx: &VPX, parts: &[Rc<Item>], x: f32, y: f32) -> Self {
        let data = &vpx.gamedata;
        let dimension = |v: f32| ((v / 20.) as i32).clamp(1, 4096);
        let width = dimension(data.right - data.left);
        let height = dimension(data.bottom - data.top);
        let center = |v: f32| ((v / 20.).floor() as i32).clamp(-4096, 4096);
        let (cx, cy) = (center(x), center(y));
        let radius = (width / 2 + (width / 2 - cx).abs() + height / 2 + (height / 2 - cy).abs())
            .max(1) as u32;
        let mut members = Vec::new();
        let mut cells = HashMap::new();
        for part in parts {
            let (x, y) = match &vpx.gameitems[part.index] {
                Part::Light(l) => (
                    l.center.x,
                    l.center.y * if l.is_backglass { 2.666 } else { 1. },
                ),
                Part::Primitive(p) => (p.position.x, p.position.y),
                Part::Flasher(f) => (f.pos_x, f.pos_y),
                _ => continue,
            };
            let (col, row) = ((x * 0.05) as i32, (y * 0.05) as i32);
            if (0..width).contains(&col) && (0..height).contains(&row) {
                cells.insert((col, row), members.len());
            }
            members.push(part.clone());
        }
        Self {
            members,
            cells,
            width,
            height,
            cx,
            cy,
            radius,
            random: 0x93bf4ac1,
        }
    }

    pub fn set_all(&self, on: Option<bool>) {
        for item in &self.members {
            item.sequence_state(on);
        }
    }

    pub fn toggle_random(&mut self, count: u32) {
        if self.members.is_empty() {
            return;
        }
        for _ in 0..count.min(65536) {
            self.random ^= self.random << 13;
            self.random ^= self.random >> 17;
            self.random ^= self.random << 5;
            let item = &self.members[self.random as usize % self.members.len()];
            // VP's GetElementState classifies every dimmed level in (0, 1] as on.
            let on = item
                .lamp()
                .map_or_else(|| item.visible(), |_| item.light_state() == 1);
            item.sequence_state(Some(!on));
        }
    }

    pub fn duration(&self, pattern: u32) -> u32 {
        match pattern {
            5..=8 => self.width as u32,
            41..=44 => self.radius,
            45..=48 => 360,
            _ => self.height as u32,
        }
    }

    pub fn trace(&self, pattern: u32, frame: u32, on: bool) {
        let polar = |angle: f32, radius: u32| {
            let (sin, cos) = angle.to_radians().sin_cos();
            let x = (self.cx as f32 + sin * radius as f32) as i32;
            let y = (self.cy as f32 - cos * radius as f32) as i32;
            if let Some(&index) = self.cells.get(&(x, y)) {
                self.members[index].sequence_state(Some(on));
            }
        };
        match pattern {
            41..=44 => {
                let radius = if pattern <= 42 {
                    frame
                } else {
                    self.radius - frame
                };
                for step in 0..720 {
                    polar(step as f32 * 0.5, radius);
                }
            }
            45..=48 => {
                let direction = if pattern <= 46 { 1. } else { -1. };
                for quarter in 0..4 {
                    let angle = direction * (frame as f32 + quarter as f32 * 0.25);
                    for radius in 0..self.radius {
                        polar(angle, radius);
                    }
                }
            }
            _ => {
                for (&(x, y), &index) in &self.cells {
                    let step = match pattern {
                        1 | 2 => self.height - 1 - y,
                        3 | 4 => y,
                        5 | 6 => x,
                        7 | 8 => self.width - 1 - x,
                        _ if (x < self.cx) == (pattern <= 30) => self.height - 1 - y,
                        _ => y,
                    };
                    if frame == step as u32 {
                        self.members[index].sequence_state(Some(on));
                    }
                }
            }
        }
    }
}
