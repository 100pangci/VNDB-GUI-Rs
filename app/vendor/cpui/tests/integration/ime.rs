//! Canvases and areas drawn in `App::paint` that take text: the input method, typed text and
//! editing keys reach only the focused widget.

use crate::common::{Driver, center};
use cpui::accesskit::{Node, Role};
use cpui::{App, Frame, FrameOutput, Key, Rect, Style, Ui};

/// The tag of the area drawn in `App::paint`.
const DOC: u32 = 7;

#[derive(Default)]
struct Notes {
    note: String,
    /// The text of the area drawn in `App::paint`.
    doc: String,
    field: String,
    /// Report a caret to the input method.
    caret: bool,
    /// The composition the canvas last drew.
    drawn: String,
    /// The composition `ui` last kept for `App::paint` to draw.
    composed: String,
    painted: bool,
    /// Backspaces seen by the rest of the window.
    backspaces: u32,
}

impl App for Notes {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).gap(10).w(320)).children(|ui| {
            let (drawn, caret) = (&mut self.drawn, self.caret);
            let editor = ui.canvas(280, 24).ime().aria_label("Note").paint(|p| {
                *drawn = p.ime().map(|ime| ime.preedit().to_owned()).unwrap_or_default();
                if caret {
                    p.ime_caret(Rect::new(40.0, 2.0, 1.0, 20.0));
                }
            });
            if let Some(ime) = ui.ime_on(&editor) {
                self.note.push_str(ime.text());
            }
            if ui.key_pressed_on(&editor, Key::Backspace) {
                self.note.pop();
            }
            let doc = ui.custom_area(DOC, 280, 24).ime().aria_label("Doc").response();
            self.composed.clear();
            if let Some(ime) = ui.ime_on(&doc) {
                self.doc.push_str(ime.text());
                self.composed.push_str(ime.preedit());
                if caret {
                    ui.set_ime_caret(&doc, Rect::new(40.0, 2.0, 1.0, 20.0));
                }
            }
            if ui.key_pressed_on(&doc, Key::Backspace) {
                self.doc.pop();
            }
            ui.text_input(&mut self.field);
            if ui.key_pressed(Key::Backspace) {
                self.backspaces += 1;
            }
        });
    }

    fn paint(&mut self, tag: u32, _frame: &mut Frame<'_>, _rect: Rect) {
        self.painted |= tag == DOC;
    }
}

fn notes(caret: bool) -> Driver<Notes> {
    let mut d = Driver::new(Notes {
        caret,
        ..Notes::default()
    });
    let editor = d.node(Role::Image, "Note");
    d.click_node(&editor);
    d
}

fn bounds(node: &Node) -> Rect {
    let b = node.bounds().unwrap();
    Rect::new(
        b.x0 as f32,
        b.y0 as f32,
        b.width() as f32,
        b.height() as f32,
    )
}

fn compose(d: &mut Driver<Notes>, preedit: &str) -> FrameOutput {
    d.ctx.input.preedit = preedit.to_owned();
    d.ctx.input.preedit_cursor = Some((preedit.len(), preedit.len()));
    d.frame()
}

#[test]
fn a_focused_canvas_composes_at_its_caret_and_commits_once() {
    let mut d = notes(true);
    let out = compose(&mut d, "ni hao");
    let canvas = bounds(&d.first(Role::Image));
    assert!(out.ime, "a focused canvas that takes text enables the IME");
    let area = Rect::new(canvas.x + 40.0, canvas.y + 2.0, 1.0, 20.0);
    assert_eq!(out.ime_area, Some(area), "candidates open at its caret");
    assert_eq!(d.app.drawn, "ni hao");
    assert_eq!(d.app.note, "", "the composition is not text yet");

    d.ctx.input.preedit.clear();
    d.type_text("你好");
    d.frame();
    assert_eq!((d.app.note.as_str(), d.app.drawn.as_str()), ("你好", ""));
    assert_eq!(d.app.field, "", "only the focused widget takes the text");
}

#[test]
fn an_area_drawn_in_paint_takes_text_like_a_canvas() {
    let mut d = notes(true);
    let doc = d.node(Role::Image, "Doc");
    d.click_node(&doc);
    assert!(d.app.painted);
    let out = compose(&mut d, "zhong");
    let area = bounds(&doc);
    let caret = Rect::new(area.x + 40.0, area.y + 2.0, 1.0, 20.0);
    assert_eq!(out.ime_area, Some(caret), "candidates open at its caret");
    assert_eq!(
        (d.app.composed.as_str(), d.app.drawn.as_str()),
        ("zhong", "")
    );

    d.ctx.input.preedit.clear();
    d.type_text("中文");
    d.key(Key::Backspace);
    assert_eq!((d.app.doc.as_str(), d.app.note.as_str()), ("中", ""));
    assert_eq!(d.app.backspaces, 0, "the area claims the editing keys");
    d.app.caret = false;
    assert_eq!(
        d.frame().ime_area,
        Some(area),
        "without a caret, at the area"
    );
}

#[test]
fn candidates_open_at_the_canvas_without_a_caret() {
    let mut d = notes(false);
    let out = d.frame();
    assert_eq!(out.ime_area, Some(bounds(&d.first(Role::Image))));
}

#[test]
fn text_and_editing_keys_reach_only_the_focused_widget() {
    let mut d = notes(true);
    d.type_text("ab");
    d.key(Key::Backspace);
    assert_eq!(d.app.note, "a");
    assert_eq!(d.app.backspaces, 0, "the canvas claims the editing keys");

    let field = d.first(Role::TextInput);
    d.click_at(center(&field));
    let out = compose(&mut d, "x");
    assert_eq!(d.app.drawn, "", "an unfocused canvas gets no composition");
    let area = out.ime_area.unwrap();
    assert!(bounds(&field).contains(area.x, area.y), "{area:?}");
    d.ctx.input.preedit.clear();
    d.type_text("c");
    assert_eq!((d.app.note.as_str(), d.app.field.as_str()), ("a", "c"));
}

#[test]
fn a_canvas_sees_keys_and_text_in_the_order_they_arrived() {
    let mut d = notes(true);
    d.ctx.input.text.push_str("ab");
    d.ctx.input.push_key(Key::Backspace);
    d.ctx.input.text.push('c');
    d.frame();
    assert_eq!(d.app.note, "ac");
}

#[test]
fn moving_focus_away_turns_the_input_method_off() {
    let mut d = notes(true);
    assert!(d.frame().ime);
    d.click_at((390.0, 290.0));
    let out = d.frame();
    assert!(!out.ime && out.ime_area.is_none());
    d.type_text("a");
    assert_eq!(d.app.note, "");
}
