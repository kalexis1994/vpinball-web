//! Transient button feedback. The browser's click (or a host activation)
//! remains the only pointer action, including file pickers and links.
use super::{Page, Runtime};
use vpw_math::Vec2;

pub(super) struct Press {
    pub id: String,
    pub inside: bool,
    pub pointer: Option<i32>,
}

impl Page {
    pub(super) fn submit_target(&self) -> Option<&str> {
        self.primary.as_deref().or_else(|| {
            self.nodes
                .iter()
                .find(|node| node.id == self.focus && node.interactive() && node.role == "button")
                .map(|node| node.id.as_str())
        })
    }
}

impl Runtime {
    pub(super) fn button_pointer(&mut self, kind: &str, pointer: i32, point: Vec2) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let press = &mut self.state.press;
        match kind {
            "down" if press.is_none() && !page.capture => {
                let Some(node) = page.hit(point) else { return };
                if !matches!(node.role, "button" | "file" | "link") {
                    return;
                }
                *press = Some(Press {
                    id: node.id.clone(),
                    pointer: Some(pointer),
                    inside: true,
                });
            }
            "move" => {
                let Some(active) = press.as_mut().filter(|p| p.pointer == Some(pointer)) else {
                    return;
                };
                let inside = page.hit(point).is_some_and(|node| node.id == active.id);
                if active.inside == inside {
                    return;
                }
                active.inside = inside;
            }
            "up" | "cancel" if press.as_ref().is_some_and(|p| p.pointer == Some(pointer)) => {
                *press = None;
            }
            _ => return,
        }
        let next = self.state.page();
        self.motion.controls_changed(self.page.as_ref(), &next);
        self.page = Some(next);
        self.dirty = true;
    }
}
