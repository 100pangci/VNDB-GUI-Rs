//! Dragging and dropping in a window: the threshold that keeps clicks, drop targets, Escape,
//! scrolling at an edge, and dropping outside the window.

use std::time::{Duration, Instant};

use crate::common::{Driver, center};
use cpui::accesskit::Role;
use cpui::{App, CursorIcon, Key, Shortcut, Style, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DragTab(usize);

struct TabsApp {
    tabs: Vec<&'static str>,
    clicks: u32,
    hovered_target: Option<usize>,
    last_relative: Option<(f32, f32)>,
    outside_dragging: bool,
    detached: Option<&'static str>,
}

impl Default for TabsApp {
    fn default() -> Self {
        Self {
            tabs: vec!["main.rs", "lib.rs", "Cargo.toml"],
            clicks: 0,
            hovered_target: None,
            last_relative: None,
            outside_dragging: false,
            detached: None,
        }
    }
}

impl App for TabsApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.hovered_target = None;
        self.last_relative = None;
        self.outside_dragging = ui.drag_outside_window();

        let mut moved = None;
        ui.container(Style::row().p(16).gap(12)).children(|ui| {
            for (i, &title) in self.tabs.iter().enumerate() {
                let r = ui.key(title, |ui| ui.button(title).response());
                if r.clicked() {
                    self.clicks += 1;
                }
                ui.drag_source(&r, || DragTab(i));
                let mut target = ui.drop_target::<DragTab>(&r);
                if target.hovered() {
                    self.hovered_target = Some(i);
                    self.last_relative = target.pointer_relative();
                }
                if let Some(DragTab(from)) = target.drop() {
                    moved = Some((from, i));
                }
            }
        });
        if let Some(DragTab(i)) = ui.drag_payload::<DragTab>() {
            let title = self.tabs[*i];
            ui.drag_preview(|ui| {
                ui.text(title);
            });
        }
        if let Some(DragTab(from)) = ui.take_dropped_outside::<DragTab>() {
            self.detached = Some(self.tabs.remove(from));
        }
        if let Some((from, to)) = moved
            && from != to
        {
            let tab = self.tabs.remove(from);
            self.tabs.insert(to, tab);
        }
    }
}

#[test]
fn dragging_past_threshold_reorders_tabs_and_suppresses_click() {
    let mut d = Driver::with_size(TabsApp::default(), 500.0, 200.0);
    let from = center(&d.node(Role::Button, "main.rs"));
    let to = center(&d.node(Role::Button, "Cargo.toml"));

    // A small movement still clicks.
    d.ctx.input.pointer = Some(from);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    d.ctx.input.pointer = Some((from.0 + 2.0, from.1));
    d.frame();
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    assert_eq!(d.app.clicks, 1);
    assert_eq!(d.app.tabs, ["main.rs", "lib.rs", "Cargo.toml"]);

    // Drag past threshold onto Cargo.toml: cursor becomes Grabbing, target hovers, drop reorders,
    // and source click is suppressed.
    d.ctx.input.pointer = Some(from);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    d.ctx.input.pointer = Some(to);
    let out = d.frame();
    assert_eq!(out.cursor, CursorIcon::Grabbing);
    assert_eq!(d.app.hovered_target, Some(2));
    let (rx, ry) = d.app.last_relative.expect("normalized relative coords");
    assert!((0.3..=0.7).contains(&rx) && (0.3..=0.7).contains(&ry));

    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    assert_eq!(d.app.clicks, 1, "drag release does not fire click");
    assert_eq!(d.app.tabs, ["lib.rs", "Cargo.toml", "main.rs"]);
}

#[derive(Default)]
struct InDialog {
    name: String,
    opened: bool,
    dropped: bool,
}

impl App for InDialog {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !std::mem::replace(&mut self.opened, true) {
            ui.open_dialog("move");
        }
        ui.dialog("move").title("Move").children(|ui| {
            let card = ui.button("Card").response();
            ui.drag_source(&card, || 1_u8);
            ui.text_input(&mut self.name).w(200);
            let bin = ui.button("Bin").response();
            self.dropped |= ui.drop_target::<u8>(&bin).drop().is_some();
        });
    }
}

#[test]
fn escape_cancels_a_drag_and_leaves_the_dialog_it_is_in() {
    let mut d = Driver::new(InDialog::default());
    let (card, bin) = (
        center(&d.node(Role::Button, "Card")),
        center(&d.node(Role::Button, "Bin")),
    );
    d.ctx.input.pointer = Some(card);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    d.ctx.input.pointer = Some(center(&d.first(Role::TextInput)));
    assert_eq!(
        d.frame().cursor,
        CursorIcon::Grabbing,
        "over a text field too"
    );
    d.key(Key::Escape);
    d.ctx.input.pointer = Some(bin);
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    let open = d.nodes().iter().any(|(_, n)| n.role() == Role::Dialog);
    assert!(open && !d.app.dropped);
}

#[test]
fn releasing_outside_window_triggers_detach() {
    let mut d = Driver::with_size(TabsApp::default(), 500.0, 200.0);
    let from = center(&d.node(Role::Button, "lib.rs"));

    d.ctx.input.pointer = Some(from);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    // Move past threshold, then outside the window bounds.
    d.ctx.input.pointer = Some((-20.0, 50.0));
    d.frame();
    assert!(d.app.outside_dragging);

    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    assert_eq!(d.app.detached, Some("lib.rs"));
    assert_eq!(d.app.tabs, ["main.rs", "Cargo.toml"]);
}

#[derive(Default)]
struct Rows {
    first: f32,
}

impl App for Rows {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.scroll().h(100).w(200).children(|ui| {
            for i in 0..20 {
                let row = ui.key(i, |ui| {
                    ui.button(format_args!("Row {i}")).w_fill().response()
                });
                ui.drag_source(&row, || i);
                if i == 0 {
                    self.first = row.rect().y;
                }
            }
        });
    }
}

#[test]
fn a_drag_near_the_edge_of_a_scroll_area_scrolls_it_to_the_end() {
    let mut d = Driver::new(Rows::default());
    let mut now = Instant::now();
    d.ctx.input.time = Some(now);
    let row = center(&d.node(Role::Button, "Row 0"));
    d.ctx.input.pointer = Some(row);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    let top = d.app.first;
    d.ctx.input.pointer = Some((row.0, 95.0));
    let mut frames = 0;
    while d.frame().repaint && frames < 200 {
        now += Duration::from_millis(16);
        d.ctx.input.time = Some(now);
        frames += 1;
    }
    let last = d.node(Role::Button, "Row 19").bounds().unwrap();
    assert!(
        d.app.first < top && last.y1 <= 100.5,
        "scrolled to the end in {frames} frames"
    );
    assert!(
        frames > 1 && frames < 200,
        "frames come while it scrolls, and stop at the end"
    );
}

struct Tasks {
    tasks: Vec<&'static str>,
    moves: Vec<(usize, usize)>,
}

impl App for Tasks {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let moved = ui.reorderable(&mut self.tasks, |task| *task).w_fill().show(|ui, task, _| {
            ui.row().h(30).children(|ui| {
                ui.text(*task);
            });
        });
        self.moves.extend(moved);
    }
}

/// The middle of the item showing `task`.
fn task(d: &Driver<Tasks>, task: &str) -> (f32, f32) {
    let found = d.nodes().into_iter().find(|(_, n)| n.value() == Some(task));
    center(&found.expect("a task").1)
}

fn tasks() -> Driver<Tasks> {
    Driver::new(Tasks {
        tasks: vec!["A", "B", "C", "D"],
        moves: Vec::new(),
    })
}

/// An item dragged past the middle of the items after it takes their place when let go, not
/// before; Escape puts it back, and carrying ends if the item is removed.
#[test]
fn a_dragged_item_moves_past_the_middle_of_its_neighbors() {
    let mut d = tasks();
    let a = task(&d, "A");
    d.ctx.input.pointer = Some(a);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    // Its bottom passes the middles of B and C, not of D.
    d.ctx.input.pointer = Some((a.0, a.1 + 50.0));
    d.frame();
    d.frame();
    assert_eq!(d.app.tasks, ["A", "B", "C", "D"], "moved only when let go");
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    assert_eq!(
        (d.app.tasks.as_slice(), d.app.moves.as_slice()),
        (&["B", "C", "A", "D"][..], &[(0, 2)][..])
    );

    let a = task(&d, "A");
    d.ctx.input.pointer = Some(a);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    d.ctx.input.pointer = Some((a.0, a.1 - 60.0));
    d.frame();
    d.key(Key::Escape);
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    assert_eq!(d.app.tasks, ["B", "C", "A", "D"]);

    // The application may remove the item it carries.
    let c = task(&d, "C");
    d.ctx.input.pointer = Some(c);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    d.ctx.input.pointer = Some((c.0, c.1 + 40.0));
    d.frame();
    d.app.tasks.retain(|&task| task != "C");
    d.frame();
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    assert_eq!(d.app.tasks, ["B", "A", "D"]);
}

/// Each item takes focus, Alt with an arrow moves it, and screen readers know its place.
#[test]
fn alt_and_an_arrow_move_the_focused_item() {
    let mut d = tasks();
    let c = task(&d, "C");
    d.click_at(c);
    d.ctx.input.shortcuts.push(Shortcut::new(Key::Up).alt());
    d.key(Key::Up);
    assert_eq!(
        (d.app.tasks.as_slice(), d.app.moves.as_slice()),
        (&["A", "C", "B", "D"][..], &[(2, 1)][..])
    );
    assert_eq!(d.first(Role::List).size_of_set(), Some(4));
}
