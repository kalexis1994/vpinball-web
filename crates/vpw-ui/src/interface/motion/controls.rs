//! Widget animation targets are rebuilt with the page. Only stable action IDs
//! and the last visible values survive a redraw or an interrupted transition.
use super::{Page, ease};
use crate::{Frame, Rect, theme::*, widgets};
use std::ops::Range;
use vpw_math::Vec2;

#[derive(Default)]
pub(crate) struct ControlLayout {
    buttons: Vec<(Rect, Range<usize>)>,
    switches: Vec<(String, usize)>,
    indicator: Option<usize>,
    pub(crate) rows: Vec<usize>,
}

impl ControlLayout {
    pub(crate) fn button(&mut self, hit: Rect, quads: Range<usize>) {
        self.buttons.push((hit, quads));
    }
}

impl Page {
    pub(crate) fn switch(&mut self, id: &str, center: Vec2, on: bool) {
        let thumb = widgets::switch(&mut self.frame, center, 1., on);
        self.controls.switches.push((id.into(), thumb));
    }

    pub(crate) fn selection_line(&mut self, bounds: Rect) {
        self.controls.indicator = Some(self.frame.quads.len());
        self.frame.fill(bounds, 0., ICE);
    }

    fn keycap(&self, id: &str) -> Option<Range<usize>> {
        let hit = self
            .nodes
            .iter()
            .find(|n| n.id == id && n.interactive())?
            .bounds();
        self.controls
            .buttons
            .iter()
            .find(|(rect, _)| *rect == hit)
            .map(|(_, range)| range.clone())
    }

    fn thumb(&self, id: &str) -> Option<usize> {
        self.controls
            .switches
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, index)| *index)
    }
}

#[derive(Default)]
struct Timer(Option<f64>);

impl Timer {
    fn progress(&mut self, now: f64, duration_ms: f64) -> f32 {
        ((now - *self.0.get_or_insert(now)) / duration_ms).clamp(0., 1.) as f32
    }
}

struct KeyTravel {
    id: String,
    timer: Timer,
    from: f32,
    depth: f32,
    down: bool,
}

impl KeyTravel {
    fn sample(&mut self, page: &Page, frame: &mut Frame, now: f64) -> bool {
        let Some(range) = page.keycap(&self.id) else {
            return false;
        };
        let t = self.timer.progress(now, if self.down { 75. } else { 155. });
        if t >= 1. {
            return false;
        }
        // A short mechanical return with one small overshoot.
        self.depth = if self.down {
            self.from + (1. - self.from) * ease(t)
        } else {
            self.from * (1. - t).powi(2) * (1. - 3.6 * t)
        };
        let quads = &mut frame.quads[range];
        let face = quads[0].bounds;
        // Compress in transit only. Both endpoints match the static paint.
        let flex = 4. * self.depth * (1. - self.depth);
        // The resting pressed layout already offsets the lettering by two pixels.
        let lift = Vec2::Y * (self.depth - f32::from(self.down)) * 2.;
        for (i, quad) in quads.iter_mut().enumerate() {
            let b = &mut quad.bounds;
            if i == 0 {
                *b = face.expand(-flex);
                b.origin.y += flex;
            } else {
                b.origin += lift;
            }
        }
        true
    }
}

#[derive(Clone, Copy)]
struct Thumb {
    x: f32,
    ink: Ink,
}

impl Thumb {
    fn read(frame: &Frame, index: usize) -> Self {
        let q = &frame.quads[index];
        Self {
            x: q.bounds.origin.x,
            ink: q.rgba,
        }
    }
}

struct Slide {
    id: String,
    timer: Timer,
    from: Thumb,
    current: Thumb,
}

impl Slide {
    fn sample(&mut self, page: &Page, frame: &mut Frame, now: f64) -> bool {
        let Some(index) = page.thumb(&self.id) else {
            return false;
        };
        let t = self.timer.progress(now, 150.);
        if t >= 1. {
            return false;
        }
        let target = Thumb::read(frame, index);
        let blend = t * t * (3. - 2. * t);
        self.current.x = self.from.x + (target.x - self.from.x) * blend;
        self.current.ink = std::array::from_fn(|i| {
            let start = self.from.ink[i] as f32;
            (start + (target.ink[i] as f32 - start) * blend).round() as u8
        });
        let thumb = &mut frame.quads[index];
        thumb.bounds.origin.x = self.current.x;
        thumb.rgba = self.current.ink;
        // A short segmented light trail stays in the vacated part of the slot.
        let travel = self.current.x - self.from.x;
        let knob = thumb.bounds;
        let edge = if travel > 0. {
            knob.origin.x
        } else {
            knob.origin.x + knob.size.x
        };
        for (step, mut ink) in [ICE, VIOLET, CHERRY].into_iter().enumerate() {
            let distance = 3. + step as f32 * 5.;
            let intensity = ((travel.abs() - distance) / 3.).clamp(0., 1.) * (1. - t);
            if intensity > 0. {
                ink[3] = (intensity * 255.) as u8;
                let x = edge - travel.signum() * distance;
                frame
                    .fill(Rect::new(x - 1., knob.origin.y + 4., 2., 8.), 0., ink)
                    .slant = 0.22;
            }
        }
        true
    }
}

struct Indicator {
    timer: Timer,
    from: Rect,
    current: Rect,
}

impl Indicator {
    fn sample(&mut self, page: &Page, frame: &mut Frame, now: f64) -> bool {
        let Some(index) = page.controls.indicator else {
            return false;
        };
        let t = self.timer.progress(now, 190.);
        if t >= 1. {
            return false;
        }
        let line = &mut frame.quads[index];
        let target = line.bounds;
        if self.from.origin.y == target.origin.y {
            // Lead with one end, then let the opposite end catch up.
            let front = ease(t);
            let tail = ease((t - 0.12) / 0.88);
            let (left, right) = if self.from.origin.x < target.origin.x {
                (tail, front)
            } else {
                (front, tail)
            };
            let start = self.from.origin.x + (target.origin.x - self.from.origin.x) * left;
            let old_end = self.from.origin.x + self.from.size.x;
            let end = old_end + (target.origin.x + target.size.x - old_end) * right;
            line.bounds.origin.x = start;
            line.bounds.size.x = end - start;
        } else {
            // Wrapped phone tabs must never sweep through the row of labels.
            let mut b = if t < 0.5 { self.from } else { target };
            let width = b.size.x * ease((2. * t - 1.).abs());
            b.origin.x += (b.size.x - width) * 0.5;
            b.size.x = width.max(0.01);
            line.bounds = b;
        }
        self.current = line.bounds;
        true
    }
}

#[derive(Default)]
pub(super) struct Controls {
    travel: Option<KeyTravel>,
    slides: Vec<Slide>,
    indicator: Option<Indicator>,
    focus: Option<Timer>,
}

impl Controls {
    pub(super) fn active(&self) -> bool {
        self.travel.is_some()
            || !self.slides.is_empty()
            || self.indicator.is_some()
            || self.focus.is_some()
    }

    pub(super) fn update(&mut self, old: &Page, page: &Page) {
        if old.focus != page.focus {
            self.focus = (!page.focus.is_empty()).then(Timer::default);
        }
        if old.pressed != page.pressed {
            let down = !page.pressed.is_empty();
            let id = if down { &page.pressed } else { &old.pressed };
            let from = self
                .travel
                .as_ref()
                .filter(|key| key.id == *id && key.timer.0.is_some())
                .map_or(f32::from(!down), |key| key.depth);
            self.travel = page.keycap(id).map(|_| KeyTravel {
                id: id.clone(),
                timer: Timer::default(),
                from,
                depth: from,
                down,
            });
        }
        for (id, index) in &page.controls.switches {
            let Some(previous) = old.thumb(id) else {
                continue;
            };
            let start = Thumb::read(&old.frame, previous);
            if start.x != page.frame.quads[*index].bounds.origin.x {
                let mut from = start;
                if let Some(i) = self.slides.iter().position(|s| s.id == *id) {
                    from = self.slides.swap_remove(i).current;
                }
                self.slides.push(Slide {
                    id: id.clone(),
                    timer: Timer::default(),
                    from,
                    current: from,
                });
            }
        }
        match (old.controls.indicator, page.controls.indicator) {
            (Some(a), Some(b)) if old.frame.quads[a].bounds != page.frame.quads[b].bounds => {
                let from = self
                    .indicator
                    .as_ref()
                    .map_or(old.frame.quads[a].bounds, |i| i.current);
                self.indicator = Some(Indicator {
                    timer: Timer::default(),
                    from,
                    current: from,
                });
            }
            (_, None) => self.indicator = None,
            _ => {}
        }
    }

    pub(super) fn draw(&mut self, page: &Page, frame: &mut Frame, now: f64) {
        self.travel.take_if(|key| !key.sample(page, frame, now));
        self.slides
            .retain_mut(|slide| slide.sample(page, frame, now));
        self.indicator
            .take_if(|line| !line.sample(page, frame, now));
        if let Some(timer) = &mut self.focus {
            let t = timer.progress(now, 230.);
            if t < 1.
                && let Some(node) = page
                    .nodes
                    .iter()
                    .find(|n| n.id == page.focus && n.interactive())
            {
                let bounds = page
                    .keycap(&page.focus)
                    .map_or(node.bounds(), |range| frame.quads[range.start].bounds);
                super::trace(frame, bounds, t);
            } else {
                self.focus = None;
            }
        }
    }
}
