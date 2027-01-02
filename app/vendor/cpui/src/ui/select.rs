//! Select: a button that lists its options under it to choose one.

use std::fmt::{self, Display, Write as _};
use std::hash::Hasher;
use std::ops::Range;

use super::menu::MenuRow;
use super::{Element, Kind, Response, Size, Ui, Widget};
use crate::element::Content;
use crate::id::{FxHasher, Id};
use crate::input::{Key, KeySet};
use crate::layout::Place;
use crate::style::{ITEM_PADDING, Sizing, Style};

/// Size of the arrow at the end of the field.
const CHEVRON: (f32, f32) = (10.0, 6.0);

/// A select, declared with [`Ui::select`].
///
/// # Examples
///
/// ```
/// # let mut size = 2;
/// # cpui::doctest::show(move |ui| {
/// let sizes = [(1, "Small"), (2, "Medium"), (3, "Large")];
/// ui.select(&mut size, &sizes).w(160);
/// # });
/// ```
#[derive(Debug)]
pub struct Select<'v, V, T> {
    value: &'v mut V,
    field: ChoiceField<'v, V, T>,
}

/// Settings shared by the select button and the editable combobox.
#[derive(Debug)]
pub(super) struct ChoiceField<'v, V, T> {
    pub(super) options: &'v [(V, T)],
    pub(super) width: Option<Sizing>,
    pub(super) size: Size,
    pub(super) off: (u32, u32),
    /// None while a closed field defers matching group titles.
    pub(super) groups: Option<Range<usize>>,
    pub(super) placeholder: Range<u32>,
    pub(super) clear: Option<fn() -> V>,
}

pub(super) const FIELD_GAP: f32 = 8.0;

impl<'v, V, T: Display> ChoiceField<'v, V, T> {
    pub(super) fn new(options: &'v [(V, T)]) -> Self {
        Self {
            options,
            width: None,
            size: Size::Medium,
            off: (0, 0),
            groups: Some(0..0),
            placeholder: 0..0,
            clear: None,
        }
    }

    /// Width, side padding and font size. Reserve the clear button's space even when hidden.
    pub(super) fn layout(&self, ui: &mut Ui<'_>, id: Id, editable: bool) -> (Sizing, f32, f32) {
        let t = &ui.ctx.theme;
        let (px, font) = (self.size.padding(t) * 12.0 / 14.0, self.size.font(t));
        let width = self.width.unwrap_or_else(|| {
            let labels = self.options.iter().map(|(_, label)| label);
            let text = widest(ui, id, labels, font).max(ui.measure(self.placeholder.clone(), font));
            let cross = self.clear.map_or(0.0, |_| super::icon::default_size(font) + FIELD_GAP);
            // The input has a caret where the button has a gap beside its spacer.
            let extra = if editable { 2.0 } else { FIELD_GAP };
            Sizing::Fixed(text + cross + 2.0 * px + FIELD_GAP + CHEVRON.0 + 2.0 + extra)
        });
        (width, px, font)
    }
}

impl<'a> Ui<'a> {
    /// A select showing the option whose value equals `value`.
    ///
    /// Options are value and text pairs; pressing the select lists them to choose from, and
    /// letting go on one, with the button held down since the press, chooses it, while a click
    /// leaves the list open. While focused, up and down change the choice. The default width fits
    /// the longest option.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Appearance;
    /// # let mut appearance = Appearance::System;
    /// # cpui::doctest::show(move |ui| {
    /// let options = [
    ///     (Appearance::System, "System"),
    ///     (Appearance::Light, "Light"),
    ///     (Appearance::Dark, "Dark"),
    /// ];
    /// if ui.select(&mut appearance, &options).changed() {
    ///     ui.set_appearance(appearance);
    /// }
    /// # });
    /// ```
    pub fn select<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        value: &'u mut V,
        options: &'u [(V, T)],
    ) -> Element<'u, 'a, Select<'u, V, T>> {
        let select = Select {
            value,
            field: ChoiceField::new(options),
        };
        Element::new(self, select)
    }
}

impl<V: PartialEq + Clone, T: Display> Element<'_, '_, Select<'_, V, T>> {
    /// Muted text shown while the value matches none of the options.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let mut country = None;
    /// let countries = [(Some("fr"), "France"), (Some("jp"), "Japan")];
    /// ui.select(&mut country, &countries)
    ///     .placeholder("Choose a country");
    /// # });
    /// ```
    pub fn placeholder(mut self, text: impl Display) -> Self {
        let range = self.ui.push_text(text);
        self.spec().field.placeholder = range;
        self
    }

    /// Disables the options of these values: they are dimmed, cannot be chosen, and the arrow
    /// keys pass over them. The app may still choose one of them.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut format = "png";
    /// # cpui::doctest::show(move |ui| {
    /// let formats = [("png", "PNG"), ("webp", "WebP")];
    /// ui.select(&mut format, &formats).disabled_options(&["webp"]);
    /// # });
    /// ```
    pub fn disabled_options(mut self, values: &[V]) -> Self {
        let options = self.spec().field.options;
        self.spec().field.off = self.ui.note_off(options, values);
        self
    }

    /// Shows headings in the list: each group starts at the option of its value, under its
    /// title, and runs to the next one. Give groups in option order for a single scan.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut food = "apple";
    /// # cpui::doctest::show(move |ui| {
    /// let foods = [("apple", "Apple"), ("pear", "Pear"), ("leek", "Leek")];
    /// let groups = [("apple", "Fruit"), ("leek", "Vegetables")];
    /// ui.select(&mut food, &foods).groups(&groups);
    /// # });
    /// ```
    pub fn groups(mut self, groups: &[(V, impl Display)]) -> Self {
        let options = self.spec().field.options;
        self.spec().field.groups = self.ui.note_groups(options, groups);
        self
    }

    /// Shows a button that sets the value back to `V::default()`, such as `None`, while another
    /// option is chosen. Delete and Backspace do the same while the list is closed.
    /// Clearing is unavailable if the default is a disabled option.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut owner = Some(1);
    /// # cpui::doctest::show(move |ui| {
    /// ui.select(&mut owner, &[(Some(1), "Ada"), (Some(2), "Grace")])
    ///     .placeholder("No one")
    ///     .clearable();
    /// # });
    /// ```
    pub fn clearable(self) -> Self
    where
        V: Default,
    {
        self.with(|w| w.field.clear = Some(V::default))
    }

    /// The width; a plain length is a fixed width.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut unit = "cm";
    /// # cpui::doctest::show(move |ui| {
    /// ui.select(&mut unit, &[("cm", "Centimeters"), ("in", "Inches")]).w(200);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|w| w.field.width = Some(width))
    }

    /// The theme's small control height and note font size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut unit = "cm";
    /// # cpui::doctest::show(move |ui| {
    /// ui.select(&mut unit, &[("cm", "cm"), ("in", "in")]).small();
    /// # });
    /// ```
    pub fn small(self) -> Self {
        self.with(|w| w.field.size = Size::Small)
    }

    /// The theme's large control height.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut unit = "cm";
    /// # cpui::doctest::show(move |ui| {
    /// ui.select(&mut unit, &[("cm", "Centimeters"), ("in", "Inches")]).large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        self.with(|w| w.field.size = Size::Large)
    }

    /// Takes the remaining width.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut unit = "cm";
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(240).children(|ui| {
    ///     ui.select(&mut unit, &[("cm", "Centimeters"), ("in", "Inches")]).w_fill();
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }
}

impl<V: PartialEq + Clone, T: Display> Widget for Select<'_, V, T> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let Select { value, field } = self;
        let (options, off, clear) = (field.options, field.off, field.clear);
        let arrows = KeySet::of(&[Key::Up, Key::Down]);
        let mut keys = KeySet::ACTIVATE.union(arrows);
        if clear.is_some() {
            keys = keys.union(KeySet::of(&[Key::Delete, Key::Backspace]));
        }
        let mut button = ui.popup_button(keys, true);
        let t = ui.ctx.theme;
        let mut current = options.iter().position(|(v, _)| v == value);
        // Closed, the arrows step through the options.
        if button.focused && !button.open && !options.is_empty() {
            let changed;
            let keys = (Key::Up, Key::Down);
            (current, changed) = ui.arrow_choice(keys, None, current, options.len(), off);
            button.response.changed |= changed;
            if let Some(i) = current
                && changed
            {
                *value = options[i].0.clone();
            }
        }

        let (width, px, font) = field.layout(ui, button.id, false);
        let ChoiceField {
            size,
            placeholder,
            groups,
            ..
        } = field;
        // Nothing to clear while the placeholder or the default shows.
        let clearable = current.and_then(|_| ui.clear_value(clear, options, off, value));
        let clear_id = button.response.id.with("clear");
        let mut cleared = false;
        let (node, shown) =
            ui.popup_button_box(&button, (width, size.height(&t), px, FIELD_GAP), |ui| {
                let shown = match current {
                    Some(i) => {
                        let text =
                            ui.widget_text(&options[i].1).text_px(font).text_color(t.foreground);
                        text.truncate().node()
                    }
                    None => {
                        let text = ui.text_from(placeholder.clone()).text_px(font);
                        text.text_color(t.muted_foreground).truncate().node()
                    }
                };
                ui.spacer();
                cleared = field_end(ui, clear_id, font, clearable.is_some());
                shown
            });
        // A placeholder is not the value.
        let shown = match current {
            Some(_) => ui.text_of(shown),
            None => 0..0,
        };

        if button.open {
            ui.ctx.claim_keys(arrows);
        }
        if !button.open && !cleared {
            let pressed = |key| ui.key_pressed_on(&button.response, key);
            cleared = pressed(Key::Delete) || pressed(Key::Backspace);
        }
        if let Some(default) = clearable.filter(|_| cleared) {
            *value = default;
            button.response.changed = true;
            if button.open {
                ui.popup_close(&button);
                button.open = false;
            }
            ui.ctx.relayout = true;
        }

        // The arrows move focus into the list, so Escape brings it back.
        ui.popup_dismiss(&mut button, true);
        let list = button.response.id.with("options");
        let open = button.open;
        let shown_by = ui.float_shown(list, open);
        if let Some(mut groups) = ui.shown_groups(shown_by, groups) {
            let anchor = button.response.last_rect;
            let width = ui.ctx.local_rect_of(button.id).map_or(anchor.w, |r| r.w);
            let mut chosen = None;
            let place = Place::Below(anchor).following(button.response.id);
            let style = |s: Style| s.w(width).opacity(shown_by);
            // The first layout can follow the press, as when the fade starts at zero.
            let opening = button.opened || ui.ctx.full_rect_of(list).is_none();
            // Before the arrows enter, keep the neighbours of the current option: it may be
            // disabled, with the next enabled one well outside the rows near view.
            let near = if opening {
                current
            } else {
                ui.local((list, "focused"), || None::<usize>).or(current)
            };
            let mut focused = None;
            // An option is a row tall, or its text's line if taller.
            let height = t.row_height.max(ui.glyph_height(t.font_size));
            ui.inert_unless(open, |ui| {
                ui.menu_panel(place, style, accesskit::Role::ListBox, |ui| {
                    let mut rows = ui.begin_culled(list, height);
                    let on = |&i: &usize| !ui.is_off(off, i);
                    let len = options.len();
                    // The first and last for wrapping, and the ones beside the starting row.
                    let kept = [
                        (0..len).find(on),
                        (0..len).rfind(on),
                        near,
                        near.and_then(|f| (0..f).rfind(on)),
                        near.and_then(|f| (f + 1..len).find(on)),
                    ];
                    for (i, (_, label)) in options.iter().enumerate() {
                        let title = ui.next_heading(&mut groups, i);
                        let headed = title.is_some();
                        if let Some(title) = title
                            && ui.culled_row(&mut rows, false)
                        {
                            ui.heading_row(title, height);
                        }
                        let needed = kept.contains(&Some(i)) || Some(i) == current;
                        if !ui.culled_row(&mut rows, needed) {
                            continue;
                        }
                        let text = ui.push_text(label);
                        let row = MenuRow {
                            text,
                            checked: Some(Some(i) == current),
                            ..MenuRow::default()
                        };
                        let outer = ui.disabled;
                        ui.disabled |= ui.is_off(off, i);
                        let row = ui.key(i, |ui| ui.menu_row(row));
                        ui.disabled = outer;
                        ui.set_position(i);
                        if open && let Some(option) = ui.ctx.access.last() {
                            if headed {
                                ui.ctx.titled.push((option.node, height));
                            }
                            if Some(i) == current {
                                ui.ctx.menu_entry = Some(option.node);
                                if opening {
                                    ui.ctx.reveal = Some(row.id);
                                }
                            }
                        }
                        if row.clicked {
                            chosen = Some(i);
                        }
                        if row.focused {
                            focused = Some(i);
                        }
                    }
                    ui.end_culled(rows);
                })
            });
            if open {
                ui.set_size(options.len());
                ui.local_mut((list, "focused"), || None, |kept| *kept = focused);
            }
            if let Some(i) = chosen.filter(|_| open) {
                button.response.changed = Some(i) != current;
                *value = options[i].0.clone();
                ui.popup_close(&button);
            }
        }
        let placeholder = Some(placeholder).filter(|text| !text.is_empty());
        ui.popup_describe(&button, node, shown, placeholder);
        button.response
    }
}

/// The width of the widest of `labels` at `font`, kept under `id` until a label or the fonts
/// change: measuring many labels every frame would shape them again once they outnumber the
/// line cache.
pub(super) fn widest<'l, T: Display + 'l>(
    ui: &mut Ui<'_>,
    id: Id,
    labels: impl Iterator<Item = &'l T> + Clone,
    font: f32,
) -> f32 {
    struct Hashing<'h>(&'h mut FxHasher);
    impl fmt::Write for Hashing<'_> {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.0.write(s.as_bytes());
            Ok(())
        }
    }
    let mut hash = FxHasher::default();
    hash.write_u32(font.to_bits());
    for label in labels.clone() {
        let _ = write!(Hashing(&mut hash), "{label}");
        hash.write_u8(0xff);
    }
    hash.write_u64(ui.renderer.font_system().revision());
    let key = hash.finish();
    match ui.local((id, "widest"), || None::<(u64, f32)>) {
        Some((kept, width)) if kept == key => width,
        _ => {
            let width = labels.fold(0.0f32, |w, label| {
                let range = ui.push_text(label);
                w.max(ui.measure(range, font))
            });
            ui.local_mut((id, "widest"), || None, |kept| *kept = Some((key, width)));
            width
        }
    }
}

/// The clear button and arrow of a choice field. Only the clear button takes its own clicks.
pub(super) fn field_end(ui: &mut Ui<'_>, clear: Id, font: f32, clearable: bool) -> bool {
    let cleared = clearable && ui.clear_button(clear, super::icon::default_size(font), 0..0);
    let (w, h) = CHEVRON;
    ui.canvas(w, h).paint(|p| {
        let c = p.theme().muted_foreground;
        p.line((1.0, 1.0), (w / 2.0, h - 1.0), 1.5, c);
        p.line((w / 2.0, h - 1.0), (w - 1.0, 1.0), 1.5, c);
    });
    ui.part_of_parent();
    cleared
}

/// Groups of a select's or combobox's options, as a range of the headings kept for the frame.
impl Ui<'_> {
    pub(super) fn note_groups<V: PartialEq, T>(
        &mut self,
        options: &[(V, T)],
        groups: &[(V, impl Display)],
    ) -> Option<Range<usize>> {
        if groups.is_empty() {
            return Some(0..0);
        }
        // Only an open list or one still fading out needs headings. The builder runs
        // before the field handles input, so an opening list asks again next pass.
        let id = self.peek_id(Kind::Select);
        if !self.ctx.popups.contains_key(&id) && self.ctx.full_rect_of(id.with("options")).is_none()
        {
            return None;
        }
        let start = self.ctx.headings.len();
        let mut from = 0;
        for (first, title) in groups {
            let begins = |(value, _): &(V, T)| first == value;
            if let Some(at) = options[from..].iter().position(begins) {
                let index = from + at;
                let title = self.push_text(title);
                self.ctx.headings.push((index as u32, title));
                from = index + 1;
            } else if let Some(index) = options[..from].iter().position(begins) {
                // An out-of-order group. Keep the first title for a repeated value.
                let headings = &self.ctx.headings[start..];
                if let Err(at) = headings.binary_search_by_key(&(index as u32), |h| h.0) {
                    let title = self.push_text(title);
                    self.ctx.headings.insert(start + at, (index as u32, title));
                }
            }
        }
        Some(start..self.ctx.headings.len())
    }

    /// Waits for the headings before laying out a list that just opened.
    pub(super) fn shown_groups(
        &mut self,
        shown: f32,
        groups: Option<Range<usize>>,
    ) -> Option<Range<usize>> {
        if shown <= 0.0 {
            return None;
        }
        self.ctx.settle |= groups.is_none();
        groups
    }

    /// Takes the title above option `index` as the list visits its options in order.
    pub(super) fn next_heading(
        &self,
        groups: &mut Range<usize>,
        index: usize,
    ) -> Option<Range<u32>> {
        let (at, title) = self.ctx.headings[groups.clone()].first()?;
        if *at as usize != index {
            return None;
        }
        groups.next();
        Some(title.clone())
    }

    /// A group's title, in a row as tall as an option.
    pub(super) fn heading_row(&mut self, title: Range<u32>, height: f32) {
        let style = Style::row().w_fill().h(height).px(ITEM_PADDING).items_center();
        self.open(style, Content::Box);
        self.text_from(title).text_sm().muted().font_medium().truncate();
        self.ctx.tree.close();
    }
}
