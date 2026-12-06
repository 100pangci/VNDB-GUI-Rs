//! Windows: open and close requests, the host's report of open windows, and a bar of the app's
//! own that works as the title bar.

use std::time::{Duration, Instant};

use crate::common::{Driver, rect_center};
use cpui::{
    App, Context, FrameOutput, Offscreen, Options, Rect, Theme, TitleBarInsets, Ui, Window,
};

#[derive(Default)]
struct Page {
    built_for: Vec<Window>,
    settings_open: bool,
    open: Rect,
    done: Rect,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.built_for.push(ui.window());
        self.settings_open = ui.is_window_open(Window::named("settings"));
        if ui.window() == Window::named("settings") {
            let done = ui.button("完成").response();
            self.done = done.rect();
            if done.clicked() {
                ui.close_window();
            }
            return;
        }
        let open = ui.button("设置").response();
        self.open = open.rect();
        if open.clicked() {
            ui.open_window(
                Window::named("settings"),
                Options::new("设置").size(300, 200),
            );
        }
    }
}

fn click(ctx: &mut Context, target: &mut Offscreen, app: &mut Page, r: Rect) -> cpui::FrameOutput {
    ctx.input.pointer = Some((r.x + 4.0, r.y + 4.0));
    ctx.input.pressed = true;
    ctx.frame(target, app);
    ctx.input.released = true;
    ctx.frame(target, app)
}

#[test]
fn a_click_requests_a_window_with_its_options() {
    let mut target = Offscreen::new(300.0, 200.0, 1.0).unwrap();
    let (mut ctx, mut app) = (Context::new(Theme::light()), Page::default());
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.built_for.last(), Some(&Window::MAIN));
    assert!(!app.settings_open);

    let open = app.open;
    let output = click(&mut ctx, &mut target, &mut app, open);
    let (window, options) = &output.open_windows[0];
    assert_eq!(*window, Window::named("settings"));
    assert_eq!(
        (options.title.as_str(), options.size),
        ("设置", (300.0, 200.0))
    );
    assert!(!output.close_window);
    // Reported once.
    assert!(ctx.frame(&mut target, &mut app).open_windows.is_empty());
}

#[test]
fn a_window_builds_its_own_interface_and_can_close_itself() {
    let settings = Window::named("settings");
    let mut target = Offscreen::new(300.0, 200.0, 1.0).unwrap();
    let (mut ctx, mut app) = (Context::new(Theme::light()), Page::default());
    ctx.set_windows(settings, &[Window::MAIN, settings]);
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.built_for.last(), Some(&settings));
    assert!(app.settings_open);

    let done = app.done;
    let output = click(&mut ctx, &mut target, &mut app, done);
    assert!(output.close_window);
    assert!(output.open_windows.is_empty());
}

/// A bar at the top of the window, with a button in it.
#[derive(Default)]
struct Bar {
    insets: TitleBarInsets,
    off: bool,
    button: Rect,
    clicks: u32,
}

impl App for Bar {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let bar = ui.title_bar_insets();
        self.insets = bar;
        let row = ui.row().w_fill().min_h(bar.height).pl(bar.left).pr(bar.right);
        row.disabled(self.off).drag_window().children(|ui| {
            let sidebar = ui.button("Sidebar").response();
            self.button = sidebar.rect();
            self.clicks += u32::from(sidebar.clicked());
        });
    }
}

/// Empty space in the bar, right of its button.
const EMPTY: (f32, f32) = (300.0, 14.0);

fn bar(off: bool) -> Driver<Bar> {
    let mut d = Driver::new(Bar {
        off,
        ..Bar::default()
    });
    d.ctx.set_title_bar_insets(TitleBarInsets::new(78.0, 12.0, 28.0));
    // Rects are read from the layout of the frame before.
    d.frame();
    d.frame();
    d
}

/// Presses at `at`, then moves the pointer; returns the output of the move.
fn drag(d: &mut Driver<Bar>, at: (f32, f32)) -> FrameOutput {
    d.ctx.input.pointer = Some(at);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    assert!(!d.frame().drag_window, "not before the pointer moves");
    d.ctx.input.pointer = Some((at.0 + 4.0, at.1));
    d.frame()
}

/// Two clicks at `at` from `start`; returns the output of the second release.
fn double_click(d: &mut Driver<Bar>, at: (f32, f32), start: Instant) -> FrameOutput {
    d.ctx.input.time = Some(start);
    d.click_at(at);
    d.ctx.input.time = Some(start + Duration::from_millis(200));
    d.click_at(at)
}

#[test]
fn a_title_bar_keeps_its_controls_clear_of_the_window_buttons() {
    let d = bar(false);
    assert_eq!(d.app.insets, TitleBarInsets::new(78.0, 12.0, 28.0));
    assert_eq!(d.app.button.x, 78.0);
}

#[test]
fn dragging_the_empty_title_bar_moves_the_window() {
    let mut d = bar(false);
    assert!(drag(&mut d, EMPTY).drag_window);
    assert!(!d.frame().drag_window, "requested once");
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();

    let button = rect_center(d.app.button);
    assert!(
        !drag(&mut d, button).drag_window,
        "the button keeps the drag"
    );
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    assert_eq!(d.app.clicks, 1);
}

#[test]
fn a_double_click_on_the_empty_title_bar_is_the_title_bars() {
    let mut d = bar(false);
    let start = Instant::now();
    assert!(double_click(&mut d, EMPTY, start).title_bar_double_click);
    assert!(!d.frame().title_bar_double_click, "requested once");
    let button = rect_center(d.app.button);
    let later = start + Duration::from_secs(1);
    assert!(!double_click(&mut d, button, later).title_bar_double_click);
    assert_eq!(d.app.clicks, 2, "the button keeps its clicks");
}

#[test]
fn a_disabled_title_bar_leaves_the_window_alone() {
    let mut d = bar(true);
    assert!(!double_click(&mut d, EMPTY, Instant::now()).title_bar_double_click);
    assert!(!drag(&mut d, EMPTY).drag_window);
}
