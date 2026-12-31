//! Pointer routing shared by touch surfaces, mouse input and projected rays.
use super::{CabinetAction, Page, Runtime};
use serde_json::json;
use vpw_math::Vec2;

pub(super) struct Press {
    pub id: String,
    pub inside: bool,
    pub pointer: Option<i32>,
}

impl Page {
    pub(super) fn submit_target(&self) -> Option<&super::Node> {
        self.nodes
            .iter()
            .find(|node| {
                node.id == self.focus
                    && node.interactive()
                    && matches!(node.role, "button" | "file" | "link" | "search" | "edit")
            })
            .or_else(|| self.control(self.primary.as_deref()?))
    }

    pub(super) fn control(&self, id: &str) -> Option<&super::Node> {
        self.nodes.iter().find(|n| n.interactive() && n.id == id)
    }
}

#[derive(Default)]
pub struct PointerResponse {
    pub cabinet: Option<CabinetAction>,
    pub page: String,
}

impl Runtime {
    /// Coordinates are logical panel pixels. The host only captures contacts
    /// and executes platform effects. A release must match the original hit.
    pub fn pointer(
        &mut self,
        kind: &str,
        pointer: i32,
        point: Vec2,
    ) -> Result<PointerResponse, String> {
        let mut response = PointerResponse::default();
        let Some(page) = &self.page else {
            return Ok(response);
        };
        let hit = page.hit(point);
        if kind == "hover" {
            if let Some(node) =
                hit.filter(|n| matches!(n.role, "button" | "file" | "link") && n.id != page.focus)
                && self.state.press.is_none()
                && self.state.volume_drag.is_none()
                && !page.capture
            {
                response.page = self.dispatch("focus", json!(node.id))?;
            }
            return Ok(response);
        }
        let slider = if kind == "down" {
            hit.filter(|n| n.range.is_some()).map(|n| &n.id)
        } else {
            self.state
                .volume_drag
                .as_ref()
                .filter(|d| d.pointer == i64::from(pointer))
                .map(|d| &d.id)
        };
        if let Some(id) = slider {
            response.page = self.dispatch("range", json!([id, kind, pointer, point.x, point.y]))?;
            return Ok(response);
        }
        if kind == "up"
            && let Some(press) = &self.state.press
            && press.pointer == Some(pointer)
            && hit.is_some_and(|n| n.id == press.id)
        {
            response.page = self.dispatch("activate", json!([press.id]))?;
            return Ok(response);
        }
        self.button_pointer(kind, pointer, point);
        response.cabinet = self.cabinet_pointer(kind, pointer, point);
        Ok(response)
    }

    fn button_pointer(&mut self, kind: &str, pointer: i32, point: Vec2) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let press = &mut self.state.press;
        match kind {
            "down" if press.is_none() && !page.capture => {
                let Some(node) = page.hit(point) else { return };
                if !matches!(node.role, "button" | "file" | "link" | "search" | "edit") {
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
