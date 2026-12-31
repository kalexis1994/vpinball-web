//! Shared mixer for Settings and the paused table.
use super::{Interface, Page, RangeInfo};
use crate::{
    Rect,
    theme::*,
    widgets::{self, VolumeScale},
};
use serde_json::Value;
use vpw_math::Vec2;

pub(super) const CHANNELS: [(&str, &str, f64); 3] = [
    ("volume", "Master volume", 1.),
    ("volumeMachine", "Machine", 1.2),
    ("volumeTable", "Table", 1.2),
];

pub(super) fn level(id: &str, value: f64) -> Option<f64> {
    let (_, _, maximum) = CHANNELS.iter().find(|(key, _, _)| *key == id)?;
    let steps = 1. / VolumeScale::STEP;
    Some((value.clamp(0., *maximum) * steps).round() / steps)
}

pub(super) fn paused(page: &mut Page, ui: &Interface) {
    page.header();
    page.nodes.last_mut().unwrap().label = "Back to pause".into();
    page.start_body();
    let column = page.column();
    let step = ((page.frame.size.y - 90.) / CHANNELS.len() as f32).min(86.);
    for index in 0..CHANNELS.len() {
        let row = Rect::new(
            column.origin.x,
            76. + index as f32 * step,
            column.size.x,
            step - 5.,
        );
        control(page, ui, index, row);
    }
    let bottom = 76. + CHANNELS.len() as f32 * step;
    if page.frame.size.y - bottom >= 32. {
        hint(page, bottom);
    }
}

pub(super) fn hint(page: &mut Page, y: f32) {
    let column = page.column();
    page.text(
        "Drag up or down for fine control",
        Rect::new(column.origin.x + 8., y, column.size.x - 16., 30.),
        MUTED,
    );
}

pub(super) fn control(page: &mut Page, ui: &Interface, index: usize, row: Rect) {
    let (id, label, max) = CHANNELS[index];
    let (x, y, w) = (row.origin.x, row.origin.y, row.size.x);
    let value = ui.model.settings[id].as_f64().unwrap_or(1.).clamp(0., max);
    let key = format!("set:{id}");
    let drag = ui.volume_drag.as_ref().filter(|drag| drag.id == key);
    let fine = drag.is_some_and(|drag| drag.fine);
    let focused = page.focus == key;
    let frame = &mut page.frame;
    widgets::plate(frame, row, 7., if focused { KEY } else { PANEL });
    let target = Rect::new(x, y + row.size.y - 44., w, 44.);
    let header = (row.size.y - 44.).max(18.);
    let label_width = w - 124. - if fine { 52. } else { 0. };
    frame.line(
        label,
        Rect::new(x + 16., y, label_width, header),
        BODY,
        PAPER,
    );
    if fine {
        frame.label("FINE", Rect::new(x + w - 154., y, 46., header), SMALL, SUN);
    }
    let text = format!("{:.1}%", value * 100.);
    let readout = Rect::new(x + w - 102., y + header * 0.5 - 12., 90., 24.);
    widgets::plate(frame, readout, 4., NIGHT);
    frame.label(
        &text,
        readout,
        BODY,
        if drag.is_some() || value > 1. {
            SUN
        } else {
            ICE
        },
    );
    VolumeScale::new(target, max).draw(frame, value, drag.is_some());
    page.node(&key, label, "range", target).range = Some(RangeInfo {
        value,
        max,
        step: VolumeScale::STEP,
        text,
    });
}

pub(super) struct VolumeDrag {
    pub(super) id: String,
    pub(super) pointer: i64,
    start_y: f32,
    last_x: f32,
    cursor: f32,
    fine: bool,
}

impl Interface {
    /// The host captures a pointer and sends its absolute logical coordinates.
    /// Keep the unrounded cursor so small movements accumulate in fine mode.
    pub(super) fn adjust_volume(&mut self, page: &Page, data: &Value) -> Option<Value> {
        let id = data[0].as_str()?;
        let phase = data[1].as_str()?;
        let pointer = data[2].as_i64()?;
        let node = page.nodes.iter().find(|n| n.id == id && n.interactive())?;
        let range = node.range.as_ref()?;
        let scale = VolumeScale::new(node.bounds(), range.max);
        let point = Vec2::new(data[3].as_f64()? as f32, data[4].as_f64()? as f32);
        let (cursor, repaint) = match phase {
            "down" if self.volume_drag.is_none() && node.bounds().contains(point) => {
                let current = scale.position(range.value);
                let cursor = if point.x > scale.position(0.)
                    && point.x < scale.position(range.max)
                    && (point.x - current).abs() <= VolumeScale::HANDLE_WIDTH / 2.
                {
                    current
                } else {
                    point.x
                };
                self.focus(id);
                self.volume_drag = Some(VolumeDrag {
                    id: id.into(),
                    pointer,
                    start_y: point.y,
                    last_x: point.x,
                    cursor,
                    fine: false,
                });
                (cursor, true)
            }
            "move" | "up" | "cancel" => {
                let drag = self
                    .volume_drag
                    .as_mut()
                    .filter(|d| d.pointer == pointer && d.id == id)?;
                if phase == "cancel" {
                    self.volume_drag = None;
                    return Some(Value::Null);
                }
                let was_fine = drag.fine;
                drag.fine = (point.y - drag.start_y).abs() >= 36.;
                let speed = if drag.fine { 0.1 } else { 1. };
                drag.cursor += (point.x - drag.last_x) * speed;
                drag.last_x = point.x;
                let cursor = drag.cursor;
                let repaint = phase == "up" || was_fine != drag.fine;
                if phase == "up" {
                    self.volume_drag = None;
                }
                (cursor, repaint)
            }
            _ => return None,
        };
        let next = level(id.strip_prefix("set:")?, scale.level_at(cursor))?;
        if next == range.value {
            repaint.then_some(Value::Null)
        } else {
            Some(self.activate(id, Some(next)))
        }
    }
}
