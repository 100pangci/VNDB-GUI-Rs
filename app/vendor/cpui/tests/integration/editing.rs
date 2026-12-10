//! Input editing.

use std::ops::Range;
use std::time::{Duration, Instant};

use cpui::{
    App, Context, Key, Offscreen, Rect, ScrollMetrics, Shortcut, Style, TextSelection, Theme, Ui,
};

#[derive(Default)]
struct Form {
    value: String,
    multiline: bool,
    password: bool,
    read_only: bool,
    max_length: Option<usize>,
    search: bool,
    input: Rect,
    changed: u32,
    submitted: u32,
    pasted: u32,
    /// Keys taken before the input every pass.
    take: Vec<Key>,
    /// Asked of the input once, in this order.
    replace: Option<(Range<usize>, String)>,
    select: Option<Range<usize>>,
    /// Read every pass.
    selection: Option<TextSelection>,
    scroll: Option<ScrollMetrics>,
}

impl App for Form {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).w(320)).children(|ui| {
            let multiline = self.multiline;
            for &key in &self.take {
                ui.take_key(key);
            }
            let input = ui.text_input(&mut self.value);
            let input = input.when(self.password, |i| i.password());
            let input = input.when(self.read_only, |i| i.read_only());
            let input = input.when_some(self.max_length, |i, n| i.max_length(n));
            let input = input.when(self.search, |i| i.icon(cpui::IconName::Search).clearable());
            let r = input.when(multiline, |i| i.multiline(3)).response();
            self.input = r.rect();
            self.changed += u32::from(r.changed());
            self.submitted += u32::from(r.submitted());
            self.pasted += u32::from(r.pasted());
            if let Some((range, text)) = self.replace.take() {
                ui.replace_text(&r, range, &text);
            }
            if let Some(range) = self.select.take() {
                ui.select_text(&r, range);
            }
            (self.selection, self.scroll) = (ui.text_selection(&r), ui.scroll_metrics(&r));
        });
    }
}

/// Presses are spaced too far apart to double-click unless asked.
struct Driver {
    r: Offscreen,
    ctx: Context,
    app: Form,
    start: Instant,
    ms: u64,
    clipboard: Option<String>,
}

impl Driver {
    fn new(value: &str, multiline: bool) -> Driver {
        let mut d = Driver {
            r: Offscreen::new(600.0, 400.0, 1.0).unwrap(),
            ctx: Context::new(Theme::light()),
            app: Form {
                value: value.into(),
                multiline,
                ..Form::default()
            },
            start: Instant::now(),
            ms: 0,
            clipboard: None,
        };
        d.frame();
        d.frame();
        d
    }

    fn frame(&mut self) {
        self.ms += 16;
        self.ctx.input.time = Some(self.start + Duration::from_millis(self.ms));
        self.clipboard = self.ctx.frame(&mut self.r, &mut self.app).clipboard;
    }

    /// Waits `gap` milliseconds, then presses and releases at `at`.
    fn click_after(&mut self, at: (f32, f32), gap: u64) {
        self.ms += gap;
        self.ctx.input.pointer = Some(at);
        self.ctx.input.pressed = true;
        self.frame();
        self.ctx.input.released = true;
        self.frame();
    }

    fn click(&mut self, at: (f32, f32)) {
        self.click_after(at, 1000);
    }

    fn focus(&mut self) {
        let r = self.app.input;
        self.click((r.right() - 4.0, r.y + 12.0));
    }

    fn keys(&mut self, keys: &[Key]) {
        self.ctx.input.keys.extend_from_slice(keys);
        self.frame();
    }

    fn shift_keys(&mut self, keys: &[Key]) {
        self.ctx.input.shift = true;
        self.keys(keys);
        self.ctx.input.shift = false;
    }

    fn type_text(&mut self, text: &str) {
        self.ctx.input.text.push_str(text);
        self.frame();
    }

    /// Composes `preedit` with an input method, which draws it at the caret, then commits `text`.
    fn compose(&mut self, preedit: &str, text: &str) {
        self.ctx.input.preedit = preedit.into();
        self.frame();
        self.ctx.input.preedit.clear();
        self.type_text(text);
    }
}

#[test]
fn select_all_then_typing_replaces_everything() {
    let mut d = Driver::new("旧的内容", false);
    d.focus();
    d.keys(&[Key::SelectAll]);
    d.type_text("新");
    assert_eq!(d.app.value, "新");
    assert!(d.app.changed > 0);
}

#[test]
fn keys_and_text_apply_in_the_order_they_arrived() {
    // Each step is a key or text, delivered in one frame or one per frame.
    enum Step {
        Key(Key),
        Text(&'static str),
    }
    use Step::{Key as K, Text as T};
    for (steps, expected) in [
        (&[K(Key::Backspace), T("x")][..], "Ax"),
        (&[T("x"), K(Key::Backspace)], "AB"),
        (
            &[T("x"), K(Key::Left), T("y"), K(Key::End), T("z")],
            "AByxz",
        ),
        (
            &[
                K(Key::Backspace),
                K(Key::Backspace),
                T("xy"),
                K(Key::Backspace),
            ],
            "x",
        ),
        // Space arrives both as a key and as text.
        (&[K(Key::Backspace), K(Key::Space), T(" "), T("x")], "A x"),
    ] {
        for split in [false, true] {
            let mut d = Driver::new("AB", false);
            d.focus();
            d.keys(&[Key::End]);
            for step in steps {
                match step {
                    K(key) => d.ctx.input.push_key(*key),
                    T(text) => d.ctx.input.text.push_str(text),
                }
                if split {
                    d.frame();
                }
            }
            d.frame();
            assert_eq!(d.app.value, expected, "split: {split}");
        }
    }
}

#[test]
fn input_beyond_the_passes_of_a_frame_waits_for_the_next() {
    let mut d = Driver::new("AB", false);
    d.focus();
    d.keys(&[Key::End]);
    for c in ['a', 'b', 'c', 'd', 'e'] {
        d.ctx.input.text.push(c);
        d.ctx.input.push_key(Key::Backspace);
    }
    d.ctx.input.text.push('f');
    let out = d.ctx.frame(&mut d.r, &mut d.app);
    assert!(out.repaint, "the rest is drawn right away");
    assert_ne!(d.app.value, "ABf");
    d.frame();
    d.frame();
    assert_eq!(d.app.value, "ABf");
}

#[test]
fn keys_pushed_directly_come_after_the_frames_text() {
    let mut d = Driver::new("AB", false);
    d.focus();
    d.keys(&[Key::End]);
    d.ctx.input.keys.push(Key::Backspace);
    d.ctx.input.text.push('x');
    d.frame();
    assert_eq!(d.app.value, "AB");
}

/// Three inputs; Enter in the first sends its text and empties it.
#[derive(Default)]
struct Chat {
    inputs: [String; 3],
    sent: Vec<String>,
}

impl App for Chat {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).gap(10).w(320)).children(|ui| {
            let [first, second, third] = &mut self.inputs;
            if ui.text_input(first).autofocus().response().submitted() {
                self.sent.push(std::mem::take(first));
            }
            ui.text_input(second);
            ui.text_input(third);
        });
    }
}

fn chat() -> (Offscreen, Context, Chat) {
    let (mut r, mut ctx, mut app) = (
        Offscreen::new(400.0, 300.0, 1.0).unwrap(),
        Context::new(Theme::light()),
        Chat::default(),
    );
    ctx.frame(&mut r, &mut app);
    ctx.frame(&mut r, &mut app);
    (r, ctx, app)
}

#[test]
fn text_typed_after_tab_goes_to_the_next_input() {
    let (mut r, mut ctx, mut app) = chat();
    for (i, text) in ["a", "b", "c"].into_iter().enumerate() {
        if i > 0 {
            ctx.input.push_key(Key::Tab);
        }
        ctx.input.text.push_str(text);
    }
    ctx.frame(&mut r, &mut app);
    assert_eq!(app.inputs, ["a", "b", "c"]);
}

#[test]
fn text_typed_after_enter_follows_what_enter_did() {
    let (mut r, mut ctx, mut app) = chat();
    ctx.input.text.push_str("hi");
    ctx.input.push_key(Key::Enter);
    ctx.input.text.push('x');
    ctx.frame(&mut r, &mut app);
    assert_eq!(
        (app.sent.as_slice(), app.inputs[0].as_str()),
        (&["hi".to_owned()][..], "x")
    );
}

#[test]
fn shift_arrows_select_and_words_move_by_word() {
    let mut d = Driver::new("hello big world", false);
    d.focus();
    // Select the last word and type over it.
    d.shift_keys(&[Key::WordLeft]);
    d.type_text("there");
    assert_eq!(d.app.value, "hello big there");
    // Selects the r.
    d.keys(&[Key::Left, Key::Left]);
    d.shift_keys(&[Key::Right]);
    d.keys(&[Key::Backspace]);
    assert_eq!(d.app.value, "hello big thee");
}

#[test]
fn copy_and_cut_fill_the_clipboard_and_paste_flattens_newlines() {
    let mut d = Driver::new("剪切这几个字", false);
    d.focus();
    d.shift_keys(&[Key::Left, Key::Left, Key::Left]);
    d.keys(&[Key::Copy]);
    assert_eq!(d.clipboard.as_deref(), Some("几个字"));
    assert_eq!(
        d.app.value, "剪切这几个字",
        "copying leaves the text unchanged"
    );
    d.keys(&[Key::Cut]);
    assert_eq!(d.clipboard.as_deref(), Some("几个字"));
    assert_eq!(d.app.value, "剪切这");
    // Without a selection, Copy and Cut do nothing.
    d.keys(&[Key::Copy, Key::Cut]);
    assert_eq!(d.clipboard, None);
    // Pasted newlines become spaces in a single-line input.
    d.type_text("第一行\n第二行");
    assert_eq!(d.app.value, "剪切这第一行 第二行");
}

#[test]
fn clicking_places_the_caret_and_double_click_selects_a_word() {
    let mut d = Driver::new("alpha beta", false);
    let r = d.app.input;
    d.click((r.x + 11.0, r.y + 12.0));
    d.type_text(">");
    assert_eq!(d.app.value, ">alpha beta");
    let at = (r.x + 10.0 + 60.0, r.y + 12.0);
    d.click(at);
    d.click_after(at, 100);
    d.type_text("gamma");
    assert_eq!(d.app.value, ">alpha gamma");
}

#[test]
fn long_text_scrolls_to_keep_the_caret_visible() {
    let mut d = Driver::new("", false);
    d.focus();
    d.type_text(&"很长的一行文字".repeat(10));
    d.frame();
    let ime = d.ctx.frame(&mut d.r, &mut d.app).ime_area.unwrap();
    let r = d.app.input;
    assert!(ime.x > r.x && ime.x < r.right(), "{ime:?} {r:?}");
    d.keys(&[Key::Home]);
    let ime = d.ctx.frame(&mut d.r, &mut d.app).ime_area.unwrap();
    assert!(ime.x < r.x + 20.0, "{ime:?}");
}

#[test]
fn multiline_inputs_insert_newlines_and_move_between_lines() {
    let mut d = Driver::new("", true);
    assert!(d.app.input.h > 60.0, "three lines tall: {:?}", d.app.input);
    d.focus();
    d.type_text("第一行");
    d.keys(&[Key::Enter]);
    d.type_text("第二行");
    assert_eq!(d.app.value, "第一行\n第二行");
    // The text lands near the end of the first line.
    d.keys(&[Key::Up]);
    d.keys(&[Key::End]);
    d.type_text("！");
    assert_eq!(d.app.value, "第一行！\n第二行");
    d.keys(&[Key::Down, Key::Home]);
    d.type_text("→");
    assert_eq!(d.app.value, "第一行！\n→第二行");
}

/// Lines kept from the last frame follow an edit that rewraps the paragraph above.
#[test]
fn moving_between_lines_follows_edits_that_rewrap() {
    let mut d = Driver::new("top\nbottom", true);
    d.focus();
    d.type_text(&" wrapped".repeat(30));
    d.keys(&[Key::Down; 12]);
    d.keys(&[Key::Home]);
    d.type_text("→");
    assert!(d.app.value.ends_with("\n→bottom"), "{:?}", d.app.value);
    d.keys(&[Key::Up; 12]);
    d.keys(&[Key::Home]);
    d.type_text("↑");
    assert!(d.app.value.starts_with("↑top wrapped"), "{:?}", d.app.value);
}

#[test]
fn dragging_selects_text() {
    let mut d = Driver::new("drag to select", false);
    let r = d.app.input;
    let y = r.y + 12.0;
    d.ctx.input.pointer = Some((r.x + 11.0, y));
    d.ctx.input.pressed = true;
    d.ctx.input.down = true;
    d.frame();
    // Dragging past the right edge selects to the end.
    d.ctx.input.pointer = Some((r.right() + 40.0, y));
    d.frame();
    d.ctx.input.released = true;
    d.ctx.input.down = false;
    d.frame();
    d.type_text("x");
    assert_eq!(d.app.value, "x");
}

#[test]
fn passwords_are_masked_and_cannot_be_copied() {
    use cpui::accesskit::Role;
    let mut d = Driver::new("密码ab", false);
    d.app.password = true;
    d.frame();
    let shown = |d: &Driver| {
        let nodes = d.ctx.accessibility().nodes;
        let input = nodes.iter().find(|(_, n)| n.role() == Role::PasswordInput);
        input.unwrap().1.value().unwrap().to_owned()
    };
    assert_eq!(
        shown(&d),
        "••••",
        "one dot per character, hidden from assistive technology too"
    );
    d.focus();
    d.type_text("c");
    assert_eq!(
        (d.app.value.as_str(), shown(&d).as_str()),
        ("密码abc", "•••••")
    );
    d.keys(&[Key::SelectAll]);
    d.keys(&[Key::Copy]);
    assert_eq!(d.clipboard, None);
    d.keys(&[Key::Cut]);
    assert_eq!(
        (d.clipboard.clone(), d.app.value.as_str()),
        (None, "密码abc")
    );
    // Arrows move by characters.
    d.keys(&[Key::End, Key::Left, Key::Left, Key::Left, Key::Backspace]);
    assert_eq!(d.app.value, "密abc");
    let r = d.app.input;
    d.click((r.x + 11.0, r.y + 12.0));
    d.type_text("<");
    d.click((r.right() - 4.0, r.y + 12.0));
    d.type_text(">");
    assert_eq!(d.app.value, "<密abc>");
    // A double click selects everything, not a word.
    d.app.value = "one two".into();
    d.frame();
    d.click((r.x + 14.0, r.y + 12.0));
    d.click_after((r.x + 14.0, r.y + 12.0), 100);
    d.type_text("x");
    assert_eq!(d.app.value, "x");
    d.app.value = "a".repeat(200);
    d.frame();
    assert_eq!(shown(&d).chars().count(), 200);
    d.keys(&[Key::End]);
    d.type_text("b");
    assert!(d.app.value.ends_with("ab") && d.app.value.len() == 201);
}

/// A paste is reported once, with the text the clipboard held or without, as when it held an
/// image; a read-only input takes none.
#[test]
fn pastes_are_reported_with_or_without_text() {
    let mut d = Driver::new("", false);
    d.focus();
    d.ctx.input.shortcuts.push(Shortcut::command('v'));
    d.frame();
    assert_eq!((d.app.pasted, d.app.changed), (1, 0));
    d.ctx.input.shortcuts.push(Shortcut::command('v'));
    d.type_text("粘贴");
    assert_eq!((d.app.pasted, d.app.value.as_str()), (2, "粘贴"));
    d.app.read_only = true;
    d.ctx.input.shortcuts.push(Shortcut::command('v'));
    d.frame();
    assert_eq!(d.app.pasted, 2);
}

/// Focus, selection and copy work; nothing changes the text.
#[test]
fn read_only_inputs_can_be_copied_but_not_changed() {
    use cpui::accesskit::Role;
    let mut d = Driver::new("只读的内容", false);
    d.app.read_only = true;
    d.frame();
    let nodes = d.ctx.accessibility().nodes;
    let input = nodes.iter().find(|(_, n)| n.role() == Role::TextInput);
    assert!(input.unwrap().1.is_read_only());
    d.focus();
    d.type_text("新");
    d.keys(&[Key::Backspace, Key::Delete, Key::Enter]);
    d.keys(&[Key::SelectAll]);
    d.keys(&[Key::Cut]);
    assert_eq!((d.clipboard.clone(), d.app.changed), (None, 0));
    d.type_text("替换");
    assert_eq!(d.app.value, "只读的内容");
    d.keys(&[Key::Copy]);
    assert_eq!(d.clipboard.as_deref(), Some("只读的内容"));
}

#[test]
fn only_an_editable_input_asks_for_the_input_method() {
    use cpui::accesskit::Role;
    let mut d = Driver::new("ab", false);
    d.focus();
    let out = d.ctx.frame(&mut d.r, &mut d.app);
    assert!(
        out.ime && out.ime_area.is_some(),
        "an editable input enables the IME"
    );

    d.app.read_only = true;
    let out = d.ctx.frame(&mut d.r, &mut d.app);
    assert!(
        !out.ime && out.ime_area.is_none(),
        "a read-only input leaves the IME off"
    );
    let tree = d.ctx.accessibility();
    let input = tree.nodes.iter().find(|(_, n)| n.role() == Role::TextInput);
    assert_eq!(Some(tree.focus), input.map(|(id, _)| *id), "it keeps focus");
    // Let hover and focus transitions finish so only the preedit could change pixels.
    let settled = |d: &mut Driver| {
        (0..30).for_each(|_| d.frame());
        d.r.snapshot().pixels.clone()
    };
    let before = settled(&mut d);
    d.ctx.input.preedit = "nihao".into();
    assert_eq!(settled(&mut d), before, "composition does not show");
    d.app.read_only = false;
    let editable = settled(&mut d);
    d.ctx.input.preedit.clear();
    assert_ne!(settled(&mut d), editable, "but does in an editable input");
    d.app.read_only = true;
    d.keys(&[Key::SelectAll]);
    d.keys(&[Key::Copy]);
    assert_eq!(d.clipboard.as_deref(), Some("ab"), "it can still be copied");
}

/// The limit counts characters; replacing a selection frees room.
#[test]
fn max_length_stops_typing_and_pasting_at_the_limit() {
    let mut d = Driver::new("中文", false);
    d.app.max_length = Some(4);
    d.focus();
    d.type_text("abc");
    assert_eq!(d.app.value, "中文ab", "room for only two more characters");
    let changes = d.app.changed;
    d.type_text("x");
    assert_eq!((d.app.value.as_str(), d.app.changed), ("中文ab", changes));
    d.shift_keys(&[Key::Left, Key::Left]);
    d.type_text("xyz");
    assert_eq!(d.app.value, "中文xy");
    // Already overlong text stays; it only cannot grow.
    d.app.value = "已经超过四个字".into();
    d.frame();
    d.keys(&[Key::End]);
    d.type_text("!");
    assert_eq!(d.app.value, "已经超过四个字");
    d.keys(&[Key::Backspace]);
    assert_eq!(d.app.value, "已经超过四个");
}

/// Clicks land on the right character beside the icon. The clear button shows only with text,
/// empties it, reports a change and keeps focus.
#[test]
fn inputs_with_an_icon_can_be_cleared() {
    use cpui::accesskit::Role;
    let mut d = Driver::new("alpha beta", false);
    let plain = d.app.input;
    d.app.search = true;
    d.frame();
    d.frame();
    let r = d.app.input;
    assert!(
        r.x > plain.x + 10.0 && r.right() < plain.right() - 10.0,
        "both sides make room"
    );
    d.click((r.x + 1.0, r.y + 12.0));
    d.type_text(">");
    assert_eq!(d.app.value, ">alpha beta");
    // Clicking the icon also focuses.
    d.keys(&[Key::Escape]);
    d.click((plain.x + 12.0, r.y + 12.0));
    d.keys(&[Key::SelectAll]);
    d.type_text("abc");
    assert_eq!(d.app.value, "abc");

    let clear = |d: &Driver| {
        let nodes = d.ctx.accessibility().nodes;
        let found = (nodes.into_iter()).find(|(_, n)| n.role() == Role::Button);
        found.map(|(_, n)| {
            let b = n.bounds().unwrap();
            assert_eq!(n.label(), Some("Clear"));
            (((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
        })
    };
    let changes = d.app.changed;
    let at = clear(&d).expect("clear button shown when there is text");
    d.click(at);
    assert_eq!(d.app.value, "");
    assert_eq!(d.app.changed, changes + 1);
    assert!(clear(&d).is_none(), "clear button disappears once empty");
    d.type_text("x");
    assert_eq!(d.app.value, "x", "focus stays in the input");
}

/// The column of the accent caret along the input's middle line, borders excluded.
fn caret_column(d: &mut Driver) -> usize {
    d.frame();
    let image = d.r.snapshot();
    let accent = {
        let c = Theme::light().accent;
        let channel = |v: f32| (v * 255.0).round() as u32;
        (channel(c.r) << 16) | (channel(c.g) << 8) | channel(c.b)
    };
    let r = d.app.input;
    let y = (r.y + r.h / 2.0) as usize;
    let row = &image.pixels[y * image.width as usize..][..image.width as usize];
    let (from, to) = ((r.x + 4.0) as usize, (r.right() - 4.0) as usize);
    (from..to).find(|&x| row[x] & 0x00ff_ffff == accent).expect("caret not found")
}

/// Without a position, or one off a character boundary, the caret is at the end.
#[test]
fn the_caret_follows_the_input_method_inside_the_composition() {
    let mut d = Driver::new("ab", false);
    d.focus();
    d.keys(&[Key::End]);
    let plain = caret_column(&mut d);
    d.ctx.input.preedit = "nihao".into();
    let end = caret_column(&mut d);
    assert!(
        end > plain,
        "preedit text sits at the caret, with the caret after it"
    );
    d.ctx.input.preedit_cursor = Some((2, 2));
    let middle = caret_column(&mut d);
    d.ctx.input.preedit_cursor = Some((0, 0));
    let start = caret_column(&mut d);
    assert!(start < middle && middle < end, "{start} {middle} {end}");
    assert_eq!(
        start, plain,
        "at the start of the preedit it matches the original caret"
    );
    // A segment being converted: the caret is at its end.
    d.ctx.input.preedit_cursor = Some((0, 2));
    assert_eq!(caret_column(&mut d), middle);
    d.ctx.input.preedit = "你好".into();
    d.ctx.input.preedit_cursor = None;
    let end = caret_column(&mut d);
    for invalid in [(1, 1), (0, 4), (9, 9), (3, 0)] {
        d.ctx.input.preedit_cursor = Some(invalid);
        assert_eq!(caret_column(&mut d), end, "{invalid:?}");
    }
    d.ctx.input.preedit_cursor = Some((3, 3));
    assert!(caret_column(&mut d) < end);
}

#[test]
fn enter_does_not_submit_a_multiline_input_that_cannot_take_a_newline() {
    for (read_only, max_length) in [(true, None), (false, Some(2))] {
        let mut d = Driver::new("ab", true);
        (d.app.read_only, d.app.max_length) = (read_only, max_length);
        d.focus();
        d.keys(&[Key::End, Key::Enter]);
        assert_eq!(d.app.value, "ab");
        assert_eq!(
            d.app.submitted, 0,
            "read_only {read_only}, max_length {max_length:?}"
        );
    }
    // A single line still submits, read-only included.
    let mut d = Driver::new("ab", false);
    d.app.read_only = true;
    d.focus();
    d.keys(&[Key::Enter]);
    assert_eq!(d.app.submitted, 1);
}

/// Sets the focused input's value the way assistive technology does.
fn set_by_assistive_technology(d: &mut Driver, text: &str) {
    use cpui::accesskit::{Action, ActionData, ActionRequest, Role, TreeId};
    let nodes = d.ctx.accessibility().nodes;
    let target = (nodes.iter())
        .find(|(_, n)| matches!(n.role(), Role::TextInput | Role::MultilineTextInput))
        .unwrap()
        .0;
    assert!(d.ctx.accessibility_action(ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: target,
        data: Some(ActionData::Value(text.into())),
    }));
    d.frame();
}

#[test]
fn a_value_set_by_assistive_technology_obeys_the_input_limits() {
    let mut d = Driver::new("", false);
    d.app.max_length = Some(5);
    d.frame();
    set_by_assistive_technology(&mut d, "a\r\nb\ncdefg");
    assert_eq!(d.app.value, "a b c");
    assert_eq!(d.app.changed, 1);
    // The same value again is not a change.
    set_by_assistive_technology(&mut d, "a b c");
    assert_eq!(d.app.changed, 1);

    let mut d = Driver::new("", true);
    set_by_assistive_technology(&mut d, "a\r\nb");
    assert_eq!(d.app.value, "a\nb");
}

#[test]
fn input_methods_compose_after_trailing_spaces_in_multiline_inputs() {
    // At the end of a paragraph, the caret moves past a typed space.
    let mut d = Driver::new("", true);
    d.focus();
    d.type_text("hello");
    let ime_x = |d: &mut Driver| d.ctx.frame(&mut d.r, &mut d.app).ime_area.unwrap().x;
    let before = ime_x(&mut d);
    d.type_text(" ");
    assert!(ime_x(&mut d) > before, "the caret passes the space");
    d.compose("ni", "你");
    assert_eq!(d.app.value, "hello 你");

    // On a line of spaces, before a newline, and among spaces where a line wraps.
    let prefix = "a".repeat(28);
    let inside = [vec![Key::Up, Key::Home], vec![Key::Right; prefix.len() + 1]].concat();
    for (value, keys, composed) in [
        ("   ".to_owned(), vec![], "   你".to_owned()),
        (
            "hello \nworld".to_owned(),
            vec![Key::Up, Key::End],
            "hello 你\nworld".to_owned(),
        ),
        (
            format!("{prefix}   next"),
            inside,
            format!("{prefix} 你  next"),
        ),
    ] {
        let mut d = Driver::new(&value, true);
        d.focus();
        d.keys(&keys);
        d.compose("ni", "你");
        assert_eq!(d.app.value, composed);
    }
}

#[test]
fn the_caret_reaches_past_trailing_spaces_in_multiline_inputs() {
    let mut d = Driver::new("hello ", true);
    d.focus();
    d.keys(&[Key::Home, Key::End]);
    d.type_text("world");
    assert_eq!(d.app.value, "hello world");

    let mut d = Driver::new("hello ", true);
    let r = d.app.input;
    d.click((r.right() - 6.0, r.y + 12.0));
    d.type_text("world");
    assert_eq!(d.app.value, "hello world");

    // Spaces hanging past the edge where the line wraps keep the caret inside.
    let mut d = Driver::new(&format!("{}{}", "a".repeat(28), " ".repeat(30)), true);
    d.focus();
    d.keys(&[Key::End]);
    let caret = d.ctx.frame(&mut d.r, &mut d.app).ime_area.unwrap();
    assert!(caret.right() <= d.app.input.right(), "{caret:?}");
}

/// Typing undoes as one step and a paste as another.
#[test]
fn undo_takes_back_typing_and_pastes() {
    let mut d = Driver::new("", false);
    d.focus();
    d.type_text("he");
    d.type_text("llo");
    d.ctx.input.shortcuts.push(Shortcut::command('v'));
    d.type_text(" world");
    d.keys(&[Key::Undo]);
    assert_eq!(d.app.value, "hello");
    d.keys(&[Key::Undo]);
    assert_eq!(d.app.value, "");
}

#[test]
fn the_app_reads_replaces_and_selects_text_in_steps_of_its_own() {
    let mut d = Driver::new("", false);
    d.focus();
    d.type_text("Some words");
    let selection = d.app.selection.unwrap();
    assert_eq!((selection.caret, selection.range()), (10, 10..10));
    let (caret, input) = (selection.caret_rect, d.app.input);
    assert!(caret.x > input.x && caret.right() < input.right() && caret.y > input.y);

    // A toolbar wraps the first word and keeps it selected; typing replaces it.
    (d.app.replace, d.app.select) = (Some((0..4, "**Some**".into())), Some(2..6));
    d.frame();
    assert_eq!(d.app.value, "**Some** words");
    assert_eq!(d.app.selection.unwrap().range(), 2..6);
    d.type_text("Many");
    assert_eq!(d.app.value, "**Many** words");
    for before in ["**Some** words", "Some words", ""] {
        d.keys(&[Key::Undo]);
        assert_eq!(d.app.value, before);
    }
}

#[test]
fn a_key_taken_before_the_input_does_not_reach_it() {
    let mut d = Driver::new("", true);
    d.focus();
    d.app.take = vec![Key::Enter];
    d.keys(&[Key::Enter]);
    assert_eq!(d.app.value, "");
    d.app.take.clear();
    d.keys(&[Key::Enter]);
    assert_eq!(d.app.value, "\n");
}

#[test]
fn a_multiline_input_scrolls_by_wheel_and_back_to_the_caret_when_it_moves() {
    let lines = (1..=20).map(|n| format!("Line {n}")).collect::<Vec<_>>().join("\n");
    let mut d = Driver::new(&lines, true);
    let scroll = d.app.scroll.unwrap();
    assert!(
        scroll.offset == 0.0 && scroll.max_offset() > 100.0,
        "{scroll:?}"
    );

    // The wheel scrolls the text, not the caret.
    let input = d.app.input;
    d.ctx.input.pointer = Some((input.x + 20.0, input.y + 20.0));
    d.ctx.input.scroll = 40.0;
    d.frame();
    d.frame();
    assert_eq!(d.app.scroll.unwrap().offset, 40.0);
    assert_eq!(d.app.selection.unwrap().caret, lines.len());

    // Moving the caret brings it into view: to the first line, then the last.
    for (at, scrolled) in [(0, false), (lines.len(), true)] {
        d.app.select = Some(at..at);
        d.frame();
        d.frame();
        assert_eq!(d.app.scroll.unwrap().offset > 0.0, scrolled);
        let caret = d.app.selection.unwrap().caret_rect;
        assert!(
            caret.y >= input.y && caret.bottom() <= input.bottom(),
            "{caret:?}"
        );
    }

    // A wheel does not move the text of a single line sideways.
    let mut d = Driver::new(&"A long line ".repeat(10), false);
    let input = d.app.input;
    (d.ctx.input.pointer, d.ctx.input.scroll) = (Some((input.x + 20.0, input.y + 10.0)), 40.0);
    d.frame();
    assert_eq!(d.app.scroll.unwrap().offset, 0.0);
}

#[test]
fn highlights_paint_behind_their_bytes_but_not_behind_a_passwords_dots() {
    struct Found {
        value: String,
        password: bool,
    }
    impl App for Found {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let matches = self.value.match_indices("tent").map(|(at, s)| at..at + s.len());
            let matches: Vec<_> = matches.collect();
            let mut input = ui.text_input(&mut self.value).w(300);
            if self.password {
                input = input.password();
            }
            for range in matches {
                input = input.highlight(range, cpui::Color::hex(0x00ff00));
            }
        }
    }

    let mut r = Offscreen::new(320.0, 60.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Found {
        value: "tent and tent".into(),
        password: false,
    };
    // Runs of columns with the highlight in them.
    let mut runs = |app: &mut Found| {
        ctx.frame(&mut r, app);
        let image = r.snapshot();
        let green = |x: u32| {
            (0..image.height)
                .any(|y| image.pixels[(y * image.width + x) as usize] & 0xffffff == 0x00ff00)
        };
        (0..image.width).filter(|&x| green(x) && (x == 0 || !green(x - 1))).count()
    };
    assert_eq!(runs(&mut app), 2, "one behind each match");
    app.password = true;
    assert_eq!(runs(&mut app), 0);
}

/// A message box that grows to three rows, near the bottom of a page.
#[derive(Default)]
struct Message {
    text: String,
    scrolled: f32,
}

impl App for Message {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.scroll().fill().children(|ui| {
            ui.column().h(250).children(|_| {});
            let area = ui.textarea(&mut self.text).multiline(1).max_rows(3);
            let area = area.aria_label("信息").response();
            self.scrolled = ui.scroll_offset(&area);
        });
    }
}

#[test]
fn a_multiline_input_grows_with_its_text_up_to_its_limit() {
    let mut d = crate::common::Driver::new(Message::default());
    let bounds = |d: &crate::common::Driver<Message>| {
        let node = d.node(cpui::accesskit::Role::MultilineTextInput, "信息");
        node.bounds().unwrap()
    };
    let height = |d: &crate::common::Driver<Message>| bounds(d).y1 - bounds(d).y0;
    let one = height(&d);
    d.key(Key::Tab);
    d.key(Key::Enter);
    let row = height(&d) - one;
    d.key(Key::Enter);
    d.frame();
    assert_eq!(
        (height(&d) - one, d.app.scrolled),
        (2.0 * row, 0.0),
        "all shows"
    );
    d.key(Key::Enter);
    d.frame();
    assert_eq!(height(&d) - one, 2.0 * row, "no taller than three");
    assert!(d.app.scrolled > 0.0);
    assert!(
        bounds(&d).y1 <= 300.0,
        "the page follows the caret as the box grows"
    );
    d.app.text.clear();
    d.frame();
    assert_eq!(height(&d), one);
    // A composition grows it too, and the page follows that as well.
    d.ctx.input.preedit = "zhongwen shurufa ".repeat(8);
    d.frame();
    d.frame();
    assert!(height(&d) > one && bounds(&d).y1 <= 300.0);
}

/// A notepad: a text area between a header and a status line, with a limit on its growing that
/// its height overrides.
#[derive(Default)]
struct Notepad {
    text: String,
    metrics: Option<ScrollMetrics>,
}

impl App for Notepad {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().fill().children(|ui| {
            ui.text("Header");
            let area = ui.textarea(&mut self.text).h_fill().max_rows(200).aria_label("正文");
            let area = area.response();
            self.metrics = ui.scroll_metrics(&area);
            ui.text("Status");
        });
    }
}

#[test]
fn a_multiline_input_takes_the_remaining_height() {
    use cpui::accesskit::Role;
    type Pad = crate::common::Driver<Notepad>;
    let area = |d: &Pad| d.node(Role::MultilineTextInput, "正文").bounds().unwrap();
    let status = |d: &Pad| d.last(Role::Label).bounds().unwrap();
    let mut d = Pad::new(Notepad::default());
    let empty = area(&d);
    assert_eq!(
        status(&d).y1,
        300.0,
        "the status line is at the bottom of the window"
    );
    // Long text scrolls inside it and does not push the status line out.
    d.app.text = "line\n".repeat(100);
    d.frame();
    d.ctx.input.pointer = Some((empty.x0 as f32 + 20.0, empty.y0 as f32 + 20.0));
    d.ctx.input.scroll = 40.0;
    d.frame();
    d.frame();
    assert_eq!(area(&d).y1, empty.y1);
    assert_eq!(d.app.metrics.unwrap().offset, 40.0);
    // A press in the space below shorter text puts the caret at its end.
    d.app.text = "one\ntwo".to_owned();
    d.frame();
    d.click_at((empty.x1 as f32 - 40.0, empty.y1 as f32 - 10.0));
    d.type_text("!");
    assert_eq!(d.app.text, "one\ntwo!");
}

/// Code in an input whose lines are not wrapped.
#[derive(Default)]
struct Source {
    code: String,
    across: Option<ScrollMetrics>,
    down: f32,
    caret: usize,
    selected: usize,
}

impl App for Source {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let area = ui.textarea(&mut self.code).mono().no_wrap().w(200);
        let area = area.response();
        self.across = ui.scroll_metrics_x(&area);
        self.down = ui.scroll_offset(&area);
        let selection = ui.text_selection(&area);
        (self.caret, self.selected) = selection.map_or((0, 0), |s| (s.caret, s.range().len()));
    }
}

#[test]
fn unwrapped_lines_scroll_across_with_the_caret() {
    let code = "x\nlet total = first + second + third + fourth;".to_owned();
    let source = Source {
        code,
        ..Source::default()
    };
    let mut d = crate::common::Driver::new(source);
    d.frame();
    let offset = |d: &crate::common::Driver<Source>| d.app.across.unwrap().offset;
    // Tab leaves the caret at the end, selecting nothing, and brings it into view.
    d.key(Key::Tab);
    d.frame();
    assert_eq!(d.app.selected, 0);
    assert!(offset(&d) > 0.0, "scrolled across");
    // A short line above shows from its start, not from where the caret is on it.
    d.key(Key::Up);
    d.frame();
    assert_eq!(offset(&d), 0.0);
}

/// A line too long for its input, above notes that wrap.
#[derive(Default)]
struct Narrow {
    line: String,
    notes: String,
    jump: Option<f32>,
    metrics: [Option<ScrollMetrics>; 2],
}

impl App for Narrow {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let line = ui.text_input(&mut self.line).autofocus().w(200).response();
        if let Some(offset) = self.jump.take() {
            ui.set_scroll_offset(&line, offset);
        }
        let notes = ui.textarea(&mut self.notes).w(200).response();
        self.metrics = [ui.scroll_metrics(&line), ui.scroll_metrics(&notes)];
    }
}

fn narrow() -> crate::common::Driver<Narrow> {
    let line = "a line of text that is longer than its input".to_owned();
    let app = Narrow {
        line,
        ..Narrow::default()
    };
    let mut d = crate::common::Driver::new(app);
    d.frame();
    d
}

#[test]
fn autofocus_and_caret_keys_show_the_caret() {
    let mut d = narrow();
    let offset = |d: &crate::common::Driver<Narrow>| d.app.metrics[0].unwrap().offset;
    let end = offset(&d);
    assert!(end > 0.0, "autofocus shows the end, where the caret is");
    d.app.jump = Some(0.0);
    d.frame();
    assert_eq!(offset(&d), 0.0);
    // The caret is already at the end: the key still shows it.
    d.key(Key::End);
    d.frame();
    assert_eq!(offset(&d), end);
}

#[test]
fn a_scrolled_line_is_drawn_by_whole_pixels() {
    let mut d = narrow();
    let mut drawn_at = |offset: f32| {
        d.app.jump = Some(offset);
        d.frame();
        d.frame();
        d.r.snapshot().pixels.clone()
    };
    // Less than half a pixel apart: drawn by fractions, the characters would move unevenly.
    assert!(drawn_at(20.0) == drawn_at(20.3));
}

#[test]
fn a_composition_scrolls_and_wraps_with_the_text() {
    let mut d = narrow();
    let metrics = |d: &crate::common::Driver<Narrow>, i: usize| d.app.metrics[i].unwrap();
    let before = metrics(&d, 0).extent;
    d.ctx.input.preedit = "zhongwenshurufa".into();
    d.frame();
    d.frame();
    let line = metrics(&d, 0);
    assert!(line.extent > before);
    assert_eq!(line.offset, line.extent - line.viewport, "its end shows");
    d.ctx.input.preedit.clear();
    d.key(Key::Tab);
    let before = metrics(&d, 1).extent;
    d.ctx.input.preedit = "zhongwen shurufa zhongwen shurufa".into();
    d.frame();
    d.frame();
    assert!(metrics(&d, 1).extent > before, "onto a second line");
    assert_eq!(d.app.notes, "", "nothing is committed yet");
}

#[test]
fn a_text_inputs_scrollbar_drags_and_leaves_the_focus() {
    let code = vec!["line"; 30].join("\n");
    let end = code.len();
    let source = Source {
        code,
        ..Source::default()
    };
    let mut d = crate::common::Driver::new(source);
    d.key(Key::Tab);
    d.frame();
    let at_end = d.app.down;
    let area = d.first(cpui::accesskit::Role::MultilineTextInput);
    let bounds = area.bounds().unwrap();
    // The thumb, at the bottom of the bar along the right.
    let (x, y) = (bounds.x1 as f32 - 5.0, bounds.y1 as f32 - 6.0);
    d.ctx.input.pointer = Some((x, y));
    d.frame();
    d.frame();
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    d.ctx.input.pointer = Some((x, y - 30.0));
    d.frame();
    (d.ctx.input.down, d.ctx.input.released) = (false, true);
    d.frame();
    assert!(d.app.down < at_end, "dragged up");
    assert_eq!(d.app.caret, end, "the press is the bar's, not the text's");
    assert!(d.frame().ime, "still focused");
}
