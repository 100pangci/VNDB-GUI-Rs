//! Widget local state: per instance, kept across frames, dropped when no longer declared.

use crate::common::{Driver, rect_center};
use std::cell::Cell;
use std::rc::Rc;

use cpui::{App, Rect, Response, Ui, Widget};

struct Counter<'a> {
    count: &'a mut u32,
    rect: &'a mut Rect,
}

impl Widget for Counter<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let n = ui.local("n", || 0u32);
        let response = ui.button(format_args!("点了 {n} 次")).response();
        if response.clicked() {
            ui.local_mut("n", || 0u32, |n| *n += 1);
        }
        *self.count = ui.local("n", || 0u32);
        *self.rect = response.rect();
        response
    }
}

/// Counts its drops.
struct Guard(Rc<Cell<u32>>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[derive(Default)]
struct Page {
    counts: [u32; 2],
    rects: [Rect; 2],
    guard_shown: bool,
    dropped: Rc<Cell<u32>>,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let [a, b] = &mut self.counts;
        let [ra, rb] = &mut self.rects;
        ui.add(Counter { count: a, rect: ra });
        ui.add(Counter { count: b, rect: rb });
        if self.guard_shown {
            let dropped = self.dropped.clone();
            ui.local_mut("guard", || Guard(dropped), |_| {});
        }
    }
}

/// The page with its second frame built.
fn page() -> Driver<Page> {
    let mut d = Driver::with_size(Page::default(), 300.0, 200.0);
    d.frame();
    d
}

fn click(d: &mut Driver<Page>, r: Rect) {
    d.click_at(rect_center(r));
    d.frame();
}

#[test]
fn each_instance_keeps_its_own_state_across_frames() {
    let mut d = page();
    let first = d.app.rects[0];
    click(&mut d, first);
    click(&mut d, first);
    assert_eq!(d.app.counts, [2, 0]);
    let second = d.app.rects[1];
    click(&mut d, second);
    for _ in 0..5 {
        d.frame();
    }
    assert_eq!(d.app.counts, [2, 1]);
}

#[test]
fn state_is_dropped_once_it_is_no_longer_declared() {
    let mut d = page();
    d.app.guard_shown = true;
    d.frame();
    d.frame();
    assert_eq!(d.app.dropped.get(), 0, "kept while declared");
    d.app.guard_shown = false;
    d.frame();
    assert_eq!(d.app.dropped.get(), 1, "dropped once no longer declared");
    d.frame();
    assert_eq!(d.app.dropped.get(), 1);
}
