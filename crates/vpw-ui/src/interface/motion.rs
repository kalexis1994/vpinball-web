//! Transient paint transforms. Layout, input and simulation clocks stay independent.
mod controls;
use super::{Page, Runtime, Screen};
use crate::{
    Finish, Frame, Rect,
    theme::{ICE, PAPER},
    widgets,
};
pub(super) use controls::ControlLayout;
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
    pub(super) disabled: bool,
    pub(super) previews: super::previews::Previews,
    controls: controls::Controls,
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
    Tab(f32),
    Loading,
}

impl Motion {
    pub(super) fn controls_changed(&mut self, previous: Option<&Page>, page: &Page) {
        if self.disabled || page.live {
            return;
        }
        if let Some(old) = previous {
            self.controls.update(old, page);
        }
    }

    pub(super) fn reset_controls(&mut self) {
        self.controls = controls::Controls::default();
    }

    pub(super) fn play(&mut self, clip: Option<Clip>) {
        self.clip = clip.filter(|_| !self.disabled);
        self.start_ms = None;
        self.next_ms = 0.;
    }

    fn sample<'a>(&'a mut self, page: &'a Page, screen: Screen, now_ms: f64) -> &'a Frame {
        let elapsed = (now_ms - *self.start_ms.get_or_insert(now_ms)).max(0.) as f32;
        let duration = match self.clip {
            Some(Clip::Tab(_)) => 205.,
            Some(Clip::Page(_)) => 220.,
            Some(Clip::Loading) => f32::INFINITY,
            _ if screen == Screen::Home && page.frame.images.is_empty() => 620.,
            _ => 300.,
        };
        if elapsed >= duration {
            self.clip = None;
        }
        if self.clip.is_none() && !self.controls.active() && !self.previews.active() {
            return &page.frame;
        }
        self.next_ms = if !self.controls.active() && matches!(self.clip, None | Some(Clip::Loading))
        {
            now_ms + 1000. / 30.
        } else {
            now_ms
        };
        let base = &page.frame;
        let frame = self.scratch.get_or_insert_with(|| Frame::new(base.size));
        frame.size = base.size;
        frame.scene = base.scene;
        frame.quads.clone_from(&base.quads);
        frame.images.clone_from(&base.images);
        frame.overlay_start = base.overlay_start;
        frame.cabinet_progress = base.cabinet_progress;
        self.controls.draw(page, frame, now_ms);
        match self.clip {
            Some(Clip::Tab(direction)) => reveal_tab(frame, page, direction, elapsed),
            Some(Clip::Loading) => {
                widgets::spinner(frame, frame.size * 0.5 - Vec2::Y * 59., 84., elapsed, 1.)
            }
            Some(clip) => reveal(frame, page, screen, clip, elapsed),
            None => {}
        }
        self.previews.draw(frame, now_ms);
        frame
    }
}

impl Runtime {
    pub fn set_motion_enabled(&mut self, enabled: bool) {
        self.motion.disabled = !enabled;
        if !enabled {
            self.motion.play(None);
            self.motion.reset_controls();
            self.motion.previews = Default::default();
            self.dirty = true;
        }
    }
    pub fn animating(&self) -> bool {
        self.motion.clip.is_some() || self.motion.controls.active() || self.motion.previews.active()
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

/// The cabinet header, tabs and footer stay fixed. Each row arrives as one
/// unit, including sliders and labels, with a short top-to-bottom delay.
fn reveal_tab(frame: &mut Frame, page: &Page, direction: f32, elapsed: f32) {
    for (row, range) in page.controls.rows.windows(2).enumerate() {
        let delay = row.min(6) as f32 * 10.;
        let amount = ease((elapsed - delay) / 145.);
        for quad in &mut frame.quads[range[0]..range[1]] {
            quad.bounds.origin.x += direction * 14. * (1. - amount);
            quad.rgba[3] = (quad.rgba[3] as f32 * (0.18 + 0.82 * amount)).round() as u8;
        }
    }
}

fn reveal(frame: &mut Frame, page: &Page, screen: Screen, clip: Clip, elapsed: f32) {
    let entered = ease(elapsed / 175.);
    let opacity = 0.3 + 0.7 * entered;
    for image in &mut frame.images {
        image.opacity = opacity;
    }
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
        for image in &mut frame.images {
            image.bounds.origin += offset;
        }
    }
    for (index, group) in page.groups.iter().enumerate() {
        let delay = index.min(6) as f32 * 12.;
        let delta = shift * (1. - ease((elapsed - delay) / 145.));
        for q in &mut frame.quads[group.quads.clone()] {
            q.bounds.origin += delta;
        }
        for image in &mut frame.images[group.images.clone()] {
            image.bounds.origin += delta;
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
            PAPER,
        );
        let spark = Rect::new(end - 2., b.origin.y + b.size.y - 4., 3., 3.);
        frame.fill(spark, 0., ICE).slant = 0.3;
    }
}
