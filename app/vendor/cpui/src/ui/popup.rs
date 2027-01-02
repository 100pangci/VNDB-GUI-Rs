//! Tooltips, popovers, context menus, dialogs and alert dialogs, drawn in overlays.
//!
//! The framework keeps the open state, by trigger widget or, for dialogs, by application key.

use std::fmt::Display;
use std::hash::Hash;
use std::ops::Range;
use std::time::Duration;

use cpui_render::Rect;

use super::collapsible::REVEAL;
use super::menu::MENU_MIN_WIDTH;
use super::scroll::with_body_viewport;
use super::{Kind, OverlayPlace, Response, Size, Ui};
use crate::context::{DialogFocus, DialogState};
use crate::id::Id;
use crate::input::{Key, KeySet, Shortcut};
use crate::layout::{FLOAT_GAP, Place, Side};
use crate::motion::MotionEffect;
use crate::platform::Instant;
use crate::style::{Align, Edges, Sizing, Style};
use crate::theme::Theme;

/// The widest a tooltip grows before its text wraps.
const TOOLTIP_WIDTH: f32 = 320.0;
/// After a tooltip, how long the next one shows without that wait: moving along a toolbar
/// names each button at once.
const TOOLTIP_WARM: Duration = Duration::from_millis(500);
/// How long the pointer rests on the trigger of a hover card before the card opens: longer than
/// for a tooltip, so that passing over the trigger does not open it.
const HOVER_CARD_OPEN: Duration = Duration::from_millis(500);
/// How long a hover card stays open once the pointer has left it and its trigger, so that the
/// pointer can cross the gap between them.
const HOVER_CARD_CLOSE: Duration = Duration::from_millis(300);
/// Logical pixels at a text scale of 1, as are the two below.
const DIALOG_WIDTH: f32 = 512.0;
const ALERT_WIDTH: f32 = 420.0;
const CONFIRM_WIDTH: f32 = 260.0;
const DIALOG_MARGIN: f32 = 16.0;
/// How deep a sheet is along its edge of the window, unless set, at a text scale of 1.
const SHEET_SIZE: (f32, f32) = (384.0, 320.0);
/// Space between a sheet and the edges of the window.
const SHEET_GAP: f32 = 8.0;
/// What a sheet leaves of the window, so that the scrim can be clicked to close it.
const SHEET_MARGIN: f32 = 48.0;
/// Width of a drawer's content, unless set, in logical pixels at a text scale of 1.
const DRAWER_WIDTH: f32 = 480.0;
/// Size of a drawer's handle, and the height of the strip that is dragged by it.
const DRAWER_HANDLE: (f32, f32) = (36.0, 4.0);
const DRAWER_GRIP: f32 = 20.0;
/// Dragged this far down, or a third of its height, a drawer closes when let go.
const DRAWER_DISMISS: f32 = 120.0;
/// How far below its place a dialog starts as it fades in, in logical pixels.
const DIALOG_RISE: f32 = 8.0;

fn dialog_id(key: impl Hash) -> Id {
    Id::ROOT.with(("dialog", key))
}

/// A tooltip being set up, created by [`Ui::tooltip_with`] and shown when dropped, after its settings
/// are chained. It holds the [`Ui`] until then, so finish the statement before drawing more.
///
/// # Examples
///
/// ```
/// # use cpui::Side;
/// # cpui::doctest::show(move |ui| {
/// let save = ui.button("Save").response();
/// ui.tooltip_with(&save, "Writes the file").side(Side::Top);
/// # });
/// ```
pub struct Tooltip<'u, 'a> {
    ui: &'u mut Ui<'a>,
    target: Response,
    focus_trigger: Option<Response>,
    text: Range<u32>,
    side: Side,
    align: Align,
    delay: Option<Duration>,
    key: Option<Shortcut>,
}

impl<'u, 'a> Tooltip<'u, 'a> {
    pub(super) fn new(ui: &'u mut Ui<'a>, target: Response, text: Range<u32>) -> Self {
        Tooltip {
            ui,
            target,
            focus_trigger: None,
            text,
            side: Side::Bottom,
            align: Align::Start,
            delay: None,
            key: None,
        }
    }

    /// The side of the widget to appear on, below by default. Without room there, it appears
    /// on the opposite side.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Side;
    /// # cpui::doctest::show(move |ui| {
    /// let save = ui.button("Save").response();
    /// ui.tooltip_with(&save, "Writes the file").side(Side::Top);
    /// # });
    /// ```
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Where along that side: [`Align::Start`] lines it up with the start of the widget, the
    /// default, [`Align::Center`] centers it on it and [`Align::End`] lines up the ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Align;
    /// # cpui::doctest::show(move |ui| {
    /// let save = ui.button("Save").response();
    /// ui.tooltip_with(&save, "Writes the file").align(Align::Center);
    /// # });
    /// ```
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Overrides the [window delay](Ui::set_tooltip_delay) for this tooltip.
    /// The pointer must wait this long even just after another tooltip.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # cpui::doctest::show(move |ui| {
    /// let save = ui.button("Save").response();
    /// ui.tooltip_with(&save, "Writes the file").delay(Duration::from_millis(600));
    /// # });
    /// ```
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }

    /// Uses a separate control's keyboard focus to show the tooltip at its original anchor.
    /// The anchor still triggers on hover. The tooltip text describes the control for assistive
    /// technology, unless it already has an explicit description. Declare both widgets first.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Side;
    /// # let mut sync = false;
    /// # cpui::doctest::show(move |ui| {
    /// let label = ui.text("Sync").response();
    /// let control = ui.switch(&mut sync, "").aria_label("Sync").response();
    /// ui.tooltip_with(&label, "Keeps this device up to date")
    ///     .focus_trigger(&control)
    ///     .side(Side::Top);
    /// # });
    /// ```
    pub fn focus_trigger(mut self, control: &Response) -> Self {
        self.focus_trigger = (control.id != self.target.id).then_some(*control);
        self
    }

    /// Shows the content declared by `f` in the tooltip instead of its text, such as a title
    /// over a line that explains it. The text stays what assistive technology reads.
    ///
    /// Inside, text is small and the theme's grays are those of the tooltip, so that muted text,
    /// key caps and separators show on it as they do on the window. A tooltip goes as the
    /// pointer leaves its widget, so it is for content to read, and controls inside are
    /// disabled: content to click belongs in a [`hover_card`](Ui::hover_card). Returns the
    /// result of `f`, or `None` while the tooltip does not show.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let save = ui.button("Save").response();
    /// ui.tooltip_with(&save, "Save: writes the file to disk").children(|ui| {
    ///     ui.text("Save").font_medium();
    ///     ui.text("Writes the file to disk");
    /// });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        // Shown here, not when dropped.
        std::mem::ManuallyDrop::new(self).show(Style::column().gap(2), |ui| {
            let theme = ui.ctx.theme.on_tooltip();
            ui.with_theme(theme, |ui| {
                ui.text_size = Some(ui.ctx.theme.font_size_sm);
                let outer = std::mem::replace(&mut ui.disabled, true);
                let result = f(ui);
                ui.disabled = outer;
                result
            })
        })
    }

    fn show<R>(&mut self, style: Style, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        self.ui.tooltip_layer(
            (&self.target, self.focus_trigger.as_ref()),
            self.text.clone(),
            (self.side, self.align, self.delay),
            style,
            f,
        )
    }
}

impl Drop for Tooltip<'_, '_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let (text, key) = (self.text.clone(), self.key);
            self.show(Style::row().gap(8), |ui| {
                let t = ui.ctx.theme;
                ui.text_from(text).text_sm().text_color(t.tooltip_foreground);
                if let Some(key) = key {
                    ui.widget_text(key).text_sm().text_color(t.tooltip_foreground.alpha(0.6));
                }
            });
        }
    }
}

fn tooltip_style(style: Style, t: &Theme) -> Style {
    style
        .max_w(t.wider(TOOLTIP_WIDTH))
        .padding(Edges::xy(8.0, 4.0))
        .bg(t.tooltip)
        .rounded(t.radius_sm)
}

impl<'a> Ui<'a> {
    /// Sets how long the pointer rests before the first tooltip in this window, 100 ms by
    /// default. Moving straight to another tooltip still shows it immediately. A tooltip's
    /// own [delay](Tooltip::delay) takes precedence. Keyboard focus never waits.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # cpui::doctest::show(move |ui| {
    /// ui.set_tooltip_delay(Duration::from_millis(500));
    /// ui.button("Copy").tooltip("Copy the result");
    /// # });
    /// ```
    pub fn set_tooltip_delay(&mut self, delay: Duration) {
        self.ctx.tooltip_delay = delay;
    }

    pub(super) fn tooltip_range(
        &mut self,
        target: &Response,
        text: Range<u32>,
        key: Option<Shortcut>,
    ) {
        let mut tooltip = Tooltip::new(self, *target, text);
        tooltip.key = key;
    }

    /// The tooltip of `target`, described to assistive technology by `text`, laid out by `style`
    /// around what `f` declares while it shows; `place` is its side, alignment and delay.
    fn tooltip_layer<R>(
        &mut self,
        (target, focus_trigger): (&Response, Option<&Response>),
        text: Range<u32>,
        (side, align, delay): (Side, Align, Option<Duration>),
        style: Style,
        f: impl FnOnce(&mut Ui<'a>) -> R,
    ) -> Option<R> {
        if self.inert {
            return None;
        }
        let control = focus_trigger.unwrap_or(target);
        let ctx = &mut *self.ctx;
        let described = ctx.access.iter().rposition(|a| a.is_of(control.id));
        if let Some(i) = described {
            ctx.access[i].tooltip = text;
        }
        // Plain labels have no hit of their own. Observe hover without intercepting a press.
        let anchor = if focus_trigger.is_some() {
            ctx.access.iter().rev().find(|a| a.id == target.id)
        } else {
            described.map(|i| &ctx.access[i])
        };
        if !self.disabled
            && let Some(a) = anchor
            && matches!(a.role, accesskit::Role::Label | accesskit::Role::Heading)
            && ctx.widgets.last().is_none_or(|&(id, _)| id != target.id)
        {
            ctx.passive_anchors.push((target.id, a.node, true));
        }
        let now = ctx.now();
        let closer = match focus_trigger {
            Some(control) => target.id.with(("tooltip focus", control.id)),
            None => target.id.with("tooltip"),
        };
        let keyboard = ctx.focus_visible
            && ctx.has_focus(control.id)
            && (focus_trigger.is_none() || ctx.focus_target(control.id).is_some());
        let hovered = target.hovered || ctx.hot_tooltip == Some(target.id);
        if ctx.tooltip_hidden == Some(closer) && !hovered && !keyboard {
            ctx.tooltip_hidden = None;
        }
        let escaped = ctx.is_top_closer(closer) && ctx.input.keys.contains(&Key::Escape);
        let activated = focus_trigger.is_some() && keyboard && ctx.keyboard_activation == ctx.focus;
        if escaped || target.clicked || control.clicked || activated {
            ctx.tooltip_hidden = Some(closer);
        }
        // The popup its control has open is where the tooltip would be, and has Escape first.
        // That is not recorded as hidden, which holds one tooltip: the one last dismissed.
        let hidden = ctx.popups.contains_key(&control.id) || ctx.tooltip_hidden == Some(closer);
        let resting = hovered && !ctx.input.down && !ctx.tooltip_pressed;
        let wait = delay.unwrap_or(ctx.tooltip_delay);
        let rested = resting
            && ctx.hot_since.is_some_and(|since| {
                // A delay too long for the clock never comes due.
                let at = since.checked_add(wait);
                // Moving along a toolbar after another tooltip skips the default wait.
                let warm = delay.is_none()
                    && ctx.tooltip_at.is_some_and(|shown| now < shown + TOOLTIP_WARM);
                let due = at.is_some_and(|at| now >= at);
                if let Some(at) = at.filter(|at| now < *at && !warm) {
                    ctx.wake_at(at);
                }
                due || warm
            });
        let anchor = if focus_trigger.is_some() {
            ctx.visible_anchor(target.id, keyboard || rested)
        } else {
            Some(target.last_rect)
        };
        let open = !hidden && anchor.is_some() && (keyboard || rested);
        if open {
            ctx.tooltip_open = true;
        }
        let shown = self.float_shown(closer, open);
        if shown <= 0.0 {
            return None;
        }
        let style = tooltip_style(style, &self.ctx.theme).opacity(shown);
        let place = Place::Anchored {
            anchor: anchor?,
            side,
            align,
        };
        let (result, id, node) = self.float_layer(place.following(target.id), style, false, f);
        if open {
            // First to take Escape, as in a dialog. Once fading out it is back where it was
            // declared.
            self.float_on_top(node);
            self.ctx.register_closer_at(closer, node);
            self.describe(id, node, accesskit::Role::Tooltip);
        }
        Some(result)
    }

    /// Draws the float at `node` over every float, also one declared later.
    fn float_on_top(&mut self, node: u32) {
        let nodes = &self.ctx.tree.nodes;
        let floats = (node..nodes.len() as u32).filter(|&i| nodes[i as usize].floating());
        self.ctx.on_top.extend(floats);
    }

    /// A bubble over a thumb in the slider's local coordinates. It stays through a drag.
    /// The slider already tells assistive technology its value.
    pub(super) fn value_bubble(
        &mut self,
        widget: Id,
        anchor: Rect,
        open: bool,
        text: impl Display,
    ) {
        // Not over other content once the widget is scrolled out of view.
        let open = open && self.ctx.visible_anchor(widget, true).is_some();
        let shown = self.float_shown(widget, open);
        if shown <= 0.0 {
            return;
        }
        let t = self.ctx.theme;
        let place = Place::Anchored {
            anchor: self.ctx.widget_transform(widget).rect(anchor),
            side: Side::Top,
            align: Align::Center,
        };
        let style = tooltip_style(Style::row(), &t).opacity(shown);
        let told = self.ctx.access.len();
        // Ids counted under its own key: it comes and goes, and must not renumber later floats.
        let (_, _, node) = self.nested(widget.with("bubble"), |ui| {
            ui.float_layer(place.following(widget), style, false, |ui| {
                let value = ui.widget_text(text).text_sm().tabular_nums(true).truncate();
                value.text_color(t.tooltip_foreground);
            })
        });
        self.ctx.access.truncate(told);
        if open {
            self.float_on_top(node);
        }
    }

    /// The trigger owns input and focus even when another widget supplies the bounds.
    fn popup_place(
        &mut self,
        trigger: &Response,
        target: Option<Id>,
        side: Side,
        align: Align,
    ) -> OverlayPlace {
        let (id, anchor) = if let Some(id) = target {
            // A disabled button or plain text may only have an accessibility record.
            if let Some(a) = self.ctx.access.iter().rev().find(|a| a.id == id) {
                self.ctx.passive_anchors.push((id, a.node, false));
            }
            (id, self.ctx.full_rect_of(id).unwrap_or_default())
        } else {
            (trigger.id, trigger.last_rect)
        };
        Place::Anchored {
            anchor,
            side,
            align,
        }
        .following(id)
    }

    /// A popover below `trigger`, toggled by clicking it. [`side`](Popover::side) and
    /// [`align`](Popover::align) place it elsewhere around the trigger.
    ///
    /// It holds any widgets, a form among them: text keeps its focus while you type, and a
    /// select or a date picker in it opens over it.
    ///
    /// Escape, a press outside, choosing a [`menu_item`](Ui::menu_item) in it and
    /// [`close_popover`](Ui::close_popover) also close it. Escape returns focus to the trigger.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut unread = false;
    /// # cpui::doctest::show(move |ui| {
    /// let filter = ui.button("Filter").response();
    /// ui.popover(&filter).children(|ui| {
    ///     ui.checkbox(&mut unread, "Unread only");
    /// });
    /// # });
    /// ```
    pub fn popover(&mut self, trigger: &Response) -> Popover<'_, 'a> {
        Popover {
            ui: self,
            trigger: *trigger,
            anchor: None,
            side: Side::Bottom,
            align: Align::Start,
            width: None,
        }
    }

    /// Asks `title` in a small panel beside `trigger` when it is clicked, for a question too
    /// small to stop the whole window with [`alert_dialog`](Ui::alert_dialog).
    ///
    /// Escape or a press outside leaves without confirming.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let remove = ui.button("Remove").response();
    /// if ui.popconfirm(&remove, "Remove this member?").danger().confirmed() {
    ///     // Remove them.
    /// }
    /// # });
    /// ```
    pub fn popconfirm(&mut self, trigger: &Response, title: impl Display) -> Popconfirm<'_, 'a> {
        let title = self.push_text(title);
        let cancel = self.push_text(self.ctx.locale.cancel);
        let confirm = self.push_text(self.ctx.locale.ok);
        Popconfirm {
            ui: self,
            trigger: *trigger,
            title,
            description: None,
            cancel,
            confirm,
            danger: false,
            side: Side::Bottom,
            align: Align::Start,
            shown: false,
        }
    }

    /// Closes the popover being declared.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut name = String::from("Untitled");
    /// # cpui::doctest::show(move |ui| {
    /// let rename = ui.button("Rename").response();
    /// ui.popover(&rename).children(|ui| {
    ///     if ui.text_input(&mut name).submitted() {
    ///         ui.close_popover();
    ///     }
    /// });
    /// # });
    /// ```
    pub fn close_popover(&mut self) {
        if let Some(id) = self.popover {
            self.ctx.popups.remove(&id);
        }
    }

    /// A card below `trigger` that opens while the pointer rests on it, for rich content such
    /// as a person's details on their name or the preview of a link. [`side`](HoverCard::side)
    /// and [`align`](HoverCard::align) place it elsewhere around the trigger.
    ///
    /// It stays open while the pointer moves from the trigger into the card and rests there, and
    /// closes a moment after the pointer leaves both, or on Escape. Focusing the trigger with the
    /// keyboard opens it too. A touch screen does not hover: a tap does what the trigger does, so
    /// the card shows a preview of what is reached otherwise, not the only way to it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let name = ui.button("@ada").link().response();
    /// ui.hover_card(&name).children(|ui| {
    ///     ui.avatar("Ada Lovelace");
    ///     ui.text("Ada Lovelace").font_bold();
    /// });
    /// # });
    /// ```
    pub fn hover_card(&mut self, trigger: &Response) -> HoverCard<'_, 'a> {
        HoverCard {
            ui: self,
            trigger: *trigger,
            side: Side::Bottom,
            align: Align::Start,
            width: None,
        }
    }

    /// A menu below `trigger`, toggled by pressing it: the actions behind a "More" button.
    /// [`side`](DropdownMenu::side) and [`align`](DropdownMenu::align) place it elsewhere around
    /// the trigger.
    ///
    /// With the mouse button held down since the press, letting go on an item chooses it, and
    /// letting go away from the menu closes it; a click leaves it open. A touch and the keyboard
    /// toggle it as a click does. Up and down move between items; Enter chooses. A choice, Escape or outside press closes
    /// it, and a choice or Escape returns focus to the trigger. For other content, such as a
    /// form, use [`Ui::popover`].
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let more = ui.button("More").outline().response();
    /// ui.dropdown_menu(&more).children(|ui| {
    ///     if ui.menu_item("Duplicate").clicked() {
    ///         // Duplicate the file.
    ///     }
    ///     ui.menu_separator();
    ///     ui.menu_item("Delete").danger();
    /// });
    /// # });
    /// ```
    pub fn dropdown_menu(&mut self, trigger: &Response) -> DropdownMenu<'_, 'a> {
        DropdownMenu {
            ui: self,
            trigger: *trigger,
            anchor: None,
            side: Side::Bottom,
            align: Align::Start,
        }
    }

    /// A menu opened at the pointer by a secondary (right) button press on `target`. Given to a
    /// text input or selectable text, it replaces their edit menu; a press on one inside `target`
    /// opens that edit menu instead.
    ///
    /// Up and down move between items; Enter chooses. A choice, Escape or outside press closes it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let file = ui.button("report.txt").ghost().response();
    /// ui.context_menu(&file).children(|ui| {
    ///     if ui.menu_item("Open").clicked() {
    ///         // Open the file.
    ///     }
    ///     ui.menu_item("Delete").danger();
    /// });
    /// # });
    /// ```
    pub fn context_menu(&mut self, target: &Response) -> ContextMenu<'_, 'a> {
        ContextMenu {
            ui: self,
            target: *target,
        }
    }

    /// Fades a temporary subtree in and out, keeping it inert while it fades out.
    ///
    /// The content declared with [`Reveal::children`] is built while `open` or while it fades
    /// out. Once closed, it stays drawn for the fade, but takes no pointer input, is skipped by
    /// Tab and assistive technology, and focus inside it is cleared. It is not built once fully
    /// hidden. Reopening while it fades out resumes from the progress it shows; with motion or
    /// the `Popup` motion effect off it closes at once.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut open = true;
    /// # let mut pinned = false;
    /// # cpui::doctest::show(move |ui| {
    /// let tools = ui.button("Tools").response();
    /// if tools.clicked() {
    ///     open = !open;
    /// }
    /// ui.reveal("tools", open)
    ///     .restore_focus(&tools)
    ///     .children(|ui, shown| {
    ///         ui.row().opacity(shown).children(|ui| {
    ///             if ui.button("Pin").clicked() {
    ///                 pinned = !pinned;
    ///             }
    ///         });
    ///     });
    /// # });
    /// ```
    pub fn reveal(&mut self, key: impl Hash, open: bool) -> Reveal<'_, 'a> {
        let id = self.parent.with(("reveal", key));
        Reveal {
            ui: self,
            id,
            open,
            restore: None,
        }
    }

    /// Opens the dialog `key`; [`Ui::dialog`] or [`Ui::alert_dialog`] shows it from the next pass.
    ///
    /// However the dialog, sheet or drawer closes, focus then goes back to the widget that had
    /// it when it showed, such as the button that opened it, if that widget is still there.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("About").clicked() {
    ///     ui.open_dialog("about");
    /// }
    /// ui.dialog("about").title("About").children(|ui| {
    ///     ui.text("Version 1.0");
    /// });
    /// # });
    /// ```
    pub fn open_dialog(&mut self, key: impl Hash) {
        let ctx = &mut *self.ctx;
        let state = ctx.dialogs.entry(dialog_id(key)).or_insert_with(|| DialogState {
            seen: ctx.frames,
            clicks: ctx.clicks,
            opening: Some(ctx.input.keyboard_origin()),
            restore: None,
        });
        state.seen = ctx.frames;
    }

    /// Closes the dialog `key`.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.dialog("about").title("About").children(|ui| {
    ///     if ui.button("Close").clicked() {
    ///         ui.close_dialog("about");
    ///     }
    /// });
    /// # });
    /// ```
    pub fn close_dialog(&mut self, key: impl Hash) {
        self.end_dialog(dialog_id(key));
    }

    /// Whether the user closed the dialog `key` in this frame, with Escape, a click on the scrim,
    /// by dragging a drawer down, or with the cancel button of an alert dialog. It is not true
    /// for [`close_dialog`](Self::close_dialog), nor for confirming an alert dialog, which the
    /// app does itself. Ask after the dialog is declared, as for `confirmed`: it is for what
    /// should follow a dismissal, such as discarding a draft.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut draft = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.dialog("rename").title("Rename").children(|ui| {
    ///     ui.text_input(&mut draft);
    /// });
    /// if ui.dialog_dismissed("rename") {
    ///     draft.clear();
    /// }
    /// # });
    /// ```
    pub fn dialog_dismissed(&self, key: impl Hash) -> bool {
        self.ctx.dismissed.contains(&dialog_id(key))
    }

    /// Whether the dialog `key` is open.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Shortcut;
    /// # cpui::doctest::show(move |ui| {
    /// if !ui.is_dialog_open("settings") && ui.shortcut_pressed(Shortcut::command(',')) {
    ///     ui.open_dialog("settings");
    /// }
    /// # });
    /// ```
    pub fn is_dialog_open(&self, key: impl Hash) -> bool {
        self.ctx.dialogs.contains_key(&dialog_id(key))
    }

    /// A modal dialog over the window, shown while the dialog `key` is open.
    ///
    /// Open it with [`Ui::open_dialog`]. Escape or a click on the scrim closes it, which
    /// [`Ui::dialog_dismissed`] tells.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut name = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Rename…").clicked() {
    ///     ui.open_dialog("rename");
    /// }
    /// ui.dialog("rename").title("Rename").children(|ui| {
    ///     ui.text_input(&mut name).autofocus();
    ///     if ui.button("Rename").primary().clicked() {
    ///         ui.close_dialog("rename");
    ///     }
    /// });
    /// # });
    /// ```
    pub fn dialog(&mut self, key: impl Hash) -> Dialog<'_, 'a> {
        let panel = self.dialog_style(DIALOG_WIDTH);
        Dialog {
            ui: self,
            id: dialog_id(key),
            title: None,
            panel,
        }
    }

    /// A sheet: a modal panel beside an edge of the window, the right one by default, shown while
    /// the dialog `key` is open. It is for more than a dialog holds, such as settings or details.
    ///
    /// Open it with [`Ui::open_dialog`] and close it with [`Ui::close_dialog`]. Escape or a click
    /// on the scrim closes it too, which [`Ui::dialog_dismissed`] tells.
    ///
    /// The content is a column as tall as the sheet. [`Ui::spacer`] pushes what follows it to
    /// the bottom, where the buttons go; a long part scrolls inside [`Ui::scroll`] with `fill`.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut name = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Edit profile").clicked() {
    ///     ui.open_dialog("profile");
    /// }
    /// ui.sheet("profile").title("Edit profile").children(|ui| {
    ///     ui.text_input(&mut name);
    ///     ui.spacer();
    ///     if ui.button("Save").primary().clicked() {
    ///         ui.close_dialog("profile");
    ///     }
    /// });
    /// # });
    /// ```
    pub fn sheet(&mut self, key: impl Hash) -> Sheet<'_, 'a> {
        Sheet {
            ui: self,
            id: dialog_id(key),
            title: None,
            description: None,
            side: Side::Right,
            size: None,
        }
    }

    /// A drawer: a panel that slides up from the bottom of the window, as tall as its content,
    /// over a dimmed window. For a short task on a small screen, or one that keeps the page in
    /// view above it.
    ///
    /// [`open_dialog`](Ui::open_dialog) and [`close_dialog`](Ui::close_dialog) open and close
    /// it by `key`. Escape, a click on the scrim, and dragging it down by its handle close it
    /// too, which [`dialog_dismissed`](Ui::dialog_dismissed) tells.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut goal = 350;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Set goal").clicked() {
    ///     ui.open_dialog("goal");
    /// }
    /// ui.drawer("goal").title("Move goal").children(|ui| {
    ///     ui.number_input(&mut goal, 0..=1000);
    ///     if ui.button("Submit").primary().w_fill().clicked() {
    ///         ui.close_dialog("goal");
    ///     }
    /// });
    /// # });
    /// ```
    pub fn drawer(&mut self, key: impl Hash) -> Drawer<'_, 'a> {
        let width = self.ctx.theme.wider(DRAWER_WIDTH);
        Drawer {
            ui: self,
            id: dialog_id(key),
            title: None,
            description: None,
            width,
        }
    }

    /// A modal question with a title, a description and two buttons, shown while `key` is open.
    ///
    /// Open with [`Ui::open_dialog`]. The confirming button, or after
    /// [`danger`](AlertDialog::danger) the cancelling one, has the focus. Escape cancels; outside
    /// clicks do nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Delete").danger().clicked() {
    ///     ui.open_dialog("delete");
    /// }
    /// let confirmed = ui
    ///     .alert_dialog("delete", "Delete “Notes”?")
    ///     .description("You cannot undo this.")
    ///     .confirm("Delete")
    ///     .danger()
    ///     .confirmed();
    /// if confirmed {
    ///     // Delete.
    /// }
    /// # });
    /// ```
    pub fn alert_dialog(&mut self, key: impl Hash, title: impl Display) -> AlertDialog<'_, 'a> {
        let title = self.push_text(title);
        let locale = self.ctx.locale;
        let cancel = self.push_text(locale.cancel);
        let confirm = self.push_text(locale.ok);
        let panel = self.dialog_style(ALERT_WIDTH);
        AlertDialog {
            ui: self,
            id: dialog_id(key),
            title,
            description: None,
            cancel,
            confirm,
            danger: false,
            shown: false,
            panel,
        }
    }

    /// The buttons of a confirmation, cancel first.
    fn answers(
        &mut self,
        (cancel, confirm): (Range<u32>, Range<u32>),
        danger: bool,
        size: Size,
    ) -> (Response, Response) {
        let gap = self.ctx.theme.spacing;
        self.row().w_fill().gap(gap).justify_end().children(|ui| {
            let cancel = ui.button_from(cancel).control_size(size).outline().response();
            let confirm = ui
                .button_from(confirm)
                .control_size(size)
                .when(danger, |b| b.danger())
                .when(!danger, |b| b.primary())
                .response();
            (cancel, confirm)
        })
    }

    /// Starts the keyboard on the answer that does no harm by mistake, as a confirmation whose
    /// `panel` is first shown, and keeps it there through presses beside the buttons.
    fn focus_answer(&mut self, panel: Id, danger: bool, (cancel, confirm): (&Response, &Response)) {
        if self.ctx.full_rect_of(panel).is_none() {
            let default = if danger { cancel.id } else { confirm.id };
            // The ring shows only if it was opened from the keyboard.
            self.ctx.focus = Some(default);
        }
        if self.ctx.focus == Some(cancel.id) || self.ctx.focus == Some(confirm.id) {
            self.ctx.focus_claimed = true;
        }
    }

    pub(super) fn panel_style(&self, padding: f32) -> Style {
        let t = self.ctx.theme;
        Style::column()
            .p(padding)
            .gap(t.spacing)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .shadow(16, 4, t.shadow)
    }

    /// Whether to close `panel`: topmost Escape, or a press outside it, its popups and `anchor`.
    pub(super) fn dismissed(&mut self, panel: Id, anchor: Rect) -> bool {
        if self.ctx.escape_closes(panel) {
            return true;
        }
        let input = &self.ctx.input;
        // The window lost the keyboard while the popup reached past it.
        if input.blurred {
            return true;
        }
        // Also the release of a press that opened a menu, where the pointer was taken off it.
        let held = input.released && self.ctx.menu_held.is_some();
        let pressed = input.pressed || input.secondary || held;
        let Some((x, y)) = input.pointer.filter(|_| pressed) else {
            return false;
        };
        !self.ctx.pointer_inside(panel) && !anchor.contains(x, y)
    }

    /// Whether a menu's trigger toggles its menu now. The press of the mouse's primary button
    /// does, so that the button can stay down while the pointer moves to a row and lets go on it
    /// (see [`menu_released_on`](Self::menu_released_on)); the click that follows is not a second
    /// toggle. A touch, an assistive technology and the keyboard (`activated`) toggle by click.
    pub(super) fn menu_toggle(&mut self, trigger: &Response, activated: bool) -> bool {
        if trigger.press_started {
            self.ctx.menu_held = Some(trigger.id);
            return true;
        }
        if trigger.clicked {
            return self.ctx.menu_held != Some(trigger.id);
        }
        activated
    }

    /// Whether the primary button, pressed on a menu's trigger, is let go on `row` after the
    /// pointer moved: the row is chosen, as when it is pressed and released. A release where the
    /// button was pressed, as in a click, only leaves the menu open.
    pub(super) fn menu_released_on(&self, row: &Response) -> bool {
        let ctx = &*self.ctx;
        ctx.menu_held.is_some() && ctx.input.released && row.hovered && ctx.moved_from_press()
    }

    /// Shows or hides the popup `id` when `toggle`, and keeps it for this frame: a popup whose
    /// trigger is no longer declared closes. Returns whether it is open, and whether it opened
    /// this frame.
    pub(super) fn popup_toggle(&mut self, id: Id, toggle: bool) -> (bool, bool) {
        let frame = self.ctx.frames;
        let opened = toggle && self.ctx.popups.remove(&id).is_none();
        if opened {
            self.ctx.popups.insert(id, frame);
        }
        let open = self.ctx.popups.get_mut(&id).map(|seen| *seen = frame).is_some();
        (open, opened)
    }

    /// Closes the popup `id` of the trigger at `anchor` when [dismissed](Self::dismissed), and
    /// on Escape returns focus to the trigger. Returns whether it closed.
    pub(super) fn popup_dismissed(&mut self, id: Id, anchor: Rect) -> bool {
        if !self.dismissed(self.peek_id(Kind::Overlay), anchor) {
            return false;
        }
        // A press outside lets focus follow the pointer.
        if self.ctx.input.keys.contains(&Key::Escape) {
            self.ctx.focus = Some(id);
        }
        self.ctx.popups.remove(&id);
        true
    }

    /// Keeps the dialog `id` for this frame and returns whether it is open. Escape, and with
    /// `scrim_closes` a click on the scrim, closes it first.
    fn dialog_open(&mut self, id: Id, scrim_closes: bool) -> bool {
        let scrim = scrim_id(id);
        let ctx = &mut *self.ctx;
        let Some(state) = ctx.dialogs.get_mut(&id) else {
            return false;
        };
        state.seen = ctx.frames;
        // A click that continues the double click which opened the dialog is not one outside
        // it: its press began before the scrim and the panel were there.
        let continued = state.clicks > 0 && ctx.clicks > state.clicks;
        if ctx.escape_closes(scrim) || (scrim_closes && ctx.clicked == Some(scrim) && !continued) {
            self.dismiss_dialog(id);
            return false;
        }
        ctx.dialogs
            .get_mut(&id)
            .unwrap()
            .restore
            .get_or_insert((ctx.focus, ctx.focus_visible));
        true
    }

    /// Closes the dialog `id` as the user's doing: see [`dialog_dismissed`](Self::dialog_dismissed).
    fn dismiss_dialog(&mut self, id: Id) {
        self.ctx.dismissed.push(id);
        self.end_dialog(id);
    }

    /// Closes the dialog `id` and gives focus back to the widget that had it before the dialog
    /// showed, if that is still there.
    fn end_dialog(&mut self, id: Id) {
        let restore = self.ctx.dialogs.remove(&id).and_then(|state| state.restore);
        let ctx = &mut *self.ctx;
        if ctx.entry_focus.as_ref().is_some_and(|entry| entry.dialog == id) {
            ctx.entry_focus = None;
        }
        // A close and reopen can happen without a layout of the closed dialog in between.
        for state in ctx.scroll.values_mut() {
            if state.viewport_reader == Some(id) {
                state.viewport_reader = None;
            }
            if state.viewport_query == Some(id) {
                state.viewport_query = None;
            }
        }
        let Some((Some(target), visible)) = restore else {
            return;
        };
        if ctx.full_rect_of(target).is_none() {
            return;
        }
        ctx.request_focus(target, ctx.input.keyboard_origin());
        ctx.modal_focus_restored = true;
        // The ring shows only if the keyboard was in use both when it opened and when it closed.
        ctx.focus_visible &= visible;
        // A click on the scrim must not clear it at the end of the pass.
        ctx.focus_claimed = true;
    }

    /// The title and, close under it, the description at the top of a modal panel.
    fn modal_header(&mut self, title: Option<Range<u32>>, description: Option<Range<u32>>) {
        if title.is_none() && description.is_none() {
            return;
        }
        let t = self.ctx.theme;
        self.column().w_fill().gap(t.spacing * 0.75).children(|ui| {
            if let Some(title) = title {
                // Between body text and a heading: the panel is small.
                let size = (t.font_size + t.font_size_heading) / 2.0;
                ui.heading_from(title).text_px(size).font_semibold();
            }
            if let Some(text) = description {
                ui.text_from(text).muted();
            }
        });
    }

    /// How far the dialog `id` is shown, from 0 to 1: it fades in as it opens and out once
    /// closed. At 0 it is not drawn.
    fn dialog_shown(&mut self, id: Id, open: bool) -> f32 {
        self.ctx.fade_effect(id, 0, open, REVEAL, MotionEffect::Popup)
    }

    /// How far the floating panel of `key` is shown, from 0 to 1: it fades in as it opens and
    /// out once closed. At 0 it is not drawn.
    pub(crate) fn float_shown(&mut self, key: Id, open: bool) -> f32 {
        self.ctx.fade_effect(key.with("shown"), 0, open, 1.0, MotionEffect::Popup)
    }

    /// Runs `f`, which declares a panel. Once closed, while it fades out, nothing in it takes
    /// input or focus or is told to assistive technology, and focus left in it is gone.
    pub(crate) fn inert_unless<R>(&mut self, open: bool, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        self.inert_unless_with(open, f).0
    }

    /// Like [`Self::inert_unless`], also returning whether focus was inside the closed subtree
    /// and was cleared.
    fn inert_unless_with<R>(&mut self, open: bool, f: impl FnOnce(&mut Ui<'a>) -> R) -> (R, bool) {
        let ctx = &mut *self.ctx;
        let before = (ctx.widgets.len(), ctx.focusables.len(), ctx.access.len());
        let focus = if open { ctx.focus } else { ctx.focus.take() };
        let inert = self.inert;
        self.inert |= !open;
        let result = f(self);
        self.inert = inert;
        let mut cleared = false;
        if !open {
            let ctx = &mut *self.ctx;
            let inside = ctx.widgets[before.0..].iter().any(|&(id, _)| Some(id) == focus);
            ctx.widgets.truncate(before.0);
            ctx.focusables.truncate(before.1);
            ctx.access.truncate(before.2);
            ctx.focus = if inside {
                cleared = true;
                None
            } else {
                focus
            };
        }
        (result, cleared)
    }

    /// The look of a dialog's panel before it is restyled, `width` wide at a text scale of 1.
    fn dialog_style(&self, width: f32) -> Style {
        let t = self.ctx.theme;
        self.panel_style(t.spacing * 2.5).w(t.wider(width)).gap(t.spacing * 2.0).shadow(
            40,
            16,
            self.modal_shadow(),
        )
    }

    /// Places a dialog's panel in the middle of the window and no wider than it, fading and
    /// rising in with `shown`.
    fn dialog_panel(&self, mut style: Style, shown: f32) -> (Place, Style, Option<f32>) {
        let (width, height) = self.renderer.logical_size();
        // A floating panel has only the window to fill or to take a share of.
        let of = |size, whole: f32| match size {
            Sizing::Grow(_) => Sizing::Fixed(whole),
            Sizing::Percent(share) => Sizing::Fixed(whole * share),
            size => size,
        };
        (style.width, style.height) = (of(style.width, width), of(style.height, height));
        style.max_width = style.max_width.min((width - 2.0 * DIALOG_MARGIN).max(0.0));
        // Content nearer the edge than the corners are round would cover them.
        let p = style.padding;
        style.clip |= p.top.min(p.right).min(p.bottom).min(p.left) < style.radius.max();
        let style = style.opacity(shown).offset(0, (1.0 - shown) * DIALOG_RISE);
        (Place::Center, style, Some(DIALOG_MARGIN))
    }

    /// Over the scrim a panel needs a deeper shadow than a popover to stand off it.
    fn modal_shadow(&self) -> cpui_render::Color {
        let shadow = self.ctx.theme.shadow;
        shadow.alpha((shadow.a * 2.5).min(1.0))
    }

    /// The panel of a sheet `size` deep along `side` of the window, sliding in from that edge
    /// with `shown`.
    fn sheet_panel(&self, side: Side, size: f32, shown: f32) -> (Place, Style, Option<f32>) {
        let t = self.ctx.theme;
        let (width, height) = self.renderer.logical_size();
        let away = 1.0 - shown;
        let style = self.panel_style(t.spacing * 2.5).gap(t.spacing * 2.0);
        let style = style.shadow(40, 8, self.modal_shadow()).opacity(shown.min(1.0));
        // A card floating a little off the edges, which slides in from beyond its own.
        let gap = SHEET_GAP;
        // Below the window's buttons of an integrated title bar, rather than under them.
        let bar = self.ctx.title_bar_insets;
        let covered = match side {
            Side::Left => bar.left,
            Side::Right => bar.right,
            Side::Top => bar.left + bar.right,
            Side::Bottom => 0.0,
        };
        let clear = if covered > 0.0 { bar.height } else { 0.0 };
        let height = height - clear;
        let style = match side {
            Side::Left | Side::Right => {
                let size = size.min(width - SHEET_MARGIN).max(0.0);
                let x = gap - away * (size + gap);
                let x = if side == Side::Left { x } else { -x };
                style.w(size).h((height - 2.0 * gap).max(0.0)).offset(x, clear + gap)
            }
            Side::Top | Side::Bottom => {
                let size = size.min(height - SHEET_MARGIN).max(0.0);
                let y = gap - away * (size + gap);
                let y = if side == Side::Top { clear + y } else { -y };
                style.w((width - 2.0 * gap).max(0.0)).h(size).offset(gap, y)
            }
        };
        // A column of its own height, not a scrolling one: a spacer in it reaches the bottom.
        (Place::Edge(side), style.overflow_hidden(), None)
    }

    /// Places a scrim and a modal panel at `place`: the title with the description close under
    /// it, then the content from `f`. The scrim fades with `shown`; once closed the panel takes
    /// no input or focus while it goes.
    fn modal<R>(
        &mut self,
        dialog: Id,
        (place, style, margin): (Place, Style, Option<f32>),
        (title, description): (Option<Range<u32>>, Option<Range<u32>>),
        (open, shown): (bool, f32),
        f: impl FnOnce(&mut Ui<'a>) -> R,
    ) -> (R, Id, u32) {
        let t = self.ctx.theme;
        let scrim = Style::default().bg(t.scrim).opacity(shown);
        let (.., scrim) = self.float_layer(Place::Fill, scrim, false, |_| {});
        if open {
            self.ctx.widgets.push((scrim_id(dialog), scrim));
            self.ctx.modal = Some(scrim);
        }
        let outer = std::mem::replace(&mut self.in_modal, true);
        let body = |ui: &mut Ui<'a>| {
            ui.modal_header(title.clone(), description);
            f(ui)
        };
        // With a margin the panel scrolls what does not fit; without, it is a plain column.
        let (result, id, node) = self.inert_unless(open, |ui| match margin {
            Some(margin) => ui.panel_layer(place, style, margin, body),
            None => ui.float_layer(place, style, true, body),
        });
        self.in_modal = outer;
        let access = self.describe(id, node, accesskit::Role::Dialog);
        access.modal = true;
        if let Some(title) = title {
            access.label = title;
        }
        (result, id, node)
    }
}

/// The id of the scrim of the dialog `id`, which takes its Escape and the clicks beside it. It
/// is named after the dialog, so that the next one declared in its place takes neither.
fn scrim_id(id: Id) -> Id {
    id.with("scrim")
}

/// A popover being declared, created by [`Ui::popover`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let more = ui.button("More").response();
/// ui.popover(&more).children(|ui| {
///     ui.menu_item("Duplicate");
///     ui.menu_item("Archive");
/// });
/// # });
/// ```
#[must_use = "a popover is declared by `children`"]
pub struct Popover<'u, 'a> {
    ui: &'u mut Ui<'a>,
    trigger: Response,
    anchor: Option<Id>,
    side: Side,
    align: Align,
    width: Option<Sizing>,
}

impl<'u, 'a> Popover<'u, 'a> {
    /// Positions the panel beside `target`, which defaults to the trigger. The trigger
    /// still toggles the panel and receives focus when Escape closes it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().children(|ui| {
    ///     let add = ui.button("Add file").response();
    ///     let more = ui.button("More").response();
    ///     ui.popover(&more).anchor(&add).children(|ui| {
    ///         ui.text("More options");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn anchor(mut self, target: &Response) -> Self {
        self.anchor = Some(target.id);
        self
    }

    /// The side of the anchor to appear on, below it by default. Without room there, it
    /// appears on the opposite side.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Side;
    /// # cpui::doctest::show(move |ui| {
    /// let info = ui.button("Info").response();
    /// ui.popover(&info).side(Side::Top).children(|ui| {
    ///     ui.text("Shown above the button");
    /// });
    /// # });
    /// ```
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Where along that side: [`Align::Start`] lines it up with the start of the anchor, the
    /// default, [`Align::Center`] centers it on the anchor and [`Align::End`] lines up the ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Align;
    /// # cpui::doctest::show(move |ui| {
    /// let share = ui.button("Share").response();
    /// ui.popover(&share).align(Align::Center).children(|ui| {
    ///     ui.text("Centered under the button");
    /// });
    /// # });
    /// ```
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// The width; a plain length is a fixed width. By default it is as wide as its content, so
    /// set one for content that fills the width, such as a form.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut name = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let rename = ui.button("Rename").response();
    /// ui.popover(&rename).w(260).children(|ui| {
    ///     ui.field("Name").children(|ui| ui.text_input(&mut name).w_fill().changed());
    /// });
    /// # });
    /// ```
    pub fn w(mut self, width: impl Into<Sizing>) -> Self {
        self.width = Some(width.into());
        self
    }

    /// Declares the content with `f` and passes it the clipped scroll viewport.
    ///
    /// Uses the same window coordinates and layout timing as [`Dialog::children_with_viewport`].
    /// The viewport is `None` before it is measured and during fade-out.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let trigger = ui.button("Details").response();
    /// ui.popover(&trigger).children_with_viewport(|ui, viewport| {
    ///     let detail = ui.button("More").response();
    ///     let _in_view = viewport.is_some_and(|view| view.intersect(detail.rect()).h > 0.0);
    /// });
    /// # });
    /// ```
    pub fn children_with_viewport<R>(
        self,
        f: impl FnOnce(&mut Ui<'a>, Option<Rect>) -> R,
    ) -> Option<R> {
        let owner = self.trigger.id.with("popover");
        self.children(with_body_viewport(owner, f))
    }

    /// Declares the content with `f` while open.
    ///
    /// Returns the result of `f`, or `None` when closed. Once closed, it fades out: `f` still
    /// runs for those frames to draw it, but nothing in it takes input.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut sort = 0;
    /// # cpui::doctest::show(move |ui| {
    /// let order = ui.button("Sort").response();
    /// ui.popover(&order).children(|ui| {
    ///     ui.radio(&mut sort, 0, "Name");
    ///     ui.radio(&mut sort, 1, "Date");
    /// });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let (result, ui, panel, node) = self.build(f)?;
        ui.describe(panel, node, accesskit::Role::Group);
        Some(result)
    }

    /// Declares the panel while it shows. Returns what `f` gave while open, with the panel.
    fn build<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<(R, &'u mut Ui<'a>, Id, u32)> {
        let ui = self.ui;
        let (id, clicked) = (self.trigger.id, self.trigger.clicked);
        let (open, _) = ui.popup_toggle(id, clicked);
        let open = open && (clicked || !ui.popup_dismissed(id, self.trigger.last_rect));
        let shown = ui.float_shown(id.with("popover"), open);
        if shown <= 0.0 {
            return None;
        }
        // Room for a short form: more inside and between its parts than a menu has.
        let spacing = ui.ctx.theme.spacing;
        let mut style = ui.panel_style(spacing * 2.0).gap(spacing * 1.5).opacity(shown);
        if let Some(width) = self.width {
            style = style.w(width);
        }
        let outer = (ui.popover.replace(id), std::mem::take(&mut ui.chosen));
        let place = ui.popup_place(&self.trigger, self.anchor, self.side, self.align);
        // Menu items in it can open submenus.
        let panel = ui.peek_id(Kind::Overlay);
        let ((result, panel, node), _) = ui.inert_unless(open, |ui| {
            ui.menu_scope(panel, |ui| ui.menu_body(panel, place, style, f))
        });
        if ui.chosen && open {
            ui.ctx.popups.remove(&id);
        }
        (ui.popover, ui.chosen) = outer;
        open.then_some((result, ui, panel, node))
    }
}

/// A small confirmation beside the button that asks for it, declared with
/// [`Ui::popconfirm`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// # let remove = ui.button("Remove").response();
/// ui.popconfirm(&remove, "Remove this member?").danger();
/// # });
/// ```
pub struct Popconfirm<'u, 'a> {
    ui: &'u mut Ui<'a>,
    trigger: Response,
    title: Range<u32>,
    description: Option<Range<u32>>,
    cancel: Range<u32>,
    confirm: Range<u32>,
    danger: bool,
    side: Side,
    align: Align,
    shown: bool,
}

impl std::fmt::Debug for Popconfirm<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popconfirm").finish_non_exhaustive()
    }
}

impl Popconfirm<'_, '_> {
    /// Muted text under the question.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let remove = ui.button("Remove").response();
    /// ui.popconfirm(&remove, "Remove?").description("They lose access at once.");
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        self.description = Some(self.ui.push_text(text));
        self
    }

    /// The text of the button that leaves without confirming.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let remove = ui.button("Remove").response();
    /// ui.popconfirm(&remove, "Remove?").cancel("Keep");
    /// # });
    /// ```
    pub fn cancel(mut self, text: impl Display) -> Self {
        self.cancel = self.ui.push_text(text);
        self
    }

    /// The text of the button that confirms.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let remove = ui.button("Remove").response();
    /// ui.popconfirm(&remove, "Remove?").confirm("Remove");
    /// # });
    /// ```
    pub fn confirm(mut self, text: impl Display) -> Self {
        self.confirm = self.ui.push_text(text);
        self
    }

    /// For what cannot be taken back: the confirm button takes the danger color, and the
    /// keyboard starts on cancel.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let remove = ui.button("Remove").response();
    /// ui.popconfirm(&remove, "Remove?").danger();
    /// # });
    /// ```
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Which side of the trigger it opens on; below by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # use cpui::Side;
    /// # let remove = ui.button("Remove").response();
    /// ui.popconfirm(&remove, "Remove?").side(Side::Top);
    /// # });
    /// ```
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// How it lines up with the trigger; their starts by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # use cpui::Align;
    /// # let remove = ui.button("Remove").response();
    /// ui.popconfirm(&remove, "Remove?").align(Align::End);
    /// # });
    /// ```
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Declares it, and returns true in the frame the confirm button is pressed.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let remove = ui.button("Remove").response();
    /// if ui.popconfirm(&remove, "Remove this member?").confirmed() {
    ///     // Remove them.
    /// }
    /// # });
    /// ```
    pub fn confirmed(mut self) -> bool {
        self.show()
    }

    fn show(&mut self) -> bool {
        self.shown = true;
        let ui = &mut *self.ui;
        let id = self.trigger.id;
        let (title, description) = (self.title.clone(), self.description.clone());
        let (cancel, accept) = (self.cancel.clone(), self.confirm.clone());
        let danger = self.danger;
        let width = ui.ctx.theme.wider(CONFIRM_WIDTH);
        let popover = ui.popover(&self.trigger).side(self.side).align(self.align).w(width);
        let built = popover.build(|ui| {
            ui.text_from(title.clone()).font_medium().w_fill();
            if let Some(text) = description.clone() {
                ui.text_from(text).text_sm().muted().w_fill();
            }
            ui.answers((cancel, accept), danger, Size::Small)
        });
        let Some(((cancel, confirm), ui, panel, node)) = built else {
            return false;
        };
        let access = ui.describe(panel, node, accesskit::Role::AlertDialog);
        access.label = title;
        if let Some(text) = description {
            access.description = text;
        }
        ui.focus_answer(panel, danger, (&cancel, &confirm));
        if cancel.clicked || confirm.clicked {
            ui.ctx.popups.remove(&id);
            ui.ctx.focus = Some(id);
        }
        confirm.clicked
    }
}

impl Drop for Popconfirm<'_, '_> {
    fn drop(&mut self) {
        if !self.shown && !std::thread::panicking() {
            self.show();
        }
    }
}

/// A temporary subtree that fades out while inert after it closes, created by [`Ui::reveal`].
///
/// # Examples
///
/// ```
/// # let mut open = true;
/// # cpui::doctest::show(move |ui| {
/// let tools = ui.button("Tools").response();
/// if tools.clicked() {
///     open = !open;
/// }
/// ui.reveal("tools", open).children(|ui, shown| {
///     ui.row().opacity(shown).children(|ui| {
///         ui.button("Pin");
///     });
/// });
/// # });
/// ```
#[must_use = "a reveal is declared by `children`"]
pub struct Reveal<'u, 'a> {
    ui: &'u mut Ui<'a>,
    id: Id,
    open: bool,
    restore: Option<Response>,
}

impl<'a> Reveal<'_, 'a> {
    /// Gives focus back to `trigger` when the content closes with focus inside it. Focus
    /// elsewhere stays where it is.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut open = true;
    /// # cpui::doctest::show(move |ui| {
    /// let tools = ui.button("Tools").response();
    /// if tools.clicked() {
    ///     open = !open;
    /// }
    /// ui.reveal("tools", open)
    ///     .restore_focus(&tools)
    ///     .children(|ui, shown| {
    ///         ui.row().opacity(shown).children(|ui| {
    ///             ui.button("Pin");
    ///         });
    ///     });
    /// # });
    /// ```
    pub fn restore_focus(mut self, trigger: &Response) -> Self {
        self.restore = Some(*trigger);
        self
    }

    /// Declares the content with `f` while it shows, giving how far it is shown (0–1) to draw
    /// it. Returns the result of `f` while open, or `None` while closing or hidden.
    ///
    /// While closing, `f` still runs so that the content can be drawn, but nothing in it takes
    /// pointer input, is reached by Tab, or is exposed to assistive technology.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut open = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.reveal("tools", open).children(|ui, shown| {
    ///     ui.column().opacity(shown).children(|ui| {
    ///         ui.button("Pin");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>, f32) -> R) -> Option<R> {
        let Reveal {
            ui,
            id,
            open,
            restore,
        } = self;
        let shown = ui.ctx.fade_effect(id, 0, open, 1.0, MotionEffect::Popup);
        if shown <= 0.0 {
            return None;
        }
        let (result, focus_cleared) = ui.inert_unless_with(open, |ui| f(ui, shown));
        if open {
            return Some(result);
        }
        if focus_cleared && let Some(trigger) = restore {
            ui.focus(&trigger);
        }
        None
    }
}

/// A hover card being declared, created by [`Ui::hover_card`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let link = ui.button("cpui.io").link().response();
/// ui.hover_card(&link).w(280).children(|ui| {
///     ui.text("CPUI").font_bold();
///     ui.text("Native interfaces drawn on the CPU.").text_sm().muted();
/// });
/// # });
/// ```
#[must_use = "a hover card is declared by `children`"]
pub struct HoverCard<'u, 'a> {
    ui: &'u mut Ui<'a>,
    trigger: Response,
    side: Side,
    align: Align,
    width: Option<Sizing>,
}

/// What a hover card keeps between frames.
#[derive(Clone, Copy, Default)]
struct HoverCardState {
    /// When the pointer and keyboard focus left the trigger and the card, while it is open.
    left: Option<Instant>,
    /// Closed by Escape or a press outside: it opens again once the pointer and keyboard focus
    /// have left the trigger.
    dismissed: bool,
    /// Keyboard focus is in the card.
    focused: bool,
}

impl<'a> HoverCard<'_, 'a> {
    /// The side of the trigger to appear on, below it by default. Without room there, it
    /// appears on the opposite side.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Side;
    /// # cpui::doctest::show(move |ui| {
    /// let name = ui.button("@ada").link().response();
    /// ui.hover_card(&name).side(Side::Top).children(|ui| {
    ///     ui.text("Shown above the name");
    /// });
    /// # });
    /// ```
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Where along that side: [`Align::Start`] lines it up with the start of the trigger, the
    /// default, [`Align::Center`] centers it on the trigger and [`Align::End`] lines up the ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Align;
    /// # cpui::doctest::show(move |ui| {
    /// let name = ui.button("@ada").link().response();
    /// ui.hover_card(&name).align(Align::Center).children(|ui| {
    ///     ui.text("Centered under the name");
    /// });
    /// # });
    /// ```
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// The width; a plain length is a fixed width. By default it is as wide as its content, so
    /// set one for text that wraps.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let name = ui.button("@ada").link().response();
    /// ui.hover_card(&name).w(280).children(|ui| {
    ///     ui.text("Wrote the first program, for a machine that was never built.");
    /// });
    /// # });
    /// ```
    pub fn w(mut self, width: impl Into<Sizing>) -> Self {
        self.width = Some(width.into());
        self
    }

    /// Declares the content with `f` and passes it the clipped scroll viewport.
    ///
    /// Uses the same window coordinates and layout timing as [`Dialog::children_with_viewport`].
    /// The viewport is `None` before it is measured and during fade-out.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let trigger = ui.button("Details").response();
    /// ui.hover_card(&trigger).children_with_viewport(|ui, viewport| {
    ///     ui.text("More information");
    ///     let _height = viewport.map(|view| view.h);
    /// });
    /// # });
    /// ```
    pub fn children_with_viewport<R>(
        self,
        f: impl FnOnce(&mut Ui<'a>, Option<Rect>) -> R,
    ) -> Option<R> {
        let owner = self.trigger.id.with("hover card");
        self.children(with_body_viewport(owner, f))
    }

    /// Declares the content with `f` while open.
    ///
    /// Returns the result of `f`, or `None` when closed. Once closed, it fades out: `f` still
    /// runs for those frames to draw it, but nothing in it takes input.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let name = ui.button("@ada").link().response();
    /// ui.hover_card(&name).children(|ui| {
    ///     ui.text("Ada Lovelace").font_bold();
    ///     ui.text("Joined December 1842").text_sm().muted();
    /// });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let ui = self.ui;
        let trigger = self.trigger;
        let id = trigger.id.with("hover card");
        let panel = ui.peek_id(Kind::Overlay);
        let mut state = ui.local(id, HoverCardState::default);
        let mut open = ui.ctx.popups.contains_key(&id);
        if open && ui.dismissed(panel, trigger.last_rect) {
            (open, state.dismissed) = (false, true);
            // Escape from the card returns focus to the trigger.
            if state.focused {
                ui.ctx.focus = Some(trigger.id);
            }
        }
        let ctx = &mut *ui.ctx;
        let now = ctx.now();
        let on_trigger = trigger.hovered;
        let on_card = open && !ctx.input.touch && ctx.pointer_inside(panel);
        let keyboard = ctx.has_focus(trigger.id) && ctx.focus_visible;
        if !on_trigger && !on_card && !keyboard {
            state.dismissed = false;
        }
        open = if open {
            if on_trigger || on_card || keyboard || state.focused {
                state.left = None;
                true
            } else {
                let at = *state.left.get_or_insert(now) + HOVER_CARD_CLOSE;
                if now < at {
                    ctx.wake_at(at);
                }
                now < at
            }
        } else if state.dismissed {
            false
        } else if keyboard {
            true
        } else if on_trigger
            && !ctx.input.down
            && let Some(since) = ctx.hot_since
        {
            let at = since + HOVER_CARD_OPEN;
            if now < at {
                ctx.wake_at(at);
            }
            now >= at
        } else {
            false
        };
        if open {
            ctx.popups.insert(id, ctx.frames);
        } else {
            ctx.popups.remove(&id);
            state = HoverCardState {
                dismissed: state.dismissed,
                ..Default::default()
            };
        }
        let shown = ui.float_shown(id, open);
        if shown <= 0.0 {
            ui.local_mut(id, HoverCardState::default, |kept| *kept = state);
            return None;
        }
        let spacing = ui.ctx.theme.spacing;
        let mut style = ui.panel_style(spacing * 2.0).gap(spacing).opacity(shown);
        if let Some(width) = self.width {
            style = style.w(width);
        }
        let place = ui.popup_place(&trigger, None, self.side, self.align);
        let widgets = ui.ctx.widgets.len();
        let (result, panel, node) =
            ui.inert_unless(open, |ui| ui.panel_layer(place, style, FLOAT_GAP, f));
        if open {
            state.focused = ui.within(panel, widgets, ui.ctx.focus) && ui.ctx.focus_visible;
        }
        ui.local_mut(id, HoverCardState::default, |kept| *kept = state);
        if !open {
            return None;
        }
        ui.describe(panel, node, accesskit::Role::Group);
        Some(result)
    }
}

/// A context menu being declared, created by [`Ui::context_menu`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let row = ui.button("photo.png").ghost().response();
/// ui.context_menu(&row).children(|ui| {
///     ui.menu_item("Open");
/// });
/// # });
/// ```
#[must_use = "a context menu is declared by `children`"]
pub struct ContextMenu<'u, 'a> {
    ui: &'u mut Ui<'a>,
    target: Response,
}

impl<'a> ContextMenu<'_, 'a> {
    /// Declares the items with `f` while open.
    ///
    /// Returns the result of `f`, or `None` when closed. Once closed, it fades out: `f` still
    /// runs for those frames to draw it, but nothing in it takes input.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let file = ui.button("report.txt").ghost().response();
    /// let chosen = ui.context_menu(&file).children(|ui| {
    ///     if ui.menu_item("Open").clicked() {
    ///         return Some("open");
    ///     }
    ///     ui.menu_item("Delete").danger().clicked().then_some("delete")
    /// });
    /// if let Some(Some(action)) = chosen {
    ///     // Perform the action.
    /// }
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let key = self.ui.parent.with(("context menu", self.target.id));
        self.ui.ctx.context_menu_targets.insert(self.target.id);
        self.show(key, f)
    }

    /// A built-in edit menu and an app menu may replace each other on the same target.
    /// Keep the open state, panel and rows in the scope of the menu that received the press.
    pub(super) fn show<R>(self, key: Id, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let ui = self.ui;
        let target = self.target;
        let frame = ui.ctx.frames;
        // Text inside that the click was on opens its own edit menu instead.
        let ctx = &*ui.ctx;
        let text = ctx.text_menu.is_some_and(|m| ctx.secondary == Some(m.target));
        let opening = target.secondary_clicked && !(text && ctx.secondary != Some(target.id));
        // Of targets one inside another, the click is for the smallest, in whatever order their
        // menus are declared.
        let area = match ui.ctx.secondary == Some(target.id) {
            true => 0.0,
            false => target.last_rect.w * target.last_rect.h,
        };
        if opening
            && ui.ctx.menu_claim.is_none_or(|(_, claimed)| area < claimed)
            && let Some(at) = ui.ctx.input.pointer
        {
            if let Some((outer, _)) = ui.ctx.menu_claim.replace((key, area)) {
                ui.ctx.menus.remove(&outer);
                ui.ctx.relayout = true;
            }
            ui.ctx.menus.insert(key, (at, frame));
        }
        // Kept while it fades out, where it was.
        let mut open = false;
        if let Some(entry) = ui.ctx.menus.get_mut(&key) {
            entry.1 = frame;
            open = true;
            let at = entry.0;
            ui.local_mut(key, || at, |kept| *kept = at);
        }
        if open && !opening {
            // A sibling overlay may have disappeared since the last layout.
            let panel = ui.nested(key, |ui| ui.peek_id(Kind::Overlay));
            let outside = Rect::new(0.0, 0.0, 0.0, 0.0);
            if ui.ctx.input.secondary || ui.dismissed(panel, outside) {
                ui.ctx.menus.remove(&key);
                open = false;
            } else if ui.ctx.input.pressed
                && ui.ctx.text_selection.is_some_and(|(id, _)| id == target.id)
            {
                ui.ctx.text_menu_pressed = true;
            }
        }
        let shown = ui.float_shown(key, open);
        if shown <= 0.0 {
            return None;
        }
        if open {
            ui.ctx.claim_keys(KeySet::of(&[Key::Up, Key::Down]));
        }
        let at = ui.local(key, || (0.0, 0.0));
        let place = Place::At(at.0, at.1).at_pointer();
        let style = |s: Style| s.min_w(MENU_MIN_WIDTH).opacity(shown);
        let (result, outcome) = ui.inert_unless(open, |ui| {
            ui.nested(key, |ui| {
                ui.menu_panel(place, style, accesskit::Role::Menu, f)
            })
        });
        if !open {
            return None;
        }
        if outcome.chosen {
            ui.ctx.menus.remove(&key);
            ui.ctx.focus = None;
        }
        Some(result)
    }
}

/// A dropdown menu being declared, created by [`Ui::dropdown_menu`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let more = ui.button("More").response();
/// ui.dropdown_menu(&more).children(|ui| {
///     ui.menu_item("Rename");
/// });
/// # });
/// ```
#[must_use = "a dropdown menu is declared by `children`"]
pub struct DropdownMenu<'u, 'a> {
    ui: &'u mut Ui<'a>,
    trigger: Response,
    anchor: Option<Id>,
    side: Side,
    align: Align,
}

impl<'a> DropdownMenu<'_, 'a> {
    /// Positions the panel beside `target`, which defaults to the trigger. The trigger
    /// still toggles the panel and receives focus when Escape closes it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().children(|ui| {
    ///     let add = ui.button("Add file").response();
    ///     let more = ui.button("More").response();
    ///     ui.dropdown_menu(&more).anchor(&add).children(|ui| {
    ///         ui.menu_item("Add folder");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn anchor(mut self, target: &Response) -> Self {
        self.anchor = Some(target.id);
        self
    }

    /// The side of the anchor to appear on, below it by default. Without room there, it
    /// appears on the opposite side.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Side;
    /// # cpui::doctest::show(move |ui| {
    /// let more = ui.button("More").response();
    /// ui.dropdown_menu(&more).side(Side::Top).children(|ui| {
    ///     ui.menu_item("Rename");
    /// });
    /// # });
    /// ```
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Where along that side: [`Align::Start`] lines it up with the start of the anchor, the
    /// default, [`Align::Center`] centers it on the anchor and [`Align::End`] lines up the ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Align;
    /// # cpui::doctest::show(move |ui| {
    /// let more = ui.button("More").response();
    /// ui.dropdown_menu(&more).align(Align::End).children(|ui| {
    ///     ui.menu_item("Rename");
    /// });
    /// # });
    /// ```
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Declares the items with `f` while open.
    ///
    /// Returns the result of `f`, or `None` when closed. Once closed, it fades out: `f` still
    /// runs for those frames to draw it, but nothing in it takes input.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let more = ui.button("More").response();
    /// let renamed = ui.dropdown_menu(&more).children(|ui| ui.menu_item("Rename").clicked());
    /// if renamed == Some(true) {
    ///     // Rename the file.
    /// }
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let ui = self.ui;
        let id = self.trigger.id;
        let toggle = ui.menu_toggle(&self.trigger, false);
        let mut open = ui.popup_toggle(id, toggle).0;
        if open {
            (ui.ctx).claim_keys(KeySet::of(&[Key::Up, Key::Down]));
            open = toggle || !ui.popup_dismissed(id, self.trigger.last_rect);
        }
        let shown = ui.float_shown(id.with("dropdown menu"), open);
        if shown <= 0.0 {
            return None;
        }
        let place = ui.popup_place(&self.trigger, self.anchor, self.side, self.align);
        let style = |s: Style| s.min_w(MENU_MIN_WIDTH).opacity(shown);
        let (result, outcome) = ui.inert_unless(open, |ui| {
            ui.menu_panel(place, style, accesskit::Role::Menu, f)
        });
        if !open {
            return None;
        }
        if outcome.chosen {
            ui.ctx.popups.remove(&id);
            ui.ctx.focus = Some(id);
        }
        Some(result)
    }
}

/// A dialog being declared, created by [`Ui::dialog`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.dialog("help").title("Keyboard shortcuts").children(|ui| {
///     ui.text("⌘N  New note");
/// });
/// # });
/// ```
#[must_use = "a dialog is declared by `children`"]
pub struct Dialog<'u, 'a> {
    ui: &'u mut Ui<'a>,
    id: Id,
    title: Option<Range<u32>>,
    panel: Style,
}

impl<'a> Dialog<'_, 'a> {
    /// Sets the panel's width in logical pixels.
    ///
    /// By default 512, more with larger text. The panel stays inside the window either way.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.dialog("about").title("About").w(320).children(|ui| {
    ///     ui.text("Version 1.0");
    /// });
    /// # });
    /// ```
    pub fn w(mut self, width: impl crate::style::Length) -> Self {
        self.panel = self.panel.w(width.px());
        self
    }

    /// Restyles the panel with `f`, which takes its default style: any size, padding, gap,
    /// border, corner radius or color of [`Style`].
    ///
    /// The panel stays inside the window, which `w_fill`, `h_fill` and percentages are of. It
    /// grows with its content up to the window's height, or `max_h`, and scrolls beyond; with
    /// `h` set, a spacer in the content reaches the bottom.
    /// Where the padding is less than the corner radius, the content is clipped to the corners.
    ///
    /// # Examples
    ///
    /// A settings window with a sidebar that reaches the edges, and no border:
    ///
    /// ```
    /// use cpui::Color;
    ///
    /// # cpui::doctest::show(move |ui| {
    /// ui.dialog("settings")
    ///     .panel(|s| s.w(800).h(520).p(0).gap(0).border(0, Color::hex(0)))
    ///     .children(|ui| {
    ///         ui.row().w_fill().h_fill().gap(0).children(|ui| {
    ///             ui.column().w(200).h_fill().p(12).bg_muted().children(|ui| {
    ///                 ui.text("General");
    ///             });
    ///             ui.column().fill().p(20).children(|ui| {
    ///                 ui.text("Language");
    ///                 ui.spacer();
    ///                 ui.button("Save").primary();
    ///             });
    ///         });
    ///     });
    /// # });
    /// ```
    pub fn panel(mut self, f: impl FnOnce(Style) -> Style) -> Self {
        self.panel = f(self.panel);
        self
    }

    /// The title, which also names the dialog for assistive technology.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.dialog("export").title("Export").children(|ui| {
    ///     ui.text("Choose a format.");
    /// });
    /// # });
    /// ```
    pub fn title(mut self, title: impl Display) -> Self {
        self.title = Some(self.ui.push_text(title));
        self
    }

    /// Declares the content with `f` and passes it the dialog's scroll viewport.
    ///
    /// The viewport is the scroll area's clip in the same logical coordinates as [`Response::rect`].
    /// The title scrolls inside it, and content can scroll through its padding. The rectangle is
    /// from the latest layout, or `None` before it is measured or during fade-out.
    /// A viewport inside a closing parent panel is also `None`.
    /// This measures clipping by layout, not occlusion by another overlay.
    /// As with [`Self::children`], the result is `None` when the dialog is closed.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.dialog("downloads").title("Downloads").children_with_viewport(|ui, viewport| {
    ///     let row = ui.button("Pause").response();
    ///     let r = row.rect();
    ///     let _fully_visible = viewport.is_some_and(|view| {
    ///         r.w > 0.0 && r.h > 0.0 && view.intersect(r) == r
    ///     });
    /// });
    /// # });
    /// ```
    pub fn children_with_viewport<R>(
        self,
        f: impl FnOnce(&mut Ui<'a>, Option<Rect>) -> R,
    ) -> Option<R> {
        let owner = self.id;
        self.children(with_body_viewport(owner, f))
    }

    /// Declares the content with `f` while open.
    ///
    /// Returns the result of `f`, or `None` when closed. Once closed, the dialog fades out:
    /// `f` still runs for those frames to draw it, but nothing in it takes input.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let saved = ui.dialog("save").title("Save changes?").children(|ui| {
    ///     ui.button("Save").primary().clicked()
    /// });
    /// if saved == Some(true) {
    ///     ui.close_dialog("save");
    /// }
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let ui = self.ui;
        let open = ui.dialog_open(self.id, true);
        let shown = ui.dialog_shown(self.id, open);
        if shown <= 0.0 {
            return None;
        }
        let panel = ui.dialog_panel(self.panel, shown);
        let opening = if open && !ui.inert {
            ui.ctx.dialogs.get_mut(&self.id).and_then(|state| state.opening.take())
        } else {
            None
        };
        let ((result, scrim, target), _, panel) =
            ui.modal(self.id, panel, (self.title, None), (open, shown), |ui| {
                let saved = std::mem::replace(&mut ui.entry_target, opening.map(|_| None));
                let scrim = ui.ctx.modal;
                let result = f(ui);
                let target = std::mem::replace(&mut ui.entry_target, saved).flatten();
                (result, scrim, target)
            });
        if let (Some(keyboard), Some(scrim), Some(target)) = (opening, scrim, target)
            && ui.ctx.modal == Some(scrim)
            && ui.ctx.dialogs.get(&self.id).is_some_and(|state| state.opening.is_none())
        {
            ui.ctx.entry_focus = Some(DialogFocus {
                dialog: self.id,
                target,
                scrim,
                panel,
                keyboard,
            });
        }
        open.then_some(result)
    }
}

/// A sheet being declared, created by [`Ui::sheet`].
///
/// # Examples
///
/// ```
/// # use cpui::Side;
/// # cpui::doctest::show(move |ui| {
/// ui.sheet("filters").title("Filters").side(Side::Left).children(|ui| {
///     ui.text("Nothing to filter yet.");
/// });
/// # });
/// ```
#[must_use = "a sheet is declared by `children`"]
pub struct Sheet<'u, 'a> {
    ui: &'u mut Ui<'a>,
    id: Id,
    title: Option<Range<u32>>,
    description: Option<Range<u32>>,
    side: Side,
    size: Option<f32>,
}

impl<'a> Sheet<'_, 'a> {
    /// The title, which also names the sheet for assistive technology.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.sheet("details").title("Details").children(|ui| {
    ///     ui.text("Created today.");
    /// });
    /// # });
    /// ```
    pub fn title(mut self, title: impl Display) -> Self {
        self.title = Some(self.ui.push_text(title));
        self
    }

    /// The text below the title.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.sheet("profile")
    ///     .title("Edit profile")
    ///     .description("Changes are saved when you press Save.")
    ///     .children(|ui| {
    ///         ui.button("Save").primary();
    ///     });
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        self.description = Some(self.ui.push_text(text));
        self
    }

    /// The edge of the window the sheet is on and slides in from, the right one by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Side;
    /// # cpui::doctest::show(move |ui| {
    /// ui.sheet("player").side(Side::Bottom).children(|ui| {
    ///     ui.text("Now playing");
    /// });
    /// # });
    /// ```
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// How far the sheet reaches into the window: its width on the left or right, by default
    /// 384, and its height at the top or bottom, by default 320. Part of the window always
    /// stays uncovered.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.sheet("log").size(520).children(|ui| {
    ///     ui.text("Nothing logged.");
    /// });
    /// # });
    /// ```
    pub fn size(mut self, size: impl crate::style::Length) -> Self {
        self.size = Some(size.px());
        self
    }

    /// Declares the content with `f` while open.
    ///
    /// Returns the result of `f`, or `None` when closed. Once closed, the sheet slides out:
    /// `f` still runs for those frames to draw it, but nothing in it takes input.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let done = ui.sheet("settings").title("Settings").children(|ui| {
    ///     ui.button("Done").primary().clicked()
    /// });
    /// if done == Some(true) {
    ///     ui.close_dialog("settings");
    /// }
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let ui = self.ui;
        let open = ui.dialog_open(self.id, true);
        let shown = ui.dialog_shown(self.id, open);
        if shown <= 0.0 {
            return None;
        }
        let size = self.size.unwrap_or(ui.ctx.theme.wider(match self.side {
            Side::Left | Side::Right => SHEET_SIZE.0,
            Side::Top | Side::Bottom => SHEET_SIZE.1,
        }));
        let panel = ui.sheet_panel(self.side, size, shown);
        let header = (self.title, self.description);
        let result = ui.modal(self.id, panel, header, (open, shown), f).0;
        open.then_some(result)
    }
}

/// A drawer being declared, created by [`Ui::drawer`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.drawer("share").title("Share").description("Anyone with the link can view.").children(|ui| {
///     if ui.button("Copy link").w_fill().clicked() {
///         ui.close_dialog("share");
///     }
/// });
/// # });
/// ```
#[must_use = "a drawer is declared by `children`"]
pub struct Drawer<'u, 'a> {
    ui: &'u mut Ui<'a>,
    id: Id,
    title: Option<Range<u32>>,
    description: Option<Range<u32>>,
    width: f32,
}

/// Kept while a drawer is dragged, and while it goes back or away after.
#[derive(Clone, Copy, Default)]
struct Drag {
    /// Where the pointer took hold, less how far the drawer was already down.
    from: Option<f32>,
    /// How far down the drawer is from its place.
    down: f32,
    /// Height of the drawer when last laid out: on its way out nothing in it is measured.
    height: f32,
}

impl<'a> Drawer<'_, 'a> {
    /// The title, which also names the drawer for screen readers.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.drawer("filters").title("Filters").children(|ui| {
    ///     ui.text("No filters yet");
    /// });
    /// # });
    /// ```
    pub fn title(mut self, title: impl Display) -> Self {
        self.title = Some(self.ui.push_text(title));
        self
    }

    /// A line under the title, in muted text.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let drawer = ui.drawer("goal").title("Move goal");
    /// drawer.description("Set your daily activity goal.").children(|ui| {
    ///     ui.text("350 kcal");
    /// });
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        self.description = Some(self.ui.push_text(text));
        self
    }

    /// The width of the content, 480 by default; the drawer itself is as wide as the window,
    /// and the content is in the middle of it. A window narrower than this is filled.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.drawer("notes").title("Notes").w(640).children(|ui| {
    ///     ui.text("Nothing written yet");
    /// });
    /// # });
    /// ```
    pub fn w(mut self, width: impl crate::style::Length) -> Self {
        self.width = width.px();
        self
    }

    /// Declares the content with `f` while open: a column under the title.
    ///
    /// Returns the result of `f`, or `None` when closed.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let done = ui.drawer("rate").title("How was it?").children(|ui| {
    ///     ui.button("Send").primary().w_fill().clicked()
    /// });
    /// if done == Some(true) {
    ///     ui.close_dialog("rate");
    /// }
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let ui = self.ui;
        let t = ui.ctx.theme;
        let mut open = ui.dialog_open(self.id, true);
        let (body, grip) = (self.id.with("body"), self.id.with("grip"));
        let pad = t.spacing * 2.5;
        // The panel reaches a corner's depth below the window, so that only its top is round.
        let under = t.radius_lg * 2.0;

        // Dragged by the grip: it follows the pointer down, and when let go it closes if it
        // is far enough down, or else goes back up.
        let held = ui.respond(grip);
        let mut drag = ui.local((self.id, "drag"), Drag::default);
        if let Some(content) = ui.ctx.full_rect_of(body).filter(|r| r.h > 0.0) {
            drag.height = content.h + DRAWER_GRIP + pad;
        }
        let height = drag.height;
        let input = &ui.ctx.input;
        if held.pressed && open {
            // Keep the last position if the cursor leaves while the grip is held.
            if let Some((_, y)) = input.pointer {
                let from = *drag.from.get_or_insert(y - drag.down);
                drag.down = (y - from).max(0.0);
            }
            ui.ctx.hold_length(self.id, 1, drag.down);
        } else {
            let released = drag.from.take().is_some() && input.released && !input.cancel;
            if open && released && drag.down > DRAWER_DISMISS.min(height / 3.0) {
                ui.dismiss_dialog(self.id);
                open = false;
            } else if open && drag.down > 0.0 {
                drag.down =
                    ui.ctx.animate_length_effect(self.id, 1, 0.0, REVEAL, MotionEffect::Popup);
            }
        }
        let shown = ui.dialog_shown(self.id, open);
        let kept = if shown > 0.0 { drag } else { Drag::default() };
        ui.local_mut((self.id, "drag"), Drag::default, |slot| *slot = kept);
        if shown <= 0.0 {
            return None;
        }

        // It slides in from below the window, and out the same way from where it was let go.
        let (window, depth) = ui.renderer.logical_size();
        // Before it has been measured it waits wholly below the window.
        let away = match height > 0.0 {
            true => (1.0 - shown) * (height - drag.down).max(0.0) + drag.down,
            false => depth,
        };
        let style = Style::column()
            .w(window)
            .items_center()
            .pb(pad + under)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg * 1.5)
            .shadow(24, -4, t.shadow)
            .offset(0, under + away);
        let width = self.width.min(window - 2.0 * pad).max(0.0);
        let (title, description) = (self.title, self.description);
        // The scrim clears as the drawer is dragged away.
        let dim = shown * (1.0 - (drag.down / height.max(1.0)).min(1.0));
        let panel = (Place::Edge(Side::Bottom), style, None);
        let (result, ..) = ui.modal(self.id, panel, (None, None), (open, dim), |ui| {
            let strip = Style::row().w_fill().h(DRAWER_GRIP).center();
            let node = ui.open(strip, crate::element::Content::Box);
            ui.ctx.widgets.push((grip, node));
            ui.ctx.grabbers.push(grip);
            if held.hovered || held.pressed {
                ui.ctx.cursor = crate::CursorIcon::ResizeVertical;
            }
            let handle = Style::default()
                .size(DRAWER_HANDLE.0, DRAWER_HANDLE.1)
                .rounded(DRAWER_HANDLE.1 / 2.0)
                .bg(t.border_strong);
            ui.leaf(handle, (0.0, 0.0), crate::element::Content::Box);
            ui.ctx.tree.close();
            let column = Style::column().w(width).gap(t.spacing * 2.0);
            let node = ui.open(column, crate::element::Content::Box);
            ui.ctx.widgets.push((body, node));
            ui.modal_header(title.clone(), description);
            let result = f(ui);
            ui.ctx.tree.close();
            result
        });
        // The dialog is the last thing described: name it by the title.
        if let (Some(title), Some(access)) = (title, ui.ctx.access.last_mut()) {
            access.label = title;
        }
        open.then_some(result)
    }
}

/// An alert dialog from [`Ui::alert_dialog`], shown even without
/// [`confirmed`](AlertDialog::confirmed).
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.alert_dialog("quit", "Quit without saving?")
///     .description("Your changes will be lost.")
///     .cancel("Keep editing")
///     .confirm("Quit");
/// # });
/// ```
pub struct AlertDialog<'u, 'a> {
    ui: &'u mut Ui<'a>,
    id: Id,
    title: Range<u32>,
    description: Option<Range<u32>>,
    cancel: Range<u32>,
    confirm: Range<u32>,
    danger: bool,
    shown: bool,
    panel: Style,
}

impl AlertDialog<'_, '_> {
    /// Sets the panel's width in logical pixels.
    ///
    /// By default 420, more with larger text. The panel stays inside the window either way.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.alert_dialog("clear", "Clear the list?").w(320).confirmed();
    /// # });
    /// ```
    pub fn w(mut self, width: impl crate::style::Length) -> Self {
        self.panel = self.panel.w(width.px());
        self
    }

    /// Restyles the panel with `f`, which takes its default style, as
    /// [`Dialog::panel`] does.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Color;
    ///
    /// # cpui::doctest::show(move |ui| {
    /// ui.alert_dialog("quit", "Quit the app?")
    ///     .panel(|s| s.border(0, Color::hex(0)).rounded(14))
    ///     .confirmed();
    /// # });
    /// ```
    pub fn panel(mut self, f: impl FnOnce(Style) -> Style) -> Self {
        self.panel = f(self.panel);
        self
    }

    /// The text below the title.
    ///
    /// # Examples
    ///
    /// ```
    /// # let count = 3;
    /// # cpui::doctest::show(move |ui| {
    /// ui.alert_dialog("rename", "Rename the files?")
    ///     .description(format_args!("{count} files will be renamed."));
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        self.description = Some(self.ui.push_text(text));
        self
    }

    /// The cancel button's text; by default [`Locale::cancel`](crate::Locale::cancel) ("Cancel").
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.alert_dialog("discard", "Discard the draft?").cancel("Keep");
    /// # });
    /// ```
    pub fn cancel(mut self, text: impl Display) -> Self {
        self.cancel = self.ui.push_text(text);
        self
    }

    /// The confirm button's text; by default [`Locale::ok`](crate::Locale::ok) ("OK").
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.alert_dialog("send", "Send the message?").confirm("Send");
    /// # });
    /// ```
    pub fn confirm(mut self, text: impl Display) -> Self {
        self.confirm = self.ui.push_text(text);
        self
    }

    /// Marks the action as irreversible: danger color, and initial focus on the cancel button.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.alert_dialog("erase", "Erase the disk?").confirm("Erase").danger();
    /// # });
    /// ```
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Shows the dialog while open and returns whether it was confirmed this frame.
    ///
    /// Confirming also closes it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.alert_dialog("reset", "Reset all settings?").confirm("Reset").confirmed() {
    ///     // Reset.
    /// }
    /// # });
    /// ```
    pub fn confirmed(mut self) -> bool {
        self.show()
    }

    fn show(&mut self) -> bool {
        self.shown = true;
        let ui = &mut *self.ui;
        let id = self.id;
        let open = ui.dialog_open(id, false);
        let shown = ui.dialog_shown(id, open);
        if shown <= 0.0 {
            return false;
        }
        let (description, cancel, accept) = (
            self.description.clone(),
            self.cancel.clone(),
            self.confirm.clone(),
        );
        let danger = self.danger;
        let header = (Some(self.title.clone()), description);
        let frame = ui.dialog_panel(self.panel, shown);
        let (answer, panel, _) = ui.modal(id, frame, header, (open, shown), |ui| {
            ui.answers((cancel, accept), danger, Size::Medium)
        });
        let (cancel, confirm) = answer;
        if !open {
            return false;
        }
        ui.focus_answer(panel, danger, (&cancel, &confirm));
        if cancel.clicked {
            ui.dismiss_dialog(id);
        } else if confirm.clicked {
            ui.end_dialog(id);
        }
        confirm.clicked
    }
}

impl Drop for AlertDialog<'_, '_> {
    fn drop(&mut self) {
        if !self.shown && !std::thread::panicking() {
            self.show();
        }
    }
}
