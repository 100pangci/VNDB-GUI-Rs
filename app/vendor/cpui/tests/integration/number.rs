//! Number inputs: where the − and + buttons sit, and that they step wherever they are.

use std::time::{Duration, Instant};

use crate::common::{Driver, center};
use cpui::accesskit::Role;
use cpui::{App, Key, Style, Ui};

/// 0: buttons after the field; 1: before it; 2: one on each side.
struct Page(u8, i32);

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20)).children(|ui| {
            let input = ui.number_input(&mut self.1, 0..=9).w(64);
            match self.0 {
                0 => input.steppers_end(),
                1 => input.steppers_start(),
                _ => input.steppers_around(),
            };
        });
    }
}

/// Left edges of the − button, the field and the + button.
fn edges(d: &Driver<Page>) -> (f64, f64, f64) {
    let x = |role, label| d.node(role, label).bounds().unwrap().x0;
    let field = d.first(Role::SpinButton).bounds().unwrap().x0;
    (
        x(Role::Button, "Decrease"),
        field,
        x(Role::Button, "Increase"),
    )
}

#[test]
fn the_buttons_sit_where_asked() {
    let (minus, field, plus) = edges(&Driver::new(Page(0, 5)));
    assert!(field < minus && minus < plus, "after the field");
    let (minus, field, plus) = edges(&Driver::new(Page(1, 5)));
    assert!(minus < plus && plus < field, "before the field");
    let (minus, field, plus) = edges(&Driver::new(Page(2, 5)));
    assert!(minus < field && field < plus, "one on each side");
}

#[test]
fn a_button_before_the_field_steps_it() {
    for placement in [1, 2] {
        let mut d = Driver::new(Page(placement, 5));
        d.click(Role::Button, "Decrease");
        assert_eq!(d.app.1, 4);
        d.click(Role::Button, "Increase");
        d.click(Role::Button, "Increase");
        assert_eq!(d.app.1, 6);
        // The field shows the value at once.
        d.frame();
        assert_eq!(d.first(Role::SpinButton).value(), Some("6"));
    }
}

#[test]
fn holding_a_button_steps_at_once_then_again_and_again_until_let_go() {
    let mut d = Driver::new(Page(0, 0));
    let start = Instant::now();
    let at = |d: &mut Driver<Page>, ms: u64| {
        d.ctx.input.time = Some(start + Duration::from_millis(ms));
        d.frame();
    };
    d.ctx.input.pointer = Some(center(&d.node(Role::Button, "Increase")));
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    at(&mut d, 0);
    assert_eq!(d.app.1, 1, "as the press starts");
    at(&mut d, 300);
    assert_eq!(d.app.1, 1, "a moment before it repeats");
    // Every 80 ms after the first 400.
    for ms in (316..=600).step_by(16) {
        at(&mut d, ms);
    }
    assert_eq!(d.app.1, 4);
    let plus = d.ctx.input.pointer;
    d.ctx.input.pointer = Some((0.0, 200.0));
    at(&mut d, 616);
    d.ctx.input.pointer = plus;
    for ms in [3000, 3016, 3032] {
        at(&mut d, ms);
    }
    assert_eq!(d.app.1, 5, "back on it: one step, not those missed");
    (d.ctx.input.released, d.ctx.input.down) = (true, false);
    at(&mut d, 3048);
    at(&mut d, 4000);
    assert_eq!(d.app.1, 5, "nothing more once let go");
    // A finger that goes on to scroll leaves the value; one that lifts steps once.
    d.ctx.input.touch = true;
    (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
    at(&mut d, 5000);
    (d.ctx.input.cancel, d.ctx.input.down) = (true, false);
    at(&mut d, 5016);
    assert_eq!(d.app.1, 5);
    d.click_at(plus.unwrap());
    assert_eq!(d.app.1, 6);
}

#[test]
fn a_button_is_disabled_at_the_end_it_steps_toward() {
    let disabled = |d: &Driver<Page>, label| d.node(Role::Button, label).is_disabled();
    let mut d = Driver::new(Page(0, 1));
    assert!(!disabled(&d, "Decrease") && !disabled(&d, "Increase"));
    d.click(Role::Button, "Decrease");
    assert_eq!(d.app.1, 0);
    d.frame();
    assert!(disabled(&d, "Decrease") && !disabled(&d, "Increase"));
    d.click(Role::Button, "Decrease");
    assert_eq!(d.app.1, 0);

    let mut d = Driver::new(Page(2, 9));
    assert!(!disabled(&d, "Decrease") && disabled(&d, "Increase"));
    d.click(Role::Button, "Increase");
    assert_eq!(d.app.1, 9);
}

#[test]
fn arrow_keys_still_stop_at_the_ends() {
    let mut d = Driver::new(Page(0, 8));
    d.click_node(&d.first(Role::SpinButton));
    d.key(Key::Up);
    d.key(Key::Up);
    assert_eq!(d.app.1, 9);
    d.frame();
    assert!(d.node(Role::Button, "Increase").is_disabled());
}

/// A number input in a row sized to its content, for values up to `.0`.
struct InRow(bool, f64);

impl App for InRow {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::row().p(20)).children(|ui| match self.0 {
            true => _ = ui.number_input(&mut self.1, 0.0..=1000.0).decimals(2),
            false => _ = ui.number_input(&mut self.1, 0.0..=9.0),
        });
    }
}

#[test]
fn a_field_in_a_row_sized_to_its_content_fits_its_values() {
    let width = |wide| {
        let d = Driver::new(InRow(wide, 1.0));
        let field = d.first(Role::SpinButton).bounds().unwrap();
        let button = d.node(Role::Button, "Increase").bounds().unwrap();
        (field.width(), button.width())
    };
    let ((wide, button), (narrow, _)) = (width(true), width(false));
    // Nothing is left to fill, so the field takes the room its widest value needs: a digit about
    // as wide as a button, and 1000.00 more than twice that.
    assert!(
        narrow >= button - 2.0 && wide > 2.0 * narrow,
        "{narrow} {wide} {button}"
    );
}
