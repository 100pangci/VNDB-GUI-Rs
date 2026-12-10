//! Pagination: a controlled page, ends that disable, and the keyboard.

use crate::common::Driver;
use cpui::accesskit::Role;
use cpui::{App, Key, Ui};

#[derive(Default)]
struct Pages {
    page: usize,
    pages: usize,
    simple: bool,
    changes: usize,
}

impl App for Pages {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let pagination = ui.pagination(&mut self.page, self.pages);
        let pagination = if self.simple {
            pagination.simple()
        } else {
            pagination
        };
        if pagination.changed() {
            self.changes += 1;
        }
    }
}

fn pages(page: usize, pages: usize) -> Driver<Pages> {
    Driver::new(Pages {
        page,
        pages,
        ..Pages::default()
    })
}

fn simple(page: usize, pages: usize) -> Driver<Pages> {
    Driver::new(Pages {
        page,
        pages,
        simple: true,
        ..Pages::default()
    })
}

fn buttons(d: &Driver<Pages>) -> usize {
    d.nodes().iter().filter(|(_, node)| node.role() == Role::Button).count()
}

#[test]
fn a_pick_changes_the_page_once() {
    let mut d = pages(0, 10);
    d.click(Role::Button, "Page 3");
    assert_eq!((d.app.page, d.app.changes), (2, 1));
    // The frame after, and the current page, report nothing more.
    d.frame();
    d.click(Role::Button, "Page 3, current");
    assert_eq!(d.app.changes, 1);
    d.click(Role::Button, "Next page");
    d.click(Role::Button, "Previous page");
    d.click(Role::Button, "Previous page");
    assert_eq!((d.app.page, d.app.changes), (1, 4));
}

#[test]
fn the_ends_disable_and_a_page_past_the_end_shows_as_the_last() {
    let first = pages(0, 10);
    assert!(first.node(Role::Button, "Previous page").is_disabled());
    assert!(!first.node(Role::Button, "Next page").is_disabled());
    let last = pages(20, 10);
    assert!(last.node(Role::Button, "Next page").is_disabled());
    assert!(!last.node(Role::Button, "Previous page").is_disabled());
    assert_eq!(
        last.node(Role::Group, "Pagination").value(),
        Some("Page 10")
    );
}

#[test]
fn the_keyboard_stays_on_a_button_as_the_page_changes() {
    // The button of the page picked keeps the focus, though pages shift under the others.
    let mut d = pages(5, 10);
    d.click(Role::Button, "Page 7");
    d.key(Key::Space);
    assert_eq!((d.app.page, d.app.changes), (6, 1));
    // The next button keeps it, and pages again.
    let mut d = pages(0, 10);
    d.click(Role::Button, "Next page");
    d.key(Key::Space);
    assert_eq!(d.app.page, 2);
    // At an end the button disables, and the focus moves to the page reached: Tab goes on from
    // there, rather than from a button that no longer takes it.
    let mut d = pages(1, 10);
    d.click(Role::Button, "Previous page");
    d.key(Key::Tab);
    d.key(Key::Space);
    assert_eq!(d.app.page, 1);
    let mut d = pages(8, 10);
    d.click(Role::Button, "Next page");
    d.ctx.input.shift = true;
    d.key(Key::Tab);
    d.ctx.input.shift = false;
    d.key(Key::Space);
    assert_eq!(d.app.page, 8);
    // The same in the simple form, where the other button takes the focus.
    let mut d = simple(3, 5);
    d.click(Role::Button, "Next page");
    d.key(Key::Space);
    assert_eq!(d.app.page, 3);
    let mut d = simple(1, 2);
    d.click(Role::Button, "Previous page");
    d.key(Key::Space);
    assert_eq!(d.app.page, 1);
}

#[test]
fn the_simple_form_shows_the_page_and_the_count() {
    let mut d = simple(2, 5);
    assert!(d.nodes().iter().any(|(_, node)| node.value() == Some("3 / 5")));
    assert_eq!(buttons(&d), 2);
    d.click(Role::Button, "Next page");
    assert_eq!((d.app.page, d.app.changes), (3, 1));
}
