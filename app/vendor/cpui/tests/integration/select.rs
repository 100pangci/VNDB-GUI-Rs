//! Selects with many options: only the options near view are built.

use crate::common::{Driver, center, rect_center};
use cpui::accesskit::Role;
use cpui::{App, Key, Rect, Style, Ui};

/// A select of a thousand options.
struct Thousand {
    selected: usize,
    options: Vec<(usize, String)>,
    field: Rect,
}

impl Thousand {
    fn new(selected: usize) -> Thousand {
        let options = (0..1000).map(|i| (i, format!("Option {i}"))).collect();
        Thousand {
            selected,
            options,
            field: Rect::default(),
        }
    }
}

impl App for Thousand {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let select = ui.select(&mut self.selected, &self.options).w(200);
            self.field = select.response().rect();
        });
    }
}

fn listed(d: &Driver<Thousand>) -> Vec<String> {
    let options = d.nodes().into_iter().filter(|(_, n)| n.role() == Role::ListBoxOption);
    options.filter_map(|(_, n)| n.label().map(str::to_owned)).collect()
}

#[test]
fn a_long_select_builds_the_options_near_view_and_its_ends() {
    let mut d = Driver::new(Thousand::new(500));
    d.click_at(rect_center(d.app.field));
    let listed = listed(&d);
    assert!(listed.len() < 60, "built {} options", listed.len());
    for kept in ["Option 0", "Option 1", "Option 500", "Option 999"] {
        assert!(listed.iter().any(|l| l == kept), "{kept} in {listed:?}");
    }
    // Up from the first option wraps to the last.
    d.key(Key::Down);
    d.key(Key::Up);
    d.key(Key::Enter);
    assert_eq!(d.app.selected, 999);
}

#[test]
fn scrolling_a_long_select_builds_the_options_it_reaches() {
    let mut d = Driver::new(Thousand::new(0));
    d.click_at(rect_center(d.app.field));
    let field = d.app.field;
    d.ctx.input.pointer = Some((field.x + 20.0, field.bottom() + 40.0));
    d.ctx.input.scroll = 20.0 * 28.0 * 10.0;
    d.frame();
    let listed = listed(&d);
    assert!(listed.len() < 60, "built {} options", listed.len());
    assert!(listed.iter().any(|l| l == "Option 210"), "{listed:?}");
}

#[test]
fn a_press_opens_the_select_and_letting_go_on_an_option_chooses_it() {
    let mut d = Driver::new(Thousand::new(0));
    d.press_at(rect_center(d.app.field));
    assert!(!listed(&d).is_empty(), "open while the button is held");
    let option = center(&d.node(Role::ListBoxOption, "Option 3"));
    d.move_to(option);
    d.release_at(option);
    assert_eq!(d.app.selected, 3);
    assert!(listed(&d).is_empty());
}

/// A select as wide as its options, whose labels the test changes.
struct Labels {
    selected: usize,
    labels: Vec<(usize, String)>,
    field: Rect,
}

impl App for Labels {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            self.field = ui.select(&mut self.selected, &self.labels).response().rect();
        });
    }
}

#[test]
fn the_width_follows_the_labels_as_they_change() {
    let labels = vec![(0, "Tea".to_owned()), (1, "Milk".to_owned())];
    let mut d = Driver::new(Labels {
        selected: 0,
        labels,
        field: Rect::default(),
    });
    d.frame();
    let narrow = d.app.field.w;
    d.app.labels[1].1 = "Milk with a long description".to_owned();
    d.frame();
    d.frame();
    assert!(
        d.app.field.w > narrow + 50.0,
        "{} after {narrow}",
        d.app.field.w
    );
}

/// Scrolls an open `Thousand` select by about `rows` options.
fn scroll_list(d: &mut Driver<Thousand>, rows: f32) {
    let field = d.app.field;
    d.ctx.input.pointer = Some((field.x + 20.0, field.bottom() + 40.0));
    d.ctx.input.scroll = rows * 28.0;
    d.frame();
}

#[test]
fn the_focused_option_keeps_its_place_when_scrolled_out_of_view() {
    let mut d = Driver::new(Thousand::new(0));
    d.click_at(rect_center(d.app.field));
    d.key(Key::Down);
    d.key(Key::Down);
    scroll_list(&mut d, 400.0);
    // The next option, not the first one near view.
    d.key(Key::Down);
    d.key(Key::Enter);
    assert_eq!(d.app.selected, 2);

    d.click_at(rect_center(d.app.field));
    d.key(Key::Down);
    scroll_list(&mut d, 400.0);
    d.key(Key::Enter);
    assert_eq!(
        d.app.selected, 0,
        "Enter chooses the focused option out of view"
    );
}

#[test]
fn assistive_technology_hears_how_many_options_there_are() {
    let mut d = Driver::new(Thousand::new(500));
    d.click_at(rect_center(d.app.field));
    let list = d.last(Role::ListBox);
    assert_eq!(list.size_of_set(), Some(1000));
    let option = d.node(Role::ListBoxOption, "Option 500");
    assert_eq!(option.position_in_set(), Some(500));
}

/// A select and tabs with their middle choice disabled, and a combobox of several with that one
/// chosen already.
#[derive(Default)]
struct Locked {
    pick: u8,
    tab: u8,
    roles: Vec<u8>,
}

impl App for Locked {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let all = [(0, "甲"), (1, "乙"), (2, "丙")];
        ui.select(&mut self.pick, &all).disabled_options(&[1]);
        ui.tabs(&mut self.tab, &[(0, "一"), (1, "二"), (2, "三")]).disabled_tabs(&[1]);
        ui.multi_combobox(&mut self.roles, &all).disabled_options(&[1]);
    }
}

#[test]
fn disabled_choices_are_passed_over_and_kept() {
    let mut d = Driver::new(Locked {
        roles: vec![1, 0],
        ..Locked::default()
    });
    d.key(Key::Tab);
    d.key(Key::Down);
    d.key(Key::Tab);
    d.key(Key::Right);
    assert_eq!((d.app.pick, d.app.tab), (2, 2));
    assert!(d.node(Role::Tab, "二").is_disabled());
    d.click(Role::Tab, "二");
    assert_eq!(d.app.tab, 2);
    // Backspace takes the choice that can be removed, then nothing.
    d.key(Key::Tab);
    d.key(Key::Backspace);
    d.key(Key::Backspace);
    assert_eq!(d.app.roles, [1]);
    // The list opens past the disabled option, which Enter would otherwise choose again.
    d.key(Key::Down);
    d.key(Key::Enter);
    assert_eq!(d.app.roles, [1, 2]);
}
