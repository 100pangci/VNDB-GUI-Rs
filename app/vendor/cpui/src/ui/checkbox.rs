//! Checkbox.

use std::fmt::Display;
use std::ops::Range;

use super::{Element, Kind, Response, Ui, Widget};
use crate::element::Content;
use crate::input::KeySet;
use crate::style::Style;

/// A checkbox, declared with [`Ui::checkbox`] and set up through [`Element`].
///
/// # Examples
///
/// ```
/// # let mut remember = true;
/// # cpui::doctest::show(move |ui| {
/// ui.checkbox(&mut remember, "Remember me").disabled(true);
/// # });
/// ```
#[derive(Debug)]
pub struct Checkbox<'v> {
    checked: &'v mut bool,
    text: Range<u32>,
    indeterminate: bool,
    label: Label,
}

/// Where a checkbox or a switch has its label, and whether the two take their row's width.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Label {
    pub(super) left: bool,
    pub(super) fill: bool,
}

impl Label {
    /// Applies this to the row of the control and its label. A label on the left of a row that
    /// fills keeps the control at the right edge.
    pub(super) fn row(self, mut style: Style) -> Style {
        if self.fill {
            style = style.w_fill();
        }
        if self.left {
            style = style.justify_between();
        }
        style
    }

    /// Declares the label's `text` if this is its place: `first`, before the control, or after it.
    pub(super) fn text(self, ui: &mut Ui<'_>, text: &Range<u32>, first: bool) {
        if self.left == first {
            let theme = ui.ctx.theme;
            ui.text_leaf_range(text.clone(), theme.font_size, theme.foreground, false);
        }
    }
}

impl<'a> Ui<'a> {
    /// A checkbox that toggles `checked` when clicked, or with Space while focused.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut agreed = false;
    /// # cpui::doctest::show(move |ui| {
    /// ui.checkbox(&mut agreed, "I accept the terms");
    /// ui.button("Continue").primary().disabled(!agreed);
    /// # });
    /// ```
    pub fn checkbox<'u>(
        &'u mut self,
        checked: &'u mut bool,
        text: impl Display,
    ) -> Element<'u, 'a, Checkbox<'u>> {
        let text = self.push_text(text);
        let checkbox = Checkbox {
            checked,
            text,
            indeterminate: false,
            label: Label::default(),
        };
        Element::new(self, checkbox)
    }
}

impl Element<'_, '_, Checkbox<'_>> {
    /// Shows a dash instead of the check mark while `indeterminate` is true.
    ///
    /// The box is then neither checked nor unchecked, like a "select all" box when only some of
    /// its items are selected. Clicking an indeterminate checkbox checks it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut items = [true, false, true];
    /// # cpui::doctest::show(move |ui| {
    /// let count = items.iter().filter(|on| **on).count();
    /// let mut all = count == items.len();
    /// let some = count > 0 && !all;
    /// if ui.checkbox(&mut all, "Select all").indeterminate(some).changed() {
    ///     items.fill(all);
    /// }
    /// # });
    /// ```
    pub fn indeterminate(self, indeterminate: bool) -> Self {
        self.with(|c| c.indeterminate = indeterminate)
    }

    /// Puts the label before the box. With [`w_fill`](Self::w_fill), the box then goes to the
    /// right edge, as in a list of settings.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut wrap = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.checkbox(&mut wrap, "Wrap lines").label_left().w_fill();
    /// # });
    /// ```
    pub fn label_left(self) -> Self {
        self.with(|c| c.label.left = true)
    }

    /// Stretches across the container: a click anywhere in the row toggles it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut wrap = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.checkbox(&mut wrap, "Wrap lines").w_fill();
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.with(|c| c.label.fill = true)
    }
}

impl Widget for Checkbox<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let id = ui.next_id(Kind::Check);
        let disabled = ui.disabled;
        let mut response = ui.respond(id);
        let (focused, ring) = ui.take_focus(id, KeySet::ACTIVATE);
        if response.clicked || ui.activated(focused) {
            *self.checked = self.indeterminate || !*self.checked;
            response.changed = true;
        }
        // Whether it stays indeterminate after a click is known only at the next declaration.
        let mixed = self.indeterminate && !response.changed;
        let theme = ui.ctx.theme;
        let filled = *self.checked || mixed;
        let checked = ui.ctx.animate(id, 0, if filled { 1.0 } else { 0.0 });
        let mixed_t = ui.ctx.animate(id, 1, if mixed { 1.0 } else { 0.0 });
        let hover = ui.ctx.fade(id, 2, response.hovered && !disabled, 1.0);
        let style = self.label.row(Style::row().gap(8)).dimmed(&theme, disabled);
        let node = ui.open(style, Content::Box);
        ui.interactive(id, node);
        self.label.text(ui, &self.text, true);
        let size = theme.font_size + 2.0;
        ui.leaf(
            // The ring goes around the box, not the label.
            Style::default()
                .w(size)
                .h(size)
                .rounded(theme.radius_sm)
                .focus_ring(&theme, ring),
            (0.0, 0.0),
            Content::Check {
                checked,
                mixed: mixed_t,
                hover,
            },
        );
        self.label.text(ui, &self.text, false);
        ui.ctx.tree.close();
        let access = ui.describe(id, node, accesskit::Role::CheckBox);
        (access.label, access.toggled) = (self.text, Some(*self.checked));
        access.mixed = mixed;
        access.disabled = disabled;
        response
    }
}
