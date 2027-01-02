use std::f32::consts::TAU;
use std::fmt;
use std::ops::RangeInclusive;

use cpui_render::{Color, Path, Rect, StrokeStyle};

use super::number::{Shown, places};
use super::{Canvas, Element, Kind, Num, Painter, Response, Tone, Ui, Widget};
use crate::element::Content;
use crate::input::{Key, KeySet};
use crate::style::{Length, Sizing, Style};

const THUMB: f32 = 16.0;
/// Width of a mark, and how far it reaches past each side of the track.
const MARK: f32 = 2.0;
/// Thickness of slider tracks and progress bars.
const TRACK: f32 = 6.0;
/// The share of a progress bar that moves along it while the length of the work is unknown.
const SWEEP: f32 = 0.4;
/// The seconds that part takes to cross the bar.
const SWEEP_SECONDS: f32 = 1.5;
/// The keys a focused thumb claims; see [`nudged`].
const KEYS: KeySet = KeySet::of(&[
    Key::Left,
    Key::Right,
    Key::Up,
    Key::Down,
    Key::Home,
    Key::End,
]);

/// A slider, declared with [`Ui::slider`].
///
/// # Examples
///
/// ```
/// # let mut volume = 50_u8;
/// # cpui::doctest::show(move |ui| {
/// ui.slider(&mut volume, 0..=100).step(5).w(200);
/// # });
/// ```
#[derive(Debug)]
pub struct Slider<'v, N> {
    value: &'v mut N,
    range: RangeInclusive<N>,
    /// Greater than 0.
    step: Option<N>,
    width: Sizing,
    height: f32,
    marks: (u32, u32),
    value_tooltip: bool,
}

impl<'a> Ui<'a> {
    /// A slider setting `value` within `range`.
    ///
    /// While focused, arrows change the value by the step, and Home and End go to the ends. Without
    /// a step, integers move by 1 and other values by 1% of the range. The width fills by default.
    ///
    /// Only user changes are written. A reversed range such as `10..=0` means `0..=10`.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut volume = 0.5_f32;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.slider(&mut volume, 0.0..=1.0).changed() {
    ///     // Apply the volume.
    /// }
    /// # });
    /// ```
    pub fn slider<'u, N: Num>(
        &'u mut self,
        value: &'u mut N,
        range: RangeInclusive<N>,
    ) -> Element<'u, 'a, Slider<'u, N>> {
        let slider = Slider {
            value,
            range,
            step: None,
            width: Sizing::FILL,
            height: THUMB,
            marks: (0, 0),
            value_tooltip: false,
        };
        Element::new(self, slider)
    }

    /// A ring showing how far work has gone, from 0 to 1, or `None` while its length is
    /// unknown: for a place too small for a [bar](Ui::progress).
    ///
    /// With motion off, the arc for unknown progress stays still.
    /// Text in its middle is a stack around it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.progress_ring(0.62);
    /// ui.progress_ring(None);
    /// # });
    /// ```
    pub fn progress_ring(
        &mut self,
        fraction: impl Into<Option<f64>>,
    ) -> Element<'_, 'a, ProgressRing> {
        let ring = ProgressRing {
            fraction: clamped(fraction.into()),
            size: None,
            tone: Tone::Accent,
        };
        Element::new(self, ring)
    }

    /// A progress bar filled to `fraction` (0–1), taking the remaining width by default. It eases
    /// to a new value, and a press on it goes to what it is in, such as a clickable row.
    ///
    /// `None` is for work whose length is not known yet, such as a download before its size
    /// arrives: a part of the bar moves along it, redrawing continuously, until there is a
    /// fraction to fill it to. With motion off, the segment stays in the middle.
    ///
    /// # Examples
    ///
    /// ```
    /// # let (done, total) = (3, 8);
    /// # cpui::doctest::show(move |ui| {
    /// ui.progress(done as f64 / total as f64);
    /// # });
    /// ```
    ///
    /// ```
    /// # let (received, size) = (512.0, None::<f64>);
    /// # cpui::doctest::show(move |ui| {
    /// ui.progress(size.map(|size| received / size));
    /// # });
    /// ```
    pub fn progress(&mut self, fraction: impl Into<Option<f64>>) -> Element<'_, 'a, Progress> {
        let fraction = clamped(fraction.into());
        let progress = Progress {
            fraction,
            width: Sizing::FILL,
            tone: Tone::Accent,
        };
        Element::new(self, progress)
    }
}

macro_rules! slider_options {
    ($kind:ident, $init:literal, $example:literal) => {
        impl<N: Num> Element<'_, '_, $kind<'_, N>> {
            /// Shows a value above the thumb on hover, drag or keyboard movement.
            /// The bubble uses the decimal places of the step and adds more for values
            /// between steps, such as a range ending partway through a step.
            ///
            /// # Examples
            ///
            /// ```
            #[doc = $init]
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".value_tooltip();")]
            /// # });
            /// ```
            pub fn value_tooltip(self) -> Self {
                self.with(|s| s.value_tooltip = true)
            }

            /// Marks these values on the track. Only `step` determines where thumbs stop.
            /// Values outside the range are left out.
            ///
            /// # Examples
            ///
            /// ```
            #[doc = $init]
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".marks(&[0, 50, 100]);")]
            /// # });
            /// ```
            pub fn marks(mut self, marks: &[N]) -> Self {
                let bounds = N::bounds(&self.spec().range);
                let marks = note_marks(self.ui, marks, bounds);
                self.with(|s| s.marks = marks)
            }

            /// Snaps to multiples of `step` from the range's start. Both endpoints are reachable.
            ///
            /// # Examples
            ///
            /// ```
            #[doc = $init]
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".step(5);")]
            /// # });
            /// ```
            pub fn step(self, step: N) -> Self {
                self.with(|s| s.step = (step > N::from_f64(0.0)).then_some(step))
            }

            /// Sets the width. A plain length is a fixed width.
            ///
            /// # Examples
            ///
            /// ```
            #[doc = $init]
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".w(160);")]
            /// # });
            /// ```
            pub fn w(self, width: impl Into<Sizing>) -> Self {
                let width = width.into();
                self.with(|s| s.width = width)
            }

            /// Takes the remaining width (the default).
            ///
            /// # Examples
            ///
            /// ```
            #[doc = $init]
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".w_fill();")]
            /// # });
            /// ```
            pub fn w_fill(self) -> Self {
                self.w(Sizing::FILL)
            }

            /// Sets the minimum layout and pointer-target height in logical pixels.
            /// The track and thumbs stay centered without growing. Non-finite heights and
            /// heights below the thumb diameter (16) use the default height.
            ///
            /// # Examples
            ///
            /// ```
            #[doc = $init]
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".min_h(40);")]
            /// # });
            /// ```
            pub fn min_h(self, height: impl Length) -> Self {
                self.with(|slider| slider.height = slider_height(height))
            }
        }
    };
}

slider_options!(
    Slider,
    "# let mut level = 40;",
    "ui.slider(&mut level, 0..=100)"
);

/// A progress bar, declared with [`Ui::progress`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.progress(0.4).w(120).tooltip("40%");
/// # });
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    /// `None` while the length of the work is unknown.
    fraction: Option<f64>,
    width: Sizing,
    tone: Tone,
}

impl Element<'_, '_, Progress> {
    /// The color of the bar, the accent color by default.
    ///
    /// Screen readers are not told the color, so say what it means in words as well.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Tone;
    /// # let used = 0.97;
    /// # cpui::doctest::show(move |ui| {
    /// ui.progress(used).tone(Tone::Danger);
    /// ui.text("Disk almost full");
    /// # });
    /// ```
    pub fn tone(self, tone: Tone) -> Self {
        self.with(|p| p.tone = tone)
    }

    /// The width; a plain length is a fixed width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.progress(0.25).w(112);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|p| p.width = width)
    }

    /// Takes the remaining width (the default).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w_fill().gap(8).children(|ui| {
    ///     ui.text("Name");
    ///     ui.progress(0.5).w_fill();
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }
}

impl Widget for Progress {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let Progress {
            fraction,
            width,
            tone,
        } = self;
        let position = progress_position(ui, fraction);
        // Where the moving part starts and ends, as shares of the bar.
        let (start, end) = match fraction {
            Some(_) => (0.0, position),
            None => {
                let start = position * (1.0 + SWEEP) - SWEEP;
                (start.max(0.0), (start + SWEEP).min(1.0))
            }
        };
        let response = ui.canvas(width, TRACK).decoration().paint(|p| {
            let (w, h) = p.size();
            let theme = *p.theme();
            p.rounded(Rect::new(0.0, 0.0, w, h), h / 2.0, theme.muted);
            if end > start {
                // No narrower than its round ends, and within the bar.
                let fill = (w * (end - start)).max(h);
                let bar = Rect::new((w * start).min(w - fill).max(0.0), 0.0, fill, h);
                p.rounded(bar, h / 2.0, tone.solid(&theme));
            }
        });
        describe_progress(ui, fraction);
        response
    }
}

/// A share of the work, within 0 to 1.
fn clamped(fraction: Option<f64>) -> Option<f64> {
    fraction.map(|fraction| match fraction.is_nan() {
        true => 0.0,
        false => fraction.clamp(0.0, 1.0),
    })
}

/// The eased fraction, or the position of the sweep while the length is unknown.
fn progress_position(ui: &mut Ui<'_>, fraction: Option<f64>) -> f32 {
    let id = ui.peek_id(Kind::Canvas);
    let moving = ui.loading_motion();
    // Keep the starting value at zero until known. While paused, record updates immediately
    // so focus returning does not replay them.
    let target = fraction.unwrap_or(0.0) as f32;
    let factor = f32::from(moving && fraction.is_some());
    let filled = ui.ctx.animate_slower(id, 0, target, factor);
    if fraction.is_some() {
        filled
    } else if moving {
        ui.ctx.repaint = true;
        (ui.elapsed().as_secs_f64() / f64::from(SWEEP_SECONDS)).fract() as f32
    } else {
        0.5
    }
}

/// Describes the canvas just drawn as progress, with its value if the length is known.
fn describe_progress(ui: &mut Ui<'_>, fraction: Option<f64>) {
    if let Some(&(id, node)) = ui.ctx.widgets.last() {
        let access = ui.describe(id, node, accesskit::Role::ProgressIndicator);
        access.numeric = fraction.map(|fraction| (fraction, 0.0, 1.0, None));
    }
}

/// A ring that fills as work goes on, declared with [`Ui::progress_ring`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.progress_ring(0.62).size(64);
/// # });
/// ```
#[derive(Debug, Clone, Copy)]
pub struct ProgressRing {
    fraction: Option<f64>,
    /// `None` fits a line of text.
    size: Option<f32>,
    tone: Tone,
}

impl Element<'_, '_, ProgressRing> {
    /// The width and height; by default that of a line of text.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.progress_ring(0.4).size(48);
    /// # });
    /// ```
    pub fn size(self, size: impl Length) -> Self {
        let size = size.px().max(0.0);
        self.with(|p| p.size = Some(size))
    }

    /// The color of the arc, the accent color by default.
    ///
    /// Screen readers are not told the color, so say what it means in words as well.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Tone;
    /// # cpui::doctest::show(move |ui| {
    /// ui.progress_ring(0.97).tone(Tone::Danger);
    /// ui.text("Disk almost full");
    /// # });
    /// ```
    pub fn tone(self, tone: Tone) -> Self {
        self.with(|p| p.tone = tone)
    }
}

impl Widget for ProgressRing {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let fraction = self.fraction;
        let position = progress_position(ui, fraction);
        let (start, share) = match fraction {
            Some(_) => (0.0, position),
            None => (position, SWEEP),
        };
        let size = self.size.unwrap_or(ui.ctx.theme.font_size + 2.0);
        let color = self.tone.solid(&ui.ctx.theme);
        // Kept between frames so that drawing the arc does not allocate.
        let key = (ui.peek_id(Kind::Canvas), "arc");
        let mut arc = ui.local_mut(key, Path::new, std::mem::take);
        let response = ui.canvas(size, size).decoration().paint(|p| {
            let width = (size / 8.0).max(2.0);
            let (center, radius) = ((size / 2.0, size / 2.0), (size - width) / 2.0);
            p.circle(center, radius, width, p.theme().muted);
            if share >= 1.0 {
                p.circle(center, radius, width, color);
            } else if share > 0.0 {
                // Clockwise from the top.
                let from = (start - 0.25) * TAU;
                arc.clear();
                arc.arc(center, radius, from, from + share * TAU);
                p.stroke_path(&arc, StrokeStyle::new(width), color);
            }
        });
        ui.local_mut(key, Path::new, |kept| *kept = arc);
        describe_progress(ui, fraction);
        response
    }
}

impl<N: Num> Widget for Slider<'_, N> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let Slider {
            value: target,
            range,
            step,
            width,
            height,
            marks,
            value_tooltip,
        } = self;
        let disabled = ui.disabled;
        let (lo, hi) = N::bounds(&range);
        let step = step.or_else(|| N::INTEGER.then(|| N::from_f64(1.0)));
        let start = lo.to_f64();
        let previous = *target;
        let mut value = previous;
        // The id and last rectangle are known before drawing, so the pointer can set the value now.
        let id = ui.peek_id(Kind::Canvas);
        let before = ui.respond(id);
        let (focused, ring) = ui.take_focus(id, KEYS);
        if !disabled {
            ui.grab(&before);
        }
        if focused {
            value = nudged(ui, value, (lo, hi), step);
        }
        if before.pressed
            && let Some((x, _)) = ui.ctx.local_pointer_for(id)
        {
            let rect = ui.ctx.local_rect_of(id).unwrap_or(before.last_rect);
            value = value_at(x, rect, (lo, hi), step);
        }
        let t = fraction_of(value, lo, hi);
        let hover = ui.ctx.fade(id, 0, before.hovered || before.pressed, 1.0);
        // Taken out to be read while drawing, and put back for the sliders after this one.
        let list = std::mem::take(&mut ui.ctx.slider_marks);
        let mut response = slider_canvas(ui, width, height, value_tooltip).paint(|p| {
            let (track, accent) = slider_track(p, disabled);
            let x = thumb_x(t, track.w);
            p.rounded(Rect { w: x, ..track }, TRACK / 2.0, accent);
            let marks = &list[marks.0 as usize..marks.1 as usize];
            draw_marks(p, track, marks, (0.0, t), accent);
            thumb(p, x, accent, ring, hover);
        });
        ui.ctx.slider_marks = list;
        if let Some(&(_, node)) = ui.ctx.widgets.last() {
            ui.focus_order(id, node);
            let access = ui.describe(id, node, accesskit::Role::Slider);
            let numeric = (value.to_f64(), start, hi.to_f64(), step.map(Num::to_f64));
            access.numeric = Some(numeric);
            access.disabled = disabled;
        }
        if value_tooltip {
            let rect = ui.ctx.local_rect_of(id).unwrap_or(before.last_rect);
            let thumb = thumb_rect(rect, t);
            let pointed = before.hovered
                && ui.ctx.local_pointer_for(id).is_some_and(|(x, y)| thumb.contains(x, y));
            let (keyed, _) = bubble_keys(ui, focused);
            let on = before.pressed || pointed || keyed;
            ui.value_bubble(id, thumb, on, ThumbValue(value, (lo, hi), step));
        }
        // Compare as the stored type, so holding still reports no change.
        response.changed = !value.same(previous);
        if response.changed {
            *target = value;
        }
        response
    }
}

/// A two-thumb slider, declared with [`Ui::range_slider`].
///
/// # Examples
///
/// ```
/// # let (mut low, mut high) = (20_u32, 80_u32);
/// # cpui::doctest::show(move |ui| {
/// ui.range_slider(&mut low, &mut high, 0..=100).step(5).w(240);
/// # });
/// ```
#[derive(Debug)]
pub struct RangeSlider<'v, N> {
    low: &'v mut N,
    high: &'v mut N,
    range: RangeInclusive<N>,
    /// Greater than 0.
    step: Option<N>,
    width: Sizing,
    height: f32,
    marks: (u32, u32),
    value_tooltip: bool,
}

impl<'a> Ui<'a> {
    /// A two-thumb slider setting `low` and `high` within `range`.
    ///
    /// `low` never exceeds `high`. A track press moves the nearer thumb. Thumbs focus separately,
    /// use the keys of [`Ui::slider`] and stop at each other. The width fills by default.
    ///
    /// The values are written only when the user changes them.
    ///
    /// # Examples
    ///
    /// ```
    /// # let (mut min_price, mut max_price) = (100.0_f64, 400.0_f64);
    /// # cpui::doctest::show(move |ui| {
    /// if ui.range_slider(&mut min_price, &mut max_price, 0.0..=1000.0).changed() {
    ///     // Filter the list again.
    /// }
    /// # });
    /// ```
    pub fn range_slider<'u, N: Num>(
        &'u mut self,
        low: &'u mut N,
        high: &'u mut N,
        range: RangeInclusive<N>,
    ) -> Element<'u, 'a, RangeSlider<'u, N>> {
        let slider = RangeSlider {
            low,
            high,
            range,
            step: None,
            width: Sizing::FILL,
            height: THUMB,
            marks: (0, 0),
            value_tooltip: false,
        };
        Element::new(self, slider)
    }
}

slider_options!(
    RangeSlider,
    "# let (mut low, mut high) = (20, 80);",
    "ui.range_slider(&mut low, &mut high, 0..=100)"
);

impl<N: Num> Widget for RangeSlider<'_, N> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let RangeSlider {
            low: low_target,
            high: high_target,
            range,
            step,
            width,
            height,
            marks,
            value_tooltip,
        } = self;
        let disabled = ui.disabled;
        let (lo, hi) = N::bounds(&range);
        let step = step.or_else(|| N::INTEGER.then(|| N::from_f64(1.0)));
        // Reversed values are read in ascending order, and written back so only on a user change.
        let previous = match (*low_target, *high_target) {
            (low, high) if low > high => (high, low),
            values => values,
        };
        let (mut low, mut high) = previous;
        // The low thumb uses the canvas id and the high one its own, so each takes focus.
        let id = ui.peek_id(Kind::Canvas);
        let upper = id.with("high");
        // For assistive technology, the two as one: the low thumb has the widget's own id.
        let whole = id.with("whole");
        let before = ui.respond(id);
        // Grab the nearer thumb; if they coincide, choose by the pointer's side.
        let pressing = !disabled && ui.ctx.input.pressed && ui.ctx.hot == Some(id);
        let pointer = ui.ctx.local_pointer_for(id);
        let rect = ui.ctx.local_rect_of(id).unwrap_or(before.last_rect);
        let grab_high = ui.local_mut(
            (id, "grabbed"),
            || false,
            |grabbed| {
                if pressing && let Some((x, _)) = pointer {
                    let ends = (fraction_of(low, lo, hi), fraction_of(high, lo, hi));
                    *grabbed = nearer_high(position_at(x, rect), ends);
                }
                *grabbed
            },
        );
        let (_, ring_low) = ui.take_focus(id, KEYS);
        if pressing && grab_high {
            ui.ctx.focus = Some(upper);
        }
        let (_, ring_high) = ui.take_focus(upper, KEYS);
        if !disabled {
            ui.grab(&before);
        }
        let focus = ui.ctx.focus.filter(|_| !disabled);
        let (on_low, on_high) = (focus == Some(id), focus == Some(upper));
        if on_low {
            low = nudged(ui, low, (lo, high), step);
        }
        if on_high {
            high = nudged(ui, high, (low, hi), step);
        }
        if before.pressed
            && let Some((x, _)) = pointer
        {
            let value = value_at(x, rect, (lo, hi), step);
            if grab_high {
                high = value.clamp_to(low, hi);
            } else {
                low = value.clamp_to(lo, high);
            }
        }
        let (t_low, t_high) = (fraction_of(low, lo, hi), fraction_of(high, lo, hi));
        let held = before.hovered || before.pressed;
        let hover_low = ui.ctx.fade(id, 0, held && !grab_high, 1.0);
        let hover_high = ui.ctx.fade(upper, 0, held && grab_high, 1.0);
        let around = ui.open(Style::column().w(width).h(height), Content::Box);
        let list = std::mem::take(&mut ui.ctx.slider_marks);
        let mut response = slider_canvas(ui, width, height, value_tooltip).paint(|p| {
            let (track, accent) = slider_track(p, disabled);
            let (x_low, x_high) = (thumb_x(t_low, track.w), thumb_x(t_high, track.w));
            p.rect(Rect::new(x_low, track.y, x_high - x_low, TRACK), accent);
            let marks = &list[marks.0 as usize..marks.1 as usize];
            draw_marks(p, track, marks, (t_low, t_high), accent);
            let mut thumbs = [
                (x_low, ring_low, hover_low),
                (x_high, ring_high, hover_high),
            ];
            if !grab_high {
                thumbs.swap(0, 1);
            }
            for (x, ring, hover) in thumbs {
                thumb(p, x, accent, ring, hover);
            }
        });
        ui.ctx.slider_marks = list;
        if let Some(&(_, node)) = ui.ctx.widgets.last() {
            ui.focus_order(id, node);
            ui.focus_order(upper, node);
            let step = step.map(Num::to_f64);
            let locale = ui.ctx.locale;
            let ends = [
                (
                    id,
                    locale.minimum,
                    (low.to_f64(), lo.to_f64(), high.to_f64(), step),
                ),
                (
                    upper,
                    locale.maximum,
                    (high.to_f64(), low.to_f64(), hi.to_f64(), step),
                ),
            ];
            for (thumb, name, numeric) in ends {
                let name = ui.push_text(name);
                let access = ui.describe(thumb, node, accesskit::Role::Slider);
                (access.label, access.owner) = (name, Some(whole));
                access.numeric = Some(numeric);
                access.disabled = disabled;
            }
        }
        ui.ctx.tree.close();
        // After its thumbs, so that what is said of the widget goes to the whole.
        let group = ui.describe(whole, around, accesskit::Role::Group);
        (group.owner, group.disabled) = (Some(id), disabled);
        if value_tooltip {
            let thumbs = [thumb_rect(rect, t_low), thumb_rect(rect, t_high)];
            let pointed = if before.pressed {
                Some(grab_high)
            } else {
                pointer.filter(|_| before.hovered).and_then(|(x, y)| {
                    let high = nearer_high(position_at(x, rect), (t_low, t_high));
                    thumbs[usize::from(high)].contains(x, y).then_some(high)
                })
            };
            let (keyboard, nudging) = bubble_keys(ui, on_low || on_high);
            let keyed = keyboard.then_some(on_high);
            // One bubble and one fade. Keep its thumb through the fade out, and let the last
            // input decide while the pointer is parked over the other thumb.
            let pointer = ui.pointer();
            let show_high = ui.local_mut((id, "bubble"), Bubble::default, |last| {
                let from_key = !before.pressed && (nudging || keyed != last.keyed);
                let moved = before.pressed || pointer != last.pointer;
                last.high = match (pointed, keyed) {
                    (_, Some(high)) if from_key => high,
                    (Some(_), Some(_)) if !moved => last.high,
                    _ => pointed.or(keyed).unwrap_or(last.high),
                };
                (last.keyed, last.pointer) = (keyed, pointer);
                last.high
            });
            let thumb = thumbs[usize::from(show_high)];
            let value = if show_high { high } else { low };
            let on = pointed.is_some() || keyed.is_some();
            ui.value_bubble(id, thumb, on, ThumbValue(value, (lo, hi), step));
        }
        response.changed = !low.same(previous.0) || !high.same(previous.1);
        if response.changed {
            (*low_target, *high_target) = (low, high);
        }
        response
    }
}

/// Whether the high of two thumbs, at `low` and `high`, is the one for a press at `at`: the
/// nearer one, and where they are as near, the one on the pointer's side.
fn nearer_high(at: f32, (low, high): (f32, f32)) -> bool {
    let (to_low, to_high) = ((at - low).abs(), (high - at).abs());
    to_high < to_low || (to_high == to_low && at > high)
}

/// The hover area and bubble anchor stay on the thumb even in a taller slider.
fn thumb_rect(rect: Rect, t: f32) -> Rect {
    let x = rect.x + thumb_x(t, rect.w) - THUMB / 2.0;
    Rect::new(x, rect.y + (rect.h - THUMB) / 2.0, THUMB, THUMB)
}

/// Whether the keyboard is showing the bubble and whether it is moving the thumb now.
/// A key after a pointer press makes the focus visible again.
fn bubble_keys(ui: &mut Ui<'_>, focused: bool) -> (bool, bool) {
    let moving = focused && ui.ctx.input.widget_keys().iter().any(|&key| KEYS.contains(key));
    ui.ctx.focus_visible |= moving;
    (focused && ui.ctx.focus_visible, moving)
}

/// Which thumb a range slider's bubble last showed and what might move it.
#[derive(Default)]
struct Bubble {
    high: bool,
    keyed: Option<bool>,
    pointer: Option<(f32, f32)>,
}

/// Formatted only when the bubble shows.
struct ThumbValue<N>(N, (N, N), Option<N>);

impl<N: Num> ThumbValue<N> {
    fn decimals(&self) -> Option<u32> {
        let Self(value, (lo, hi), step) = *self;
        if N::INTEGER {
            return Some(0);
        }
        // Either end, and a value set by the app, may fall between steps.
        if let Some(step) = step {
            let digits = places(step).max(places(lo)).unwrap_or(0);
            return Some(digits.max(places(value)?));
        }
        // Two places for continuous sliders, more to tell their keyboard steps apart.
        let span = hi.to_f64() - lo.to_f64();
        let extra = if span > 0.0 {
            -span.log10().floor() as u32
        } else {
            0
        };
        let mut digits = 2 + extra;
        if value == lo || value == hi {
            digits = digits.max(places(value)?);
        }
        (digits <= f64::DIGITS).then_some(digits)
    }
}

impl<N: Num> fmt::Display for ThumbValue<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.decimals() {
            Some(digits) => Shown(self.0, digits as usize).fmt(f),
            None => write!(f, "{:e}", self.0),
        }
    }
}

/// The value after key presses. Arrows move by the step, or 1% of the range without one.
fn nudged<N: Num>(ui: &Ui<'_>, mut value: N, (lo, hi): (N, N), step: Option<N>) -> N {
    let span = hi.to_f64() - lo.to_f64();
    for &key in ui.ctx.input.widget_keys() {
        let up = match key {
            Key::Left | Key::Down => false,
            Key::Right | Key::Up => true,
            Key::Home => {
                value = lo;
                continue;
            }
            Key::End => {
                value = hi;
                continue;
            }
            _ => continue,
        };
        value = match step {
            Some(step) => value.offset(step, up),
            None => {
                let delta = if up { span / 100.0 } else { -span / 100.0 };
                N::from_f64(value.to_f64() + delta)
            }
        }
        .clamp_to(lo, hi);
    }
    value
}

/// The value at pointer `x` on the slider `rect`, snapped to the step.
fn value_at<N: Num>(x: f32, rect: Rect, (lo, hi): (N, N), step: Option<N>) -> N {
    let at = position_at(x, rect);
    if at <= 0.0 {
        lo
    } else if at >= 1.0 {
        hi
    } else {
        N::interpolate(lo, hi, f64::from(at), step)
    }
}

// A disabled slider still draws and has bounds, but must not take presses from its parent.
fn slider_canvas<'u, 'a>(
    ui: &'u mut Ui<'a>,
    width: Sizing,
    height: f32,
    track: bool,
) -> Canvas<'u, 'a> {
    let disabled = ui.disabled;
    let canvas = ui.canvas(width, height);
    if disabled {
        canvas.pointer_events_none()
    } else if track {
        canvas.track_pointer()
    } else {
        canvas
    }
}

fn slider_height(height: impl Length) -> f32 {
    let height = height.px();
    if height.is_finite() {
        height.max(THUMB)
    } else {
        THUMB
    }
}

fn position_at(x: f32, rect: Rect) -> f32 {
    ((x - rect.x - THUMB / 2.0) / (rect.w - THUMB).max(1.0)).clamp(0.0, 1.0)
}

/// The position (0–1) of `value`; 0 for an empty or unbounded range.
fn fraction_of<N: Num>(value: N, lo: N, hi: N) -> f32 {
    let fraction = value.fraction(lo, hi);
    if fraction.is_finite() {
        fraction.clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

/// Keeps where `marks` lie between the ends for this pass, and returns their place in the list.
fn note_marks<N: Num>(ui: &mut Ui<'_>, marks: &[N], (lo, hi): (N, N)) -> (u32, u32) {
    let list = &mut ui.ctx.slider_marks;
    let start = list.len() as u32;
    let shares = marks.iter().map(|mark| mark.fraction(lo, hi) as f32);
    list.extend(shares.filter(|share| (0.0..=1.0).contains(share)));
    (start, list.len() as u32)
}

/// Draws a mark across the track at each of `marks`, in `accent` within the `filled` part.
fn draw_marks(p: &mut Painter<'_>, track: Rect, marks: &[f32], filled: (f32, f32), accent: Color) {
    let idle = p.theme().border_strong;
    for &share in marks {
        let x = thumb_x(share, track.w) - MARK / 2.0;
        let mark = Rect::new(x, track.y - MARK, MARK, TRACK + 2.0 * MARK);
        let within = (filled.0..=filled.1).contains(&share);
        p.rounded(mark, MARK / 2.0, if within { accent } else { idle });
    }
}

fn slider_track(p: &mut Painter<'_>, disabled: bool) -> (Rect, Color) {
    let (w, h) = p.size();
    let theme = *p.theme();
    let track = Rect::new(0.0, (h - TRACK) / 2.0, w, TRACK);
    p.rounded(track, TRACK / 2.0, theme.muted);
    let accent = if disabled {
        theme.border_strong
    } else {
        theme.accent
    };
    (track, accent)
}

fn thumb_x(fraction: f32, width: f32) -> f32 {
    fraction * (width - THUMB) + THUMB / 2.0
}

/// A thumb at `x`, its rim thinner as `hover` goes from 0 to 1.
fn thumb(p: &mut Painter<'_>, x: f32, accent: Color, ring: f32, hover: f32) {
    let (_, h) = p.size();
    let theme = *p.theme();
    let thumb = Rect::new(x - THUMB / 2.0, (h - THUMB) / 2.0, THUMB, THUMB);
    if ring > 0.0 {
        let halo = Rect::new(thumb.x - 3.0, thumb.y - 3.0, THUMB + 6.0, THUMB + 6.0);
        p.rounded(halo, halo.w / 2.0, theme.ring.alpha(theme.ring.a * ring));
    }
    p.rounded(thumb, THUMB / 2.0, accent);
    let inner = 3.0 - hover;
    let core = Rect::new(
        thumb.x + inner,
        thumb.y + inner,
        THUMB - 2.0 * inner,
        THUMB - 2.0 * inner,
    );
    p.rounded(core, core.w / 2.0, theme.surface);
}
