//! A button that copies a text and shows that it has.

use std::fmt::Display;
use std::ops::Range;
use std::time::Duration;

use super::{Element, IconName, Kind, Response, Size, Ui, Widget};
use crate::platform::Instant;

/// How long the button shows that it has copied.
const SHOWN: Duration = Duration::from_secs(2);

/// A button that copies a text, declared with [`Ui::copy_button`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.copy_button("cargo add cpui").small();
/// # });
/// ```
#[derive(Debug)]
pub struct CopyButton {
    text: Range<u32>,
    size: Size,
}

impl<'a> Ui<'a> {
    /// An icon button that writes `text` to the clipboard. When the host confirms the write,
    /// a check mark shows for two seconds.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let command = "cargo add cpui";
    /// ui.row().gap(8).children(|ui| {
    ///     ui.text(command).mono();
    ///     ui.copy_button(command);
    /// });
    /// # });
    /// ```
    pub fn copy_button(&mut self, text: impl Display) -> Element<'_, 'a, CopyButton> {
        let text = self.push_text(text);
        let button = CopyButton {
            text,
            size: Size::Medium,
        };
        Element::new(self, button)
    }
}

impl Element<'_, '_, CopyButton> {
    /// A smaller button.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.copy_button("token").small();
    /// # });
    /// ```
    pub fn small(self) -> Self {
        self.with(|b| b.size = Size::Small)
    }

    /// A larger button.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.copy_button("token").large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        self.with(|b| b.size = Size::Large)
    }
}

impl Widget for CopyButton {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let key = (ui.peek_id(Kind::Button), "copied");
        let now = ui.ctx.now();
        let result = ui.take_copy_result(key);
        let until = ui.local_mut(
            key,
            || None::<Instant>,
            |until| {
                if let Some(result) = result {
                    *until = (result == crate::CopyOutcome::Copied).then(|| now + SHOWN);
                }
                until.filter(|&at| now < at)
            },
        );
        let locale = ui.ctx.locale;
        let (label, icon) = match until {
            Some(at) => {
                ui.ctx.wake_at(at);
                (locale.copied, IconName::Check)
            }
            None => (locale.copy, IconName::Copy),
        };
        let button = ui.button(label).icon(icon).icon_only().ghost();
        let response = button.control_size(self.size).tooltip(label).response();
        if response.clicked {
            let text = &ui.ctx.strings[self.text.start as usize..self.text.end as usize];
            ui.ctx.copy_text(text.to_owned(), Some(super::copy_id(key)));
            if until.is_some() {
                ui.local_mut(key, || None::<Instant>, |kept| *kept = None);
                ui.ctx.relayout = true;
            }
        }
        response
    }
}
