//! Icons from the `cpui-icons` set, drawn as strokes.

use cpui_render::{Color, Rect, Stroke};

use super::{Bitmap, Element, Kind, Response, Ui, Widget};
use crate::element::{Cmd, Content};
use crate::style::{Length, Style};

/// The name of an icon, from the [`cpui_icons`] crate.
///
/// # Examples
///
/// ```
/// # use cpui::IconName;
/// # cpui::doctest::show(move |ui| {
/// ui.row().gap(8).children(|ui| {
///     ui.icon(IconName::Folder);
///     ui.text("Documents");
/// });
/// # });
/// ```
pub use cpui_icons::IconName;

/// A group of related icons, from the [`cpui_icons`] crate, where it is named `Category`.
///
/// # Examples
///
/// ```
/// # use cpui::{IconCategory, IconName};
/// # cpui::doctest::show(move |ui| {
/// for &icon in IconName::ALL.iter().filter(|i| i.category() == IconCategory::Arrows) {
///     ui.icon(icon);
/// }
/// # });
/// ```
pub use cpui_icons::Category as IconCategory;

/// What the icon of a button, menu item, input or other widget shows: one of the built-in icons,
/// drawn in the widget's text color, or a bitmap, as an icon loaded while the app runs, drawn as
/// it is. Setters take either, an [`IconName`] or a `&Bitmap`.
///
/// A bitmap keeps its aspect ratio within the icon's square, and dims with a disabled widget;
/// give it at least as many pixels as the square has physical pixels, so that it stays sharp.
///
/// # Examples
///
/// ```
/// # use cpui::{Bitmap, IconName};
/// # let logo = Bitmap::from_rgba(32, 32, vec![0x80_u8; 32 * 32 * 4]).unwrap();
/// # cpui::doctest::show(move |ui| {
/// ui.button("Open").icon(IconName::Folder);
/// ui.button("Service").icon(&logo);
/// # });
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum IconSource {
    /// A built-in icon.
    Named(IconName),
    /// A bitmap.
    Bitmap(Bitmap),
}

impl From<IconName> for IconSource {
    fn from(name: IconName) -> IconSource {
        IconSource::Named(name)
    }
}

impl From<&Bitmap> for IconSource {
    fn from(bitmap: &Bitmap) -> IconSource {
        IconSource::Bitmap(bitmap.clone())
    }
}

/// An icon, declared with [`Ui::icon`] and set up through [`Element`].
///
/// # Examples
///
/// ```
/// # use cpui::IconName;
/// # cpui::doctest::show(move |ui| {
/// let danger = ui.theme().danger;
/// ui.icon(IconName::Warning).size(20).text_color(danger);
/// # });
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Icon {
    name: IconName,
    size: f32,
    color: Color,
}

impl Element<'_, '_, Icon> {
    /// The side length in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.icon(IconName::Folder).size(32);
    /// # });
    /// ```
    pub fn size(self, size: impl Length) -> Self {
        self.with(|i| i.size = size.px())
    }

    /// The color.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// let muted = ui.theme().muted_foreground;
    /// ui.icon(IconName::Info).text_color(muted);
    /// # });
    /// ```
    pub fn text_color(self, color: Color) -> Self {
        self.with(|i| i.color = color)
    }
}

impl Widget for Icon {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let id = ui.next_id(Kind::Icon);
        let response = ui.respond(id);
        let node = ui.icon_leaf(self.name, self.size, self.color);
        ui.decoration(id, node);
        response
    }
}

impl<'a> Ui<'a> {
    /// An icon in the text color, 2 logical pixels larger than the font size. Color and size
    /// follow the settings of its containers.
    ///
    /// For its straight lines to be sharp, it may be drawn up to half a physical pixel off its
    /// place and up to 2% larger or smaller, a pixel at most, its shape unchanged.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.icon(IconName::Info).tooltip("Takes effect once saved");
    /// # });
    /// ```
    pub fn icon(&mut self, name: IconName) -> Element<'_, 'a, Icon> {
        let theme = &self.ctx.theme;
        let icon = Icon {
            name,
            size: self.text_size.unwrap_or(theme.font_size) + 2.0,
            color: self.text_color.unwrap_or(theme.foreground),
        };
        Element::new(self, icon)
    }

    /// The node of an icon slot, `size` square, which ignores the pointer: a built-in icon in
    /// `color`, or a bitmap fitted inside.
    pub(super) fn icon_slot(&mut self, icon: &IconSource, size: f32, color: Color) -> u32 {
        let bitmap = match icon {
            IconSource::Named(name) => return self.icon_leaf(*name, size, color),
            IconSource::Bitmap(bitmap) => bitmap,
        };
        let (w, h) = bitmap.size();
        let fit = size / (w.max(h).max(1) as f32);
        let (w, h) = (w as f32 * fit, h as f32 * fit);
        let style = Style::default().w(w).h(h).mx((size - w) / 2.0).my((size - h) / 2.0);
        self.leaf(style, (0.0, 0.0), Content::Image(bitmap.clone()))
    }

    /// An icon node that ignores the pointer.
    pub(super) fn icon_leaf(&mut self, name: IconName, size: f32, color: Color) -> u32 {
        let start = self.ctx.cmds.len() as u32;
        let rect = Rect::new(0.0, 0.0, size, size);
        self.ctx.cmds.push(Cmd::Icon { name, rect, color });
        let cmds = start..self.ctx.cmds.len() as u32;
        let style = Style::default().w(size).h(size);
        let element = Content::Drawing {
            cmds,
            size: (size, size),
        };
        self.leaf(style, (0.0, 0.0), element)
    }
}

/// An icon's strokes in logical pixels, for the painter.
pub(crate) struct Shapes {
    items: [Stroke; MOST],
    len: usize,
    width: f32,
}

/// The most shapes an icon is made of.
const MOST: usize = 40;

/// The sizes an icon may take to put more of its edges on whole pixels, the nearest first.
const SIZES: [f32; 5] = [1.0, 0.99, 1.01, 0.98, 1.02];

/// A straight line of an icon along one axis: where on the icon grid, and how long.
type Stem = (f32, f32);

/// The stems of an icon across one axis.
#[derive(Clone, Copy)]
struct Stems {
    items: [Stem; MOST],
    len: usize,
}

impl Stems {
    fn push(&mut self, stem: Stem) {
        if let Some(slot) = self.items.get_mut(self.len) {
            *slot = stem;
            self.len += 1;
        }
    }

    /// The move of at most half a pixel, within `room`, that leaves strokes `width` wide on
    /// these stems least blurred, `unit` physical pixels to a grid unit from a whole pixel, and
    /// the blur left.
    fn place(&self, unit: f32, width: f32, room: (f32, f32)) -> (f32, f32) {
        let stems = &self.items[..self.len];
        // How much of a pixel the two edges of a stroke leave partly covered.
        let blur = |at: f32| {
            let part = |edge: f32| (edge - edge.floor()) * (edge.ceil() - edge);
            part(at - width / 2.0) + part(at + width / 2.0)
        };
        let left = |by: f32| -> f32 {
            let each = stems.iter().map(|&(at, length)| length * blur(at * unit + by));
            each.sum()
        };
        // The least is where an edge comes onto a whole pixel, so only those moves are tried.
        let mut best = (0.0f32, left(0.0));
        for &(at, _) in stems {
            for edge in [at * unit - width / 2.0, at * unit + width / 2.0] {
                let by = edge.round() - edge;
                if by < room.0 || by > room.1 {
                    continue;
                }
                let blurred = left(by);
                let nearer = blurred < best.1 + 1e-3 && by.abs() < best.0.abs();
                if blurred < best.1 - 1e-3 || nearer {
                    best = (by, blurred);
                }
            }
        }
        best
    }
}

/// How an icon `side` physical pixels across, its corner on a whole one, is drawn for its
/// straight edges to fall on whole pixels as far as they can: the size it takes, in times its
/// own, and the move in physical pixels. Its shape stays as it is.
fn fit(shapes: &cpui_icons::Shapes, side: f32) -> (f32, (f32, f32)) {
    let none = Stems {
        items: [(0.0, 0.0); MOST],
        len: 0,
    };
    let [mut across, mut down] = [none; 2];
    let mut dots = [none; 2];
    // How far its shapes reach on the grid, across and down; a curve taken for its circle.
    let mut reach = [(f32::MAX, f32::MIN); 2];
    let mut extend = |x: f32, y: f32| {
        for (axis, v) in reach.iter_mut().zip([x, y]) {
            *axis = (axis.0.min(v), axis.1.max(v));
        }
    };
    for shape in shapes {
        match *shape {
            cpui_icons::Shape::Line { from, to } => {
                extend(from.0, from.1);
                extend(to.0, to.1);
                // Curves meet the grid only where they turn: the straight lines decide.
                if from.0 == to.0 {
                    across.push((from.0, (to.1 - from.1).abs()));
                }
                if from.1 == to.1 {
                    down.push((from.1, (to.0 - from.0).abs()));
                }
            }
            // A dot of a pixel or so, which spreads thinly over several unless centered on one.
            cpui_icons::Shape::Circle { center, radius }
                if (cpui_icons::STROKE_WIDTH + 2.0 * radius) * side <= 1.5 * cpui_icons::GRID =>
            {
                extend(center.0, center.1);
                dots[0].push((center.0, 1.0));
                dots[1].push((center.1, 1.0));
            }
            cpui_icons::Shape::Circle { center, radius }
            | cpui_icons::Shape::Arc { center, radius, .. } => {
                extend(center.0 - radius, center.1 - radius);
                extend(center.0 + radius, center.1 + radius);
            }
        }
    }
    let width = cpui_icons::STROKE_WIDTH * side / cpui_icons::GRID;
    // An axis without straight lines goes by such dots, centered as a line a pixel wide is.
    let mut widths = [width; 2];
    for ((stems, dots), width) in [&mut across, &mut down].into_iter().zip(dots).zip(&mut widths) {
        if stems.len == 0 && dots.len > 0 {
            (*stems, *width) = (dots, 1.0);
        }
    }
    let mut best = (1.0, (0.0, 0.0), f32::MAX);
    // No more than a pixel larger or smaller, whatever its size.
    for size in SIZES.into_iter().filter(|s| (s - 1.0).abs() * side <= 1.0) {
        let unit = size * side / cpui_icons::GRID;
        // Sized about its middle.
        let inset = (1.0 - size) * side / 2.0;
        let place = |stems: &Stems, (from, to): (f32, f32), wide: f32| {
            let mut moved = *stems;
            for stem in &mut moved.items[..moved.len] {
                stem.0 += inset / unit;
            }
            // What is drawn stays in the icon's square.
            let half = cpui_icons::STROKE_WIDTH / 2.0;
            let low = -((from - half) * unit + inset);
            let high = side - ((to + half) * unit + inset);
            moved.place(unit, wide, (low.min(0.0), high.max(0.0)))
        };
        let (x, blur_x) = place(&across, reach[0], widths[0]);
        let (y, blur_y) = place(&down, reach[1], widths[1]);
        // Another size has to be worth it.
        if blur_x + blur_y < best.2 * 0.9 {
            best = (size, (x + inset, y + inset), blur_x + blur_y);
        }
    }
    (best.0, best.1)
}

impl Shapes {
    /// The strokes of `name` in `rect`, whose corner is on a physical pixel at `scale`, placed as
    /// [`fit`] says.
    pub(crate) fn of(name: IconName, rect: Rect, scale: f32) -> Shapes {
        let source = name.shapes();
        let (size, (x, y)) = fit(&source, rect.w * scale);
        let unit = size * rect.w / cpui_icons::GRID;
        let origin = (rect.x + x / scale, rect.y + y / scale);
        let at = |(x, y): (f32, f32)| (origin.0 + x * unit, origin.1 + y * unit);
        let mut shapes = Shapes {
            items: [Stroke::Line(0.0, 0.0, 0.0, 0.0); MOST],
            len: 0,
            // Every icon of a size is drawn with strokes of one width.
            width: cpui_icons::STROKE_WIDTH * rect.w / cpui_icons::GRID,
        };
        for (slot, shape) in shapes.items.iter_mut().zip(&source) {
            *slot = match *shape {
                cpui_icons::Shape::Line { from, to } => {
                    let ((x0, y0), (x1, y1)) = (at(from), at(to));
                    Stroke::Line(x0, y0, x1, y1)
                }
                cpui_icons::Shape::Circle { center, radius } => {
                    let (x, y) = at(center);
                    Stroke::Circle(x, y, radius * unit)
                }
                cpui_icons::Shape::Arc {
                    center,
                    radius,
                    start,
                    end,
                } => {
                    let (x, y) = at(center);
                    Stroke::Arc(x, y, radius * unit, start.to_radians(), end.to_radians())
                }
            };
            shapes.len += 1;
        }
        shapes
    }

    pub(crate) fn as_slice(&self) -> &[Stroke] {
        &self.items[..self.len]
    }

    /// The stroke width in logical pixels.
    pub(crate) fn width(&self) -> f32 {
        self.width
    }
}
