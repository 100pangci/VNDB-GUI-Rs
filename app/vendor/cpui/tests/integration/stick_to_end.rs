//! Scroll areas and lists that keep to their end while there, scrolling to the end, and reading and
//! setting how far they are scrolled.

use crate::common::Driver;
use cpui::{App, Ui};

/// A log of `lines` lines in a 200 × 100 scroll area at the top left, sticky or not, or a list of
/// as many rows.
#[derive(Default)]
struct Log {
    lines: usize,
    sticky: bool,
    list: bool,
    horizontal: bool,
    jump: bool,
    keep_jumping: bool,
    at_end: bool,
    /// An offset to set every pass, and the one read.
    set: Option<f32>,
    offset: f32,
}

impl App for Log {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let area = if self.list {
            let list = ui.list(self.lines).row_height(20).w(200).h(100);
            let list = if self.sticky {
                list.stick_to_end()
            } else {
                list
            };
            list.show(|ui, row| {
                ui.text(format_args!("Line {row}"));
            })
        } else {
            let (_, area) = (ui.scroll().w(200).h(100))
                .when(self.horizontal, |area| area.flex_row().gap(8))
                .when(self.sticky, |area| area.stick_to_end())
                .children_with_response(|ui| {
                    for line in 0..self.lines {
                        ui.text(format_args!("Line {line}"));
                    }
                });
            area
        };
        if std::mem::take(&mut self.jump) || self.keep_jumping {
            ui.scroll_to_end(&area);
        }
        if let Some(offset) = self.set {
            ui.set_scroll_offset(&area, offset);
        }
        self.at_end = ui.is_scrolled_to_end(&area);
        self.offset = ui.scroll_offset(&area);
    }
}

fn log(lines: usize, sticky: bool) -> Driver<Log> {
    let mut d = Driver::new(Log {
        lines,
        sticky,
        ..Log::default()
    });
    d.frame();
    d
}

/// Where line `line` is, if it is built.
fn line(d: &Driver<Log>, line: usize) -> Option<cpui::accesskit::Rect> {
    let text = format!("Line {line}");
    let nodes = d.nodes().into_iter();
    nodes
        .filter(|(_, n)| n.value() == Some(text.as_str()))
        .find_map(|(_, n)| n.bounds())
}

/// Whether line `line` is wholly inside the area.
fn in_view(d: &Driver<Log>, number: usize) -> bool {
    line(d, number).is_some_and(|r| r.x0 >= 0.0 && r.x1 <= 200.5 && r.y0 >= 0.0 && r.y1 <= 100.5)
}

/// Scrolls with the wheel over the area.
fn wheel(d: &mut Driver<Log>, dy: f32) {
    d.ctx.input.pointer = Some((10.0, 10.0));
    d.ctx.input.scroll = dy;
    d.frame();
    d.frame();
}

#[test]
fn a_sticky_area_starts_at_its_end_and_follows_new_lines_in_the_same_frame() {
    let mut d = log(20, true);
    assert!(in_view(&d, 19) && !in_view(&d, 0));
    assert!(d.app.at_end);
    for lines in [21, 30, 31] {
        d.app.lines = lines;
        d.frame();
        assert!(in_view(&d, lines - 1), "line {} of {lines}", lines - 1);
    }
}

#[test]
fn scrolling_away_stops_following_and_scrolling_back_follows_again() {
    let mut d = log(20, true);
    wheel(&mut d, -60.0);
    assert!(!d.app.at_end);
    let before = line(&d, 10);
    d.app.lines = 25;
    d.frame();
    assert_eq!(line(&d, 10), before, "what the user reads stays in place");
    assert!(!in_view(&d, 24));
    wheel(&mut d, 1000.0);
    assert!(d.app.at_end && in_view(&d, 24));
    d.app.lines = 26;
    d.frame();
    assert!(in_view(&d, 25), "follows again");
}

#[test]
fn an_area_that_does_not_stick_keeps_its_place() {
    let mut d = log(20, false);
    assert!(in_view(&d, 0) && !d.app.at_end);
    d.app.lines = 25;
    d.frame();
    assert!(in_view(&d, 0));
}

#[test]
fn scroll_to_end_reaches_lines_added_in_the_same_frame() {
    let mut d = log(20, false);
    d.app.lines = 40;
    d.app.jump = true;
    d.frame();
    assert!(in_view(&d, 39));
    // Asked every pass at the end already, the window idles.
    d.app.keep_jumping = true;
    d.frame();
    assert!(!d.frame().repaint);
    // A sticky area brought back to its end follows again.
    let mut d = log(20, true);
    wheel(&mut d, -60.0);
    d.app.jump = true;
    d.frame();
    d.app.lines = 21;
    d.frame();
    assert!(in_view(&d, 20));
}

#[test]
fn content_that_fits_is_at_its_end() {
    let d = log(3, false);
    assert!(d.app.at_end && in_view(&d, 0) && in_view(&d, 2));
}

#[test]
fn a_sticky_list_builds_and_shows_its_last_rows() {
    let mut d = Driver::new(Log {
        lines: 10_000,
        sticky: true,
        list: true,
        ..Log::default()
    });
    d.frame();
    assert!(in_view(&d, 9_999) && d.app.at_end);
    d.app.lines = 10_050;
    d.frame();
    assert!(
        in_view(&d, 10_049),
        "rows added at the end are built and shown"
    );
    wheel(&mut d, -100.0);
    assert!(!d.app.at_end);
    d.app.lines = 10_060;
    d.frame();
    assert!(!in_view(&d, 10_059));
    d.app.jump = true;
    d.frame();
    assert!(in_view(&d, 10_059) && d.app.at_end);
}

#[test]
fn a_horizontal_area_sticks_to_its_right_end() {
    let mut d = Driver::new(Log {
        lines: 12,
        sticky: true,
        horizontal: true,
        ..Log::default()
    });
    d.frame();
    assert!(in_view(&d, 11) && !in_view(&d, 0));
    d.app.lines = 13;
    d.frame();
    assert!(in_view(&d, 12));
}

#[test]
fn scrolling_away_by_less_than_a_pixel_a_frame_stops_following() {
    for (list, horizontal) in [(false, false), (true, false), (false, true)] {
        let mut d = Driver::new(Log {
            lines: 200,
            sticky: true,
            list,
            horizontal,
            ..Log::default()
        });
        d.frame();
        // Half a pixel a frame, as a slow trackpad scrolls, while lines are added.
        for step in 0..80 {
            d.app.lines += usize::from(step % 10 == 0);
            wheel(&mut d, -0.5);
        }
        let case = format!("list: {list}, horizontal: {horizontal}");
        assert!(!d.app.at_end && !in_view(&d, d.app.lines - 1), "{case}");
        d.app.lines += 1;
        d.frame();
        assert!(!in_view(&d, d.app.lines - 1), "no longer follows: {case}");
        wheel(&mut d, 1000.0);
        d.app.lines += 1;
        d.frame();
        assert!(
            d.app.at_end && in_view(&d, d.app.lines - 1),
            "follows again: {case}"
        );
    }
    // Content that fits is at its end, whichever way it is scrolled.
    let mut d = log(3, true);
    wheel(&mut d, -0.5);
    d.app.lines = 20;
    d.frame();
    assert!(d.app.at_end && in_view(&d, 19));
}

#[test]
fn the_offset_reads_how_far_an_area_is_scrolled_and_sets_it_in_the_same_frame() {
    for list in [false, true] {
        let mut d = Driver::new(Log {
            lines: 200,
            list,
            ..Log::default()
        });
        d.frame();
        let start = line(&d, 0).unwrap().y0;
        assert_eq!(d.app.offset, 0.0);
        wheel(&mut d, 30.0);
        assert_eq!(d.app.offset, 30.0, "list: {list}");
        // The first line moves up by 2000; a list, which builds only rows near the view, puts
        // row 100 of its 20 high rows where the first was.
        d.app.set = Some(2000.0);
        d.frame();
        assert_eq!(d.app.offset, 2000.0);
        assert!(!d.frame().repaint, "asked again, it idles");
        let (row, moved) = if list { (100, 0.0) } else { (0, 2000.0) };
        let at = line(&d, row).map(|r| r.y0 + moved);
        assert_eq!(at, Some(start), "list: {list}");
        // Past the end, as far as the content allows.
        d.app.set = Some(1.0e9);
        d.frame();
        assert!(d.app.at_end && in_view(&d, 199), "list: {list}");
    }
}
