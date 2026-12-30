use crate::{
    Frame, Rect,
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
        self.button_face(id, label, b, accent);
        self.node(id, label, "button", b);
    }
    pub(super) fn button_face(&mut self, id: &str, label: &str, b: Rect, accent: bool) {
        let focused = self.focus == id;
        let state = if focused || (accent && self.focus.is_empty()) {
            State::Focused
        } else {
            State::Idle
        };
        widgets::button(&mut self.frame, b, state);
        self.frame.label(label, b.expand(-7.), 14., state.ink());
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
            self.button("prev", "<", Rect::new(mid - 94., y, 44., 36.), false);
        }
        self.frame.label(
            &format!("{} / {}", self.index + 1, self.pages),
            Rect::new(mid - 44., y, 88., 36.),
            13.,
            MUTED,
        );
        if self.index + 1 < self.pages {
            self.button("next", ">", Rect::new(mid + 50., y, 44., 36.), false);
        }
    }
    pub fn search(&mut self, query: &str, b: Rect) {
        widgets::plate(
            &mut self.frame,
            b,
            6.,
            if self.focus == "search" { ICE } else { LINE },
        );
        widgets::plate(&mut self.frame, b.expand(-1.), 5., PANEL);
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
        self.header_bar(b, 95.);
        self.button("back", "<", Rect::new(b.origin.x, 16., 44., 42.), false);
        self.nodes.last_mut().unwrap().label = back.into();
        self.button(
            id,
            label,
            Rect::new(b.origin.x + b.size.x - 88., 16., 88., 42.),
            false,
        );
    }
    pub(super) fn header_in(&mut self, b: Rect) {
        self.header_bar(b, 56.);
        self.button("back", "<", Rect::new(b.origin.x, 16., 44., 42.), false);
        self.nodes.last_mut().unwrap().label = "Back to the menu".into();
    }
    fn header_bar(&mut self, b: Rect, margin: f32) {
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
        widgets::title(
            &mut self.frame,
            &self.name.to_uppercase(),
            Vec2::new(size.x / 2., 36.),
            32.,
            b.size.x - margin * 2.,
        );
        self.node(
            "",
            self.name,
            "heading",
            Rect::new(size.x / 2. - 65., 20., 130., 36.),
        );
    }
}
