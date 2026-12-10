//! Multiple selection in tables.

use crate::common;

use std::collections::BTreeSet;

use common::Driver;
use cpui::accesskit::Role;
use cpui::{Align, App, Key, ScrollMetrics, TableColumn, Ui};

#[derive(Default)]
struct Page {
    picked: BTreeSet<usize>,
    last: Option<usize>,
    changes: u32,
    /// Shows 3 rows instead of 8.
    shrunk: bool,
    /// Leaves the last chosen row to the table.
    unbound: bool,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let columns = [TableColumn::new("名称")];
        let rows = if self.shrunk { 3 } else { 8 };
        let table = ui.table(&columns, rows).row_height(20.0).h(240).selection(&mut self.picked);
        let table = if self.unbound {
            table
        } else {
            table.selected(&mut self.last)
        };
        let result = table.show(|row, i| {
            row.text(format_args!("第 {i} 行"));
        });
        self.changes += u32::from(result.changed());
    }
}

fn click(d: &mut Driver<Page>, row: usize, command: bool, shift: bool) {
    let rows: Vec<_> = (d.nodes().into_iter()).filter(|(_, n)| n.role() == Role::Row).collect();
    (d.ctx.input.command, d.ctx.input.shift) = (command, shift);
    d.click_node(&rows[row].1);
    (d.ctx.input.command, d.ctx.input.shift) = (false, false);
}

fn picked(d: &Driver<Page>) -> Vec<usize> {
    d.app.picked.iter().copied().collect()
}

#[test]
fn clicks_select_one_row_toggle_with_command_and_extend_with_shift() {
    let mut d = Driver::new(Page::default());
    click(&mut d, 1, false, false);
    assert_eq!((picked(&d), d.app.last), (vec![1], Some(1)));
    click(&mut d, 4, true, false);
    assert_eq!(picked(&d), [1, 4]);
    click(&mut d, 4, true, false);
    assert_eq!(picked(&d), [1]);
    // Shift selects from the last anchor.
    click(&mut d, 6, false, true);
    assert_eq!(picked(&d), [4, 5, 6]);
    click(&mut d, 2, false, true);
    assert_eq!(picked(&d), [2, 3, 4]);
    click(&mut d, 0, false, false);
    assert_eq!(picked(&d), [0]);
    let selected: Vec<_> = (d.nodes().into_iter())
        .filter(|(_, n)| n.role() == Role::Row)
        .map(|(_, n)| n.is_selected())
        .collect();
    assert_eq!(selected[..2], [Some(true), Some(false)]);
}

#[test]
fn the_keyboard_moves_extends_and_selects_all() {
    let mut d = Driver::new(Page::default());
    click(&mut d, 2, false, false);
    d.key(Key::Down);
    assert_eq!(picked(&d), [3]);
    d.ctx.input.shift = true;
    d.key(Key::Down);
    d.key(Key::Down);
    assert_eq!(
        picked(&d),
        [3, 4, 5],
        "Shift with an arrow extends from the anchor"
    );
    d.key(Key::Up);
    assert_eq!(picked(&d), [3, 4]);
    d.ctx.input.shift = false;
    d.key(Key::SelectAll);
    assert_eq!(picked(&d), (0..8).collect::<Vec<_>>());
    let changes = d.app.changes;
    d.key(Key::SelectAll);
    d.frame();
    assert_eq!(d.app.changes, changes);
}

#[test]
fn rows_that_are_gone_leave_the_selection() {
    let mut d = Driver::new(Page::default());
    click(&mut d, 6, false, false);
    let changes = d.app.changes;
    d.app.shrunk = true;
    d.frame();
    assert_eq!((picked(&d), d.app.last), (vec![], None));
    assert!(d.app.changes > changes, "reported as a change");
    // Back, row 6 is another record: it stays deselected, so Enter activates nothing.
    d.app.shrunk = false;
    d.frame();
    assert_eq!((picked(&d), d.app.last), (vec![], None));
    // Shift selects from the target, as the anchor is gone too.
    click(&mut d, 1, false, true);
    assert_eq!(picked(&d), [1]);
}

#[test]
fn a_secondary_click_keeps_a_selection_it_lands_on() {
    let mut d = Driver::new(Page::default());
    click(&mut d, 1, false, false);
    click(&mut d, 3, false, true);
    let rows: Vec<_> = (d.nodes().into_iter()).filter(|(_, n)| n.role() == Role::Row).collect();
    let secondary = |d: &mut Driver<Page>, row: usize| {
        d.ctx.input.pointer = Some(common::center(&rows[row].1));
        d.ctx.input.secondary = true;
        d.frame();
        d.frame();
    };
    secondary(&mut d, 2);
    assert_eq!(picked(&d), [1, 2, 3]);
    secondary(&mut d, 6);
    assert_eq!(picked(&d), [6]);
}

/// Where the text `value` is shown.
fn shown<A: App>(d: &Driver<A>, value: &str) -> cpui::accesskit::Rect {
    let nodes = d.nodes();
    let found = nodes.iter().find(|(_, n)| n.value() == Some(value));
    found.unwrap().1.bounds().unwrap()
}

struct Wide;

impl App for Wide {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let columns = [
            TableColumn::new("名称").w(120).resizable().align(Align::End),
            TableColumn::new("大小"),
        ];
        ui.table(&columns, 3).row_height(20.0).show(|row, i| {
            row.text(format_args!("甲{i}"));
            row.text(format_args!("乙{i}"));
        });
    }
}

/// No narrower than the minimum; a double click restores the declared width.
#[test]
fn dragging_a_header_edge_resizes_the_column() {
    let mut d = Driver::new(Wide);
    // Left edges of the second column's header and body text.
    let second = |d: &Driver<Wide>| (shown(d, "大小").x0, shown(d, "乙0").x0);
    assert_eq!(
        second(&d),
        (145.0, 145.0),
        "border 1, padding 12, first column 120, gap 12"
    );
    assert_eq!(
        (shown(&d, "名称").x1, shown(&d, "甲0").x1),
        (133.0, 133.0),
        "the handle takes nothing from its column"
    );
    // The handle is 7 wide, in the gap after the column, centered at 139.5.
    let drag = |d: &mut Driver<Wide>, from: f32, x: f32| {
        d.ctx.input.pointer = Some((from, 11.0));
        (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
        d.frame();
        d.ctx.input.pointer = Some((x, 11.0));
        d.frame();
        (d.ctx.input.released, d.ctx.input.down) = (true, false);
        d.frame();
        d.frame();
    };
    drag(&mut d, 139.5, 219.5);
    assert_eq!(
        second(&d),
        (225.0, 225.0),
        "the handle's centre follows the pointer: 80 wider"
    );
    drag(&mut d, 219.5, 20.0);
    assert_eq!(
        second(&d),
        (65.0, 65.0),
        "not below the minimum width of 40"
    );
    // The handle is now at 13 + 40 + 6.5.
    let at = (59.5, 11.0);
    d.click_at(at);
    d.click_at(at);
    d.frame();
    assert_eq!(second(&d), (145.0, 145.0));
}

/// The app's empty vector gets filled; drags write to it and its widths are used.
#[derive(Default)]
struct Kept {
    widths: Vec<f32>,
}

impl App for Kept {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let columns = [
            TableColumn::new("名称").w(120).resizable(),
            TableColumn::new("大小"),
        ];
        let table = ui.table(&columns, 3).row_height(20.0);
        table.column_widths(&mut self.widths).show(|row, i| {
            row.text(format_args!("甲{i}"));
            row.text(format_args!("乙{i}"));
        });
    }
}

#[test]
fn column_widths_can_be_bound_to_the_application() {
    let mut d = Driver::new(Kept::default());
    assert_eq!(
        d.app.widths,
        [-1.0, -1.0],
        "columns never dragged are negative"
    );
    let second = |d: &Driver<Kept>| shown(d, "乙0").x0;
    d.ctx.input.pointer = Some((139.5, 11.0));
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    assert_eq!(d.app.widths, [-1.0, -1.0], "a press alone records no width");
    d.ctx.input.pointer = Some((219.5, 11.0));
    d.frame();
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    d.frame();
    d.frame();
    assert_eq!(d.app.widths, [200.0, -1.0]);
    assert_eq!(second(&d), 225.0);
    d.app.widths = vec![60.0, -1.0];
    d.frame();
    d.frame();
    assert_eq!(second(&d), 85.0);
}

/// The column's own left edge moves as the one before it takes the room it gives up.
struct AfterFill(Vec<f32>);

impl App for AfterFill {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let columns = [
            TableColumn::new("名称"),
            TableColumn::new("大小").w(200).resizable(),
        ];
        let table = ui.table(&columns, 0).column_widths(&mut self.0);
        table.show(|_, _| {});
    }
}

#[test]
fn a_column_after_a_filling_one_narrows_as_far_as_the_pointer_moves() {
    let mut d = Driver::new(AfterFill(Vec::new()));
    // The column ends at 400 - 13; its handle is centered 6.5 past that.
    d.ctx.input.pointer = Some((393.5, 11.0));
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    d.frame();
    d.ctx.input.pointer = Some((383.5, 11.0));
    for _ in 0..4 {
        d.frame();
    }
    assert_eq!(d.app.0, [-1.0, 190.0]);
}

/// Columns of 300 and 200 in the 360 beside a strip, as beside an app's sidebar, and then in a
/// scroll area there that scrolls across itself.
#[derive(Default)]
struct Panned {
    wrapped: bool,
    widths: Vec<f32>,
    across: Option<ScrollMetrics>,
}

impl App for Panned {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().gap(0).children(|ui| {
            ui.column().w(40).children(|_| {});
            let mut table = |ui: &mut Ui<'_>| {
                let columns = [
                    TableColumn::new("名称").w(300).resizable(),
                    TableColumn::new("大小").w(200).resizable(),
                ];
                let table = ui.table(&columns, 1).column_widths(&mut self.widths);
                let table = table.show(|row, _| {
                    row.text("甲");
                    row.text("乙");
                });
                self.across = ui.scroll_metrics_x(&table.response());
            };
            ui.column().fill().children(|ui| match self.wrapped {
                true => {
                    ui.scroll().flex_row().w_fill().children(table);
                }
                false => table(ui),
            });
        });
    }
}

#[test]
fn columns_wider_than_the_table_scroll_across_with_their_headers() {
    let mut d = Driver::new(Panned::default());
    d.frame();
    let across = |d: &Driver<Panned>| {
        let m = d.app.across.unwrap();
        (m.offset, m.viewport, m.extent)
    };
    assert_eq!(across(&d), (0.0, 358.0, 536.0), "the table keeps its place");
    // The wheel over the header scrolls as over the rows.
    d.ctx.input.pointer = Some((200.0, 11.0));
    d.frame();
    d.ctx.input.scroll_x = 40.0;
    d.frame();
    d.frame();
    assert_eq!((shown(&d, "大小").x0, shown(&d, "乙").x0), (325.0, 325.0));
    // Past the first column's edge, the second's, out of view until focused.
    d.key(Key::Tab);
    d.key(Key::Tab);
    let edge = d.node(Role::Splitter, "大小").bounds().unwrap();
    assert!(edge.x1 <= 400.0, "{edge:?}");
    // Then the table, which Left and Right scroll.
    d.key(Key::Tab);
    let from = across(&d).0;
    d.key(Key::Left);
    d.frame();
    assert_eq!(across(&d).0, from - 40.0);
    d.app.widths = vec![150.0, 100.0];
    d.frame();
    d.frame();
    assert_eq!(across(&d), (0.0, 358.0, 358.0), "they fit again");
    (d.app.wrapped, d.app.widths) = (true, Vec::new());
    d.frame();
    d.frame();
    assert_eq!(across(&d), (0.0, 536.0, 536.0), "the area around scrolls");
}

/// With nothing selected, keys toward the end start from the end, as in a list box.
#[test]
fn without_a_selection_keys_start_from_the_end_they_point_to() {
    for (key, row) in [
        (Key::Down, 0),
        (Key::PageDown, 0),
        (Key::Home, 0),
        (Key::Up, 7),
        (Key::PageUp, 7),
        (Key::End, 7),
    ] {
        let mut d = Driver::new(Page::default());
        d.key(Key::Tab);
        d.key(key);
        assert_eq!(d.app.last, Some(row), "{key:?}");
    }
}

/// The edge is a Tab stop: arrows step the width, Enter restores the declared one.
#[test]
fn the_keyboard_resizes_a_column_from_its_edge() {
    let mut d = Driver::new(Wide);
    let second = |d: &Driver<Wide>| shown(d, "乙0").x0;
    let edge = d.node(Role::Splitter, "名称");
    let range = (edge.min_numeric_value(), edge.max_numeric_value());
    assert_eq!(edge.numeric_value(), Some(120.0));
    assert_eq!(range.0, Some(40.0));
    assert!(range.1 >= Some(120.0));
    d.key(Key::Tab);
    d.key(Key::Right);
    d.frame();
    assert_eq!(second(&d), 161.0);
    assert_eq!(d.node(Role::Splitter, "名称").numeric_value(), Some(136.0));
    for _ in 0..8 {
        d.key(Key::Left);
    }
    d.frame();
    assert_eq!(second(&d), 65.0, "not below the minimum width of 40");
    d.key(Key::Enter);
    d.frame();
    assert_eq!(second(&d), 145.0);
}
