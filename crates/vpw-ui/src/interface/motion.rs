//! Transient paint transforms. Layout, input and simulation clocks stay independent.
use super::{Page, Runtime, Screen};
use crate::{
    Finish, Frame, Rect,
    theme::{ICE, PAPER, SPECTRUM},
};
use std::ops::Range;
use vpw_math::Vec2;

/// Commands for a single tile or menu item move together, including its photo.
pub(super) struct Group {
    quads: Range<usize>,
    images: Range<usize>,
}

impl Page {
    pub(super) fn stagger(&mut self, draw: impl FnOnce(&mut Page)) {
        let first = self.frame.quads.len();
        let image = self.frame.images.len();
        draw(self);
        self.groups.push(Group {
            quads: first..self.frame.quads.len(),
            images: image..self.frame.images.len(),
        });
    }
}

#[derive(Default)]
pub(super) struct Motion {
    disabled: bool,
    clip: Option<Clip>,
    start_ms: Option<f64>,
    next_ms: f64,
    scratch: Option<Frame>,
}

#[derive(Clone, Copy)]
pub(super) enum Clip {
    Enter,
    Return,
    Page(f32),
    Focus(Rect),
    Loading,
}

impl Motion {
    pub(super) fn play(&mut self, clip: Option<Clip>) {
        self.clip = clip.filter(|_| !self.disabled);
        self.start_ms = None;
        self.next_ms = 0.;
    }

    fn sample<'a>(&'a mut self, page: &'a Page, screen: Screen, now_ms: f64) -> &'a Frame {
        let Some(clip) = self.clip else {
            return &page.frame;
        };
        let elapsed = (now_ms - *self.start_ms.get_or_insert(now_ms)).max(0.) as f32;
        if matches!(clip, Clip::Loading) {
            self.next_ms = now_ms + 85.;
        }
        let duration = match clip {
            Clip::Focus(_) => 250.,
            Clip::Page(_) => 220.,
            Clip::Loading => f32::INFINITY,
            _ if screen == Screen::Home && page.frame.images.is_empty() => 620.,
            _ => 300.,
        };
        if elapsed >= duration {
            self.clip = None;
            return &page.frame;
        }
        let base = &page.frame;
        let frame = self.scratch.get_or_insert_with(|| Frame::new(base.size));
        frame.size = base.size;
        frame.scene = base.scene;
        frame.quads.clone_from(&base.quads);
        frame.images.clone_from(&base.images);
        frame.image_opacity = 1.;
        frame.cabinet_progress = 1.;
        match clip {
            Clip::Focus(bounds) => trace(frame, bounds, elapsed / duration),
            Clip::Loading => chase(frame, elapsed),
            _ => reveal(frame, page, screen, clip, elapsed),
        }
        frame
    }
}

impl Runtime {
    pub fn set_motion_enabled(&mut self, enabled: bool) {
        self.motion.disabled = !enabled;
        if !enabled {
            self.motion.play(None);
            self.dirty = true;
        }
    }
    pub fn animating(&self) -> bool {
        self.motion.clip.is_some()
    }
    pub fn needs_frame(&self, now_ms: f64) -> bool {
        self.dirty || self.rebuild || self.animating() && now_ms >= self.motion.next_ms
    }
    /// Sample with a monotonic presentation timestamp. The final sample is always
    /// the unmodified frame, even if several animation frames were missed.
    pub fn frame_at(&mut self, now_ms: f64) -> Option<&Frame> {
        let page = self.page.as_ref()?;
        Some(self.motion.sample(page, self.state.screen, now_ms))
    }
}

fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

fn reveal(frame: &mut Frame, page: &Page, screen: Screen, clip: Clip, elapsed: f32) {
    let entered = ease(elapsed / 175.);
    let opacity = 0.3 + 0.7 * entered;
    frame.image_opacity = opacity;
    let shift = match clip {
        Clip::Page(direction) => Vec2::X * direction * 15.,
        Clip::Return => Vec2::Y * -10.,
        _ => Vec2::Y * 12.,
    };
    let offset = shift * (1. - entered);
    if screen == Screen::Home {
        frame.cabinet_progress = (elapsed / 540.).min(1.);
    }
    let first = if matches!(clip, Clip::Page(_)) {
        page.body_start
    } else {
        usize::from(screen != Screen::Pause)
    };
    for (index, q) in frame.quads.iter_mut().enumerate().skip(first) {
        q.rgba[3] = (q.rgba[3] as f32 * opacity).round() as u8;
        if index > 0
            && (screen == Screen::Pause || page.groups.is_empty() && q.bounds.size.y < frame.size.y)
        {
            q.bounds.origin += offset;
        }
    }
    if page.groups.is_empty() {
        for (_, rect) in &mut frame.images {
            rect.origin += offset;
        }
    }
    for (index, group) in page.groups.iter().enumerate() {
        let delay = index.min(6) as f32 * 12.;
        let delta = shift * (1. - ease((elapsed - delay) / 145.));
        for q in &mut frame.quads[group.quads.clone()] {
            q.bounds.origin += delta;
        }
        for (_, rect) in &mut frame.images[group.images.clone()] {
            rect.origin += delta;
        }
    }
    if screen == Screen::Home && elapsed > 130. {
        let t = (elapsed - 130.) / 490.;
        if let Some(logo) = page.nodes.iter().find(|n| n.role == "heading") {
            let b = logo.bounds();
            let center = b.origin + b.size * Vec2::new(t, 0.32);
            let radius = b.size.y * 0.55 * (std::f32::consts::PI * t).sin();
            if radius > 0.5 {
                frame
                    .fill(
                        Rect {
                            origin: center - radius,
                            size: Vec2::splat(radius * 2.),
                        },
                        0.,
                        PAPER,
                    )
                    .finish = Finish::Star;
            }
        }
    }
}

fn trace(frame: &mut Frame, b: Rect, t: f32) {
    let width = (b.size.x - 18.).max(1.);
    let start = b.origin.x + 9. + width * ease((t - 0.38) / 0.62);
    let end = b.origin.x + 9. + width * ease(t / 0.75);
    if end > start {
        frame.fill(
            Rect::new(start, b.origin.y + b.size.y - 3., end - start, 2.),
            0.,
            ICE,
        );
    }
}

fn chase(frame: &mut Frame, elapsed: f32) {
    let center = frame.size * 0.5 + Vec2::Y * 65.;
    let step = (elapsed / 85.) as usize;
    for i in 0..12 {
        let distance = (step + 12 - i) % 12;
        let mut ink = SPECTRUM[i / 2];
        ink[3] = 255u8.saturating_sub((distance * 35).min(255) as u8).max(44);
        frame
            .fill(
                Rect::new(center.x + (i as f32 - 6.) * 13., center.y, 9., 5.),
                0.,
                ink,
            )
            .slant = 0.34;
    }
}
