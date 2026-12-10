//! Frame flow, cursors, secondary and middle clicks and clicks in a row, scrollbars and wakeups.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::common::{Driver, rect_center};
use cpui::accesskit::{Action, ActionRequest, Role, TreeId};
use cpui::{
    App, Attention, Context, CursorIcon, Key, Offscreen, Response, Style, Theme, Ui, Waker,
};

#[derive(Default)]
struct Counter {
    count: u32,
    name: String,
    button: Option<Response>,
    input: Option<Response>,
    double: u32,
    middle: u32,
    /// The click count of each click.
    runs: Vec<u32>,
    menu: Vec<&'static str>,
    first_row: usize,
}

impl App for Counter {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).gap(10).w(300)).children(|ui| {
            ui.heading(format_args!("计数 {}", self.count));
            let button = ui.button("加一").response();
            self.count += u32::from(button.clicked());
            self.double += u32::from(button.double_clicked());
            self.middle += u32::from(button.middle_clicked());
            if button.clicked() {
                self.runs.push(button.clicks());
            }
            ui.context_menu(&button).children(|ui| {
                for item in ["复制", "删除"] {
                    if ui.menu_item(item).clicked() {
                        self.menu.push(item);
                    }
                }
            });
            self.button = Some(button);
            self.input = Some(ui.text_input(&mut self.name).placeholder("名字").response());
            let mut first = usize::MAX;
            let list = Style::column().w_fill().h(100);
            ui.list(1000).row_height(20.0).style(list).show(|ui, row| {
                first = first.min(row);
                ui.text(format_args!("第 {row} 行"));
            });
            self.first_row = first;
        });
    }
}

fn counter() -> Driver<Counter> {
    Driver::with_size(Counter::default(), 400.0, 400.0)
}

impl Driver<Counter> {
    fn heading(&self) -> String {
        self.first(Role::Heading).label().unwrap().to_owned()
    }
}

#[test]
fn the_presented_frame_reflects_state_changed_by_its_input() {
    let mut d = counter();
    let at = rect_center(d.app.button.as_ref().unwrap().rect());
    d.click_at(at);
    // The heading, declared first, already shows the count in the release frame.
    assert_eq!((d.app.count, d.heading().as_str()), (1, "计数 1"));
}

#[test]
fn the_first_frame_already_knows_its_layout() {
    let d = counter();
    let button = d.app.button.as_ref().unwrap().rect();
    assert!(button.w > 0.0 && button.h > 0.0);
}

#[test]
fn clicks_in_a_row_are_counted_until_a_pause() {
    let mut d = counter();
    let at = rect_center(d.app.button.as_ref().unwrap().rect());
    let start = Instant::now();
    for ms in [0, 200, 400, 1_000] {
        d.ctx.input.time = Some(start + Duration::from_millis(ms));
        d.click_at(at);
    }
    assert_eq!(d.app.runs, [1, 2, 3, 1]);
    assert_eq!(
        (d.app.count, d.app.double),
        (4, 1),
        "only the second is a double click"
    );
}

#[test]
fn keyboard_and_assistive_clicks_count_one_even_after_a_double_click() {
    let mut d = counter();
    let at = rect_center(d.app.button.as_ref().unwrap().rect());
    d.click_at(at);
    d.click_at(at);
    let target_node = d.id(Role::Button, "加一");
    let click = ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node,
        data: None,
    };
    assert!(d.ctx.accessibility_action(click));
    d.frame();
    d.key(Key::Space);
    assert_eq!(d.app.runs, [1, 2, 1, 1]);
    assert_eq!(d.app.double, 1);
}

#[test]
fn hovering_a_text_input_shows_the_text_cursor() {
    let mut d = counter();
    assert_eq!(d.frame().cursor, CursorIcon::Default);
    assert!(!d.ctx.pointer_grabbed());
    d.ctx.input.pointer = Some(rect_center(d.app.input.as_ref().unwrap().rect()));
    assert_eq!(d.frame().cursor, CursorIcon::Text);
}

#[test]
fn secondary_click_opens_a_menu_that_closes_on_choice() {
    let mut d = counter();
    let at = rect_center(d.app.button.as_ref().unwrap().rect());
    d.ctx.input.pointer = Some(at);
    d.ctx.input.secondary = true;
    d.frame();
    let menu = |d: &Driver<Counter>| {
        let nodes = d.ctx.accessibility().nodes;
        nodes
            .into_iter()
            .find(|(_, n)| n.role() == Role::Menu)
            .map(|(_, n)| n.bounds().unwrap())
    };
    let bounds = menu(&d).expect("the menu is open");
    assert_eq!(
        (bounds.x0 as f32, bounds.y0 as f32),
        at,
        "the menu is at the pointer"
    );
    d.click_at((bounds.x0 as f32 + 20.0, bounds.y1 as f32 - 12.0));
    assert_eq!(d.app.menu, ["删除"]);
    assert!(menu(&d).is_none());
    assert_eq!(
        d.app.count, 0,
        "clicking a menu item does not click the button below"
    );
}

#[test]
fn a_middle_click_is_released_on_the_widget_it_was_pressed_on() {
    let mut d = counter();
    let on = rect_center(d.app.button.as_ref().unwrap().rect());
    let mut middle = |to: (f32, f32)| {
        d.ctx.input.pointer = Some(on);
        (d.ctx.input.middle_pressed, d.ctx.input.middle_down) = (true, true);
        d.frame();
        d.ctx.input.pointer = Some(to);
        (d.ctx.input.middle_released, d.ctx.input.middle_down) = (true, false);
        d.frame();
    };
    middle(on);
    middle((on.0, on.1 + 200.0));
    assert_eq!((d.app.middle, d.app.count), (1, 0));
}

#[test]
fn arrow_keys_and_enter_choose_a_menu_item() {
    let mut d = counter();
    d.ctx.input.pointer = Some(rect_center(d.app.button.as_ref().unwrap().rect()));
    d.ctx.input.secondary = true;
    d.frame();
    for key in [cpui::Key::Down, cpui::Key::Down, cpui::Key::Enter] {
        d.ctx.input.keys.push(key);
        d.frame();
    }
    assert_eq!(d.app.menu, ["删除"]);
    let nodes = d.ctx.accessibility().nodes;
    assert!(nodes.iter().all(|(_, n)| n.role() != Role::Menu));
    assert_eq!(d.app.count, 0);
}

#[test]
fn always_on_top_requests_reach_the_frame_they_were_made_in() {
    struct Pin(Option<bool>);
    impl App for Pin {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            if let Some(pinned) = self.0.take() {
                ui.set_always_on_top(pinned);
            }
        }
    }
    let mut r = Offscreen::new(100.0, 100.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Pin(None);
    assert_eq!(ctx.frame(&mut r, &mut app).always_on_top, None);
    app.0 = Some(true);
    assert_eq!(ctx.frame(&mut r, &mut app).always_on_top, Some(true));
    assert_eq!(ctx.frame(&mut r, &mut app).always_on_top, None, "sent once");
    app.0 = Some(false);
    assert_eq!(ctx.frame(&mut r, &mut app).always_on_top, Some(false));
}

#[test]
fn focus_and_attention_requests_reach_the_frame_they_were_made_in() {
    #[derive(Default)]
    struct Waiting(u32);
    impl App for Waiting {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            match std::mem::take(&mut self.0) {
                1 => ui.request_attention(Attention::Critical),
                2 => {
                    // The last request of the frame wins.
                    ui.request_attention(Attention::Informational);
                    ui.cancel_attention();
                    ui.focus_window();
                }
                _ => {}
            }
        }
    }
    let mut r = Offscreen::new(100.0, 100.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Waiting(0);
    let idle = ctx.frame(&mut r, &mut app);
    assert!(!idle.focus_window && idle.attention.is_none());
    app.0 = 1;
    let asked = ctx.frame(&mut r, &mut app);
    assert_eq!(asked.attention, Some(Some(Attention::Critical)));
    assert!(!asked.focus_window);
    assert!(ctx.frame(&mut r, &mut app).attention.is_none(), "sent once");
    app.0 = 2;
    let done = ctx.frame(&mut r, &mut app);
    assert_eq!(done.attention, Some(None));
    assert!(done.focus_window);
    assert!(!ctx.frame(&mut r, &mut app).focus_window, "sent once");
}

#[test]
fn a_title_and_badge_set_every_frame_reach_the_window_when_they_change() {
    struct Inbox(u32);
    impl App for Inbox {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.set_title(format_args!("Inbox ({})", self.0));
            if self.0 > 0 {
                ui.set_badge(self.0);
            } else {
                ui.clear_badge();
            }
        }
    }
    let mut r = Offscreen::new(100.0, 100.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Inbox(3);
    let first = ctx.frame(&mut r, &mut app);
    assert_eq!(first.title.as_deref(), Some("Inbox (3)"));
    assert_eq!(first.badge, Some(Some("3".to_owned())));
    let again = ctx.frame(&mut r, &mut app);
    assert_eq!((again.title, again.badge), (None, None), "unchanged");
    app.0 = 12;
    let more = ctx.frame(&mut r, &mut app);
    assert_eq!(more.title.as_deref(), Some("Inbox (12)"));
    assert_eq!(more.badge, Some(Some("12".to_owned())), "a longer text");
    app.0 = 1;
    let fewer = ctx.frame(&mut r, &mut app);
    assert_eq!(fewer.badge, Some(Some("1".to_owned())), "a shorter one");
    app.0 = 0;
    let read = ctx.frame(&mut r, &mut app);
    assert_eq!(read.badge, Some(None));
    assert_eq!(ctx.frame(&mut r, &mut app).badge, None, "cleared once");
}

#[test]
fn dropped_files_and_fullscreen_requests_pass_through() {
    struct Drop(Vec<std::path::PathBuf>, bool);
    impl App for Drop {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.0.extend_from_slice(ui.dropped_files());
            self.1 = ui.files_hovering();
            if !ui.dropped_files().is_empty() {
                ui.set_fullscreen(true);
            }
        }
    }
    let mut r = Offscreen::new(100.0, 100.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Drop(Vec::new(), false);
    ctx.input.file_hover = true;
    let hovering = ctx.frame(&mut r, &mut app);
    assert!(app.1 && hovering.fullscreen.is_none());
    ctx.input.file_hover = false;
    ctx.input.dropped.push("/tmp/a.txt".into());
    let dropped = ctx.frame(&mut r, &mut app);
    assert_eq!(app.0, [std::path::PathBuf::from("/tmp/a.txt")]);
    assert_eq!(dropped.fullscreen, Some(true));
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.0.len(), 1, "dropped files are reported for one frame");
}

#[test]
fn dragging_the_scrollbar_scrolls_the_list() {
    let mut d = counter();
    let input = d.app.input.as_ref().unwrap().rect();
    // The list is below the input, its scrollbar at the right.
    let (right, top) = (input.right(), input.bottom() + 10.0);
    d.ctx.input.pointer = Some((right - 5.0, top + 6.0));
    d.frame();
    assert!(
        d.ctx.pointer_grabbed(),
        "the scrollbar handles its own drag"
    );
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    assert_eq!(d.app.first_row, 0);
    d.ctx.input.pointer = Some((right - 5.0, top + 6.0 + 38.0));
    d.frame();
    // Track 96, thumb 24: just over half of the 72 travel scrolls just over halfway.
    assert!((480..560).contains(&d.app.first_row), "{}", d.app.first_row);
}

#[test]
fn wakers_quit_and_title_reach_the_window_layer() {
    struct Commands(u32);
    impl App for Commands {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.0 += 1;
            ui.set_title(format_args!("第 {} 帧", self.0));
            if self.0 == 1 {
                ui.waker().wake();
                ui.quit();
            }
        }
    }
    let mut r = Offscreen::new(100.0, 100.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let woken = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&woken);
    ctx.set_waker(Waker::new(move || {
        counter.fetch_add(1, Ordering::Relaxed);
    }));
    let mut app = Commands(0);
    let first = ctx.frame(&mut r, &mut app);
    assert!(woken.load(Ordering::Relaxed) >= 1);
    assert!(first.quit);
    assert!(first.title.is_some_and(|t| t.starts_with("第 ")));
    assert!(
        !ctx.frame(&mut r, &mut app).quit,
        "the quit request is reported for one frame"
    );
}

#[derive(Default)]
struct Strip {
    first: f32,
}

impl App for Strip {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).w(240)).children(|ui| {
            ui.scroll().style(Style::row().w_fill().gap(10)).children(|ui| {
                for i in 0..10 {
                    let button = ui.key(i, |ui| ui.button(i).w(80).response());
                    if i == 0 {
                        self.first = button.rect().x;
                    }
                }
            });
        });
    }
}

#[test]
fn rows_scroll_sideways_with_either_wheel_axis() {
    let mut r = Offscreen::new(300.0, 200.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Strip::default();
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.first, 20.0);
    ctx.input.pointer = Some((100.0, 30.0));
    ctx.input.scroll_x = 150.0;
    ctx.frame(&mut r, &mut app);
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.first, -130.0);
    // With no vertical scroll area, the wheel scrolls it, up to 890 - 200.
    ctx.input.scroll = 1000.0;
    ctx.frame(&mut r, &mut app);
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.first, 20.0 - 690.0);
}
