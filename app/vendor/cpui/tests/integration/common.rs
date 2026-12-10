//! Drives apps offscreen for integration tests, finding widgets in the accessibility tree.
//!
//! Motion is off, and press and release take a frame each. Tests needing clocks, motion or other
//! frame orders have their own drivers.

use cpui::accesskit::{Node, NodeId, Role};
use cpui::{App, Context, FrameOutput, Key, Offscreen, Rect, Theme};

pub struct Driver<A: App> {
    pub r: Offscreen,
    pub ctx: Context,
    pub app: A,
}

impl<A: App> Driver<A> {
    /// Runs `app` in a 400 × 300 window with the first frame built.
    pub fn new(app: A) -> Driver<A> {
        Driver::with_size(app, 400.0, 300.0)
    }

    pub fn with_size(app: A, width: f32, height: f32) -> Driver<A> {
        Driver::with_scale(app, width, height, 1.0)
    }

    pub fn with_scale(app: A, width: f32, height: f32, scale: f32) -> Driver<A> {
        let theme = Theme {
            motion: 0.0,
            ..Theme::light()
        };
        let mut d = Driver {
            r: Offscreen::new(width, height, scale).unwrap(),
            ctx: Context::new(theme),
            app,
        };
        d.frame();
        d
    }

    pub fn frame(&mut self) -> FrameOutput {
        self.ctx.frame(&mut self.r, &mut self.app)
    }

    pub fn nodes(&self) -> Vec<(NodeId, Node)> {
        self.ctx.accessibility().nodes
    }

    pub fn node(&self, role: Role, label: &str) -> Node {
        self.find(role, label).1
    }

    pub fn id(&self, role: Role, label: &str) -> NodeId {
        self.find(role, label).0
    }

    fn find(&self, role: Role, label: &str) -> (NodeId, Node) {
        let found =
            (self.nodes().into_iter()).find(|(_, n)| n.role() == role && n.label() == Some(label));
        found.unwrap_or_else(|| panic!("no {role:?} {label}"))
    }

    pub fn first(&self, role: Role) -> Node {
        self.first_of(role).1
    }

    /// The first such node with its id.
    pub fn first_of(&self, role: Role) -> (NodeId, Node) {
        let found = self.nodes().into_iter().find(|(_, n)| n.role() == role);
        found.unwrap_or_else(|| panic!("no {role:?}"))
    }

    /// The last such node: popups are declared later, on top.
    pub fn last(&self, role: Role) -> Node {
        let found = self.nodes().into_iter().rfind(|(_, n)| n.role() == role);
        found.unwrap_or_else(|| panic!("no {role:?}")).1
    }

    /// Presses and releases at `at`; returns the output of the release.
    pub fn click_at(&mut self, at: (f32, f32)) -> FrameOutput {
        self.ctx.input.pointer = Some(at);
        (self.ctx.input.pressed, self.ctx.input.down) = (true, true);
        self.frame();
        (self.ctx.input.released, self.ctx.input.down) = (true, false);
        self.frame()
    }

    /// Presses at `at` and keeps the button down.
    pub fn press_at(&mut self, at: (f32, f32)) {
        self.ctx.input.pointer = Some(at);
        (self.ctx.input.pressed, self.ctx.input.down) = (true, true);
        self.frame();
    }

    /// Moves the pointer to `at`, the button still down.
    pub fn move_to(&mut self, at: (f32, f32)) {
        self.ctx.input.pointer = Some(at);
        self.frame();
    }

    /// Lets go of the button at `at`.
    pub fn release_at(&mut self, at: (f32, f32)) {
        self.ctx.input.pointer = Some(at);
        (self.ctx.input.released, self.ctx.input.down) = (true, false);
        self.frame();
    }

    pub fn click_node(&mut self, node: &Node) {
        self.click_at(center(node));
    }

    pub fn click(&mut self, role: Role, label: &str) {
        let node = self.node(role, label);
        self.click_node(&node);
    }

    pub fn key(&mut self, key: Key) {
        self.ctx.input.keys.push(key);
        self.frame();
    }

    pub fn type_text(&mut self, text: &str) {
        self.ctx.input.text.push_str(text);
        self.frame();
    }
}

/// The middle of `r`.
pub fn rect_center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

pub fn center(node: &Node) -> (f32, f32) {
    let b = node.bounds().unwrap();
    (((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
}
