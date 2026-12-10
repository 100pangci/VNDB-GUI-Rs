//! Nested submenus in menu bars, context menus, dropdown menus and popovers.

use std::time::{Duration, Instant};

use crate::common::{Driver, center};
use cpui::accesskit::Role;
use cpui::{App, Key, Style, Ui};

#[derive(Default)]
struct MenuApp {
    open: Vec<&'static str>,
    chosen: Option<&'static str>,
    wrap: bool,
}

impl App for MenuApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.open.clear();
        ui.menu_bar().children(|ui| {
            let file = ui.menu("File").children(|ui| {
                if ui.menu_item("New").clicked() {
                    self.chosen = Some("New");
                }
                let recent = ui.submenu("Open Recent").children(|ui| {
                    if ui.menu_item("main.rs").clicked() {
                        self.chosen = Some("main.rs");
                    }
                    let older = ui.submenu("Older").children(|ui| {
                        if ui.menu_item("archive.rs").clicked() {
                            self.chosen = Some("archive.rs");
                        }
                        if ui.menu_item("Wrap").checked(self.wrap).clicked() {
                            self.wrap = !self.wrap;
                        }
                    });
                    if older.is_some() {
                        self.open.push("Older");
                    }
                });
                if recent.is_some() {
                    self.open.push("Open Recent");
                }
                let export = ui.submenu("Export").children(|ui| {
                    if ui.menu_item("PDF").clicked() {
                        self.chosen = Some("PDF");
                    }
                });
                if export.is_some() {
                    self.open.push("Export");
                }
                let locked = ui.submenu("Locked").disabled(true).children(|ui| {
                    ui.menu_item("Hidden");
                });
                if locked.is_some() {
                    self.open.push("Locked");
                }
            });
            if file.is_some() {
                self.open.push("File");
            }
            let edit = ui.menu("Edit").children(|ui| {
                if ui.menu_item("Undo").clicked() {
                    self.chosen = Some("Undo");
                }
            });
            if edit.is_some() {
                self.open.push("Edit");
            }
        });
        ui.column().p(20).children(|ui| {
            ui.text("Document");
        });
    }
}

fn menu_app() -> Driver<MenuApp> {
    Driver::with_size(MenuApp::default(), 700.0, 400.0)
}

fn hover<A: App>(d: &mut Driver<A>, label: &str) {
    hover_at(d, center(&d.node(Role::MenuItem, label)));
}

fn hover_at<A: App>(d: &mut Driver<A>, at: (f32, f32)) {
    d.ctx.input.pointer = Some(at);
    d.frame();
    d.frame();
}

fn focused_label<A: App>(d: &Driver<A>) -> Option<String> {
    let tree = d.ctx.accessibility();
    tree.nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .and_then(|(_, n)| n.label().map(str::to_owned))
}

#[test]
fn hovering_opens_a_submenu_that_crossing_other_rows_keeps_open() {
    let mut d = menu_app();
    let mut now = Instant::now();
    d.ctx.input.time = Some(now);
    d.click(Role::MenuItem, "File");
    hover(&mut d, "Locked");
    assert_eq!(d.app.open, ["File"], "a disabled submenu does not open");
    // The arrow is at the end of the row.
    let row = d.node(Role::MenuItem, "Open Recent").bounds().unwrap();
    hover_at(
        &mut d,
        (row.x1 as f32 - 13.0, (row.y0 + row.y1) as f32 / 2.0),
    );
    assert_eq!(d.app.open, ["Open Recent", "File"]);
    // A row crossed on the way keeps it; one rested on takes over.
    for (row, after) in [("Export", &["Export", "File"][..]), ("New", &["File"][..])] {
        hover(&mut d, row);
        assert_ne!(d.app.open, after, "{row} only crossed");
        now += Duration::from_millis(300);
        assert_eq!(
            d.frame().wake,
            Some(now),
            "a frame is due when {row} takes over"
        );
        d.ctx.input.time = Some(now);
        d.frame();
        assert_eq!(d.app.open, after, "{row} rested on");
    }
}

#[test]
fn choosing_in_deep_submenu_closes_whole_chain_while_checked_keeps_it_open() {
    let mut d = menu_app();
    d.click(Role::MenuItem, "File");
    hover(&mut d, "Open Recent");
    hover(&mut d, "Older");
    assert_eq!(d.app.open, ["Older", "Open Recent", "File"]);

    // Clicking a checked item inside a nested submenu keeps the whole chain open.
    d.click(Role::MenuItemCheckBox, "Wrap");
    d.frame();
    assert!(d.app.wrap);
    assert_eq!(d.app.open, ["Older", "Open Recent", "File"]);

    // Clicking a leaf item closes all three levels.
    d.click(Role::MenuItem, "archive.rs");
    d.frame();
    assert_eq!(d.app.chosen, Some("archive.rs"));
    assert!(d.app.open.is_empty());
}

#[test]
fn right_opens_submenu_and_left_or_escape_closes_one_level_at_a_time() {
    let mut d = menu_app();
    d.click(Role::MenuItem, "File");
    // Move to "Open Recent" (second item).
    d.key(Key::Down);
    d.key(Key::Down);
    assert_eq!(focused_label(&d).as_deref(), Some("Open Recent"));

    // Right opens the submenu instead of switching to Edit, and focuses its first item.
    d.key(Key::Right);
    assert_eq!(d.app.open, ["Open Recent", "File"]);
    assert_eq!(focused_label(&d).as_deref(), Some("main.rs"));

    // Navigate to nested "Older" and open it with Right.
    d.key(Key::Down);
    assert_eq!(focused_label(&d).as_deref(), Some("Older"));
    d.key(Key::Right);
    assert_eq!(d.app.open, ["Older", "Open Recent", "File"]);
    assert_eq!(focused_label(&d).as_deref(), Some("archive.rs"));

    // Left closes only "Older" and returns focus to its trigger.
    d.key(Key::Left);
    assert_eq!(d.app.open, ["Open Recent", "File"]);
    assert_eq!(focused_label(&d).as_deref(), Some("Older"));

    // Escape closes only "Open Recent" and returns focus to its trigger.
    d.key(Key::Escape);
    assert_eq!(d.app.open, ["File"]);
    assert_eq!(focused_label(&d).as_deref(), Some("Open Recent"));

    // With no submenu open, Left now cycles to Edit in the menu bar.
    d.key(Key::Left);
    assert_eq!(d.app.open, ["Edit"]);
}

#[derive(Default)]
struct PopoverSubmenu {
    chosen: Option<&'static str>,
}

impl App for PopoverSubmenu {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let trigger = ui.button("Actions").response();
            ui.popover(&trigger).children(|ui| {
                ui.submenu("Export").children(|ui| {
                    if ui.menu_item("SVG").clicked() {
                        self.chosen = Some("SVG");
                    }
                });
            });
        });
    }
}

#[test]
fn submenu_works_inside_popover() {
    let mut d = Driver::with_size(PopoverSubmenu::default(), 600.0, 300.0);
    d.click(Role::Button, "Actions");
    d.frame();
    hover(&mut d, "Export");
    d.click(Role::MenuItem, "SVG");
    d.frame();
    assert_eq!(d.app.chosen, Some("SVG"));
    assert!(
        !d.nodes().iter().any(|(_, n)| n.role() == Role::Menu),
        "popover and submenu closed after choosing"
    );
}
