//! Comboboxes: typing in the field filters the options, for one value or several.

use std::cell::Cell;
use std::fmt;

use crate::common::Driver;
use cpui::accesskit::Role;
use cpui::{App, Key, Sizing, Ui};

const FRUITS: [(u8, &str); 5] = [
    (1, "Apple"),
    (2, "Apricot"),
    (3, "Banana"),
    (4, "Cherry"),
    (5, "Grape"),
];

#[derive(Default)]
struct Page {
    fruit: u8,
    changes: u32,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // The button above keeps the list below the combobox.
        ui.button("Other");
        let combobox = ui.combobox(&mut self.fruit, &FRUITS).placeholder("Pick");
        self.changes += u32::from(combobox.w(200).changed());
    }
}

fn options(d: &Driver<impl App>) -> Vec<String> {
    (d.nodes().into_iter())
        .filter(|(_, n)| n.role() == Role::ListBoxOption)
        .map(|(_, n)| n.label().unwrap().to_owned())
        .collect()
}

fn open(d: &mut Driver<impl App>) {
    let trigger = d.first(Role::ComboBox);
    d.click_node(&trigger);
    d.frame();
}

#[test]
fn it_shows_the_placeholder_until_a_value_matches() {
    let mut d = Driver::new(Page::default());
    let node = d.first(Role::ComboBox);
    assert_eq!((node.value(), node.placeholder()), (None, Some("Pick")));
    assert_eq!(node.is_expanded(), Some(false));
    d.app.fruit = 3;
    d.frame();
    assert_eq!(d.first(Role::ComboBox).value(), Some("Banana"));
}

#[test]
fn a_closed_unfocused_combobox_skips_match_formatting() {
    struct Label {
        text: &'static str,
        formats: Cell<usize>,
    }

    impl fmt::Display for Label {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            self.formats.set(self.formats.get() + 1);
            f.write_str(self.text)
        }
    }

    struct Picker {
        selected: Vec<u8>,
        multiple: bool,
        width: Option<Sizing>,
        options: [(u8, Label); 2],
    }

    impl App for Picker {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().w(260).children(|ui| {
                let field = if self.multiple {
                    ui.multi_combobox(&mut self.selected, &self.options)
                } else {
                    ui.combobox(&mut self.selected[0], &self.options)
                };
                field.when_some(self.width, |field, width| field.w(width));
            });
        }
    }

    for (width, multiple, formats) in [
        (Some(Sizing::Fixed(200.0)), false, 0),
        (Some(Sizing::FILL), false, 0),
        (Some(Sizing::Percent(0.75)), false, 0),
        (None, true, 0),
        (None, false, 1), // Automatic width still checks its measurement cache.
    ] {
        let mut d = Driver::new(Picker {
            selected: vec![1],
            multiple,
            width,
            options: [(1, "Apple"), (2, "Pear")].map(|(id, text)| {
                (
                    id,
                    Label {
                        text,
                        formats: Cell::new(0),
                    },
                )
            }),
        });
        d.app.options[1].1.formats.set(0);
        d.frame();
        let field = d.first(Role::ComboBox);
        assert_eq!(field.is_expanded(), Some(false));
        assert_eq!(
            d.app.options[1].1.formats.get(),
            formats,
            "unselected label formats with width {width:?}, multiple: {multiple}"
        );

        d.app.options[1].1.text = "Green pear";
        d.click_node(&field);
        d.frame();
        let pear = d.node(Role::ListBoxOption, "Green pear");
        d.click_node(&pear);
        let expected: &[u8] = if multiple { &[1, 2] } else { &[2] };
        assert_eq!(d.app.selected, expected);
    }
}

#[test]
fn typing_filters_the_options_ignoring_case() {
    let mut d = Driver::new(Page::default());
    open(&mut d);
    assert_eq!(d.first(Role::ComboBox).is_expanded(), Some(true));
    assert_eq!(options(&d).len(), 5);
    d.type_text("AP");
    d.frame();
    assert_eq!(options(&d), ["Apple", "Apricot", "Grape"]);
    d.type_text("r");
    d.frame();
    assert_eq!(options(&d), ["Apricot"]);
    d.type_text("zz");
    d.frame();
    assert!(options(&d).is_empty());
    let texts: Vec<_> = (d.nodes().into_iter())
        .filter_map(|(_, n)| n.value().map(str::to_owned))
        .collect();
    assert!(texts.iter().any(|t| t == "No results"), "{texts:?}");
    assert_eq!(
        (d.app.fruit, d.app.changes),
        (0, 0),
        "filtering does not change the value"
    );
}

#[test]
fn composing_does_not_filter_until_mixed_text_is_committed() {
    #[derive(Default)]
    struct Picker {
        selected: u8,
    }

    impl App for Picker {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.button("Other");
            ui.combobox(
                &mut self.selected,
                &[
                    (1, "工具Tool"),
                    (2, "Tool软件Kit"),
                    (3, "TOOL软件下载"),
                    (4, "tool"),
                ],
            );
        }
    }

    let mut d = Driver::new(Picker::default());
    open(&mut d);
    d.type_text("tOOL");
    d.frame();
    assert_eq!(
        options(&d),
        ["工具Tool", "Tool软件Kit", "TOOL软件下载", "tool"]
    );

    let preedit = "ruanjian";
    d.ctx.input.preedit = preedit.to_owned();
    d.ctx.input.preedit_cursor = Some((preedit.len(), preedit.len()));
    assert!(d.frame().ime);
    assert_eq!(d.first(Role::ComboBox).value(), Some("tOOL"));
    assert_eq!(
        options(&d),
        ["工具Tool", "Tool软件Kit", "TOOL软件下载", "tool"]
    );

    d.ctx.input.preedit.clear();
    d.ctx.input.preedit_cursor = None;
    d.type_text("软件");
    d.frame();
    assert_eq!(options(&d), ["Tool软件Kit", "TOOL软件下载"]);

    d.type_text("kIT");
    d.frame();
    assert_eq!(options(&d), ["Tool软件Kit"]);
    d.key(Key::Enter);
    assert_eq!(d.app.selected, 2);
}

#[test]
fn keys_the_list_takes_leave_the_typing_order_intact() {
    let mut d = Driver::new(Page::default());
    open(&mut d);
    // In one frame: the list takes Down, and Backspace still removes the `x` typed before it.
    d.ctx.input.text.push_str("ap");
    d.ctx.input.push_key(Key::Down);
    d.ctx.input.text.push('x');
    d.ctx.input.push_key(Key::Backspace);
    d.ctx.input.text.push('r');
    d.frame();
    d.frame();
    assert_eq!(d.first(Role::ComboBox).value(), Some("apr"));
}

#[test]
fn han_queries_match_contiguous_text_in_mixed_labels() {
    #[derive(Default)]
    struct Picker(usize);

    impl App for Picker {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.button("Other");
            ui.combobox(
                &mut self.0,
                &[
                    (1, "工具Kit"),
                    (2, "工具CATALOG"),
                    (3, "工Tool具"),
                    (4, "Device工具Kit"),
                ],
            )
            .w(200);
        }
    }

    let mut d = Driver::new(Picker::default());
    let field = d.first(Role::ComboBox);
    d.click_node(&field);
    d.frame();

    let preedit = "gongju";
    d.ctx.input.preedit = preedit.to_owned();
    d.ctx.input.preedit_cursor = Some((preedit.len(), preedit.len()));
    assert!(d.frame().ime);
    assert_eq!(d.first(Role::ListBox).size_of_set(), Some(4));
    d.ctx.input.preedit.clear();
    d.ctx.input.preedit_cursor = None;

    let labels = |d: &Driver<Picker>| -> Vec<_> {
        d.nodes()
            .into_iter()
            .filter(|(_, node)| node.role() == Role::ListBoxOption)
            .map(|(_, node)| node.label().unwrap().to_owned())
            .collect()
    };
    d.type_text("工具");
    assert_eq!(labels(&d), ["工具Kit", "工具CATALOG", "Device工具Kit"]);
    d.type_text("kIT");
    assert_eq!(labels(&d), ["工具Kit", "Device工具Kit"]);
    d.key(Key::Down);
    d.key(Key::Enter);
    assert_eq!(d.app.0, 4);
}

#[test]
fn arrows_move_through_the_matches_and_enter_chooses() {
    let mut d = Driver::new(Page::default());
    open(&mut d);
    d.type_text("a");
    d.frame();
    assert_eq!(options(&d), ["Apple", "Apricot", "Banana", "Grape"]);
    d.key(Key::Down);
    d.key(Key::Down);
    d.key(Key::Up);
    d.key(Key::Enter);
    assert_eq!((d.app.fruit, d.app.changes), (2, 1));
    let node = d.first(Role::ComboBox);
    assert_eq!(
        (node.value(), node.is_expanded()),
        (Some("Apricot"), Some(false))
    );
    assert!(options(&d).is_empty(), "the list closes after a selection");
    // Focus stays: an arrow shows every option again, with the current one highlighted.
    d.key(Key::Down);
    d.frame();
    assert_eq!(options(&d).len(), 5);
    assert_eq!(d.app.fruit, 2, "the arrow that opens it does not move");
    d.key(Key::Down);
    d.key(Key::Enter);
    assert_eq!(d.app.fruit, 3);
}

#[test]
fn clicking_an_option_chooses_it() {
    let mut d = Driver::new(Page::default());
    open(&mut d);
    d.click(Role::ListBoxOption, "Cherry");
    d.frame();
    assert_eq!((d.app.fruit, d.app.changes), (4, 1));
    open(&mut d);
    let selected: Vec<_> = (d.nodes().into_iter())
        .filter(|(_, n)| n.role() == Role::ListBoxOption && n.is_selected() == Some(true))
        .map(|(_, n)| n.label().unwrap().to_owned())
        .collect();
    assert_eq!(selected, ["Cherry"]);
    // Choosing the same option is not a change.
    d.click(Role::ListBoxOption, "Cherry");
    d.frame();
    assert_eq!(d.app.changes, 1);
}

#[test]
fn escape_and_a_press_outside_close_it_without_choosing() {
    let mut d = Driver::new(Page::default());
    open(&mut d);
    d.type_text("ban");
    d.key(Key::Escape);
    d.frame();
    assert!(options(&d).is_empty());
    assert_eq!(d.app.fruit, 0);
    open(&mut d);
    assert_eq!(options(&d).len(), 5);
    d.click(Role::Button, "Other");
    d.frame();
    assert!(options(&d).is_empty());
    assert_eq!((d.app.fruit, d.app.changes), (0, 0));
}

#[test]
fn typing_in_the_closed_field_opens_the_list() {
    let mut d = Driver::new(Page::default());
    d.key(Key::Tab);
    d.key(Key::Tab);
    assert_eq!(d.first(Role::ComboBox).is_expanded(), Some(false));
    d.type_text("ch");
    d.frame();
    assert_eq!(options(&d), ["Cherry"]);
    d.key(Key::Enter);
    assert_eq!(d.app.fruit, 4);
    assert_eq!(d.first(Role::ComboBox).value(), Some("Cherry"));
}

#[test]
fn closing_without_choosing_puts_the_chosen_option_back() {
    let mut d = Driver::new(Page {
        fruit: 3,
        ..Page::default()
    });
    open(&mut d);
    // The chosen text is selected, so typing replaces it; every option shows until then.
    assert_eq!(options(&d).len(), 5);
    d.type_text("gr");
    d.frame();
    assert_eq!(d.first(Role::ComboBox).value(), Some("gr"));
    let field = d.first_of(Role::ComboBox).0;
    d.key(Key::Escape);
    d.frame();
    assert_eq!(d.first(Role::ComboBox).value(), Some("Banana"));
    assert_eq!((d.app.fruit, d.app.changes), (3, 0));
    // Closing the list leaves the keyboard in the field.
    assert_eq!(d.ctx.accessibility().focus, field);
}

#[derive(Default)]
struct Many {
    fruits: Vec<u8>,
    changes: u32,
}

impl App for Many {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.button("Other");
        let combobox = ui.multi_combobox(&mut self.fruits, &FRUITS).placeholder("Pick");
        self.changes += u32::from(combobox.changed());
    }
}

#[test]
fn several_options_are_chosen_and_removed() {
    let mut d = Driver::new(Many::default());
    let field = d.first(Role::ComboBox);
    assert_eq!(field.placeholder(), Some("Pick"));
    d.click_node(&field);
    d.frame();
    d.click(Role::ListBoxOption, "Banana");
    d.frame();
    // The list stays open for the next one.
    d.click(Role::ListBoxOption, "Apple");
    d.frame();
    assert_eq!((d.app.fruits.clone(), d.app.changes), (vec![3, 1], 2));
    assert_eq!(d.first(Role::ComboBox).is_expanded(), Some(true));
    // Typing filters, Enter chooses, and the text is cleared for the next search.
    d.type_text("gr");
    d.frame();
    d.key(Key::Enter);
    d.frame();
    assert_eq!(d.app.fruits, [3, 1, 5]);
    assert_eq!(d.first(Role::ComboBox).value(), None);
    // Choosing a chosen option removes it.
    d.click(Role::ListBoxOption, "Apple");
    d.frame();
    assert_eq!(d.app.fruits, [3, 5]);
    // Backspace in the empty field removes the last one.
    d.key(Key::Backspace);
    assert_eq!(d.app.fruits, [3]);
    // Each chosen option has a button that removes it.
    let remove = (d.nodes().into_iter())
        .find(|(_, n)| n.role() == Role::Button && n.description() == Some("Banana"));
    let remove = remove.expect("a button to remove Banana").1;
    d.click_node(&remove);
    d.frame();
    assert!(d.app.fruits.is_empty());
    assert_eq!(d.first(Role::ComboBox).is_expanded(), Some(true));
    assert_eq!(d.app.changes, 6);
}

#[test]
fn a_click_on_the_arrow_or_a_check_is_on_the_field_or_its_option() {
    let mut d = Driver::new(Many::default());
    // The arrow is past the end of the text, and a check at the end of its option.
    let text = d.first(Role::ComboBox).bounds().unwrap();
    d.click_at((text.x1 as f32 + 13.0, (text.y0 + text.y1) as f32 / 2.0));
    assert_eq!(d.first(Role::ComboBox).is_expanded(), Some(true));
    d.click(Role::ListBoxOption, "Banana");
    d.frame();
    let option = d.node(Role::ListBoxOption, "Banana").bounds().unwrap();
    d.click_at((
        option.x1 as f32 - 13.0,
        (option.y0 + option.y1) as f32 / 2.0,
    ));
    assert!(d.app.fruits.is_empty());
}

struct NumberedLabel {
    number: usize,
    formats: Cell<usize>,
}

impl fmt::Display for NumberedLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.formats.set(self.formats.get() + 1);
        write!(f, "Option {}", self.number)
    }
}

/// A combobox of a thousand options.
struct Thousand {
    value: usize,
    options: Vec<(usize, NumberedLabel)>,
}

impl App for Thousand {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.button("Other");
        ui.combobox(&mut self.value, &self.options).w(200);
    }
}

#[test]
fn a_long_list_builds_and_formats_the_options_near_view_and_follows_the_keyboard() {
    let options = (0..1000)
        .map(|i| {
            (
                i,
                NumberedLabel {
                    number: i,
                    formats: Cell::new(0),
                },
            )
        })
        .collect();
    let mut d = Driver::new(Thousand { value: 0, options });
    let trigger = d.first(Role::ComboBox);
    d.click_node(&trigger);
    d.frame();
    assert_eq!(d.first(Role::ListBox).size_of_set(), Some(1000));
    for (_, label) in &d.app.options {
        label.formats.set(0);
    }
    d.frame();
    let formats: usize = d.app.options.iter().map(|(_, label)| label.formats.get()).sum();
    assert!(formats < 60, "formatted {formats} labels");

    let built = |d: &Driver<Thousand>| {
        let nodes = d.nodes().into_iter();
        nodes.filter(|(_, n)| n.role() == Role::ListBoxOption).count()
    };
    assert!(built(&d) < 60, "built {} options", built(&d));
    for _ in 0..100 {
        d.key(Key::Down);
    }
    assert!(built(&d) < 60);
    assert_eq!(
        d.node(Role::ListBoxOption, "Option 100").position_in_set(),
        Some(100)
    );
    d.key(Key::Enter);
    assert_eq!(d.app.value, 100);

    // Opening with a selection further down and then clearing a query both restore all rows.
    d.key(Key::Down);
    assert_eq!(
        d.node(Role::ListBoxOption, "Option 100").is_selected(),
        Some(true)
    );
    d.type_text("999");
    d.frame();
    assert_eq!(d.first(Role::ListBox).size_of_set(), Some(1));
    for _ in 0..3 {
        d.key(Key::Backspace);
    }
    assert_eq!(d.first(Role::ListBox).size_of_set(), Some(1000));
    d.app.options.clear();
    d.frame();
    assert_eq!(d.first(Role::ListBox).size_of_set(), Some(0));
    d.key(Key::Enter);
    assert_eq!(d.app.value, 100);
}

#[test]
fn a_field_over_a_combobox_scrolled_out_of_view_takes_the_press() {
    #[derive(Default)]
    struct Scrolled {
        name: String,
        fruit: u8,
    }

    impl App for Scrolled {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.text_input(&mut self.name).w(200);
            ui.scroll().h(80).children(|ui| {
                ui.combobox(&mut self.fruit, &FRUITS).w(200);
                ui.column().h(200);
            });
        }
    }

    let mut d = Driver::new(Scrolled::default());
    // The combobox scrolls up under the field.
    d.ctx.input.pointer = Some((50.0, 60.0));
    d.ctx.input.scroll = 40.0;
    d.frame();
    let name = d.first(Role::TextInput);
    d.click_node(&name);
    d.type_text("Kiwi");
    assert_eq!(d.app.name, "Kiwi");
}
