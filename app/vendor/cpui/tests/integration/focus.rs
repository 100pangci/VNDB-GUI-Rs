//! Keyboard focus and shortcuts.

use crate::common::Driver;
use cpui::accesskit::Role;
use cpui::{App, Context, Key, Offscreen, Response, Shortcut, Style, Theme, Ui, Widget};

#[derive(Default)]
struct Form {
    name: String,
    clicks: u32,
    agree: bool,
    volume: f64,
    tab: usize,
    fruit: usize,
    dialog: bool,
    dialog_clicks: u32,
    saved: u32,
}

impl App for Form {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.shortcut_pressed(Shortcut::command('s')) {
            self.saved += 1;
        }
        ui.container(Style::column().p(20).gap(10).w(300)).children(|ui| {
            ui.text_input(&mut self.name).placeholder("名字");
            self.clicks += u32::from(ui.button("提交").clicked());
            ui.checkbox(&mut self.agree, "同意");
            ui.slider(&mut self.volume, 0.0..=10.0).step(1.0);
            ui.tabs(&mut self.tab, &[(0, "一"), (1, "二"), (2, "三")]);
            ui.select(&mut self.fruit, &[(0, "苹果"), (1, "香蕉"), (2, "橙子")]);
            let mut clicks = 0;
            if self.dialog {
                ui.open_dialog("dialog");
            }
            ui.dialog("dialog").title("对话框").children(|ui| {
                clicks += u32::from(ui.button("甲").clicked());
                clicks += u32::from(ui.button("乙").clicked());
            });
            self.dialog = ui.is_dialog_open("dialog");
            self.dialog_clicks += clicks;
        });
    }
}

fn form(app: Form) -> Driver<Form> {
    let mut d = Driver::with_size(app, 400.0, 400.0);
    d.frame();
    d
}

/// Sends `keys` in one frame, then draws an idle one.
fn keys(d: &mut Driver<Form>, keys: &[Key]) {
    d.ctx.input.keys.extend_from_slice(keys);
    d.frame();
    d.frame();
}

fn tab(d: &mut Driver<Form>, n: usize, back: bool) {
    d.ctx.input.shift = back;
    for _ in 0..n {
        keys(d, &[Key::Tab]);
    }
    d.ctx.input.shift = false;
}

#[test]
fn tab_moves_focus_in_order_and_space_activates() {
    let mut d = form(Form::default());
    // The second Tab reaches the button.
    tab(&mut d, 2, false);
    keys(&mut d, &[Key::Space]);
    assert_eq!(d.app.clicks, 1);
    tab(&mut d, 1, false);
    keys(&mut d, &[Key::Space]);
    assert!(d.app.agree);
    tab(&mut d, 1, true);
    keys(&mut d, &[Key::Enter]);
    assert_eq!(d.app.clicks, 2);
    assert_eq!(d.app.name, "", "the space did not land in the input");
}

#[test]
fn tabbing_into_an_input_selects_its_text() {
    let mut d = form(Form {
        name: "旧名字".into(),
        ..Form::default()
    });
    tab(&mut d, 1, false);
    d.ctx.input.text.push('新');
    d.frame();
    assert_eq!(d.app.name, "新");
}

#[test]
fn arrows_adjust_the_focused_slider_tabs_and_select() {
    let mut d = form(Form::default());
    tab(&mut d, 4, false);
    keys(&mut d, &[Key::Right, Key::Right, Key::Right]);
    assert_eq!(d.app.volume, 3.0);
    keys(&mut d, &[Key::End]);
    assert_eq!(d.app.volume, 10.0);
    tab(&mut d, 1, false);
    keys(&mut d, &[Key::Right, Key::Right, Key::Right]);
    assert_eq!(d.app.tab, 2, "stops at the last one");
    tab(&mut d, 1, false);
    keys(&mut d, &[Key::Down]);
    assert_eq!(d.app.fruit, 1);
    keys(&mut d, &[Key::Up, Key::Up]);
    assert_eq!(d.app.fruit, 0);
}

#[test]
fn dialogs_keep_focus_inside() {
    let mut d = form(Form {
        dialog: true,
        ..Form::default()
    });
    for _ in 0..5 {
        tab(&mut d, 1, false);
        keys(&mut d, &[Key::Space]);
    }
    assert_eq!(
        (d.app.dialog_clicks, d.app.clicks, d.app.agree),
        (5, 0, false)
    );
}

#[test]
fn shortcuts_are_reported_to_the_ui() {
    let mut d = form(Form::default());
    d.ctx.input.shortcuts.push(Shortcut::command('S'));
    d.frame();
    d.frame();
    assert_eq!(d.app.saved, 1);
    d.ctx.input.shortcuts.push(Shortcut::command('s').shift());
    d.frame();
    assert_eq!(d.app.saved, 1, "with Shift held it is a different shortcut");
}

#[test]
fn clear_focus_takes_the_keyboard_from_widgets_but_not_from_an_open_menu() {
    use crate::common::Driver;
    use cpui::accesskit::Role;

    #[derive(Default)]
    struct Editor {
        query: String,
        typed: String,
        holds: bool,
        focus: bool,
        copied: bool,
    }

    impl App for Editor {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let input = ui.text_input(&mut self.query).response();
            if std::mem::take(&mut self.focus) {
                ui.focus(&input);
            }
            // Before the menu, and every frame, as an app that has the keyboard does.
            if self.holds {
                ui.clear_focus();
                self.typed.push_str(&ui.input().text);
            }
            let more = ui.button("More").response();
            ui.dropdown_menu(&more).children(|ui| {
                self.copied |= ui.menu_item("Copy").clicked();
            });
            if ui.button("Settings").clicked() {
                ui.open_dialog("settings");
            }
            ui.dialog("settings").title("Settings").children(|ui| {
                if ui.button("Done").clicked() {
                    ui.close_dialog("settings");
                }
            });
        }
    }

    let mut d = Driver::new(Editor::default());
    d.app.focus = true;
    assert!(d.frame().ime);
    d.app.holds = true;
    assert!(!d.frame().ime, "the input method closes at once");
    d.type_text("a");
    assert_eq!((d.app.query.as_str(), d.app.typed.as_str()), ("", "a"));

    d.click(Role::Button, "More");
    d.key(Key::Down);
    d.key(Key::Enter);
    assert!(d.app.copied, "the menu is still used from the keyboard");

    // A request that waits for the dialog to close is dropped with the focus.
    d.app.holds = false;
    d.click(Role::Button, "Settings");
    (d.app.holds, d.app.focus) = (true, true);
    d.frame();
    d.app.holds = false;
    d.click(Role::Button, "Done");
    assert!(!d.frame().ime);

    d.app.focus = true;
    assert!(d.frame().ime, "the input can take the focus again");
}

#[test]
fn tab_passes_over_a_widget_that_is_no_tab_stop() {
    use crate::common::Driver;
    use cpui::accesskit::Role;

    #[derive(Default)]
    struct Bar(Vec<&'static str>);
    impl App for Bar {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.0.clear();
            for (label, stop) in [("Close", false), ("Save", true), ("Open", true)] {
                if ui.button(label).tab_stop(stop).response().focused() {
                    self.0.push(label);
                }
            }
        }
    }

    let mut d = Driver::new(Bar::default());
    let tab = |d: &mut Driver<Bar>, back: bool| {
        d.ctx.input.shift = back;
        d.key(Key::Tab);
        d.ctx.input.shift = false;
        d.frame();
        d.app.0.clone()
    };
    assert_eq!(tab(&mut d, false), ["Save"]);
    assert_eq!(
        tab(&mut d, true),
        ["Open"],
        "back past it, round to the end"
    );
    d.click(Role::Button, "Close");
    assert_eq!(d.app.0, ["Close"], "a press still focuses it");
    assert_eq!(
        tab(&mut d, false),
        ["Save"],
        "and Tab goes on to its neighbor"
    );
}

#[test]
fn a_focus_ring_the_window_edge_would_cut_goes_inside() {
    // A window button drawn on a canvas, filled by its own painting.
    struct Corner(cpui::Rect);
    impl App for Corner {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.container(Style::row().w_fill().justify_end()).children(|ui| {
                let button = ui.canvas(46, 32).focusable().paint(|p| {
                    let (w, h) = p.size();
                    p.rect(cpui::Rect::new(0.0, 0.0, w, h), p.theme().muted);
                });
                self.0 = button.rect();
            });
        }
    }

    let theme = Theme {
        motion: 0.0,
        ..Theme::light()
    };
    let mut r = Offscreen::new(200.0, 100.0, 1.0).unwrap();
    let mut ctx = Context::new(theme);
    let mut app = Corner(cpui::Rect::default());
    ctx.frame(&mut r, &mut app);
    // The button's last column, at its middle.
    let (x, y) = (
        (app.0.right() - 1.0) as u32,
        (app.0.y + app.0.h / 2.0) as u32,
    );
    let at = |r: &Offscreen| {
        let image = r.snapshot();
        image.pixels[(y * image.width + x) as usize]
    };
    let before = at(&r);
    ctx.input.keys.push(Key::Tab);
    ctx.frame(&mut r, &mut app);
    ctx.frame(&mut r, &mut app);
    assert_ne!(
        at(&r),
        before,
        "the ring shows inside the button, over its fill"
    );
}

#[test]
fn a_focus_ring_a_scroll_area_would_cut_goes_inside() {
    // A button drawn on a canvas, in a scroll area as tall as it is, plus `pad` around it.
    struct Strip(f32, cpui::Rect);
    impl App for Strip {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.container(Style::column().p(20)).children(|ui| {
                ui.scroll().w(120).h(32.0 + 2.0 * self.0).p(self.0).children(|ui| {
                    let button = ui.canvas(46, 32).focusable().paint(|p| {
                        let (w, h) = p.size();
                        p.rect(cpui::Rect::new(0.0, 0.0, w, h), p.theme().muted);
                    });
                    self.1 = button.rect();
                });
            });
        }
    }

    // Whether focusing the button changes the first row of its fill, where an inside ring draws.
    let ring_inside = |pad: f32| {
        let mut d = Driver::with_size(Strip(pad, cpui::Rect::default()), 200.0, 100.0);
        let at = |d: &Driver<Strip>| {
            let image = d.r.snapshot();
            let (x, y) = ((d.app.1.x + d.app.1.w / 2.0) as u32, d.app.1.y as u32);
            image.pixels[(y * image.width + x) as usize]
        };
        let before = at(&d);
        d.key(Key::Tab);
        at(&d) != before
    };
    assert!(ring_inside(0.0), "the area's edge would cut it");
    assert!(!ring_inside(4.0), "room around the button keeps it outside");
}

/// A field and a button as one widget of the app's own, returning the button's response.
struct Search<'a>(&'a mut String, &'a mut Vec<&'static str>);

impl Widget for Search<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.text_input(self.0);
        let go = ui.button("搜索").response();
        if go.focused() || go.lost_focus() {
            self.1.push("search");
        }
        go
    }
}

/// A combobox, whose input holds the keyboard for it, between a text input and a slider of two
/// thumbs.
#[derive(Default)]
struct Told {
    name: String,
    fruit: usize,
    low: f64,
    high: f64,
    query: String,
    lost: Vec<&'static str>,
    released: Vec<&'static str>,
}

impl App for Told {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let name = ui.text_input(&mut self.name).response();
        let fruit = ui.combobox(&mut self.fruit, &[(0, "苹果"), (1, "香蕉")]);
        let fruit = fruit.response();
        let volume = ui.range_slider(&mut self.low, &mut self.high, 0.0..=10.0);
        let volume = volume.aria_label("音量").response();
        ui.add(Search(&mut self.query, &mut self.lost));
        for (widget, response) in [("name", name), ("fruit", fruit), ("volume", volume)] {
            if response.lost_focus() {
                self.lost.push(widget);
            }
            if response.released() {
                self.released.push(widget);
            }
        }
    }
}

#[test]
fn widgets_are_told_when_the_keyboard_leaves_and_when_a_press_ends() {
    let mut d = Driver::new(Told::default());
    // Into the name, then through its edit menu and out of it again.
    d.key(Key::Tab);
    d.ctx.input.pointer = Some(crate::common::center(&d.first(Role::TextInput)));
    d.ctx.input.secondary = true;
    d.frame();
    d.key(Key::Down);
    d.key(Key::Escape);
    d.frame();
    assert!(d.app.lost.is_empty(), "the menu is the name's own");
    // On to the combobox, down its list and choosing there, then on.
    for key in [Key::Tab, Key::Down, Key::Down, Key::Enter, Key::Tab] {
        d.key(key);
        d.frame();
    }
    assert_eq!(d.app.lost, ["name", "fruit"], "once each, on leaving");
    // From one thumb to the other is not leaving.
    d.key(Key::Tab);
    d.frame();
    assert_eq!(d.app.lost, ["name", "fruit"]);
    // Typing in the app's own widget says nothing of the button beside the field.
    d.key(Key::Tab);
    d.type_text("a");
    assert_eq!(d.app.query, "a");
    assert_eq!(d.app.lost, ["name", "fruit", "volume"]);
    // Dragged and let go far from the slider.
    let at = crate::common::center(&d.node(Role::Group, "音量"));
    d.ctx.input.pointer = Some(at);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    d.ctx.input.pointer = Some((390.0, 290.0));
    d.frame();
    assert!(d.app.released.is_empty(), "still held");
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    d.frame();
    assert_eq!(d.app.released, ["volume"]);
}

/// Widgets whose own id is no Tab stop, and items that Tab passes over, each below the fold of a
/// dialog, where focus asked for waits for layout and then scrolls.
#[derive(Default)]
struct Deep {
    which: u8,
    at: Option<cpui::Time>,
    fruit: usize,
    row: Option<u8>,
    opened: bool,
    ask: bool,
    scrolled: f32,
    asked: Option<cpui::Response>,
}

impl App for Deep {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !std::mem::replace(&mut self.opened, true) {
            ui.open_dialog("d");
        }
        ui.dialog("d").title("Deep").children(|ui| {
            let area = ui.scroll().h(100).children_with_response(|ui| {
                ui.column().h(200).children(|_| {});
                let options = [(0, "Apple"), (1, "Pear")];
                match self.which {
                    0 => ui.time_input(&mut self.at).response(),
                    1 => ui.combobox(&mut self.fruit, &options).response(),
                    2 => {
                        ui.radio(&mut self.fruit, 0, "Apple");
                        ui.radio(&mut self.fruit, 1, "Pear").response()
                    }
                    _ => {
                        let mut second = None;
                        ui.tree(&mut self.row).children(|tree| {
                            tree.item(0, "one").show();
                            second = Some(tree.item(1, "two").show());
                        });
                        second.expect("declared")
                    }
                }
            });
            (self.asked, self.scrolled) = (Some(area.0), ui.scroll_offset(&area.1));
            if std::mem::take(&mut self.ask) {
                ui.focus(&area.0);
            }
        });
    }
}

#[test]
fn focus_asked_of_a_widget_reaches_its_part_or_item_and_scrolls_to_it() {
    for which in 0..4 {
        let app = Deep {
            which,
            ..Deep::default()
        };
        let mut d = Driver::new(app);
        d.app.ask = true;
        for _ in 0..3 {
            d.frame();
        }
        assert!(d.app.asked.is_some_and(|r| r.focused()), "widget {which}");
        // The 100 pixel area reaches past the 200 above the widget.
        assert!(d.app.scrolled > 120.0, "widget {which}: {}", d.app.scrolled);
    }
}

#[test]
fn a_secondary_press_on_a_part_is_one_on_the_widget() {
    #[derive(Default)]
    struct Month {
        date: Option<cpui::Date>,
        rect: cpui::Rect,
        pressed: bool,
    }
    impl App for Month {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let calendar = ui.calendar(&mut self.date).response();
            self.rect = calendar.rect();
            self.pressed |= calendar.secondary_clicked();
        }
    }
    let mut d = Driver::new(Month::default());
    d.ctx.input.pointer = Some(crate::common::rect_center(d.app.rect));
    d.frame();
    d.ctx.input.secondary = true;
    d.frame();
    assert!(d.app.pressed);
}
