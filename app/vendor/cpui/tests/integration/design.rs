//! The size every row shares: in a menu, list, table, tree, sidebar or accordion, a row is the
//! theme's row height. Control heights are checked in `theme`. Lines of one width are as thick
//! wherever they are.

use crate::common::Driver;
use cpui::accesskit::Role;
use cpui::{App, Color, Context, Offscreen, Style, TableColumn, Theme, Ui};

#[derive(Default)]
struct Page {
    fruit: usize,
    page: usize,
    selected: Option<&'static str>,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).gap(12).w(360)).children(|ui| {
            ui.select(&mut self.fruit, &[(0, "Apple"), (1, "Pear")]).aria_label("Fruit");
            ui.sidebar_item(&mut self.page, 0, "Inbox");
            ui.tree(&mut self.selected).children(|tree| {
                tree.item("src", "src").show();
            });
            ui.collapsible("More").children(|ui| {
                ui.text("Body");
            });
            ui.accordion().children(|a| {
                a.item("Shipping").children(|ui| {
                    ui.text("Body");
                });
            });
            let columns = [TableColumn::new("File")];
            ui.table(&columns, 1).show(|row, _| {
                row.text("a.txt");
            });
        });
    }
}

fn height(d: &Driver<Page>, role: Role, label: &str) -> f64 {
    d.node(role, label).bounds().unwrap().height()
}

#[test]
fn rows_take_the_row_height() {
    let mut d = Driver::with_size(Page::default(), 400.0, 700.0);
    // A table lays out its rows once it knows its height.
    d.frame();
    let row = f64::from(d.ctx.theme().row_height);
    assert_eq!(height(&d, Role::Link, "Inbox"), row);
    assert_eq!(height(&d, Role::TreeItem, "src"), row);
    assert_eq!(height(&d, Role::Button, "More"), row);
    assert_eq!(height(&d, Role::Button, "Shipping"), row);
    let rows = d.nodes().into_iter().filter(|(_, n)| n.role() == Role::Row);
    let rows: Vec<f64> = rows.map(|(_, n)| n.bounds().unwrap().height()).collect();
    assert_eq!(rows, [row]);
    // The options of an open select.
    d.click(Role::ComboBox, "Fruit");
    assert_eq!(height(&d, Role::ListBoxOption, "Pear"), row);
}

#[test]
fn lines_of_one_width_are_as_thick_wherever_they_are() {
    struct Lines;
    impl App for Lines {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let black = Color::hex(0x000000);
            ui.column().gap(3).children(|ui| {
                // Square and rounded borders and separators, each at another height.
                for _ in 0..3 {
                    ui.row().size(60, 9).border(1, black);
                    ui.row().size(60, 12).rounded(4).border(1, black);
                    ui.separator();
                }
            });
        }
    }
    let mut theme = Theme::light();
    theme.border = Color::hex(0x000000);
    for (scale, thick) in [(1.0, 1), (1.25, 1), (1.5, 1), (1.75, 1), (2.0, 2)] {
        let mut target = Offscreen::new(100.0, 120.0, scale).unwrap();
        Context::new(theme).frame(&mut target, &mut Lines);
        let image = target.snapshot();
        let x = (30.0 * scale) as u32;
        let column = (0..image.height).map(|y| image.pixels[(y * image.width + x) as usize]);
        let dark: Vec<bool> = column.map(|p| p & 0xff < 0x80).collect();
        let lines: Vec<usize> =
            (dark.split(|&d| !d)).map(<[bool]>::len).filter(|&n| n > 0).collect();
        assert_eq!(lines, [thick; 15], "×{scale}");
    }
}
