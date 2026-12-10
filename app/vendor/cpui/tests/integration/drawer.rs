//! Drawers: panels from the bottom of the window, closed by dragging them down.

use crate::common::Driver;
use cpui::accesskit::Role;
use cpui::{App, Key, Ui};

#[derive(Default)]
struct Drawn {
    shown: bool,
    dismissed: u32,
}

impl App for Drawn {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.button("Open").clicked() {
            ui.open_dialog("drawer");
        }
        let drawer = ui.drawer("drawer").title("Move goal");
        self.shown = drawer.children(|ui| drop(ui.button("Submit"))).is_some();
        self.dismissed += u32::from(ui.dialog_dismissed("drawer"));
    }
}

#[test]
fn a_drawer_closes_when_dragged_far_enough_down() {
    let mut d = Driver::new(Drawn::default());
    d.click(Role::Button, "Open");
    d.frame();
    assert!(d.app.shown);
    let panel = d.node(Role::Dialog, "Move goal").bounds().unwrap();
    let grip = (200.0, panel.y0 as f32 + 8.0);
    let hold = |d: &mut Driver<Drawn>, by: f32| {
        d.ctx.input.pointer = Some(grip);
        d.frame();
        (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
        d.frame();
        d.ctx.input.pointer = Some((grip.0, grip.1 + by));
        d.frame();
    };
    let release = |d: &mut Driver<Drawn>, cancel: bool| {
        (d.ctx.input.released, d.ctx.input.down, d.ctx.input.cancel) = (true, false, cancel);
        d.frame();
        d.frame();
    };
    // A little way, and it stays.
    hold(&mut d, 10.0);
    release(&mut d, false);
    assert!(d.app.shown);
    // Most of its height, and it goes when let go, even outside the window, but not before.
    hold(&mut d, 200.0);
    d.ctx.input.pointer = None;
    d.frame();
    assert!(d.app.shown);
    release(&mut d, false);
    assert!(!d.app.shown);
    assert_eq!(d.app.dismissed, 1);
    // A cancelled drag keeps it open, and Escape closes it.
    d.click(Role::Button, "Open");
    d.frame();
    hold(&mut d, 200.0);
    release(&mut d, true);
    assert!(d.app.shown);
    d.key(Key::Escape);
    d.frame();
    assert!(!d.app.shown);
    assert_eq!(d.app.dismissed, 2);
}
