//! Selecting and copying labels, and double-click word selection in inputs.

use crate::common::Driver;
use cpui::{App, Key, Rect, Style, Ui};

struct Page {
    name: String,
    input: Rect,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).gap(10).w(360)).children(|ui| {
            ui.text("hello world 你好").selectable();
            ui.text("不可选中的文字");
            self.input = ui.text_input(&mut self.name).response().rect();
        });
    }
}

fn page() -> Driver<Page> {
    Driver::new(Page {
        name: "alpha beta".into(),
        input: Rect::new(0.0, 0.0, 0.0, 0.0),
    })
}

fn press(d: &mut Driver<Page>, at: (f32, f32)) {
    d.ctx.input.pointer = Some(at);
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
}

fn release(d: &mut Driver<Page>) {
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
}

fn copied(d: &mut Driver<Page>) -> Option<String> {
    d.ctx.input.keys.push(Key::Copy);
    d.frame().clipboard
}

#[test]
fn dragging_across_a_selectable_label_selects_its_text() {
    let mut d = page();
    press(&mut d, (20.0, 28.0));
    d.ctx.input.pointer = Some((370.0, 28.0));
    d.frame();
    release(&mut d);
    assert_eq!(copied(&mut d).as_deref(), Some("hello world 你好"));
    press(&mut d, (200.0, 250.0));
    release(&mut d);
    assert_eq!(copied(&mut d), None);
}

#[test]
fn double_click_selects_a_word_and_triple_click_everything() {
    let mut d = page();
    for _ in 0..2 {
        press(&mut d, (30.0, 28.0));
        release(&mut d);
    }
    assert_eq!(copied(&mut d).as_deref(), Some("hello"));
    press(&mut d, (30.0, 28.0));
    release(&mut d);
    assert_eq!(copied(&mut d).as_deref(), Some("hello world 你好"));
}

#[test]
fn plain_labels_are_not_selectable() {
    let mut d = page();
    press(&mut d, (20.0, 55.0));
    d.ctx.input.pointer = Some((200.0, 55.0));
    d.frame();
    release(&mut d);
    assert_eq!(copied(&mut d), None);
}

#[test]
fn double_click_in_a_text_input_keeps_the_whole_word() {
    let mut d = page();
    let at = (d.app.input.x + 16.0, d.app.input.y + d.app.input.h / 2.0);
    for _ in 0..2 {
        press(&mut d, at);
        release(&mut d);
    }
    assert_eq!(copied(&mut d).as_deref(), Some("alpha"));
}
