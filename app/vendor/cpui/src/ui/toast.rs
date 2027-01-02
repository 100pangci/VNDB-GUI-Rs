//! Toasts, queued by the framework and shown at an edge of the window for a while.

use std::fmt::Display;
use std::hash::Hash;
use std::ops::Range;
use std::time::Duration;

use super::collapsible::REVEAL;
use super::{IconName, IconSource, Tone, Ui};
use crate::action::{Action, ActionKey};
use crate::context::Context;
use crate::id::Id;
use crate::input::{Key, KeySet};
use crate::motion::MotionEffect;
use crate::platform::Instant;
use crate::style::{Direction, Edges, Length, Look, Style};
use cpui_render::Rect;

const DURATION: Duration = Duration::from_secs(4);
const DURATION_WITH_ACTION: Duration = Duration::from_secs(8);
/// Older toasts wait, with their timers running.
const VISIBLE: usize = 3;
/// Width of a toast in logical pixels at a text scale of 1, unless the window is narrow.
const WIDTH: f32 = 360.0;
/// Below this window width (logical pixels), toasts fill it.
const NARROW: f32 = 480.0;
/// How far each older toast shows behind the one in front of it while the stack is closed.
const PEEK: f32 = 10.0;
/// How much narrower each older toast is on each side while the stack is closed.
const INSET: f32 = 12.0;
/// How far from outside its edge a toast comes in.
const ENTER: f32 = 24.0;
/// Size of the close button, and how far it reaches outside the toast's corner.
const CLOSE: f32 = 18.0;
const CLOSE_OUT: f32 = 6.0;

/// Where toasts show in the window, set with [`Ui::set_toast_position`].
///
/// # Examples
///
/// ```
/// # use cpui::ToastPosition;
/// # cpui::doctest::show(move |ui| {
/// ui.set_toast_position(ToastPosition::TopCenter);
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastPosition {
    /// At the top, on the left.
    TopLeft,
    /// At the top, in the middle.
    TopCenter,
    /// At the top, on the right.
    TopRight,
    /// At the bottom, on the left.
    BottomLeft,
    /// At the bottom, in the middle.
    BottomCenter,
    /// At the bottom, on the right.
    #[default]
    BottomRight,
}

impl ToastPosition {
    fn top(self) -> bool {
        use ToastPosition::*;
        matches!(self, TopLeft | TopCenter | TopRight)
    }
}

/// How a [toast](Ui::toast) shows its tone.
///
/// # Examples
///
/// ```
/// # use cpui::ToastStyle;
/// # cpui::doctest::show(move |ui| {
/// ui.set_toast_style(ToastStyle::Alert);
/// ui.toast("Saved").success();
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastStyle {
    /// A surface with a colored icon for non-neutral tones.
    #[default]
    Default,
    /// An opaque tint, text and icon in the colors of an [alert](Ui::alert).
    Alert,
}

/// Keep only the overrides so a toast can follow theme changes while it is showing.
#[derive(Debug, Clone, Copy)]
struct Panel {
    look: Option<Look>,
    padding: Edges,
    gap: f32,
}

#[derive(Debug)]
pub(crate) struct Entry {
    id: Id,
    title: String,
    description: String,
    tone: Tone,
    icon: Option<IconSource>,
    icon_size: Option<f32>,
    style: Option<ToastStyle>,
    panel: Option<Box<Panel>>,
    action: Option<(String, ActionKey)>,
    /// `None` stays until closed.
    duration: Option<Duration>,
    /// `None` while paused or without a duration.
    deadline: Option<Instant>,
    /// Time remaining while paused.
    left: Duration,
    closing: bool,
    /// Removed once a closing toast reaches 0.
    opacity: f32,
    /// The action and close buttons, used to tell whether focus is in the toast.
    buttons: [Option<Id>; 2],
    /// The content node to measure this pass and its last laid-out height.
    content: Option<u32>,
    natural: f32,
    /// Where it was last asked to be: distance from the edge, height and inset on each side. A
    /// closing toast fades there.
    place: (f32, f32, f32),
    /// Among the newest three.
    shows: bool,
    /// Its content shows: it is the newest, or the stack is open.
    leads: bool,
}

impl Entry {
    /// A card leaving the stack fades out without taking input or announcing its actions.
    fn visible(&self) -> bool {
        self.shows && !self.closing
    }
}

impl Context {
    /// A toast without motion or a timer needs its measured height in the same frame.
    pub(crate) fn measure_toasts(&mut self) {
        for toast in &mut self.toasts {
            if let Some(node) = toast.content.take() {
                let height = self.tree.nodes[node as usize].rect.h;
                self.relayout |= toast.natural != height;
                toast.natural = height;
            }
        }
    }
}

/// How one toast is drawn this frame.
struct Card {
    /// In the overlay, inside the window's margin.
    rect: Rect,
    opacity: f32,
    /// Opacity of the content.
    content: f32,
}

fn toast_id(key: impl Hash) -> Id {
    Id::ROOT.with(("toast", key))
}

/// A toast being set up, created by [`Ui::toast`] and added to the window when dropped.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// if ui.button("Save").clicked() {
///     ui.toast("Saved").success();
/// }
/// # });
/// ```
pub struct Toast<'u, 'a> {
    ui: &'u mut Ui<'a>,
    title: Range<u32>,
    description: Option<Range<u32>>,
    tone: Tone,
    icon: Option<IconSource>,
    icon_size: Option<f32>,
    style: Option<ToastStyle>,
    panel: Option<Style>,
    action: Option<(Range<u32>, ActionKey)>,
    key: Option<Id>,
    duration: Option<Option<Duration>>,
}

impl<'a> Ui<'a> {
    /// Shows a short message at an edge of the window for a few seconds: the bottom right, or
    /// where [`set_toast_position`](Ui::set_toast_position) puts it.
    ///
    /// Call once per event. Reusing the key (by default the text) of a visible toast updates and
    /// restarts it, so a toast declared every frame stays. The newest three show as a stack: the
    /// newest in front, with the edges of the two before it behind. The pointer on the stack, or
    /// focus in it, opens it to show each in full, and pauses the timers. Older ones wait and
    /// come back as those close. A toast shows its close button while the pointer is on it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Copy link").clicked() {
    ///     ui.copy_text_with_id("link", "https://example.com");
    /// }
    /// if ui.take_copy_result("link") == Some(cpui::CopyOutcome::Copied) {
    ///     ui.toast("Link copied");
    /// }
    /// # });
    /// ```
    pub fn toast(&mut self, text: impl Display) -> Toast<'_, 'a> {
        let title = self.push_text(text);
        Toast {
            ui: self,
            title,
            description: None,
            tone: Tone::Neutral,
            icon: None,
            icon_size: None,
            style: None,
            panel: None,
            action: None,
            key: None,
            duration: None,
        }
    }

    /// Sets where toasts show, for the ones showing and those to come. The bottom right by
    /// default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::ToastPosition;
    /// # cpui::doctest::show(move |ui| {
    /// ui.set_toast_position(ToastPosition::TopRight);
    /// ui.toast("Saved");
    /// # });
    /// ```
    pub fn set_toast_position(&mut self, position: ToastPosition) {
        self.ctx.toast_position = position;
    }

    /// Sets the default [style](ToastStyle) for current and future toasts in this window.
    /// A toast's own [style](Toast::style) takes precedence.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::ToastStyle;
    /// # cpui::doctest::show(move |ui| {
    /// ui.set_toast_style(ToastStyle::Alert);
    /// ui.toast("Disk almost full").warning();
    /// # });
    /// ```
    pub fn set_toast_style(&mut self, style: ToastStyle) {
        self.ctx.toast_style = style;
    }

    /// Sets the space between the toast stack and each edge after the safe area, title bar
    /// and [app insets](Ui::set_toast_insets). Defaults to 16 logical pixels per side.
    /// Negative margins count as zero.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Edges, ToastPosition};
    /// # cpui::doctest::show(move |ui| {
    /// ui.set_toast_position(ToastPosition::TopCenter);
    /// ui.set_toast_margin(Edges { top: 0.0, ..Edges::all(16) });
    /// # });
    /// ```
    pub fn set_toast_margin(&mut self, margin: Edges) {
        self.ctx.toast_margin = Edges {
            top: margin.top.max(0.0),
            bottom: margin.bottom.max(0.0),
            left: margin.left.max(0.0),
            right: margin.right.max(0.0),
        };
    }

    /// Sets the width of toasts in logical pixels.
    ///
    /// By default 360, more with larger text, or the window's width when it is narrow. A set
    /// width also applies to narrow windows. Toasts stay inside the window either way.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.set_toast_width(240);
    /// ui.toast("Saved");
    /// # });
    /// ```
    pub fn set_toast_width(&mut self, width: impl Length) {
        self.ctx.toast_width = Some(width.px().max(0.0));
    }

    /// Keeps toasts clear of bars the app draws along the edges of the window: each of `insets`
    /// is how far one reaches in from its edge, such as the height of a title bar drawn with
    /// [`Options::decorations`](crate::Options::decorations) off. Toasts keep clear of the safe
    /// area and of an [integrated title bar](crate::Options::integrated_title_bar) on their own.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Edges, ToastPosition};
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w_fill().h(40).drag_window().children(|ui| {
    ///     ui.text("Notes");
    /// });
    /// ui.set_toast_position(ToastPosition::TopCenter);
    /// ui.set_toast_insets(Edges { top: 40.0, ..Edges::default() });
    /// # });
    /// ```
    pub fn set_toast_insets(&mut self, insets: Edges) {
        self.ctx.toast_insets = insets;
    }

    /// Closes the toast with the key `key`, which without [`Toast::key`] is its text.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut done = false;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Uploading…").key("upload").persistent();
    /// if done {
    ///     ui.close_toast("upload");
    /// }
    /// # });
    /// ```
    pub fn close_toast(&mut self, key: impl Hash) {
        let id = toast_id(key);
        if let Some(t) = self.ctx.toasts.iter_mut().find(|t| t.id == id) {
            t.closing = true;
        }
    }
}

impl Toast<'_, '_> {
    /// Smaller text below the title, muted by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Upload failed").description("Check your connection.").danger();
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        self.description = Some(self.ui.push_text(text));
        self
    }

    /// Sets the icon and its color, and the panel and text colors with [`ToastStyle::Alert`].
    /// An explicit [icon](Self::icon) takes precedence.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Tone;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Synced").tone(Tone::Success);
    /// # });
    /// ```
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// The accent color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Update available").primary();
    /// # });
    /// ```
    pub fn primary(self) -> Self {
        self.tone(Tone::Accent)
    }

    /// The success color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Saved").success();
    /// # });
    /// ```
    pub fn success(self) -> Self {
        self.tone(Tone::Success)
    }

    /// The warning color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Disk almost full").warning();
    /// # });
    /// ```
    pub fn warning(self) -> Self {
        self.tone(Tone::Warning)
    }

    /// The danger color. Screen readers announce the toast at once.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Could not save").danger();
    /// # });
    /// ```
    pub fn danger(self) -> Self {
        self.tone(Tone::Danger)
    }

    /// The icon before the text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Starred").icon(IconName::Star);
    /// # });
    /// ```
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Sets the icon's side length in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Saved").success().icon_size(16);
    /// # });
    /// ```
    pub fn icon_size(mut self, size: impl Length) -> Self {
        self.icon_size = super::icon::length(size);
        self
    }

    /// Overrides the [window style](Ui::set_toast_style) for this toast.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::ToastStyle;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Could not save").danger().style(ToastStyle::Alert);
    /// # });
    /// ```
    pub fn style(mut self, style: ToastStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Changes the panel's appearance, padding and gap. The stack controls its size and position.
    /// The content leaves room for the close button in the top right corner.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Saved").success().panel(|s| s.px(12).py(10).gap(10).rounded(6));
    /// # });
    /// ```
    pub fn panel(mut self, f: impl FnOnce(Style) -> Style) -> Self {
        self.panel = Some(f(self.panel.unwrap_or_else(|| self.ui.toast_panel())));
        self
    }

    /// Adds a button, such as Undo, that triggers `action` and closes the toast.
    ///
    /// The default duration becomes 8 seconds. A disabled action disables the button.
    ///
    /// # Examples
    ///
    /// ```
    /// cpui::actions! {
    ///     enum Command {
    ///         Undo = "undo",
    ///     }
    /// }
    ///
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Delete").danger().clicked() {
    ///     ui.toast("Note deleted").action("Undo", Command::Undo);
    /// }
    /// if ui.action(Command::Undo) {
    ///     // Restore the note.
    /// }
    /// # });
    /// ```
    pub fn action<A: Action>(mut self, label: impl Display, action: A) -> Self {
        let label = self.ui.push_text(label);
        self.action = Some((label, ActionKey::of(action)));
        self
    }

    /// Identifies the toast by `key` instead of its text.
    ///
    /// # Examples
    ///
    /// ```
    /// # let percent = 40;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast(format_args!("Uploading… {percent}%")).key("upload");
    /// # });
    /// ```
    pub fn key(mut self, key: impl Hash) -> Self {
        self.key = Some(toast_id(key));
        self
    }

    /// How long the toast shows: 4 seconds by default, 8 with an action.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Reconnected").duration(Duration::from_secs(2));
    /// # });
    /// ```
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(Some(duration));
        self
    }

    /// Keeps the toast until its close button or [`Ui::close_toast`] closes it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Offline").description("Changes are saved on this device.").persistent();
    /// # });
    /// ```
    pub fn persistent(mut self) -> Self {
        self.duration = Some(None);
        self
    }
}

impl Drop for Toast<'_, '_> {
    fn drop(&mut self) {
        let panel = self.panel.map(|s| Panel {
            look: Look::diff(&self.ui.toast_panel(), &s),
            padding: s.padding,
            gap: s.gaps().0,
        });
        let ctx = &mut *self.ui.ctx;
        let now = ctx.now();
        let id = self.key.unwrap_or_else(|| {
            toast_id(&ctx.strings[self.title.start as usize..self.title.end as usize])
        });
        let duration = self.duration.unwrap_or(Some(if self.action.is_some() {
            DURATION_WITH_ACTION
        } else {
            DURATION
        }));
        // One too long for the clock never ends.
        let duration = duration.filter(|&d| now.checked_add(d).is_some());
        let index = match ctx.toasts.iter().position(|t| t.id == id) {
            Some(i) => i,
            None => {
                ctx.toasts.push(Entry {
                    id,
                    title: String::new(),
                    description: String::new(),
                    tone: Tone::Neutral,
                    icon: None,
                    icon_size: None,
                    style: None,
                    panel: None,
                    action: None,
                    duration: None,
                    deadline: None,
                    left: Duration::ZERO,
                    closing: false,
                    opacity: 0.0,
                    buttons: [None; 2],
                    content: None,
                    natural: 0.0,
                    place: (0.0, 0.0, 0.0),
                    shows: true,
                    leads: true,
                });
                ctx.animate_slower_effect(id, 0, 0.0, 1.0, MotionEffect::Popup);
                ctx.toasts.len() - 1
            }
        };
        let text = |range: &Range<u32>| &ctx.strings[range.start as usize..range.end as usize];
        let t = &mut ctx.toasts[index];
        text(&self.title).clone_into(&mut t.title);
        self.description.as_ref().map_or("", text).clone_into(&mut t.description);
        t.action = self.action.as_ref().map(|(label, key)| {
            let mut value = t.action.take().map(|(s, _)| s).unwrap_or_default();
            text(label).clone_into(&mut value);
            (value, *key)
        });
        (t.tone, t.icon, t.duration, t.closing) = (self.tone, self.icon.take(), duration, false);
        (t.style, t.icon_size) = (self.style, self.icon_size);
        match (&mut t.panel, panel) {
            (Some(kept), Some(panel)) => **kept = panel,
            (slot, panel) => *slot = panel.map(Box::new),
        }
        t.left = duration.unwrap_or_default();
        t.deadline = duration.map(|d| now + d);
    }
}

impl Ui<'_> {
    /// Advances the timers and declares the toasts. Runs after the application's UI.
    pub(crate) fn toasts(&mut self) {
        if self.ctx.toasts.is_empty() {
            return;
        }
        let now = self.ctx.now();
        let pointer = self.ctx.input.pointer;
        let focus = self.ctx.focus;
        let focused = |t: &Entry| focus.is_some() && t.buttons.contains(&focus);
        // The pointer on the stack, or focus in it, opens it and stops the timers. The stack is
        // the toasts and the gaps between them.
        let around =
            (self.ctx.toasts.iter())
                .filter_map(|t| self.ctx.full_rect_of(t.id))
                .reduce(|a, b| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Rect::new(
                        x,
                        y,
                        a.right().max(b.right()) - x,
                        a.bottom().max(b.bottom()) - y,
                    )
                });
        let on_stack = pointer.zip(around).is_some_and(|((x, y), r)| r.contains(x, y));
        let paused = on_stack || self.ctx.toasts.iter().any(focused);
        // Escape closes the toast holding focus.
        if self.ctx.input.keys.contains(&Key::Escape)
            && let Some(t) = self.ctx.toasts.iter_mut().find(|t| focused(t))
        {
            t.closing = true;
            self.ctx.input.keys.retain(|&k| k != Key::Escape);
        }
        // Older toasts past the limit, at the front of the queue.
        let hidden = self.ctx.toasts.len().saturating_sub(VISIBLE);
        let mut wake: Option<Instant> = None;
        for t in self.ctx.toasts.iter_mut() {
            if t.closing || t.duration.is_none() {
                continue;
            }
            if paused {
                if let Some(deadline) = t.deadline.take() {
                    t.left = deadline.saturating_duration_since(now);
                }
                continue;
            }
            let deadline = *t.deadline.get_or_insert(now + t.left);
            if deadline <= now {
                t.closing = true;
            } else {
                wake = Some(wake.map_or(deadline, |w| w.min(deadline)));
            }
        }
        if let Some(at) = wake {
            self.ctx.wake_at(at);
        }
        // Hidden toasts close without fading.
        let mut i = 0;
        self.ctx.toasts.retain(|t| {
            let keep = !(t.closing && i < hidden);
            i += 1;
            keep
        });
        self.build_toasts(paused);
    }

    /// Declares the toasts in a full-window, pointer-transparent overlay: the newest three, and
    /// those on their way in or out.
    ///
    /// Closed, the stack shows the newest toast with the edges of two older ones behind it;
    /// `open`, each one in full, the newest nearest the window's edge. Every toast eases to
    /// where it belongs, whatever changed: a new toast, one closing, or the stack opening.
    fn build_toasts(&mut self, open: bool) {
        let t = self.ctx.theme;
        let (safe, own) = (self.ctx.insets, self.ctx.toast_insets);
        let bar = self.ctx.title_bar_insets.height;
        let (window, height) = self.renderer.logical_size();
        let narrow = window < NARROW;
        let position = self.ctx.toast_position;
        // The safe area, a title bar and the app's own bars overlap at an edge: the deepest counts.
        let margin = self.ctx.toast_margin;
        let padding = Edges {
            left: safe.left.max(own.left) + margin.left,
            top: safe.top.max(bar).max(own.top) + margin.top,
            right: safe.right.max(own.right) + margin.right,
            bottom: safe.bottom.max(own.bottom) + margin.bottom,
        };
        // Enter through the margin without sliding across a title bar or safe area.
        let enter = if position.top() && padding.top > margin.top {
            ENTER.min((margin.top - CLOSE_OUT).max(0.0))
        } else if !position.top() && padding.bottom > margin.bottom {
            ENTER.min(margin.bottom)
        } else {
            ENTER
        };
        let inner = (
            (window - padding.left - padding.right).max(0.0),
            (height - padding.top - padding.bottom).max(0.0),
        );
        let width = match self.ctx.toast_width {
            Some(width) => width,
            None if narrow => inner.0,
            None => t.wider(WIDTH),
        }
        .min(inner.0);
        use ToastPosition::*;
        let left = match position {
            TopLeft | BottomLeft => 0.0,
            TopCenter | BottomCenter => (inner.0 - width) / 2.0,
            TopRight | BottomRight => inner.0 - width,
        };
        let mut entries = std::mem::take(&mut self.ctx.toasts);
        // From the newest: how many are in front of each, and how tall those are together.
        // Closed, all are as tall as the newest one that has been measured.
        let front = entries.iter().rev().find(|e| !e.closing && e.natural > 0.0);
        let front = front.map_or(0.0, |e| e.natural);
        let (mut depth, mut before) = (0, 0.0);
        for entry in entries.iter_mut().rev() {
            if entry.closing {
                continue;
            }
            let behind = depth.min(VISIBLE - 1) as f32;
            entry.place = match open {
                true => (before, entry.natural, 0.0),
                false => (behind * PEEK, front, behind * INSET),
            };
            entry.shows = depth < VISIBLE;
            entry.leads = open || depth == 0;
            depth += 1;
            before += entry.natural + t.spacing;
        }
        let viewport = Style::stack().padding(padding);
        let place = crate::layout::Place::Fill;
        self.float_layer(place, viewport, false, |ui| {
            // Oldest first, so that newer ones lie over them.
            for entry in &mut entries {
                let show = entry.visible();
                let target = if show { 1.0 } else { 0.0 };
                let shown =
                    ui.ctx.animate_slower_effect(entry.id, 0, target, REVEAL, MotionEffect::Popup);
                entry.opacity = shown;
                if shown <= 0.0 && !show {
                    continue;
                }
                let measured = entry.natural > 0.0;
                // Before it is measured it is not seen, and waits outside the edge to come in.
                let (offset, height, inset) = match measured {
                    true => entry.place,
                    false => (-enter, 0.0, entry.place.2),
                };
                let offset =
                    ui.ctx.animate_length_effect(entry.id, 1, offset, REVEAL, MotionEffect::Popup);
                let inset =
                    ui.ctx.animate_length_effect(entry.id, 3, inset, REVEAL, MotionEffect::Popup);
                let height = match measured {
                    true => ui.ctx.animate_length_effect(
                        entry.id,
                        2,
                        height,
                        REVEAL,
                        MotionEffect::Popup,
                    ),
                    false => 0.0,
                };
                let content = ui.ctx.animate_slower_effect(
                    entry.id,
                    4,
                    f32::from(entry.leads),
                    REVEAL,
                    MotionEffect::Popup,
                );
                let y = match position.top() {
                    true => offset,
                    false => inner.1 - offset - height,
                };
                let card = Card {
                    rect: Rect::new(left + inset, y, width - 2.0 * inset, height),
                    opacity: if measured { shown } else { 0.0 },
                    content,
                };
                ui.toast_card(entry, card);
            }
        });
        entries.retain(|e| !(e.closing && e.opacity <= 0.0));
        self.ctx.toasts = entries;
    }

    fn toast_panel(&self) -> Style {
        let space = self.ctx.theme.spacing * 1.5;
        Style {
            direction: Direction::Stack,
            // The tone supplies the background unless the app sets one.
            background: None,
            ..self.panel_style(space).gap(space)
        }
    }

    fn toast_card(&mut self, entry: &mut Entry, card: Card) {
        let t = self.ctx.theme;
        let Rect { x, y, w, h } = card.rect;
        // A box of the height the stack gives it; the content keeps its own, and shows only
        // while the toast leads or the stack is open.
        let alert = entry.style.unwrap_or(self.ctx.toast_style) == ToastStyle::Alert;
        let (tint, fg) = entry.tone.colors(&t);
        let bg = if alert {
            t.background.mix(tint, tint.a).alpha(1.0)
        } else {
            t.surface
        };
        let mut style = self.toast_panel().bg(bg);
        if let Some(panel) = &entry.panel {
            if let Some(look) = &panel.look {
                look.blend(&mut style, 1.0);
            }
            style.padding = panel.padding;
            style.gap = panel.gap;
        }
        // Keep the corner clear before hover too, so revealing Close never moves the action.
        let margin = self.ctx.toast_margin;
        let right = CLOSE - CLOSE_OUT.min(margin.right);
        let top = CLOSE_OUT.min(margin.top);
        let mut padding = std::mem::take(&mut style.padding);
        if padding.top < CLOSE - top {
            padding.right = padding.right.max(right);
        }
        let gap = std::mem::take(&mut style.gap);
        let style = style.w(w).h(h).offset(x, y).opacity(card.opacity * style.opacity);
        let node = self.open(style, crate::element::Content::Box);
        if entry.visible() {
            self.ctx.widgets.push((entry.id, node));
        }
        let pointer = self.ctx.input.pointer;
        let over = self.ctx.full_rect_of(entry.id).zip(pointer);
        let over = over.is_some_and(|(r, (x, y))| r.contains(x, y));
        let focus = self.ctx.focus;
        let focused = focus.is_some() && entry.buttons.contains(&focus);
        let style = Style::row().w(w).padding(padding).gap(gap).opacity(card.content);
        entry.content = Some(self.open(style, crate::element::Content::Box));
        // Keep measuring the stack, but a covered or departing card must not take input.
        let interactive = entry.visible() && entry.leads && card.content >= 0.5;
        let icon = entry.icon.clone().or(match entry.tone {
            Tone::Neutral if !alert => None,
            tone => Some(tone.icon().into()),
        });
        let title = self.push_text(&entry.title);
        let description =
            (!entry.description.is_empty()).then(|| self.push_text(&entry.description));
        let reveal = self.ctx.animate(entry.id, 5, f32::from(interactive && (over || focused)));
        entry.buttons = [None; 2];
        self.inert_unless(interactive, |ui| {
            ui.nested(entry.id, |ui| {
                // Center the message as a whole beside the action. Inside the message
                // the icon follows the first line, even when the title wraps.
                if entry.action.is_some() {
                    ui.open(Style::row().w_fill().gap(gap), crate::element::Content::Box);
                }
                let mut column = Style::column();
                if let Some(icon) = icon {
                    let size =
                        entry.icon_size.unwrap_or_else(|| super::icon::default_size(t.font_size));
                    if alert || entry.icon_size.is_some() || entry.panel.is_some() {
                        let line = ui.message_icon(&icon, size, fg);
                        column = column.self_start().mt((size - line).max(0.0) / 2.0);
                    } else {
                        ui.icon_slot(&icon, size, fg);
                    }
                }
                ui.message_column(column, |ui| {
                    ui.text_from(title.clone()).w_fill().text_color(if alert {
                        fg
                    } else {
                        t.foreground
                    });
                    if let Some(d) = description.clone() {
                        let color = if alert { fg } else { t.muted_foreground };
                        ui.text_from(d).w_fill().text_sm().text_color(color);
                    }
                });
                if let Some((label, key)) = &entry.action {
                    ui.ctx.tree.close();
                    // Updating a keyed toast must not redirect a pending click to a new action.
                    let enabled = ui.ctx.action_enabled(*key);
                    let response = ui.key(key, |ui| {
                        ui.button(label).small().disabled(!enabled).response()
                    });
                    entry.buttons[0] = Some(response.id());
                    if response.clicked() {
                        ui.ctx.trigger(*key);
                        entry.closing = true;
                    }
                }
            });
            ui.ctx.tree.close();
            let id = entry.id.with("close");
            if interactive && !entry.closing {
                ui.ctx.reveal_on_focus.push((id, node));
            }
            entry.buttons[1] = Some(id);
            let corner = Style::default().offset(w - right, -top).opacity(reveal);
            entry.closing |= ui.toast_close(id, corner);
        });
        self.ctx.tree.close();
        if !entry.visible() {
            return;
        }
        let access = self.describe(entry.id, node, accesskit::Role::Status);
        access.speaks = true;
        access.label = title;
        if let Some(d) = description {
            access.description = d;
        }
        access.live = Some(if entry.tone == Tone::Danger {
            accesskit::Live::Assertive
        } else {
            accesskit::Live::Polite
        });
    }

    fn toast_close(&mut self, id: Id, corner: Style) -> bool {
        let t = self.ctx.theme;
        self.open(corner, crate::element::Content::Box);
        let response = self.respond(id);
        let (focused, ring) = self.take_focus(id, KeySet::ACTIVATE);
        let hover = self.ctx.animate(id, 0, f32::from(response.hovered));
        let style = Style::row()
            .size(CLOSE, CLOSE)
            .center()
            .rounded(CLOSE / 2.0)
            .bg(t.surface)
            .border(1, t.border.mix(t.border_strong, hover))
            .focus_ring(&t, ring);
        let button = self.open(style, crate::element::Content::Box);
        self.interactive(id, button);
        let color = t.muted_foreground.mix(t.foreground, hover);
        self.icon_leaf(IconName::Close, 10.0, color);
        self.ctx.tree.close();
        self.ctx.tree.close();
        let label = self.push_text(self.ctx.locale.close);
        self.describe(id, button, accesskit::Role::Button).label = label;
        response.clicked || self.activated(focused)
    }
}

#[cfg(test)]
mod tests;
