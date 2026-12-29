//! Independent preview transitions survive focus and layout changes.
use super::Runtime;
use crate::{Frame, widgets};
use std::collections::HashMap;

const FADE_MS: f64 = 360.;

#[derive(Default)]
struct Transition {
    started_ms: Option<f64>,
    ready_ms: Option<f64>,
    uploaded: bool,
}

#[derive(Default)]
pub(super) struct Previews(HashMap<String, Transition>);

impl Runtime {
    /// The host missed its cache and queued a real render for this card.
    pub fn preview_pending(&mut self, key: &str) {
        if !self.motion.disabled
            && self
                .page
                .as_ref()
                .is_some_and(|page| page.frame.images.iter().any(|image| image.key == key))
        {
            self.motion.previews.0.entry(key.into()).or_default();
            self.dirty = true;
        }
    }

    pub fn preview_finished(&mut self, key: &str, uploaded: bool) {
        let active = &mut self.motion.previews.0;
        if !uploaded {
            active.remove(key);
        } else if let Some(transition) = active.get_mut(key) {
            transition.uploaded = true;
        }
        self.dirty = true;
    }
}

impl Previews {
    pub fn retain_visible(&mut self, frame: &Frame) {
        self.0
            .retain(|id, _| frame.images.iter().any(|image| &image.key == id));
    }

    pub fn active(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn draw(&mut self, frame: &mut Frame, now_ms: f64) {
        for index in 0..frame.images.len() {
            let image = &mut frame.images[index];
            let Some(state) = self.0.get_mut(&image.key) else {
                continue;
            };
            let elapsed = (now_ms - *state.started_ms.get_or_insert(now_ms)).max(0.) as f32;
            let t = if state.uploaded {
                ((now_ms - *state.ready_ms.get_or_insert(now_ms)) / FADE_MS).clamp(0., 1.) as f32
            } else {
                0.
            };
            if t >= 1. {
                self.0.remove(&image.key);
                continue;
            }
            let mix = t * t * (3. - 2. * t);
            let opacity = image.opacity;
            image.opacity *= mix;
            // The opaque photo is composited last, over the original poster.
            let rect = image.bounds;
            widgets::spinner(
                frame,
                rect.origin + rect.size * 0.5,
                (rect.size.y * 0.62).min(108.),
                elapsed,
                opacity * (1. - mix),
            );
        }
    }
}
