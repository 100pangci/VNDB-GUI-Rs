//! Stars for rating something.

use cpui_render::{FillRule, Path};

use super::{Element, Kind, Response, Size, Ui, Widget};
use crate::input::{Key, KeySet};

const KEYS: KeySet = KeySet::of(&[
    Key::Left,
    Key::Right,
    Key::Up,
    Key::Down,
    Key::Home,
    Key::End,
]);

/// Stars for a rating, declared with [`Ui::rating`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let mut stars = 4;
/// ui.rating(&mut stars).small();
/// # });
/// ```
#[derive(Debug)]
pub struct Rating<'v> {
    value: &'v mut u8,
    max: u8,
    clearable: bool,
    read_only: bool,
    size: Size,
}

impl<'a> Ui<'a> {
    /// Stars to click, or to set with the arrow keys; `value` is how many are chosen, 0 while
    /// not rated.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let mut stars = 0;
    /// if ui.rating(&mut stars).changed() {
    ///     // Save it.
    /// }
    /// # });
    /// ```
    pub fn rating<'u>(&'u mut self, value: &'u mut u8) -> Element<'u, 'a, Rating<'u>> {
        let rating = Rating {
            value,
            max: 5,
            clearable: false,
            read_only: false,
            size: Size::Medium,
        };
        Element::new(self, rating)
    }
}

impl Element<'_, '_, Rating<'_>> {
    /// How many stars there are; 5 by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let mut stars = 3;
    /// ui.rating(&mut stars).max(10);
    /// # });
    /// ```
    pub fn max(self, max: u8) -> Self {
        self.with(|r| r.max = max.max(1))
    }

    /// Lets the user go back to 0, by clicking the chosen star again or with the keys.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let mut stars = 3;
    /// ui.rating(&mut stars).clearable();
    /// # });
    /// ```
    pub fn clearable(self) -> Self {
        self.with(|r| r.clearable = true)
    }

    /// Shows a rating that cannot be changed, such as someone else's.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let mut stars = 3;
    /// ui.rating(&mut stars).read_only();
    /// # });
    /// ```
    pub fn read_only(self) -> Self {
        self.with(|r| r.read_only = true)
    }

    /// Smaller stars.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let mut stars = 3;
    /// ui.rating(&mut stars).small();
    /// # });
    /// ```
    pub fn small(self) -> Self {
        self.with(|r| r.size = Size::Small)
    }

    /// Larger stars.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// # let mut stars = 3;
    /// ui.rating(&mut stars).large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        self.with(|r| r.size = Size::Large)
    }
}

impl Widget for Rating<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let Rating {
            value,
            max,
            clearable,
            read_only,
            size,
        } = self;
        let t = ui.ctx.theme;
        let cell = size.font(&t) + 8.0;
        let disabled = ui.disabled;
        let fixed = disabled || read_only;
        let id = ui.peek_id(Kind::Canvas);
        let before = ui.respond(id);
        let least = u8::from(!clearable);
        // A value past the last star shows as all of them, and is kept until the user changes it.
        let mut chosen = (*value).min(max);
        let (mut focused_ring, mut set) = (0.0, None);
        if !read_only {
            let (focused, ring) = ui.take_focus(id, KEYS);
            focused_ring = ring;
            if focused {
                for &key in ui.ctx.input.widget_keys() {
                    let next = match key {
                        Key::Left | Key::Down => chosen.saturating_sub(1).max(least),
                        Key::Right | Key::Up => chosen.saturating_add(1).min(max),
                        Key::Home => 1,
                        Key::End => max,
                        _ => continue,
                    };
                    (chosen, set) = (next, Some(next));
                }
            }
        }
        // The star under the pointer, the space beside one belonging to it.
        let rect = ui.ctx.local_rect_of(id).unwrap_or(before.last_rect);
        let pointed = (ui.ctx.local_pointer_for(id))
            .filter(|_| !fixed && (before.hovered || before.pressed || before.clicked))
            .map(|(x, _)| (((x - rect.x) / cell) as u8).saturating_add(1).min(max));
        if before.clicked
            && let Some(star) = pointed
        {
            let next = if clearable && star == chosen { 0 } else { star };
            (chosen, set) = (next, Some(next));
        }
        let lit = pointed.unwrap_or(chosen);
        let key = (id, "star");
        let mut star = ui.local_mut(key, Path::new, std::mem::take);
        let mut response = ui.canvas(cell * f32::from(max), cell).paint(|p| {
            let theme = *p.theme();
            let on = if disabled {
                theme.muted_foreground
            } else {
                theme.warning
            };
            for i in 0..max {
                let center = (cell * (f32::from(i) + 0.5), cell / 2.0);
                outline(&mut star, center, cell / 2.0 - 2.0);
                let color = if i < lit { on } else { theme.border_strong };
                p.fill_path(&star, FillRule::NonZero, color);
            }
        });
        ui.local_mut(key, Path::new, |kept| *kept = star);
        if let Some(&(_, node)) = ui.ctx.widgets.last() {
            let style = &mut ui.ctx.tree.nodes[node as usize].style;
            *style = std::mem::take(style).rounded(t.radius_sm).focus_ring(&t, focused_ring);
            if !read_only {
                ui.focus_order(id, node);
            }
            let label = ui.push_text(ui.ctx.locale.rating);
            let role = if read_only {
                accesskit::Role::Meter
            } else {
                accesskit::Role::Slider
            };
            let access = ui.describe(id, node, role);
            access.label = label;
            access.numeric = Some((chosen.into(), 0.0, max.into(), (!read_only).then_some(1.0)));
            access.disabled = disabled;
        }
        response.changed = set.is_some_and(|next| !fixed && next != *value);
        if response.changed {
            *value = chosen;
        }
        response
    }
}

/// Sets `path` to a star of five points reaching `radius` from `center`.
fn outline(path: &mut Path, (x, y): (f32, f32), radius: f32) {
    path.clear();
    for point in 0..10u8 {
        let angle = (f32::from(point) / 10.0 - 0.25) * std::f32::consts::TAU;
        let reach = if point % 2 == 0 {
            radius
        } else {
            radius * 0.45
        };
        let (px, py) = (x + reach * angle.cos(), y + reach * angle.sin());
        if point == 0 {
            path.move_to(px, py);
        } else {
            path.line_to(px, py);
        }
    }
    path.close();
}
