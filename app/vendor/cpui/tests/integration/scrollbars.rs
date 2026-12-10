//! When scrollbars show, the room they keep, and areas that come to rest on a child.

use std::time::{Duration, Instant};

use crate::common::Driver;
use cpui::accesskit::Role;
use cpui::{App, Scrollbar, Ui};

/// Rows with a button at their far edge in a 200 × 100 area at the top left, or a list of them.
#[derive(Default)]
struct Rows {
    show: Scrollbar,
    gutter: bool,
    snap: bool,
    list: bool,
    /// An offset to set from code once, and the one read.
    set: Option<f32>,
    offset: f32,
}

impl App for Rows {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let row = |ui: &mut Ui<'_>, n: usize| {
            ui.row().w_fill().h(40).justify_between().children(|ui| {
                ui.text(format_args!("Row {n}"));
                ui.button(format_args!("Remove {n}")).w(24);
            });
        };
        let area = if self.list {
            let mut list = ui.list(30).row_height(40).w(200).h(100).scrollbar(self.show);
            if self.gutter {
                list = list.scrollbar_gutter();
            }
            if self.snap {
                list = list.snap_start();
            }
            list.show(row)
        } else {
            let area = ui.scroll().w(200).h(100).scrollbar(self.show);
            let area = area.when(self.gutter, |a| a.scrollbar_gutter());
            let area = area.when(self.snap, |a| a.snap_start());
            area.children_with_response(|ui| (0..30).for_each(|n| row(ui, n))).1
        };
        if let Some(offset) = self.set.take() {
            ui.set_scroll_offset(&area, offset);
        }
        self.offset = ui.scroll_offset(&area);
    }
}

fn rows(show: Scrollbar, gutter: bool) -> Driver<Rows> {
    let mut d = Driver::new(Rows {
        show,
        gutter,
        ..Rows::default()
    });
    d.frame();
    d
}

/// The pixel at the top of the right edge, where the thumb is drawn, with the pointer at `at`,
/// `ms` into the test.
fn edge_pixel(d: &mut Driver<Rows>, at: (f32, f32), ms: u64) -> u32 {
    d.ctx.input.pointer = Some(at);
    d.ctx.input.time = Some(start() + Duration::from_millis(ms));
    d.frame();
    let snap = d.r.snapshot();
    snap.pixels[(10 * snap.width + 196) as usize]
}

/// A clock all drivers of a test share.
fn start() -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Whether the thumb is drawn, the pointer at `at`, `ms` into the test: the edge differs from the
/// same rows, scrolled as far, without a scrollbar. The pointer stays off the buttons, which it
/// would light.
fn thumb_shown(d: &mut Driver<Rows>, at: (f32, f32), ms: u64) -> bool {
    let shown = edge_pixel(d, at, ms);
    let mut bare = rows(Scrollbar::Never, d.app.gutter);
    (bare.ctx.input.pointer, bare.ctx.input.scroll) = (Some((50.0, 40.0)), d.app.offset);
    bare.frame();
    shown != edge_pixel(&mut bare, (300.0, 40.0), ms)
}

#[test]
fn scrollbars_show_as_asked_and_a_gutter_keeps_the_far_edge_clear() {
    // Over the area, and a moment after the pointer leaves.
    let mut hover = rows(Scrollbar::Hover, false);
    assert!(thumb_shown(&mut hover, (50.0, 40.0), 1000));
    assert!(thumb_shown(&mut hover, (300.0, 40.0), 1300));
    assert!(!thumb_shown(&mut hover, (300.0, 40.0), 2000));

    // At the edge where it can be grabbed, or while scrolling, a trackpad's too.
    let mut scroll = rows(Scrollbar::Scroll, false);
    assert!(!thumb_shown(&mut scroll, (50.0, 40.0), 1000));
    scroll.ctx.input.scroll = 30.0;
    assert!(thumb_shown(&mut scroll, (50.0, 40.0), 1100));
    assert!(!thumb_shown(&mut scroll, (50.0, 40.0), 2000));
    // Coming to the edge, short of the bar itself, is a change a window redraws for.
    scroll.ctx.input.pointer = Some((188.0, 40.0));
    assert!(scroll.ctx.hover_changed());
    assert!(thumb_shown(&mut scroll, (195.0, 40.0), 2100));
    scroll.ctx.input.pointer = Some((195.0, 20.0));
    scroll.frame();
    assert!(scroll.ctx.pointer_grabbed(), "the bar takes its own drag");

    assert!(thumb_shown(
        &mut rows(Scrollbar::Auto, false),
        (300.0, 40.0),
        1000
    ));

    // Never shown, the edge belongs to the rows, and the wheel still scrolls.
    let mut never = rows(Scrollbar::Never, false);
    never.ctx.input.pointer = Some((196.0, 40.0));
    never.frame();
    assert!(!never.ctx.pointer_grabbed());
    never.ctx.input.scroll = 30.0;
    never.frame();
    never.frame();
    assert_eq!(never.app.offset, 30.0);

    // The buttons end before the bar, whether it shows or not.
    let mut kept = rows(Scrollbar::Hover, true);
    let edge = |d: &Driver<Rows>| d.node(Role::Button, "Remove 0").bounds().unwrap().x1;
    let outside = edge(&kept);
    assert!(thumb_shown(&mut kept, (196.0, 40.0), 1000));
    assert_eq!(edge(&kept), outside);
    assert!(outside <= 186.0, "{outside}");
    assert!(edge(&rows(Scrollbar::Hover, false)) > 190.0);
}

#[test]
fn snapping_areas_and_lists_rest_on_a_row_after_scrolling_and_a_fling_lands_on_one() {
    let frame_at = |d: &mut Driver<Rows>, ms: u64| {
        d.ctx.input.time = Some(start() + Duration::from_millis(ms));
        d.frame();
    };
    for list in [false, true] {
        let snapping = Rows {
            snap: true,
            list,
            ..Rows::default()
        };
        let mut d = Driver::new(snapping);
        (d.ctx.input.pointer, d.ctx.input.scroll) = (Some((50.0, 50.0)), 70.0);
        frame_at(&mut d, 0);
        // A trackpad's events, momentum too, come closer together than this: it waits.
        frame_at(&mut d, 50);
        assert_eq!(d.app.offset, 70.0, "list {list}");
        frame_at(&mut d, 400);
        frame_at(&mut d, 400);
        assert_eq!(d.app.offset, 80.0, "list {list}");
        // Code puts it where it says, between rows, and there it stays.
        d.app.set = Some(130.0);
        frame_at(&mut d, 500);
        frame_at(&mut d, 1000);
        assert_eq!(d.app.offset, 130.0, "list {list}");

        // A finger flicks up 16 px a frame, about 1000 px/s: it goes on to a row, never back.
        d.ctx.input.down = true;
        for frame in 0..8 {
            (d.ctx.input.scroll, d.ctx.input.touch_scroll) = (16.0, true);
            frame_at(&mut d, 2000 + frame * 16);
        }
        (d.ctx.input.released, d.ctx.input.down) = (true, false);
        let mut last = d.app.offset;
        for frame in 8..200 {
            frame_at(&mut d, 2000 + frame * 16);
            assert!(d.app.offset >= last, "back from {last} to {}", d.app.offset);
            last = d.app.offset;
        }
        let row = (last / 40.0).round() * 40.0;
        assert!(
            last > 500.0 && (last - row).abs() < 0.01,
            "list {list}: {last}"
        );
    }
}
