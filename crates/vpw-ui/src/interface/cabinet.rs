//! Pointer capture for cabinet controls. A second finger may hold a flipper
//! while the first one leaves the button or releases the shooter rod.
use super::{Page, Runtime, Screen};
use vpw_math::Vec2;

#[derive(Debug, PartialEq)]
pub enum CabinetAction {
    Key(String, bool),
    Coin,
    Pull(f32),
    Release,
    NewBall,
}

#[derive(Default)]
pub(super) struct Pointers {
    contacts: Vec<(i32, String)>,
    origin: f32,
}

impl Pointers {
    fn handle(
        &mut self,
        page: &Page,
        kind: &str,
        pointer: i32,
        point: Vec2,
    ) -> Option<CabinetAction> {
        use CabinetAction::*;
        let index = self.contacts.iter().position(|(id, _)| *id == pointer);
        match kind {
            "double" if page.hit(point)?.role == "plunger" => Some(NewBall),
            "down" if index.is_none() => {
                let node = page.hit(point)?;
                if !matches!(node.role, "hold" | "plunger") {
                    return None;
                }
                let held = self.contacts.iter().any(|(_, key)| key == &node.id);
                if node.id == "coin" {
                    return Some(Coin);
                }
                if node.role == "plunger" {
                    if held {
                        return None;
                    }
                    self.origin = point.y;
                    self.contacts.push((pointer, node.id.clone()));
                    return Some(Pull(0.));
                }
                self.contacts.push((pointer, node.id.clone()));
                (!held).then(|| Key(node.id.clone(), true))
            }
            "move" if self.contacts[index?].1 == "plunger" => {
                Some(Pull(((point.y - self.origin) / 96.).clamp(0., 1.)))
            }
            "up" | "cancel" => {
                let (_, id) = self.contacts.swap_remove(index?);
                if self.contacts.iter().any(|(_, key)| key == &id) {
                    return None;
                }
                if id == "plunger" {
                    Some(Release)
                } else {
                    Some(Key(id, false))
                }
            }
            _ => None,
        }
    }
}

impl Runtime {
    /// Coordinates are local to the panel, even when a captured ray leaves it.
    pub(super) fn cabinet_pointer(
        &mut self,
        kind: &str,
        pointer: i32,
        point: Vec2,
    ) -> Option<CabinetAction> {
        if self.state.screen != Screen::Game {
            return None;
        }
        let action = self
            .pointers
            .handle(self.page.as_ref()?, kind, pointer, point)?;
        match &action {
            CabinetAction::Key(key, true) => self.state.model.held.push(key.clone()),
            CabinetAction::Key(key, false) => self.state.model.held.retain(|k| k != key),
            CabinetAction::Pull(amount) => self.state.model.pull = *amount,
            CabinetAction::Release => self.state.model.pull = 0.,
            _ => return Some(action),
        }
        self.page = Some(self.state.page());
        self.dirty = true;
        Some(action)
    }
}
