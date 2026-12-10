//! Trees.

use std::collections::BTreeSet;

use crate::common::{Driver, center};
use cpui::accesskit::{Node, Role};
use cpui::{App, Key, Ui};

#[derive(Default)]
struct Files {
    selected: Option<&'static str>,
    /// Inserts an item before `src`: open state follows values, not positions.
    extra: bool,
    log: Log,
}

#[derive(Default)]
struct Log {
    changes: u32,
    opened: Option<&'static str>,
    /// Items declared this pass.
    built: Vec<&'static str>,
}

fn leaf(tree: &mut cpui::TreeUi<'_, '_, &'static str>, log: &mut Log, value: &'static str) {
    log.built.push(value);
    let r = tree.item(value, value).show();
    log.changes += u32::from(r.changed());
    if r.submitted() {
        log.opened = Some(value);
    }
}

impl App for Files {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (extra, log) = (self.extra, &mut self.log);
        log.built.clear();
        ui.column().p(10).w(300).children(|ui| {
            ui.tree(&mut self.selected).children(|tree| {
                if extra {
                    leaf(tree, log, "new.txt");
                }
                let r = tree.item("src", "src").children(|tree| {
                    leaf(tree, log, "main.rs");
                    leaf(tree, log, "lib.rs");
                });
                log.changes += u32::from(r.changed());
                leaf(tree, log, "README.md");
            });
        });
    }
}

impl Driver<Files> {
    fn item(&self, label: &str) -> Node {
        self.node(Role::TreeItem, label)
    }

    fn click_item(&mut self, label: &str) {
        let b = self.item(label).bounds().unwrap();
        self.click_at(((b.x0 + 60.0) as f32, ((b.y0 + b.y1) / 2.0) as f32));
    }

    fn click_arrow(&mut self, label: &str) {
        let b = self.item(label).bounds().unwrap();
        self.click_at(((b.x0 + 12.0) as f32, ((b.y0 + b.y1) / 2.0) as f32));
    }
}

#[test]
fn clicking_selects_and_the_arrow_expands() {
    let mut d = Driver::new(Files::default());
    assert_eq!(
        d.app.log.built,
        ["README.md"],
        "children are not declared while collapsed"
    );
    d.click_item("src");
    assert_eq!((d.app.selected, d.app.log.changes), (Some("src"), 1));
    assert_eq!(
        d.app.log.built,
        ["README.md"],
        "clicking the label selects without expanding"
    );
    d.click_arrow("src");
    assert_eq!(d.app.log.built, ["main.rs", "lib.rs", "README.md"]);
    assert_eq!(
        d.app.selected,
        Some("src"),
        "clicking the arrow keeps the selection"
    );
    d.click_item("lib.rs");
    assert_eq!((d.app.selected, d.app.log.changes), (Some("lib.rs"), 2));
    d.click_item("lib.rs");
    assert_eq!(d.app.log.changes, 2);
}

#[test]
fn double_click_toggles_a_branch_and_activates_an_item() {
    let mut d = Driver::new(Files::default());
    d.click_item("src");
    d.click_item("src");
    assert_eq!(d.app.log.built, ["main.rs", "lib.rs", "README.md"]);
    d.click_item("README.md");
    d.click_item("README.md");
    assert_eq!(d.app.log.opened, Some("README.md"));
}

#[test]
fn expansion_follows_the_value_not_the_position() {
    let mut d = Driver::new(Files::default());
    d.click_arrow("src");
    assert!(d.app.log.built.contains(&"main.rs"));
    d.app.extra = true;
    d.frame();
    assert_eq!(
        d.app.log.built,
        ["new.txt", "main.rs", "lib.rs", "README.md"]
    );
}

#[test]
fn arrow_keys_follow_the_tree_pattern() {
    let mut d = Driver::new(Files::default());
    d.click_item("src");
    d.key(Key::Right);
    assert_eq!(d.app.log.built, ["main.rs", "lib.rs", "README.md"]);
    assert_eq!(d.app.selected, Some("src"));
    d.key(Key::Right);
    assert_eq!(d.app.selected, Some("main.rs"));
    d.key(Key::Down);
    assert_eq!(d.app.selected, Some("lib.rs"));
    d.key(Key::End);
    assert_eq!(d.app.selected, Some("README.md"));
    d.key(Key::Up);
    assert_eq!(d.app.selected, Some("lib.rs"));
    d.key(Key::Left);
    assert_eq!(d.app.selected, Some("src"));
    d.key(Key::Left);
    assert_eq!(d.app.log.built, ["README.md"]);
    d.key(Key::Home);
    assert_eq!(d.app.selected, Some("src"));
    d.key(Key::Down);
    d.key(Key::Enter);
    assert_eq!(d.app.log.opened, Some("README.md"));
}

#[test]
fn assistive_technology_sees_levels_selection_and_expansion() {
    let mut d = Driver::new(Files::default());
    d.click_arrow("src");
    d.click_item("main.rs");
    let src = d.item("src");
    assert_eq!(src.is_expanded(), Some(true));
    assert_eq!(src.level(), Some(0));
    assert_eq!(src.is_selected(), Some(false));
    let main = d.item("main.rs");
    assert_eq!(main.level(), Some(1));
    assert_eq!(main.is_selected(), Some(true));
    assert_eq!(
        main.is_expanded(),
        None,
        "an item without children reports no expanded state"
    );
    let nodes = d.ctx.accessibility().nodes;
    assert!(nodes.iter().any(|(_, n)| n.role() == Role::Tree));
}

/// A hundred folders of a hundred files in a scroll area; the first folder starts open.
#[derive(Default)]
struct Long {
    selected: Option<(usize, Option<usize>)>,
}

impl App for Long {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().p(10).w(300).children(|ui| {
            ui.scroll().h(200).children(|ui| {
                ui.tree(&mut self.selected).children(|tree| {
                    for f in 0..100 {
                        let folder = tree.item((f, None), format_args!("Folder {f}"));
                        folder.default_open(f == 0).children(|tree| {
                            for i in 0..100 {
                                tree.item((f, Some(i)), format_args!("File {f}.{i}")).show();
                            }
                        });
                    }
                });
            });
        });
    }
}

impl Driver<Long> {
    fn built(&self) -> Vec<String> {
        let items = self.nodes().into_iter().filter(|(_, n)| n.role() == Role::TreeItem);
        items.filter_map(|(_, n)| n.label().map(str::to_owned)).collect()
    }

    /// Whether `label` is built and inside the scroll area.
    fn in_view(&self, label: &str) -> bool {
        let built = self.nodes().into_iter().find(|(_, n)| n.label() == Some(label));
        built
            .and_then(|(_, n)| n.bounds())
            .is_some_and(|b| b.y0 >= 10.0 && b.y1 <= 210.0)
    }
}

#[test]
fn a_long_tree_builds_only_the_rows_near_view() {
    let mut d = Driver::new(Long::default());
    let built = d.built();
    assert!(d.in_view("Folder 0") && d.in_view("File 0.0"));
    assert!(built.len() < 60, "built {} rows", built.len());

    // One frame scrolls to the end, and the rows there are built in it. The scroll area is as
    // wide as the labels, so the pointer stays near its left edge.
    d.ctx.input.pointer = Some((40.0, 100.0));
    d.ctx.input.scroll = 1.0e9;
    d.frame();
    assert!(d.in_view("Folder 99"), "{:?}", d.built());
    assert!(d.built().len() < 60);
}

#[test]
fn the_keyboard_reaches_rows_that_were_not_built() {
    let mut d = Driver::new(Long::default());
    d.click(Role::TreeItem, "File 0.1");
    d.key(Key::End);
    assert_eq!(d.app.selected, Some((99, None)));
    assert!(
        d.in_view("Folder 99"),
        "the focused row is built and scrolled to"
    );
    d.key(Key::Home);
    assert_eq!(d.app.selected, Some((0, None)));
    assert!(d.in_view("Folder 0"));
}

#[derive(Default)]
struct MultiFiles {
    last: Option<&'static str>,
    picked: BTreeSet<&'static str>,
    changes: u32,
}

impl App for MultiFiles {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let changes = &mut self.changes;
        ui.column().p(10).w(300).children(|ui| {
            ui.tree(&mut self.last).selection(&mut self.picked).children(|tree| {
                let r = tree.item("src", "src").default_open(true).children(|tree| {
                    *changes += u32::from(tree.item("main.rs", "main.rs").show().changed());
                    *changes += u32::from(tree.item("lib.rs", "lib.rs").show().changed());
                });
                *changes += u32::from(r.changed());
                *changes += u32::from(tree.item("Cargo.toml", "Cargo.toml").show().changed());
                *changes += u32::from(tree.item("README.md", "README.md").show().changed());
            });
        });
    }
}

fn click(d: &mut Driver<MultiFiles>, label: &str, command: bool, shift: bool) {
    (d.ctx.input.command, d.ctx.input.shift) = (command, shift);
    d.click(Role::TreeItem, label);
    (d.ctx.input.command, d.ctx.input.shift) = (false, false);
}

fn secondary_click(d: &mut Driver<MultiFiles>, label: &str) {
    d.ctx.input.pointer = Some(center(&d.node(Role::TreeItem, label)));
    d.ctx.input.secondary = true;
    d.frame();
}

fn picked(d: &Driver<MultiFiles>) -> Vec<&'static str> {
    d.app.picked.iter().copied().collect()
}

#[test]
fn multi_select_clicks_toggle_with_command_and_extend_with_shift() {
    // An item no row shows, as in a closed branch, leaves the selection on a click.
    let mut d = Driver::new(MultiFiles {
        picked: ["hidden"].into(),
        ..MultiFiles::default()
    });
    // Display order: src, main.rs, lib.rs, Cargo.toml, README.md.
    click(&mut d, "main.rs", false, false);
    assert_eq!((picked(&d), d.app.last), (vec!["main.rs"], Some("main.rs")));

    // Command-click toggles another item on, then off.
    click(&mut d, "Cargo.toml", true, false);
    assert_eq!(picked(&d), ["Cargo.toml", "main.rs"]);
    click(&mut d, "Cargo.toml", true, false);
    assert_eq!(picked(&d), ["main.rs"]);

    // Shift-click extends from the last non-Shift anchor (Cargo.toml) down to README.md, and
    // replaces the rest.
    d.app.picked.insert("hidden");
    click(&mut d, "README.md", false, true);
    assert_eq!(picked(&d), ["Cargo.toml", "README.md"]);
    // Shift-click above the anchor selects upward from Cargo.toml to src.
    click(&mut d, "src", false, true);
    assert_eq!(picked(&d), ["Cargo.toml", "lib.rs", "main.rs", "src"]);
    assert_eq!(d.node(Role::TreeItem, "lib.rs").is_selected(), Some(true));
    assert_eq!(
        d.node(Role::TreeItem, "README.md").is_selected(),
        Some(false)
    );

    // Plain click collapses back to one item.
    click(&mut d, "README.md", false, false);
    assert_eq!(
        (picked(&d), d.app.last),
        (vec!["README.md"], Some("README.md"))
    );
}

#[test]
fn multi_select_keyboard_extends_selects_all_and_keeps_one_tab_stop() {
    let mut d = Driver::new(MultiFiles::default());
    click(&mut d, "main.rs", false, false);
    d.ctx.input.shift = true;
    d.key(Key::Down);
    d.key(Key::Down);
    assert_eq!(
        (picked(&d), d.app.last),
        (vec!["Cargo.toml", "lib.rs", "main.rs"], Some("Cargo.toml"))
    );
    d.key(Key::Up);
    assert_eq!(
        (picked(&d), d.app.last),
        (vec!["lib.rs", "main.rs"], Some("lib.rs"))
    );
    d.ctx.input.shift = false;

    // Plain arrow collapses back to one item.
    d.key(Key::Down);
    assert_eq!(picked(&d), ["Cargo.toml"]);

    // Command + A selects all visible items; repeating it reports no change.
    d.key(Key::SelectAll);
    assert_eq!(
        picked(&d),
        ["Cargo.toml", "README.md", "lib.rs", "main.rs", "src"]
    );
    let changes = d.app.changes;
    d.key(Key::SelectAll);
    d.frame();
    assert_eq!(d.app.changes, changes);

    // Only one item in the tree stays a Tab stop even with 5 items selected.
    d.click_at((290.0, 290.0));
    d.key(Key::Tab);
    let first_focus = d.ctx.accessibility().focus;
    d.key(Key::Tab);
    let second_focus = d.ctx.accessibility().focus;
    assert_eq!(
        first_focus, second_focus,
        "Tab wraps over the single stop instead of stepping through every selected tree item"
    );
}

#[test]
fn multi_select_secondary_click_preserves_existing_selection() {
    let mut d = Driver::new(MultiFiles::default());
    click(&mut d, "src", false, false);
    click(&mut d, "lib.rs", false, true);
    assert_eq!(picked(&d), ["lib.rs", "main.rs", "src"]);

    // Right-clicking an item already inside the selection keeps all three selected.
    secondary_click(&mut d, "main.rs");
    assert_eq!(picked(&d), ["lib.rs", "main.rs", "src"]);

    // Right-clicking outside the selection selects only that item.
    secondary_click(&mut d, "README.md");
    assert_eq!(
        (picked(&d), d.app.last),
        (vec!["README.md"], Some("README.md"))
    );
}

#[test]
fn multi_select_reaches_culled_rows_in_a_long_tree() {
    #[derive(Default)]
    struct LongMulti {
        last: Option<(usize, Option<usize>)>,
        picked: BTreeSet<(usize, Option<usize>)>,
    }
    impl App for LongMulti {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().p(10).w(300).children(|ui| {
                ui.scroll().h(200).children(|ui| {
                    ui.tree(&mut self.last).selection(&mut self.picked).children(|tree| {
                        for f in 0..40 {
                            tree.item((f, None), format_args!("Folder {f}")).show();
                        }
                    });
                });
            });
        }
    }

    let mut d = Driver::new(LongMulti::default());
    d.click(Role::TreeItem, "Folder 1");
    d.ctx.input.shift = true;
    d.key(Key::End);
    d.ctx.input.shift = false;
    assert_eq!(d.app.picked.len(), 39);
    assert!(d.app.picked.contains(&(1, None)));
    assert!(d.app.picked.contains(&(39, None)));
    assert!(!d.app.picked.contains(&(0, None)));

    d.key(Key::SelectAll);
    assert_eq!(d.app.picked.len(), 40);
}

/// The app keeps what is expanded, in a tree and in a collapsible section.
#[derive(Default)]
struct Kept {
    selected: Option<u8>,
    folders: BTreeSet<u8>,
    section: bool,
}

impl App for Kept {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let tree = ui.tree(&mut self.selected).expanded(&mut self.folders);
        tree.children(|tree| {
            tree.item(1, "src").children(|tree| {
                tree.item(2, "main.rs").show();
            });
        });
        ui.collapsible("Advanced").open(&mut self.section).children(|ui| {
            ui.text("Port");
        });
    }
}

#[test]
fn the_app_keeps_and_changes_what_is_expanded() {
    let mut d = Driver::new(Kept::default());
    let shows = |d: &Driver<Kept>, label: &str| {
        let nodes = d.nodes();
        nodes.iter().any(|(_, n)| n.label() == Some(label) || n.value() == Some(label))
    };
    // Right opens the folder, and a click the section.
    d.key(Key::Tab);
    d.key(Key::Right);
    d.click(Role::Button, "Advanced");
    assert_eq!((d.app.folders.contains(&1), d.app.section), (true, true));
    assert!(shows(&d, "main.rs") && shows(&d, "Port"));
    d.app.folders.clear();
    d.app.section = false;
    d.frame();
    d.frame();
    assert!(!shows(&d, "main.rs") && !shows(&d, "Port"));
}
