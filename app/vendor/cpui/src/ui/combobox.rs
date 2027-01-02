//! Combobox: a select whose field is a text input that filters the options.

use std::fmt::Display;
use std::ops::Range;

use super::collapsible::REVEAL;
use super::indicator;
use super::menu::check_mark;
use super::scroll::ScrollSetup;
use super::select::{ChoiceField, FIELD_GAP, field_end};
use super::{Element, Kind, Pattern, Response, Size, Ui, Widget};
use crate::element::Content;
use crate::id::Id;
use crate::input::{Key, KeySet};
use crate::layout::{FLOAT_GAP, Place, float_bounds, float_room};
use crate::motion::MotionEffect;
use crate::style::{Sizing, Style};
use cpui_render::Rect;

/// Maximum list height in logical pixels at a text scale of 1; more scrolls.
const LIST_MAX: f32 = 240.0;
/// Padding around the list, in logical pixels.
const PAD: f32 = 4.0;
/// Space between chosen options, and around them in the field, in logical pixels.
const CHIP_GAP: f32 = 4.0;
/// The least width the text takes beside the chosen options before it wraps under them.
const INPUT_MIN: f32 = 48.0;
/// Width of a field of several options, unless set.
const MULTI_WIDTH: f32 = 240.0;

/// A combobox, declared with [`Ui::combobox`] or [`Ui::multi_combobox`] and set up through
/// [`Element`].
///
/// # Examples
///
/// ```
/// # let mut city = "";
/// # cpui::doctest::show(move |ui| {
/// let cities = [("ber", "Berlin"), ("lis", "Lisbon"), ("osl", "Oslo")];
/// ui.combobox(&mut city, &cities).placeholder("Select a city").w(200);
/// # });
/// ```
#[derive(Debug)]
pub struct Combobox<'v, V, T> {
    value: Chosen<'v, V>,
    field: ChoiceField<'v, V, T>,
    created: Option<&'v mut Option<String>>,
    /// The value as the text it is, where any text may be typed.
    free: Option<fn(&mut V) -> &mut String>,
}

/// What the application keeps: one value, or several in the order they were chosen.
#[derive(Debug)]
enum Chosen<'v, V> {
    One(&'v mut V),
    Many(&'v mut Vec<V>),
}

#[derive(Debug, Default)]
struct State {
    /// The text in the field: what the user typed, or the chosen option until they type.
    query: String,
    /// The user typed since the list opened, and the text filters the options.
    typed: bool,
    /// Highlighted index among the matches.
    active: usize,
    /// Interactive rows in the last layout: widget, filtered position and original target.
    built: Vec<(Id, usize, Row)>,
    /// The highlight still needs scrolling into view.
    reveal: bool,
    /// The matching options as (option index, text), and the lowercase query and option text
    /// they are found with: kept between frames so that filtering does not allocate.
    matches: Vec<(usize, Range<u32>)>,
    needle: String,
    lower: String,
    /// Enter picks the highlighted row. Not so where the text is a value of its own and nothing
    /// has pointed at a row, so that opening the list and pressing Enter keeps the text.
    armed: bool,
    /// The value before the typing that Escape takes back.
    before: Option<String>,
    /// List keys waiting for the field to take text, so they use the options it leaves.
    later: Vec<Key>,
}

impl State {
    /// A move and a key can arrive together. The row just entered takes precedence over
    /// the previous keyboard highlight. Both refer to the list as it was last shown.
    fn target(&self, entered: Option<Id>, keyed: bool) -> Option<(Id, Row)> {
        if let Some(hit) = entered
            && let Some(&(_, _, row)) = self.built.iter().find(|r| r.0 == hit)
        {
            return Some((hit, row));
        }
        if keyed && self.armed {
            let &(id, _, row) = self.built.iter().find(|r| r.1 == self.active)?;
            return Some((id, row));
        }
        None
    }

    /// Matches are in option order. The final row can create a nonempty, unmatched name.
    fn filter<V, T: Display>(
        &mut self,
        ui: &mut Ui<'_>,
        options: &[(V, T)],
        rows: &mut Rows,
        can_create: bool,
    ) {
        rows.matches.clear();
        rows.filtered = self.typed && !self.query.is_empty();
        if !rows.filtered {
            rows.count = options.len();
            rows.create = false;
            self.active = self.active.min(rows.count.saturating_sub(1));
            return;
        }
        self.needle.clear();
        self.needle.extend(self.query.chars().flat_map(char::to_lowercase));
        let mut exact = false;
        let han = han_anchor(&self.needle);
        // Text of Han characters alone matches as it is.
        let han_only = han.is_some_and(|han| han.len() == self.needle.len());
        let trimmed = self.needle.trim();
        for (i, (_, label)) in options.iter().enumerate() {
            let range = ui.push_text(label);
            let text = &ui.ctx.strings[range.start as usize..range.end as usize];
            if han.is_some_and(|han| !text.contains(han)) {
                continue;
            }
            if !han_only {
                lowercase_into(&mut self.lower, text);
                exact |= self.lower == trimmed;
                if !self.lower.contains(self.needle.as_str()) {
                    continue;
                }
            } else {
                exact |= text == trimmed;
            }
            rows.matches.push((i, range));
        }
        rows.count = rows.matches.len();
        rows.create = can_create && !exact && !trimmed.is_empty();
        self.active = self.active.min(rows.len().saturating_sub(1));
    }
}

/// Writes `text` in lowercase to `out`, the leading ASCII in one step.
fn lowercase_into(out: &mut String, text: &str) {
    // Checking the whole text first is faster when it is all ASCII. The first non-ASCII byte
    // begins a character.
    let ascii = if text.is_ascii() {
        text.len()
    } else {
        text.bytes().position(|b| !b.is_ascii()).unwrap_or(0)
    };
    let (head, rest) = text.split_at(ascii);
    out.clear();
    out.push_str(head);
    out.make_ascii_lowercase();
    out.extend(rest.chars().flat_map(char::to_lowercase));
}

fn is_han(ch: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&ch)
}

/// The first run of CJK Unified Ideographs in `needle`. Lowercasing keeps these characters and
/// makes none from others, so text whose lowercase contains the run contains it as it is.
fn han_anchor(needle: &str) -> Option<&str> {
    let mut chars = needle.char_indices();
    let (start, _) = chars.find(|&(_, ch)| is_han(ch))?;
    let end = chars.find(|&(_, ch)| !is_han(ch)).map_or(needle.len(), |(at, _)| at);
    Some(&needle[start..end])
}

impl<'a> Ui<'a> {
    /// A select you can type in. The field shows the option whose value equals `value`; clicking
    /// it, or typing in it, lists the options under it, and what is typed filters them,
    /// ignoring case. Up and Down move through the matches, Enter chooses one, and Escape closes
    /// the list and puts the chosen option back in the field.
    ///
    /// Each option is a value and the text shown for it. When no option equals `value`, the
    /// [placeholder](Element::placeholder) is shown.
    ///
    /// Prefer [`Ui::select`] for a handful of options.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut zone = "utc";
    /// # cpui::doctest::show(move |ui| {
    /// let zones = [("utc", "UTC"), ("cet", "Central European Time"), ("jst", "Japan Standard Time")];
    /// if ui.combobox(&mut zone, &zones).changed() {
    ///     // Apply the time zone.
    /// }
    /// # });
    /// ```
    pub fn combobox<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        value: &'u mut V,
        options: &'u [(V, T)],
    ) -> Element<'u, 'a, Combobox<'u, V, T>> {
        self.combobox_of(Chosen::One(value), options)
    }

    /// A combobox for several options. The chosen ones are shown in the field, each with a
    /// button that removes it, and `values` holds their values in the order they were chosen.
    /// Choosing an option again removes it, the list stays open, and Backspace in the empty
    /// field removes the last one.
    ///
    /// The field is 240 wide unless you set a [width](Element::w), and grows taller as the
    /// options wrap.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut tags = vec!["bug"];
    /// # cpui::doctest::show(move |ui| {
    /// let all = [("bug", "Bug"), ("docs", "Documentation"), ("perf", "Performance")];
    /// if ui.multi_combobox(&mut tags, &all).placeholder("Add labels").changed() {
    ///     // Save the labels.
    /// }
    /// # });
    /// ```
    pub fn multi_combobox<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        values: &'u mut Vec<V>,
        options: &'u [(V, T)],
    ) -> Element<'u, 'a, Combobox<'u, V, T>> {
        self.combobox_of(Chosen::Many(values), options)
    }

    fn combobox_of<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        value: Chosen<'u, V>,
        options: &'u [(V, T)],
    ) -> Element<'u, 'a, Combobox<'u, V, T>> {
        let mut field = ChoiceField::new(options);
        if matches!(value, Chosen::Many(_)) {
            field.width = Some(Sizing::Fixed(MULTI_WIDTH));
        }
        let combobox = Combobox {
            value,
            field,
            created: None,
            free: None,
        };
        Element::new(self, combobox)
    }
}

impl<'v, V: PartialEq + Clone, T: Display> Element<'_, '_, Combobox<'v, V, T>> {
    /// Lets the user create an option from the text they typed. While the text is not the text
    /// of an option, ignoring case and the spaces around it, the list ends with a row that
    /// creates it: Enter on that row, or a click on it, writes the text without those spaces to
    /// `created`, empties the field, and for a single choice closes the list. Enter chooses the
    /// highlighted option first, so the row is reached with the arrow keys, or is the only one
    /// when nothing matches. It stays in `created` until the app takes it.
    ///
    /// The combobox changes neither its options nor its values: what a new option is, as an id
    /// from a database, is the app's to say. Add the option and choose it, if that is what the
    /// user expects: a value with no option shows nothing. The frame is built again, so the
    /// field already shows it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut tags = vec!["bug".to_owned()];
    /// # cpui::doctest::show(move |ui| {
    /// let mut known = vec![("bug".to_owned(), "Bug".to_owned())];
    /// let mut created = None;
    /// ui.multi_combobox(&mut tags, &known).placeholder("Add tags").creatable(&mut created);
    /// if let Some(name) = created.take() {
    ///     known.push((name.clone(), name.clone()));
    ///     tags.push(name);
    /// }
    /// # });
    /// ```
    pub fn creatable(self, created: &'v mut Option<String>) -> Self {
        self.with(|c| c.created = Some(created))
    }
}

impl<T: Display> Element<'_, '_, Combobox<'_, String, T>> {
    /// Takes any text as the value, beside the options: for an e-mail domain or a host name.
    ///
    /// The value follows what is typed, which still filters the list. Enter picks the highlighted
    /// option, or submits the text where there is none, and Escape takes the typing back. A value
    /// that is an option shows as its label. There is no row to create an option, and a
    /// [multiple combobox](Ui::multi_combobox) is not affected.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let mut domain = String::new();
    /// let known = [("gmail.com".to_owned(), "Gmail")];
    /// let field = ui.combobox(&mut domain, &known).free_text().response();
    /// if field.submitted() || field.lost_focus() {
    ///     domain = domain.trim().to_lowercase();
    /// }
    /// # });
    /// ```
    pub fn free_text(self) -> Self {
        self.with(|c| c.free = Some(|v| v))
    }
}

impl<V: PartialEq + Clone, T: Display> Element<'_, '_, Combobox<'_, V, T>> {
    /// Disables the options of these values: they are dimmed, cannot be chosen, and the arrow
    /// keys pass over them. A multiple combobox keeps one the app has chosen: it cannot be
    /// removed.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut roles = vec!["owner"];
    /// # cpui::doctest::show(move |ui| {
    /// let all = [("owner", "Owner"), ("editor", "Editor")];
    /// ui.multi_combobox(&mut roles, &all).disabled_options(&["owner"]);
    /// # });
    /// ```
    pub fn disabled_options(mut self, values: &[V]) -> Self {
        let options = self.spec().field.options;
        self.spec().field.off = self.ui.note_off(options, values);
        self
    }

    /// Shows headings in the list: each group starts at the option of its value, under its
    /// title, and runs to the next one. Filtering keeps the titles of the groups with matches.
    /// Give groups in option order for a single scan.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut food = "apple";
    /// # cpui::doctest::show(move |ui| {
    /// let foods = [("apple", "Apple"), ("pear", "Pear"), ("leek", "Leek")];
    /// let groups = [("apple", "Fruit"), ("leek", "Vegetables")];
    /// ui.combobox(&mut food, &foods).groups(&groups);
    /// # });
    /// ```
    pub fn groups(mut self, groups: &[(V, impl Display)]) -> Self {
        let options = self.spec().field.options;
        self.spec().field.groups = self.ui.note_groups(options, groups);
        self
    }

    /// Shows a button that clears the choice. A single value goes back to `V::default()`, such
    /// as `None`, as it does when the field's text is erased. If the default is a disabled
    /// option or the current choice is missing from the list, the button stays hidden and
    /// erasing the search keeps the choice. Free text can always be erased. With multiple
    /// choices, the button removes all but the disabled ones.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut tags: Vec<String> = Vec::new();
    /// # cpui::doctest::show(move |ui| {
    /// let options = [("bug".to_string(), "Bug"), ("docs".to_string(), "Docs")];
    /// ui.multi_combobox(&mut tags, &options).clearable();
    /// # });
    /// ```
    pub fn clearable(self) -> Self
    where
        V: Default,
    {
        self.with(|w| w.field.clear = Some(V::default))
    }

    /// The text shown while nothing is chosen and nothing is typed.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut language = None;
    /// # cpui::doctest::show(move |ui| {
    /// let languages = [(Some("en"), "English"), (Some("fr"), "French")];
    /// ui.combobox(&mut language, &languages).placeholder("Select a language");
    /// # });
    /// ```
    pub fn placeholder(mut self, text: impl Display) -> Self {
        let range = self.ui.push_text(text);
        self.spec().field.placeholder = range;
        self
    }

    /// The width; a plain length is a fixed width. By default a combobox for one option is as
    /// wide as its longest option.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut font = "sans";
    /// # cpui::doctest::show(move |ui| {
    /// ui.combobox(&mut font, &[("sans", "Sans-serif"), ("mono", "Monospace")]).w(220);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|w| w.field.width = Some(width))
    }

    /// Takes the remaining width.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut font = "sans";
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(240).children(|ui| {
    ///     ui.combobox(&mut font, &[("sans", "Sans-serif"), ("mono", "Monospace")]).w_fill();
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }

    /// The small size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut unit = "cm";
    /// # cpui::doctest::show(move |ui| {
    /// ui.combobox(&mut unit, &[("cm", "Centimeters"), ("in", "Inches")]).small();
    /// # });
    /// ```
    pub fn small(self) -> Self {
        self.with(|w| w.field.size = Size::Small)
    }

    /// The large size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut unit = "cm";
    /// # cpui::doctest::show(move |ui| {
    /// ui.combobox(&mut unit, &[("cm", "Centimeters"), ("in", "Inches")]).large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        self.with(|w| w.field.size = Size::Large)
    }
}

impl<V: PartialEq + Clone, T: Display> Widget for Combobox<'_, V, T> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let Combobox {
            mut value,
            field,
            created,
            free,
        } = self;
        let (options, off, clear) = (field.options, field.off, field.clear);
        let id = ui.next_id(Kind::Select);
        let (t, disabled, frame) = (ui.ctx.theme, ui.disabled, ui.ctx.frames);
        let mut response = ui.respond(id);
        // The chosen options, measured apart from the field, whose height eases after theirs.
        let chosen_box = id.with("chosen");
        let inside = ui.respond(chosen_box);
        response.merge_clicks(&inside);
        response.hovered |= inside.hovered;
        let anchor = response.last_rect;
        let input = ui.nested(id, |ui| ui.peek_id(Kind::Input));
        let clear_id = id.with("clear");
        let overlay = ui.peek_id(Kind::Overlay);
        let multiple = matches!(value, Chosen::Many(_));
        let free = free.filter(|_| !multiple);
        let mut state = ui.local_mut((id, "combobox"), State::default, std::mem::take);
        state.armed |= free.is_none();
        if disabled {
            ui.ctx.popups.remove(&id);
        }
        let mut open = ui.ctx.popups.contains_key(&id);

        // A press on the field or the list keeps the text focused: the list stays open, and
        // typing goes on. The widget pressed decides, not the field's rect, which may be covered
        // or scrolled out of view.
        let ctx = &mut *ui.ctx;
        let chips = match &value {
            Chosen::One(_) => 0,
            Chosen::Many(values) => values.len(),
        };
        // Pressing the clear button leaves the focus as it is: focusing the text may add a line,
        // which would move the button from under the pointer.
        let typing = ctx.focus == Some(input);
        let on_field = |hot: Id| {
            [id, chosen_box, input].contains(&hot)
                || (typing && hot == clear_id)
                || (0..chips).any(|n| hot == chip_id(id, n))
        };
        let pressed = ctx.input.pressed && !disabled;
        if pressed && (ctx.hot.is_some_and(on_field) || (open && ctx.pointer_inside(overlay))) {
            (ctx.focus, ctx.focus_claimed) = (Some(input), true);
        }
        let focused = ctx.focus == Some(input) && !disabled;

        // The field outside the text shows and hides the list; the text and typing show it.
        let mut opened = false;
        if !disabled && response.clicked {
            (open, opened) = (!open, !open);
        } else if !disabled && !open && ui.respond(input).clicked {
            (open, opened) = (true, true);
        }
        if open && !opened && (ui.dismissed(overlay, anchor) || !focused) {
            open = false;
            if focused
                && ui.ctx.input.keys.contains(&Key::Escape)
                && let (Some(text), Chosen::One(v)) = (free, &mut value)
                && let Some(before) = state.before.take()
            {
                let v = text(v);
                response.changed |= *v != before;
                *v = before;
                state.typed = false;
            }
        }

        let keys = [Key::Up, Key::Down, Key::Enter];
        let keyed = focused
            && (!state.later.is_empty()
                || ui.ctx.input.widget_keys().iter().any(|key| keys.contains(key)));
        let target = if open && !opened {
            state.target(ui.ctx.pointer_entered, keyed)
        } else {
            None
        };
        state.built.clear();
        let can_create = free.is_none() && created.is_some();
        let mut rows = Rows {
            matches: std::mem::take(&mut state.matches),
            filtered: false,
            count: options.len(),
            create: false,
            off,
        };
        let prefilter = keyed || target.is_some();
        if prefilter {
            state.filter(ui, options, &mut rows, can_create);
        }
        if let Some((hit, row)) = target {
            // A removed or replaced option must not redirect Enter to its neighbor or Create.
            state.armed = false;
            if let Some(n) = rows.position(row)
                && rows.item(ui, id, options, &state.query, n).0 == hit
            {
                (state.active, state.armed) = (n, true);
            }
        }

        // Arrows and Enter are handled here: the input would move its caret on Up and Down.
        let mut chosen = None;
        let mut submits = false;
        if !focused {
            // Keys held for a pass that did not come are stale once focus is gone.
            state.later.clear();
        } else {
            // The list stays as it is while an input method composes. Keys that came with text
            // wait for the input to take it, so they act on the options it leaves.
            let composing = !ui.ctx.input.preedit.is_empty();
            let pending = !ui.ctx.input.widget_text().is_empty() || ui.ctx.input.widget_pasted();
            let take = if open || pending {
                &keys[..]
            } else {
                &keys[..2]
            };
            let replay = std::mem::take(&mut state.later);
            let held = replay.iter().map(|&key| (true, key));
            let fresh = ui.ctx.input.widget_keys().iter().map(|&key| (false, key));
            for (replayed, key) in held.chain(fresh).filter(|_| !composing) {
                if pending && !replayed && keys.contains(&key) {
                    state.later.push(key);
                    ui.ctx.relayout = true;
                    continue;
                }
                match key {
                    Key::Up | Key::Down if !open => (open, opened) = (true, true),
                    // The first press only shows which row Enter would pick.
                    Key::Up | Key::Down if !state.armed => state.armed = true,
                    Key::Down => {
                        let next =
                            (state.active + 1..rows.len()).find(|&n| rows.enabled(ui, n).is_some());
                        state.active = next.unwrap_or(state.active);
                    }
                    Key::Up => {
                        let next = (0..state.active).rfind(|&n| rows.enabled(ui, n).is_some());
                        state.active = next.unwrap_or(state.active);
                    }
                    Key::Enter if open => {
                        chosen = rows.active(ui, &state);
                        if free.is_some() && chosen.is_none() {
                            (open, submits) = (false, true);
                        }
                    }
                    // Backspace with nothing typed removes the last chosen option that can be.
                    Key::Enter if free.is_some() => submits = true,
                    Key::Backspace if state.query.is_empty() && !pending => {
                        if let Chosen::Many(values) = &mut value {
                            let last =
                                values.iter().rposition(|v| !ui.value_is_off(options, off, v));
                            if let Some(at) = last {
                                values.remove(at);
                                response.changed = true;
                            }
                        }
                        continue;
                    }
                    _ => continue,
                }
                state.reveal = true;
            }
            // A key held for the next pass leaves the input as the list would have taken it,
            // so the text field under it does not also act on it.
            ui.ctx.input.widget_keys_mut().retain(|key| !take.contains(key));
            ui.ctx.claim_keys(KeySet::of(take));
        }
        // Opening, showing the label and clearing a single choice share one lookup.
        let show_value = opened || !state.typed || !open;
        let current = match &value {
            Chosen::One(v) if show_value || (clear.is_some() && free.is_none()) => {
                options.iter().position(|(o, _)| o == *v)
            }
            _ => None,
        };
        if opened {
            let first = match &value {
                Chosen::One(_) => current,
                Chosen::Many(values) => options.iter().position(|(o, _)| values.contains(o)),
            };
            (state.active, state.reveal, state.typed) = (first.unwrap_or(0), true, false);
            state.armed = free.is_none() || first.is_some();
            // Typing replaces the chosen option's text.
            (ui.ctx.focus, ui.ctx.tabbed) = (Some(input), Some(input));
        }

        // The field.
        let (width, px, font) = field.layout(ui, id, true);
        let ChoiceField {
            size,
            placeholder,
            groups,
            ..
        } = field;
        let height = size.height(&t);
        // Chosen options sit as close to the border on the left as above and below.
        let chips = matches!(&value, Chosen::Many(values) if !values.is_empty());
        let hovered = response.hovered || ui.respond(input).hovered;
        let hover = ui.ctx.animate(id, 0, if hovered { 1.0 } else { 0.0 });
        let ring = ui.ctx.animate(id, 1, if focused { 1.0 } else { 0.0 });
        // As the chosen options wrap onto another line the field grows smoothly, not at once.
        let natural = ui.ctx.local_rect_of(chosen_box).map(|r| r.h.max(height));
        let eased = natural.map(|h| {
            let shown = ui.ctx.animate_length_effect(id, 2, h, REVEAL, MotionEffect::Popup);
            (h, shown)
        });
        // Always the eased height once it is known: the frame an option is added draws the old
        // height, and the next ones ease to the new.
        let sized = match eased {
            Some((natural, shown)) if shown != natural => Style::row().h(shown).overflow_hidden(),
            Some((natural, _)) => Style::row().h(natural),
            None => Style::row().min_h(height),
        };
        let style = sized
            .w(width)
            .gap(FIELD_GAP)
            .pl(if chips { CHIP_GAP } else { px })
            .pr(px)
            .bg(t.surface)
            .field_frame(&t, (hover, ring, ring), ui.invalid)
            .rounded(t.radius)
            .dimmed(&t, disabled);
        let node = ui.open(style, Content::Box);
        if !disabled {
            ui.ctx.widgets.push((id, node));
        }
        // Erasing a search must not clear an unmatched value, e.g. while options load.
        let default = match &value {
            Chosen::One(v) if free.is_some() || current.is_some() => {
                ui.clear_value(clear, options, off, v)
            }
            _ => None,
        };
        if show_value {
            state.typed = false;
            let shown = match &mut value {
                Chosen::One(v) => match current {
                    Some(i) => ui.push_text(&options[i].1),
                    // A text of its own shows as it is.
                    None => free.map_or(0..0, |text| ui.push_text(text(v))),
                },
                Chosen::Many(_) => 0..0,
            };
            let shown = &ui.ctx.strings[shown.start as usize..shown.end as usize];
            if state.query != shown {
                state.query.clear();
                state.query.push_str(shown);
            }
        }
        let clearable = match &value {
            Chosen::One(_) => default.is_some(),
            Chosen::Many(values) => {
                !disabled
                    && clear.is_some()
                    && values.iter().any(|v| !ui.value_is_off(options, off, v))
            }
        };
        let (mut removed, mut cleared) = (None, false);
        let input_response = ui.nested(id, |ui| {
            let mut field = None;
            if let Chosen::Many(values) = &value {
                // Chosen options and the text wrap together, a little inside the border.
                let chip = height - 2.0 - 2.0 * CHIP_GAP;
                let wrap = Style::row().flex_wrap().w_fill().gap(CHIP_GAP).py(CHIP_GAP);
                let wrap = ui.open(wrap, Content::Box);
                if !ui.disabled {
                    ui.ctx.widgets.push((chosen_box, wrap));
                }
                for (n, v) in values.iter().enumerate() {
                    if let Some(i) = options.iter().position(|(o, _)| o == v) {
                        let label = ui.push_text(&options[i].1);
                        let locked = ui.is_off(off, i) && !ui.disabled;
                        if chip_of(ui, chip_id(id, n), label, (chip, font), locked) {
                            removed = Some(n);
                        }
                    }
                }
                // Text being typed has room of its own; an empty field at rest takes no line.
                let resting = !focused && state.query.is_empty() && !values.is_empty();
                let room = if resting { 1.0 } else { INPUT_MIN };
                field = Some(Style::row().w_fill().min_w(room).h(chip));
            }
            if let Some(style) = field {
                ui.open(style, Content::Box);
            }
            let mut text = ui.text_input(&mut state.query).bare().w_fill();
            text = match size {
                Size::Small => text.small(),
                Size::Medium => text,
                Size::Large => text.large(),
            };
            let none = match &value {
                Chosen::One(_) => true,
                Chosen::Many(values) => values.is_empty(),
            };
            if none {
                text = text.placeholder_range(placeholder.clone());
            }
            let typed = text.response();
            if field.is_some() {
                ui.ctx.tree.close();
                ui.ctx.tree.close();
            }
            cleared = field_end(ui, clear_id, font, clearable);
            typed
        });
        ui.ctx.tree.close();
        if let (Some(n), Chosen::Many(values)) = (removed, &mut value) {
            values.remove(n);
            response.changed = true;
        }
        let erased = free.is_none() && input_response.changed && state.query.is_empty();
        if cleared || erased {
            // A list key for the previous query must not restore a choice or create an empty name.
            chosen = None;
            state.later.clear();
            if let (Some(default), Chosen::One(v)) = (default, &mut value) {
                **v = default;
                response.changed = true;
            }
        }
        if cleared {
            if let Chosen::Many(values) = &mut value {
                values.retain(|v| ui.value_is_off(options, off, v));
                response.changed = true;
            } else {
                open = false;
            }
            state.query.clear();
            (state.typed, state.before) = (false, None);
            ui.ctx.relayout = true;
        }
        response.pasted |= input_response.pasted;
        response.submitted |= !cleared && free.is_some() && (submits || input_response.submitted);
        if input_response.changed && !cleared {
            (state.typed, state.active, state.reveal) = (true, 0, true);
            state.armed = free.is_none() || !state.query.is_empty();
            open = true;
            if let (Some(text), Chosen::One(v)) = (free, &mut value) {
                let v = text(v);
                if *v != state.query {
                    state.before.get_or_insert_with(|| v.clone());
                    v.clone_from(&state.query);
                    response.changed = true;
                }
            }
        }

        let shown = ui.float_shown(input, open);
        if let Some(groups) = ui.shown_groups(shown, groups) {
            if !prefilter || input_response.changed || cleared || opened {
                state.filter(ui, options, &mut rows, can_create);
            }
            // The highlight rests on an option that can be chosen.
            if rows.enabled(ui, state.active).is_none() {
                let mut after = (state.active + 1..rows.len()).chain(0..state.active);
                if let Some(n) = after.find(|&n| rows.enabled(ui, n).is_some()) {
                    state.active = n;
                }
            }
            let is_chosen = |i: usize| match &value {
                Chosen::One(v) => options[i].0 == **v,
                Chosen::Many(values) => values.contains(&options[i].0),
            };
            if let Some(clicked) = panel(
                ui,
                response,
                &rows,
                options,
                &mut state,
                (open, shown, groups),
                is_chosen,
            ) {
                // A click already chose the row. Replaying Enter could toggle it back off.
                state.later.clear();
                chosen = Some(clicked);
            }
        }
        if chosen == Some(Row::Create) {
            if let Some(created) = created {
                *created = Some(state.query.trim().to_owned());
            }
            // The app adds the option; the field waits, empty, for it.
            state.query.clear();
            (state.typed, state.active) = (false, 0);
            if !multiple {
                open = false;
                ui.ctx.tabbed = Some(input);
            }
            ui.ctx.relayout = true;
        } else if let Some(Row::Option(i)) = chosen {
            let option = &options[i].0;
            match &mut value {
                Chosen::One(v) => {
                    response.changed |= **v != *option;
                    **v = option.clone();
                    // The list closes, and the field shows the choice.
                    open = false;
                    ui.ctx.tabbed = Some(input);
                }
                Chosen::Many(values) => {
                    // Choosing again removes it; the list stays for the next one.
                    match values.iter().position(|v| v == option) {
                        Some(at) => drop(values.remove(at)),
                        None => values.push(option.clone()),
                    }
                    response.changed = true;
                    state.query.clear();
                }
            }
            state.typed = false;
            ui.ctx.relayout = true;
        }
        match open {
            true => drop(ui.ctx.popups.insert(id, frame)),
            false => {
                ui.ctx.popups.remove(&id);
                state.before = None;
            }
        }
        // The input is the combobox to assistive technology.
        if let Some(access) = ui.ctx.access.iter_mut().rev().find(|a| a.id == input) {
            (access.expanded, access.owner) = (Some(open), Some(id));
        }
        state.matches = rows.matches;
        ui.local_mut((id, "combobox"), State::default, |kept| *kept = state);
        response
    }
}

/// The button removing the `n`th chosen option of the combobox `id`.
fn chip_id(id: Id, n: usize) -> Id {
    id.with(("chip", n))
}

/// A chosen option in the field, `height` tall, with the button `id` to remove it unless it is
/// `locked`. Returns whether the button was clicked.
fn chip_of(
    ui: &mut Ui<'_>,
    id: Id,
    label: Range<u32>,
    (height, font): (f32, f32),
    locked: bool,
) -> bool {
    let t = ui.ctx.theme;
    let style = Style::row().h(height).pl(6).pr(4).gap(2).bg(t.muted).rounded(t.radius_sm);
    ui.open(if locked { style.pr(6) } else { style }, Content::Box);
    let node = ui.text_leaf_range(label.clone(), font - 1.0, t.foreground, false);
    if locked {
        // A locked chip has no button to name it, so its text is read by itself.
        ui.describe(id, node, accesskit::Role::Label).value = label;
        ui.ctx.tree.close();
        return false;
    }
    let removed = ui.clear_button(id, font - 2.0, label);
    ui.ctx.tree.close();
    removed
}

/// A row of the list that is chosen: an option by its index, or the row creating the typed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Row {
    Option(usize),
    Create,
}

impl Row {
    fn disabled(self, ui: &Ui<'_>, off: (u32, u32)) -> bool {
        matches!(self, Row::Option(i) if ui.is_off(off, i))
    }
}

/// One mapping from visible option indices to targets for the keyboard and the panel.
/// Group headings affect layout only.
struct Rows {
    matches: Vec<(usize, Range<u32>)>,
    filtered: bool,
    count: usize,
    create: bool,
    off: (u32, u32),
}

impl Rows {
    fn len(&self) -> usize {
        self.count + usize::from(self.create)
    }

    fn row(&self, n: usize) -> Row {
        if n == self.count {
            Row::Create
        } else if self.filtered {
            Row::Option(self.matches[n].0)
        } else {
            Row::Option(n)
        }
    }

    fn position(&self, row: Row) -> Option<usize> {
        match row {
            Row::Option(i) if self.filtered => self.matches.binary_search_by_key(&i, |m| m.0).ok(),
            Row::Option(i) => (i < self.count).then_some(i),
            Row::Create => self.create.then_some(self.count),
        }
    }

    fn enabled(&self, ui: &Ui<'_>, n: usize) -> Option<Row> {
        (n < self.len()).then(|| self.row(n)).filter(|row| !row.disabled(ui, self.off))
    }

    /// The label distinguishes a replacement at the same index. Reuse the text from filtering.
    fn item<V, T: Display>(
        &self,
        ui: &mut Ui<'_>,
        owner: Id,
        options: &[(V, T)],
        query: &str,
        n: usize,
    ) -> (Id, Range<u32>, Row) {
        let row = self.row(n);
        let text = match row {
            Row::Create => ui.push_text(Pattern {
                pattern: ui.ctx.locale.create,
                hole: "{text}",
                value: query.trim(),
            }),
            Row::Option(_) if self.filtered => self.matches[n].1.clone(),
            Row::Option(i) => ui.push_text(&options[i].1),
        };
        let label = &ui.ctx.strings[text.start as usize..text.end as usize];
        (owner.with((row, label)), text, row)
    }

    fn active(&self, ui: &Ui<'_>, state: &State) -> Option<Row> {
        if state.armed {
            self.enabled(ui, state.active)
        } else {
            None
        }
    }
}

/// Moves each title to its group's first match, returning the number of nonempty groups.
fn filter_headings(headings: &mut [(u32, Range<u32>)], matches: &[(usize, Range<u32>)]) -> usize {
    let (mut kept, mut at) = (0, 0);
    for i in 0..headings.len() {
        let first = headings[i].0 as usize;
        at += matches[at..].partition_point(|&(option, _)| option < first);
        let Some(&(option, _)) = matches.get(at) else {
            break;
        };
        // A match at or beyond the next title belongs to a later group.
        if headings.get(i + 1).is_some_and(|h| h.0 as usize <= option) {
            continue;
        }
        headings[kept] = (at as u32, headings[i].1.clone());
        kept += 1;
    }
    kept
}

/// Shows the field's matches and returns the row clicked, taking no input during fade-out.
fn panel<V, T: Display>(
    ui: &mut Ui<'_>,
    response: Response,
    list_rows: &Rows,
    options: &[(V, T)],
    state: &mut State,
    (open, shown, mut groups): (bool, f32, Range<usize>),
    is_chosen: impl Fn(usize) -> bool,
) -> Option<Row> {
    let anchor = response.last_rect;
    let width = ui.ctx.local_rect_of(response.id).map_or(anchor.w, |r| r.w);
    let t = ui.ctx.theme;
    let locale = ui.ctx.locale;
    let mut chosen = None;
    if list_rows.filtered {
        let headings = &mut ui.ctx.headings[groups.clone()];
        groups.end = groups.start + filter_headings(headings, &list_rows.matches);
    }
    let titles = &ui.ctx.headings[groups.clone()];
    let before = titles.partition_point(|&(at, _)| at as usize <= state.active);
    let headed = titles[..before].last().is_some_and(|h| h.0 as usize == state.active);
    let style = ui.panel_style(0.0).gap(0).w(width).rounded(t.radius).opacity(shown);
    // An option is a row tall, or its text's line if taller.
    let height = t.row_height.max(ui.glyph_height(t.font_size));
    let active_top = (state.active + before) as f32 * height;
    let layer = |ui: &mut Ui<'_>| {
        let place = Place::Below(anchor);
        let (window_w, window_h) = ui.renderer.logical_size();
        let window = Rect::new(0.0, 0.0, window_w, window_h);
        let bounds = float_bounds(place, false, window, ui.ctx.tree.screen);
        // Within the border, so that it never covers the field.
        let room = float_room(place, bounds) - 2.0 * FLOAT_GAP - 2.0;
        ui.float_layer(place.following(response.id), style, true, |ui| {
            let list = ui.peek_id(Kind::Scroll);
            if state.reveal
                && let Some(scroll) = ui.ctx.scroll.get_mut(&list)
                && scroll.viewport > 0.0
            {
                // In a short list the option takes precedence over its title.
                let (from, viewport) = (scroll.offset, scroll.viewport);
                let above = if headed && viewport >= 2.0 * height {
                    height
                } else {
                    0.0
                };
                let top = active_top - above;
                let offset = super::list::reveal(from, viewport, top, above + height + 2.0 * PAD);
                // A fling or wheel glide would carry it off.
                if offset != from {
                    scroll.offset = offset;
                    ui.ctx.stop_scrolling(list);
                }
                state.reveal = false;
            }
            let tallest = ui.ctx.theme.taller_rows(LIST_MAX).min(room.max(0.0));
            let area = Style::column().w_fill().max_h(tallest).p(PAD).gap(0);
            ui.scroll_area(area, false, ScrollSetup::default(), |ui| {
                if list_rows.len() == 0 {
                    ui.open(Style::row().w_fill().py(12).center(), Content::Box);
                    ui.widget_text(locale.no_results).text_sm().muted();
                    ui.ctx.tree.close();
                }
                let rows_id = response.id.with("options");
                let mut rows = ui.begin_culled(rows_id, height);
                // The highlight follows the active row by its key, sliding between rows.
                let active = list_rows.active(ui, state);
                let rect = active.and_then(|_| {
                    let width = ui.ctx.full_rect_of(rows_id)?.w;
                    Some(Rect::new(0.0, active_top, width, height))
                });
                if active.is_some() && rect.is_none() {
                    // The column's width is known once it has been laid out.
                    ui.ctx.settle = true;
                }
                indicator::show(ui, rows_id, active.zip(rect));
                for n in 0..list_rows.len() {
                    if let Some(title) = ui.next_heading(&mut groups, n)
                        && ui.culled_row(&mut rows, false)
                    {
                        ui.heading_row(title, height);
                    }
                    if !ui.culled_row(&mut rows, n == state.active) {
                        continue;
                    }
                    let (id, text, row) = list_rows.item(ui, response.id, options, &state.query, n);
                    let selected = matches!(row, Row::Option(i) if is_chosen(i));
                    let outer = ui.disabled;
                    ui.disabled |= row.disabled(ui, list_rows.off);
                    let response = option(ui, id, text, selected);
                    if !ui.disabled && open {
                        state.built.push((id, n, row));
                        if response.clicked {
                            chosen = Some(row);
                        }
                    }
                    ui.disabled = outer;
                    ui.set_position(n);
                }
                ui.end_culled(rows);
            });
        })
    };
    let (_, overlay, node) = ui.inert_unless(open, layer);
    if !open {
        return None;
    }
    ui.describe(overlay, node, accesskit::Role::ListBox);
    ui.set_size(list_rows.len());
    chosen
}

fn option(ui: &mut Ui<'_>, id: Id, text: Range<u32>, selected: bool) -> Response {
    let response = ui.respond(id);
    let t = ui.ctx.theme;
    let disabled = ui.disabled;
    let style = Style::item(&t, 0.0).dimmed(&t, disabled);
    let node = ui.open(style, Content::Box);
    if !disabled {
        ui.ctx.widgets.push((id, node));
    }
    ui.text_leaf_range(text.clone(), t.font_size, t.foreground, false);
    ui.nested(id, |ui| {
        ui.spacer();
        if selected {
            check_mark(ui);
        }
    });
    ui.ctx.tree.close();
    let access = ui.describe(id, node, accesskit::Role::ListBoxOption);
    (access.label, access.selected, access.disabled) = (text, Some(selected), disabled);
    response
}
