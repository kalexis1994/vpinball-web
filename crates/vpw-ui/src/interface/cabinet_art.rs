//! Per-export edits are isolated from the compiled catalog and other editions.
use super::Page;
use crate::{Rect, theme::*, widgets};
use serde_json::{Value, json};

const SURFACES: [(&str, &str); 7] = [
    ("backglass", "Backglass"),
    ("cabinetRight", "Right side"),
    ("cabinetLeft", "Left side"),
    ("cabinetFront", "Front"),
    ("backboxRight", "Right head"),
    ("backboxLeft", "Left head"),
    ("speakerPanel", "Speakers"),
];

#[derive(Default)]
pub(super) struct Editor {
    pub open: bool,
    pub panels: Value,
    pub error: bool,
    index: usize,
    revision: u32,
}

impl Editor {
    fn surfaces(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        SURFACES.into_iter().filter(|(key, _)| {
            matches!(
                self.panels[*key]["source"]["kind"].as_str(),
                Some("vpx" | "asset")
            )
        })
    }

    pub fn available(&self) -> bool {
        self.surfaces().next().is_some()
    }

    pub fn new(panels: Value) -> Self {
        Self {
            panels,
            ..Self::default()
        }
    }

    pub fn action(&mut self, action: &str, original: &Value) -> Value {
        if !self.available() || (!self.open && action != "open") {
            return Value::Null;
        }
        if action == "done" {
            self.open = false;
            return json!(["close-art"]);
        }
        let count = self.surfaces().count();
        match action {
            "open" => self.open = true,
            "next" => self.index = (self.index + 1) % count,
            "prev" => self.index = (self.index + count - 1) % count,
            _ => {}
        }
        let (key, _) = self.surfaces().nth(self.index).unwrap();
        let mapping = &mut self.panels[key];
        match action {
            "rotate" => {
                mapping["clockwise"] =
                    json!((mapping["clockwise"].as_u64().unwrap_or(0) + 90) % 360)
            }
            "flipX" | "flipY" => mapping[action] = json!(mapping[action] != true),
            "fit" if key != "backglass" => {
                mapping["fit"] = json!(match mapping["fit"].as_str() {
                    Some("stretch") => "contain",
                    Some("cover") => "stretch",
                    _ => "cover",
                })
            }
            "reset" => *mapping = original[key].clone(),
            _ => {}
        }
        self.error = false;
        self.revision += 1;
        json!(["preview-art", {"key":key, "mapping":mapping, "revision":self.revision}])
    }

    pub fn draw(&self, p: &mut Page) {
        let (key, label) = self.surfaces().nth(self.index).unwrap();
        let mapping = &self.panels[key];
        let source = &mapping["source"];
        let name = source["name"]
            .as_str()
            .or(source["id"].as_str())
            .unwrap_or_default();
        let column = p.column();
        let (x, w) = (column.origin.x, column.size.x);
        let bottom = p.frame.size.y - 56.;
        let start = 88.;
        let controls = bottom - 98.;
        let compact = controls < 240.;
        p.button("art:prev", "<", Rect::new(x, start, 44., 36.), false);
        p.nodes.last_mut().unwrap().label = "Previous panel".into();
        p.button(
            "art:next",
            ">",
            Rect::new(x + w - 44., start, 44., 36.),
            false,
        );
        p.nodes.last_mut().unwrap().label = "Next panel".into();
        p.text(
            &format!(
                "{} / {}  {}",
                self.index + 1,
                self.surfaces().count(),
                label
            ),
            Rect::new(x + 52., start, w - 104., 36.),
            ICE,
        );
        let top = if compact { 128. } else { 158. };
        if !compact {
            p.text(name, Rect::new(x, 126., w, 26.), PAPER);
        }
        let preview = Rect::new(x, top, w, (controls - top - 6.).max(1.));
        widgets::plate(&mut p.frame, preview, 5., PANEL);
        if self.error {
            p.text("Preview unavailable", preview, SUN);
        } else {
            let id = format!("cabinet-print:{}", self.revision);
            p.frame.image(&id, preview);
            p.node(&id, &format!("{label} · {name}"), "image", preview);
        }
        let half = (w - 8.) / 2.;
        let button = |i: usize| {
            Rect::new(
                x + (i % 2) as f32 * (half + 8.),
                controls + (i / 2) as f32 * 48.,
                half,
                41.,
            )
        };
        let angle = mapping["clockwise"].as_u64().unwrap_or(0);
        p.button(
            "art:rotate",
            &format!("Rotate · {angle}°"),
            button(0),
            false,
        );
        if key != "backglass" {
            let fit = mapping["fit"].as_str().unwrap_or("contain");
            p.button("art:fit", &format!("Fit · {fit}"), button(1), false);
        } else {
            p.text("Original aspect", button(1), ICE);
        }
        for (i, axis) in ["X", "Y"].into_iter().enumerate() {
            let field = format!("flip{axis}");
            let state = if mapping[&field] == true { "On" } else { "Off" };
            p.button(
                &format!("art:{field}"),
                &format!("Flip {axis} · {state}"),
                button(i + 2),
                false,
            );
        }
        p.button(
            "art:reset",
            "Reset panel",
            Rect::new(x, bottom, half, 42.),
            false,
        );
        p.button(
            "art:done",
            "Done",
            Rect::new(x + half + 8., bottom, half, 42.),
            true,
        );
    }
}
