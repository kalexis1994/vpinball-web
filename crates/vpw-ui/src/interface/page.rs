use crate::{
    Frame, GlyphAtlas, Rect,
    theme::*,
    widgets::{self, State},
};
use serde::Serialize;
use vpw_math::Vec2;

/// Bounds are the same logical pixels used for drawing and pointer tests.
#[derive(Serialize, Debug)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub role: &'static str,
    pub rect: [f32; 4],
    pub checked: Option<bool>,
    pub value: Option<String>,
    pub disabled: bool,
}

impl Node {
    pub fn bounds(&self) -> Rect {
        let [x, y, w, h] = self.rect;
        Rect::new(x, y, w, h)
    }
    pub fn interactive(&self) -> bool {
        !self.disabled
            && matches!(
                self.role,
                "button" | "file" | "link" | "range" | "search" | "hold" | "plunger"
            )
    }
}

pub struct Page {
    pub frame: Frame,
    pub(super) groups: Vec<super::motion::Group>,
    pub(super) body_start: usize,
    pub nodes: Vec<Node>,
    pub focus: String,
    pub primary: Option<String>,
    pub name: &'static str,
    pub modal: bool,
    pub pages: usize,
    pub index: usize,
    pub capture: bool,
    pub live: bool,
    pub score: Option<[f32; 4]>,
}

impl Page {
    pub fn new(size: Vec2, focus: &str, name: &'static str) -> Self {
        Self {
            frame: Frame::new(size),
            groups: Vec::new(),
            body_start: 1,
            nodes: vec![],
            focus: focus.into(),
            primary: None,
            name,
            modal: false,
            pages: 1,
            index: 0,
            capture: false,
            live: false,
            score: None,
        }
    }
    /// Accept either a pointer position or the projection of a spatial ray.
    pub fn hit(&self, point: Vec2) -> Option<&Node> {
        self.nodes
            .iter()
            .rev()
            .find(|node| node.interactive() && node.bounds().contains(point))
    }

    pub fn node(&mut self, id: &str, label: &str, role: &'static str, b: Rect) -> &mut Node {
        self.nodes.push(Node {
            id: id.into(),
            label: label.into(),
            role,
            rect: [b.origin.x, b.origin.y, b.size.x, b.size.y],
            checked: None,
            value: None,
            disabled: false,
        });
        self.nodes.last_mut().unwrap()
    }
    pub fn button(&mut self, id: &str, label: &str, b: Rect, accent: bool) {
        self.button_face(id, label, b, accent, 14.);
        self.node(id, label, "button", b);
    }
    pub(super) fn button_face(&mut self, id: &str, label: &str, b: Rect, accent: bool, em: f32) {
        let focused = self.focus == id;
        let state = if focused || (accent && self.focus.is_empty()) {
            State::Focused
        } else {
            State::Idle
        };
        widgets::button(&mut self.frame, b, state);
        self.frame.label(label, b.expand(-7.), em, state.ink());
    }
    fn arrow(&mut self, id: &str, label: &str, bounds: Rect) {
        let symbol = if id == "next" { ">" } else { "<" };
        self.button_face(id, symbol, bounds, false, 22.);
        self.node(id, label, "button", bounds);
    }
    pub fn text(&mut self, label: &str, b: Rect, ink: Ink) {
        self.frame.line(label, b, 13., ink);
        self.node("", label, "text", b);
    }
    /// Keep the header and toolbar stationary during pagination.
    pub(super) fn start_body(&mut self) {
        self.body_start = self.frame.quads.len();
    }
    pub fn page_range(
        &mut self,
        requested: usize,
        len: usize,
        capacity: usize,
    ) -> std::ops::Range<usize> {
        let cap = capacity.max(1);
        self.pages = len.div_ceil(cap).max(1);
        self.index = requested.min(self.pages - 1);
        let start = self.index * cap;
        start..(start + cap).min(len)
    }
    pub fn pager(&mut self, b: Rect) {
        if self.pages <= 1 {
            return;
        }
        let mid = b.origin.x + b.size.x * 0.5;
        let y = b.origin.y;
        if self.index > 0 {
            self.arrow(
                "prev",
                "Previous page",
                Rect::new(mid - 94., y, 44., b.size.y),
            );
        }
        let counter = Rect::new(mid - 44., y, 88., b.size.y);
        self.frame.label(
            &format!("{} / {}", self.index + 1, self.pages),
            counter,
            14.,
            PAPER,
        );
        self.node(
            "",
            &format!("Page {} of {}", self.index + 1, self.pages),
            "text",
            counter,
        );
        if self.index + 1 < self.pages {
            self.arrow("next", "Next page", Rect::new(mid + 50., y, 44., b.size.y));
        }
    }
    pub fn search(&mut self, query: &str, b: Rect) {
        widgets::outlined_plate(
            &mut self.frame,
            b,
            6.,
            PANEL,
            if self.focus == "search" { ICE } else { LINE },
            1.,
        );
        self.frame.line(
            if query.is_empty() {
                "Search tables"
            } else {
                query
            },
            b.expand(-11.),
            14.,
            if query.is_empty() { MUTED } else { PAPER },
        );
        self.node("search", "Search tables", "search", b).value = Some(query.into());
    }
    pub fn column(&self) -> Rect {
        self.column_with_limit(900.)
    }
    pub(super) fn column_with_limit(&self, max_width: f32) -> Rect {
        let size = self.frame.size;
        let width = (size.x - 32.).min(max_width);
        Rect::new((size.x - width) / 2., 16., width, size.y - 32.)
    }
    pub fn header(&mut self) {
        self.header_in(self.column());
    }
    pub(super) fn header_action(&mut self, id: &str, label: &str, back: &str) {
        let b = self.column();
        self.header_bar(b, 100.);
        self.arrow("back", back, Rect::new(b.origin.x, 16., 44., 42.));
        self.button(
            id,
            label,
            Rect::new(b.origin.x + b.size.x - 88., 16., 88., 42.),
            false,
        );
    }
    pub(super) fn header_in(&mut self, b: Rect) {
        self.header_bar(b, 12.);
        self.arrow(
            "back",
            "Back to the menu",
            Rect::new(b.origin.x, 16., 44., 42.),
        );
    }
    fn header_bar(&mut self, b: Rect, right_inset: f32) {
        let size = self.frame.size;
        self.frame.fill(
            Rect {
                origin: Vec2::ZERO,
                size,
            },
            0.,
            NIGHT,
        );
        widgets::cabinet_trim(&mut self.frame, Rect::new(0., 0., size.x, 84.), 0.);
        // Keep the title centered until it would touch a control. Then use
        // the space between the back arrow and the optional right action.
        let title = self.name.to_uppercase();
        let left = b.origin.x + 56.;
        let right = b.origin.x + b.size.x - right_inset;
        let units = GlyphAtlas::width_in_em(&title);
        let width = (32. * units).min(right - left);
        let x = (size.x * 0.5 - width * 0.5).min(right - width).max(left);
        let heading = Rect::new(x, 18., width, 36.);
        widgets::title(
            &mut self.frame,
            &title,
            heading.origin + heading.size * 0.5,
            width / units,
            width + 1.,
        );
        self.node("", self.name, "heading", heading);
    }
}
