//! A labeled figure, with its unit and change.

use std::fmt::Display;
use std::ops::Range;

use super::{Kind, Tone, Ui};
use crate::element::Content;
use crate::style::Style;

/// A figure of a dashboard, declared with [`Ui::statistic`] and added when dropped.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// # use cpui::Tone;
/// ui.statistic("Response time", 84)
///     .unit("ms")
///     .change("-12%", Tone::Success);
/// # });
/// ```
pub struct Statistic<'u, 'a> {
    ui: &'u mut Ui<'a>,
    label: Range<u32>,
    value: Range<u32>,
    unit: Option<Range<u32>>,
    change: Option<(Range<u32>, Tone)>,
}

impl std::fmt::Debug for Statistic<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Statistic").finish_non_exhaustive()
    }
}

impl<'a> Ui<'a> {
    /// A figure with a small label over it, such as one of a row at the top of a dashboard.
    ///
    /// The app formats its numbers. Screen readers hear one group named by the label.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.statistic("Active users", "112,893");
    /// # });
    /// ```
    pub fn statistic(&mut self, label: impl Display, value: impl Display) -> Statistic<'_, 'a> {
        let (label, value) = (self.push_text(label), self.push_text(value));
        Statistic {
            ui: self,
            label,
            value,
            unit: None,
            change: None,
        }
    }
}

impl Statistic<'_, '_> {
    /// Small muted text after the value, such as a unit.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.statistic("Response time", 84).unit("ms");
    /// # });
    /// ```
    pub fn unit(mut self, text: impl Display) -> Self {
        self.unit = Some(self.ui.push_text(text));
        self
    }

    /// Small text after the value saying how it changed, in the color of `tone`. The app
    /// chooses the tone: a rise is good for revenue and bad for errors.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # use cpui::Tone;
    /// ui.statistic("Errors", 42).change("+8", Tone::Danger);
    /// # });
    /// ```
    pub fn change(mut self, text: impl Display, tone: Tone) -> Self {
        self.change = Some((self.ui.push_text(text), tone));
        self
    }
}

impl Drop for Statistic<'_, '_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let ui = &mut *self.ui;
        let t = ui.ctx.theme;
        let label = self.label.clone();
        let value = self.value.clone();
        let (unit, change) = (self.unit.take(), self.change.take());
        let id = ui.next_id(Kind::Container);
        let node = ui.open(Style::column().gap(4), Content::Box);
        ui.nested(id, |ui| {
            ui.text_from(label.clone()).text_sm().muted();
            ui.row().gap(6).items_baseline().children(|ui| {
                ui.text_from(value).text_px(t.font_size_heading * 1.5).font_bold();
                if let Some(unit) = unit {
                    ui.text_from(unit).text_sm().muted();
                }
                if let Some((change, tone)) = change {
                    ui.text_from(change).text_sm().text_color(tone.colors(&t).1);
                }
            });
        });
        ui.ctx.tree.close();
        ui.describe(id, node, accesskit::Role::Group).label = label;
    }
}
