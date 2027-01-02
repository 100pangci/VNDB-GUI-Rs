//! Events in time order, each with a dot on a line.

use std::fmt::{self, Debug, Display, Formatter};
use std::ops::Range;

use super::{IconSource, Kind, Tone, Ui};
use crate::element::Content;
use crate::style::Style;

/// Width of the column of dots and icons.
const MARKER: f32 = 18.0;
const DOT: f32 = 9.0;
/// Room left between a marker and the line.
const LINE_GAP: f32 = 3.0;

/// A list of events in time order, declared with [`Ui::timeline`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.timeline().children(|timeline| {
///     timeline.item("Order placed").description("12 May, 09:14");
/// });
/// # });
/// ```
#[must_use = "a timeline is declared by `children`"]
pub struct Timeline<'u, 'a> {
    ui: &'u mut Ui<'a>,
}

/// The events of a [`Timeline`], declared one after another.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.timeline().children(|timeline| {
///     timeline.item("Shipped");
/// });
/// # });
/// ```
pub struct TimelineUi<'u, 'a> {
    ui: &'u mut Ui<'a>,
    count: usize,
    /// The node of the last event's line.
    line: Option<usize>,
}

/// An event of a [`Timeline`], added when dropped.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.timeline().children(|timeline| {
///     timeline.item("Shipped").description("13 May, 16:02");
/// });
/// # });
/// ```
pub struct TimelineItem<'u, 'r, 'a> {
    list: &'u mut TimelineUi<'r, 'a>,
    title: Range<u32>,
    description: Option<Range<u32>>,
    icon: Option<IconSource>,
    tone: Tone,
    shown: bool,
}

impl Debug for Timeline<'_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Timeline").finish_non_exhaustive()
    }
}

impl Debug for TimelineUi<'_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimelineUi").field("count", &self.count).finish_non_exhaustive()
    }
}

impl Debug for TimelineItem<'_, '_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimelineItem").finish_non_exhaustive()
    }
}

impl<'a> Ui<'a> {
    /// A history or a log: events one under another, joined by a line. For progress through a
    /// task, use [`steps`](Ui::steps).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.timeline().children(|timeline| {
    ///     timeline.item("Order placed");
    ///     timeline.item("Payment declined");
    /// });
    /// # });
    /// ```
    pub fn timeline(&mut self) -> Timeline<'_, 'a> {
        Timeline { ui: self }
    }
}

impl<'a> Timeline<'_, 'a> {
    /// Declares the events with `f`.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.timeline().children(|timeline| {
    ///     timeline.item("Created");
    /// });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut TimelineUi<'_, 'a>) -> R) -> R {
        let ui = self.ui;
        let label = ui.push_text(ui.ctx.locale.timeline);
        let id = ui.next_id(Kind::Container);
        let node = ui.open(Style::column().w_fill(), Content::Box);
        let (result, count, line) = ui.nested(id, |ui| {
            let mut list = TimelineUi {
                ui,
                count: 0,
                line: None,
            };
            let result = f(&mut list);
            (result, list.count, list.line)
        });
        ui.ctx.tree.close();
        // The last event has no next one to draw a line to.
        if let Some(line) = line {
            ui.ctx.tree.nodes[line].style.background = None;
        }
        let access = ui.describe(id, node, accesskit::Role::List);
        (access.label, access.size_of_set) = (label, Some(count));
        result
    }
}

impl<'r, 'a> TimelineUi<'r, 'a> {
    /// An event named `title`.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.timeline().children(|timeline| {
    ///     timeline.item("Order placed");
    /// });
    /// # });
    /// ```
    pub fn item(&mut self, title: impl Display) -> TimelineItem<'_, 'r, 'a> {
        let title = self.ui.push_text(title);
        TimelineItem {
            list: self,
            title,
            description: None,
            icon: None,
            tone: Tone::Neutral,
            shown: false,
        }
    }
}

impl<'a> TimelineItem<'_, '_, 'a> {
    /// Muted text under the name, such as the time.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.timeline().children(|timeline| {
    ///     timeline.item("Shipped").description("09:14");
    /// });
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        self.description = Some(self.list.ui.push_text(text));
        self
    }

    /// The color of the dot or icon.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # use cpui::Tone;
    /// ui.timeline().children(|timeline| {
    ///     timeline.item("Shipped").tone(Tone::Danger);
    /// });
    /// # });
    /// ```
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// An icon in place of the dot.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # use cpui::IconName;
    /// ui.timeline().children(|timeline| {
    ///     timeline.item("Shipped").icon(IconName::Check);
    /// });
    /// # });
    /// ```
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Declares it with content under it, such as a link or a comment.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.timeline().children(|timeline| {
    ///     timeline.item("Shipped").children(|ui| {
    ///         ui.button("Track parcel").link();
    ///     });
    /// });
    /// # });
    /// ```
    pub fn children<R>(mut self, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        self.build(f)
    }

    fn build<R>(&mut self, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        self.shown = true;
        let list = &mut *self.list;
        let index = list.count;
        list.count += 1;
        let ui = &mut *list.ui;
        let t = ui.ctx.theme;
        let id = ui.next_id(Kind::Row);
        let node = ui.open(
            Style::row().w_fill().items_start().gap(t.spacing),
            Content::Box,
        );
        let height = t.control_height_sm;
        // The line down to the next event, from under the marker to the bottom of this one.
        let line = Style::default()
            .absolute()
            .left((MARKER / 2.0).floor())
            .top((height + MARKER) / 2.0 + LINE_GAP)
            .bottom(0)
            .w(1)
            .bg(t.border);
        list.line = Some(ui.ctx.tree.nodes.len());
        ui.leaf(line, (0.0, 0.0), Content::Rule);
        let color = match self.tone {
            Tone::Neutral => t.border_strong,
            tone => tone.solid(&t),
        };
        let (title, description) = (self.title.clone(), self.description.clone());
        let icon = self.icon.take();
        let (result, bare) = ui.nested(id, |ui| {
            ui.open(Style::row().w(MARKER).h(height).center(), Content::Box);
            match &icon {
                Some(icon) => {
                    ui.icon_slot(icon, MARKER - 2.0, color);
                }
                None => {
                    let dot = Style::default().w(DOT).h(DOT).rounded(DOT / 2.0).bg(color);
                    ui.leaf(dot, (0.0, 0.0), Content::Box);
                }
            }
            ui.ctx.tree.close();
            let content = Style::column().fill().pb(t.spacing * 2.0).items_start();
            ui.open(content, Content::Box);
            ui.open(
                Style::row().w_fill().min_h(height).items_center(),
                Content::Box,
            );
            ui.text_from(title.clone()).w_fill();
            ui.ctx.tree.close();
            if let Some(text) = description.clone() {
                ui.text_from(text).text_sm().muted().w_fill();
            }
            let nodes = ui.ctx.tree.nodes.len();
            let result = f(ui);
            let bare = ui.ctx.tree.nodes.len() == nodes;
            ui.ctx.tree.close();
            (result, bare)
        });
        ui.ctx.tree.close();
        let access = ui.describe(id, node, accesskit::Role::ListItem);
        (access.label, access.position_in_set) = (title, Some(index));
        // Speaking for its text would also hide the content under it from screen readers.
        access.speaks = bare;
        if let Some(text) = description {
            access.description = text;
        }
        result
    }
}

impl Drop for TimelineItem<'_, '_, '_> {
    fn drop(&mut self) {
        if !self.shown && !std::thread::panicking() {
            self.build(|_| {});
        }
    }
}
