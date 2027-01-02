//! Draws the layout tree in preorder.

use std::hash::{Hash, Hasher};

use cpui_render::{
    Color, Corners, Direction, Font, Frame, LineCap, PathList, Rect, Stroke, StrokeStyle,
};

use crate::app::App;
use crate::context::Context;
use crate::element::{Cmd, Content, ReplayPath};
use crate::layout::Side;
use crate::style::{BorderStyle, Style};
use crate::theme::Theme;
use crate::ui::Shapes;

/// What painting reads from a theme. Everything else is resolved into styles while building, so
/// damage compares these for a node built under a scoped theme.
pub(crate) struct Ink {
    foreground: Color,
    muted_foreground: Color,
    surface: Color,
    border_strong: Color,
    accent: Color,
    accent_hover: Color,
    accent_foreground: Color,
    pub(crate) ring: Color,
    pub(crate) selection: Color,
    radius_sm: f32,
}

impl Ink {
    pub(crate) fn of(theme: &Theme) -> Ink {
        Ink {
            foreground: theme.foreground,
            muted_foreground: theme.muted_foreground,
            surface: theme.surface,
            border_strong: theme.border_strong,
            accent: theme.accent,
            accent_hover: theme.accent_hover,
            accent_foreground: theme.accent_foreground,
            ring: theme.ring,
            selection: theme.selection,
            radius_sm: theme.radius_sm,
        }
    }
}

impl Hash for Ink {
    fn hash<H: Hasher>(&self, h: &mut H) {
        let colors = [
            self.foreground,
            self.muted_foreground,
            self.surface,
            self.border_strong,
            self.accent,
            self.accent_hover,
            self.accent_foreground,
            self.ring,
            self.selection,
        ];
        for c in colors {
            [c.r, c.g, c.b, c.a].map(f32::to_bits).hash(h);
        }
        self.radius_sm.to_bits().hash(h);
    }
}

pub(crate) fn paint<A: App>(ctx: &Context, frame: &mut Frame<'_>, app: &mut A) {
    // Base rects go first; the renderer skips them when filling the background.
    if !ctx.base.is_empty() {
        frame.base(&ctx.base);
    }
    // Floating layers stack in declaration order. One in a popup window is drawn there.
    for layer in 0..=ctx.top_layer {
        if !ctx.is_detached(layer) {
            paint_layer(ctx, frame, app, layer);
        }
    }
}

/// Paints the subtree of the float `node`, on `layer`, into its popup window.
pub(crate) fn paint_detached<A: App>(
    ctx: &Context,
    frame: &mut Frame<'_>,
    app: &mut A,
    node: usize,
    layer: u16,
) {
    let end = ctx.tree.nodes[node].end as usize;
    paint_range(ctx, frame, app, layer, node, end);
}

fn paint_layer<A: App>(ctx: &Context, frame: &mut Frame<'_>, app: &mut A, layer: u16) {
    paint_range(ctx, frame, app, layer, 0, ctx.tree.nodes.len());
}

fn paint_range<A: App>(
    ctx: &Context,
    frame: &mut Frame<'_>,
    app: &mut A,
    layer: u16,
    mut i: usize,
    end: usize,
) {
    while i < end {
        if ctx.layers[i] != layer {
            i += 1;
            continue;
        }
        let node = &ctx.tree.nodes[i];
        let seen = ctx.reach(i, 0.0);
        if seen.w <= 0.0 || seen.h <= 0.0 || ctx.opacities[i] <= 0.0 {
            // An invisible clipping container hides its whole subtree.
            i = if node.style.clip || ctx.opacities[i] <= 0.0 {
                node.end as usize
            } else {
                i + 1
            };
            continue;
        }
        if let Some(around) = ctx.around(i) {
            paint_around(ctx, frame, i, around);
        }
        let has_inner = i + 1 < node.end as usize || !matches!(ctx.elements[i], Content::Box);
        let style = &node.style;
        let sides = style.has_side_borders();
        // A rounded leaf can share a single outer mask between its fill and sides.
        // Without overflow clipping, children must still be free to extend past the box.
        let mask = if has_inner {
            style.clip
        } else {
            sides && style.border_style == BorderStyle::Solid
        };
        if mask && style.radius.max() > 0.0 {
            if !style.clip && style.has_outset() {
                paint_around(ctx, frame, i, ctx.own_clip(i));
            }
            paint_rounded_clip(ctx, frame, app, layer, i);
            i = node.end as usize;
            continue;
        }
        // A partial redraw skips what it cannot reach; the children are visited on their own.
        if !frame.damaged(seen.inset(-2.0, -2.0)) {
            i += 1;
            continue;
        }
        in_place(ctx, frame, i, ctx.own_clip(i), |frame, rect, clip| {
            paint_node(ctx, frame, app, i, rect, clip, true);
            if sides && style.border.is_some() {
                // Changing one side on hover must not lift the other three over the children.
                paint_sides(ctx, frame, i, rect, clip, SidePass::Inherited);
            }
        });
        if !sides {
            i += 1;
        } else {
            // Keep the edge over this subtree, but below later siblings and other layers.
            paint_range(ctx, frame, app, layer, i + 1, node.end as usize);
            in_place(ctx, frame, i, ctx.own_clip(i), |frame, rect, clip| {
                paint_sides(ctx, frame, i, rect, clip, SidePass::Overrides);
                if ring_inside(ctx, i) {
                    paint_inset_ring(frame, &node.style, rect, clip);
                }
            });
            i = node.end as usize;
        }
    }
}

/// Runs `paint` for node `i` at its opacity, where it would be unscrolled, moved by the whole
/// physical pixels its scroll areas move it by, so that it covers the same pixels, moved, and they
/// can be copied. `paint` gets the rect to draw and the clip.
fn in_place(
    ctx: &Context,
    frame: &mut Frame<'_>,
    i: usize,
    (clipped, clipped_px): (Rect, Pixels),
    paint: impl FnOnce(&mut Frame<'_>, Rect, Rect),
) {
    let run = |frame: &mut Frame<'_>| {
        let rect = ctx.tree.nodes[i].rect;
        let ((x, y), shift) = ctx.tree.drawn[i];
        let t = ctx.tree.transform_of(i);
        if !t.is_identity() {
            let w_scale = frame.scale();
            let eff_scale = w_scale * t.scale;
            let tx_px = t.x * w_scale + shift.0 as f32;
            let ty_px = t.y * w_scale + shift.1 as f32;
            let shift_x = round_half_up(tx_px) as i32;
            let shift_y = round_half_up(ty_px) as i32;
            let rem_x = (tx_px - shift_x as f32) / eff_scale;
            let rem_y = (ty_px - shift_y as f32) / eff_scale;
            let clip = clipped_px;
            let (x0, y0, x1, y1) = clip;
            let local_rect = Rect::new(x + rem_x, y + rem_y, rect.w, rect.h);
            let within = Rect::new(
                (x0 - shift_x) as f32 / eff_scale,
                (y0 - shift_y) as f32 / eff_scale,
                (x1 - x0) as f32 / eff_scale,
                (y1 - y0) as f32 / eff_scale,
            );
            return frame.transformed(eff_scale, (shift_x, shift_y), clip, |f| {
                paint(f, local_rect, within)
            });
        }
        if shift == (0, 0) {
            return paint(frame, rect, clipped);
        }
        let clip = clipped_px;
        // A custom area draws where the app knows it is, so its pixels are not copied.
        if matches!(ctx.elements[i], Content::Custom { .. }) {
            return frame.shifted((0, 0), clip, |f| paint(f, rect, clipped));
        }
        let s = frame.scale();
        let (x0, y0, x1, y1) = clip;
        let (dx, dy) = shift;
        let unscrolled = Rect::new(x, y, rect.w, rect.h);
        let within = Rect::new(
            (x0 - dx) as f32 / s,
            (y0 - dy) as f32 / s,
            (x1 - x0) as f32 / s,
            (y1 - y0) as f32 / s,
        );
        frame.shifted(shift, clip, |f| paint(f, unscrolled, within));
    };
    match ctx.opacities[i] {
        opacity if opacity < 1.0 => frame.with_opacity(opacity, run),
        _ => run(frame),
    }
}

/// Paints the shadow and the ring of clipping node `i` within `around`.
fn paint_around(ctx: &Context, frame: &mut Frame<'_>, i: usize, around: (Rect, Pixels)) {
    let style = &ctx.tree.nodes[i].style;
    let inside = ring_inside(ctx, i);
    in_place(ctx, frame, i, around, |frame, rect, clip| {
        let rect = boxed(style, rect, frame.scale());
        decorate_outer(frame, style, rect, clip, (inside, true))
    });
}

/// Paints a clipping container with rounded corners and its subtree on `layer`: its background
/// square and its children clipped to the corners, then its border over them.
fn paint_rounded_clip<A: App>(
    ctx: &Context,
    frame: &mut Frame<'_>,
    app: &mut A,
    layer: u16,
    i: usize,
) {
    let node = &ctx.tree.nodes[i];
    let style = &node.style;
    let scale = frame.scale();
    let inside = ring_inside(ctx, i);
    let border = style.uniform_border().filter(|&(w, c)| w > 0.0 && c.a > 0.0);
    let sides = style.has_side_borders();
    let t = ctx.tree.transform_of(i);
    let (outer, radius, shift) = if t.is_identity() {
        let ((x, y), shift) = ctx.tree.drawn[i];
        let unscrolled = Rect::new(x, y, node.rect.w, node.rect.h);
        (boxed(style, unscrolled, scale), style.radius, shift)
    } else {
        let outer = boxed(style, t.rect(node.rect), scale);
        (outer, style.radius.map(|r| r * t.scale), (0, 0))
    };
    frame.within_rounded(outer, radius, shift, ctx.clips_px[i], |frame| {
        let filled = style.background.is_some() || style.gradient.is_some();
        if filled || !matches!(ctx.elements[i], Content::Box) {
            in_place(ctx, frame, i, ctx.own_clip(i), |frame, rect, clip| {
                if let Some(bg) = style.background {
                    frame.rect_clipped(rect, 0.0, bg, clip);
                }
                paint_gradient(frame, style, rect, clip, true);
                paint_node(ctx, frame, app, i, rect, clip, false);
            });
        }
        paint_range(ctx, frame, app, layer, i + 1, node.end as usize);
        if border.is_some() || sides || inside {
            in_place(ctx, frame, i, ctx.own_clip(i), |frame, rect, clip| {
                // Under a subtree scale the frame's scale is the display scale times it.
                let scale = frame.scale();
                if sides {
                    paint_sides(ctx, frame, i, rect, clip, SidePass::Clipped);
                } else if let Some((w, color)) = border {
                    let w = line_width(w, scale);
                    let rect = boxed(style, rect, scale);
                    match style.border_style {
                        BorderStyle::Solid => {
                            paint_clipped_border(frame, rect, style.radius, w, color, clip)
                        }
                        broken => {
                            paint_broken_border(frame, rect, style.radius, (w, color, broken), clip)
                        }
                    }
                }
                if inside {
                    paint_inset_ring(frame, style, rect, clip);
                }
            });
        }
    });
}

/// Paints node `i` in `rect` within `clip`, with its background, border and shadow when
/// `decorated`.
fn paint_node<A: App>(
    ctx: &Context,
    frame: &mut Frame<'_>,
    app: &mut A,
    i: usize,
    rect: Rect,
    clip: Rect,
    decorated: bool,
) {
    let theme = ctx.ink(i);
    let style = &ctx.tree.nodes[i].style;
    let visible = clip.intersect(rect);
    let decorated = decorated && !ctx.based[i];
    let inside = decorated && ring_inside(ctx, i);
    if decorated {
        let drawn = match ctx.elements[i] {
            Content::Rule => rule(rect, frame.scale()),
            _ => rect,
        };
        let outer = ctx.around(i).is_none();
        decorate(frame, style, drawn, clip, (inside, outer));
    }

    let inner = ctx.tree.nodes[i].content_in(rect);
    match &ctx.elements[i] {
        Content::Box | Content::Rule => {}
        content @ Content::Rich { pieces, .. } => {
            let parts = crate::rich::Paint {
                theme,
                strings: &ctx.strings,
                runs: &ctx.runs,
                pieces: &ctx.pieces[pieces.start as usize..pieces.end as usize],
            };
            crate::rich::paint(frame, &parts, content, inner, clip);
        }
        Content::Text {
            text,
            font,
            color,
            lines,
            cut,
            metrics,
            align,
            selection,
            ..
        } => {
            let face = *font;
            let lines = &ctx.lines[lines.start as usize..lines.end as usize];
            let (text, direction) = cut.display(text, lines);
            let ellipsis = *cut == crate::wrap::Cut::End;
            let whole = &ctx.strings[text.start as usize..text.end as usize];
            let mut paragraphs = crate::wrap::Paragraphs::new(whole);
            // Selection background of the line at byte `a` of `strings`, top left `(x, top)`.
            let selected = (text.start + selection.start, text.start + selection.end);
            let m = frame.metrics(face);
            let line = metrics.line;
            // Draws the line `(a, b)` of `strings` at `top` and `baseline`, ending with an
            // ellipsis if `ends`: at the text's end, so on the left for right-to-left.
            let mut draw = |frame: &mut Frame<'_>, (a, b): (u32, u32), top, baseline, ends| {
                let s = &ctx.strings[a as usize..b as usize];
                let para = paragraphs.range((a - text.start) as usize);
                let para = text.start as usize + para.start..text.start as usize + para.end;
                let dir = direction.unwrap_or_else(|| paragraphs.dir((a - text.start) as usize));
                // The row as part of its paragraph, when it lies in one and that is short enough:
                // it then keeps the order the rest of the paragraph gives its letters.
                let within = para.start <= a as usize && b as usize <= para.end;
                let row = match within && para.len() <= crate::wrap::PARAGRAPH_LIMIT {
                    true => Some((
                        &ctx.strings[para.clone()],
                        a as usize - para.start..b as usize - para.start,
                    )),
                    false => None,
                };
                let marker = match ends {
                    true => frame.measure(face, crate::wrap::ELLIPSIS),
                    false => 0.0,
                };
                let (left, text_left) = crate::wrap::label_offsets(
                    *align,
                    inner.w,
                    dir,
                    || match row.clone() {
                        Some(row) => frame.measure_row(face, row, dir),
                        None => match (face.letter_spacing != 0.0).then_some(dir) {
                            Some(dir) => frame.measure_line(face, s, dir),
                            None => frame.measure(face, s),
                        },
                    },
                    marker,
                );
                let text_left = inner.x + text_left;
                let ell = crate::wrap::ELLIPSIS;
                if ends && dir.is_rtl() {
                    frame.text(face, (inner.x + left, baseline), ell, *color, clip);
                }
                let (lo, hi) = (selected.0.max(a), selected.1.min(a + s.len() as u32));
                if lo < hi {
                    let (bands, n) = match row.clone() {
                        Some(row) => spans_row(
                            frame,
                            face,
                            row,
                            dir,
                            (lo as usize - para.start)..(hi as usize - para.start),
                        ),
                        None => spans(frame, face, s, dir, (lo - a) as usize..(hi - a) as usize),
                    };
                    for &(x1, x2) in &bands[..n] {
                        let band = Rect::new(text_left + x1, top, x2 - x1, line);
                        frame.rect_clipped(band, 0.0, theme.selection, clip);
                    }
                }
                let end = match row {
                    Some(row) => {
                        frame.text_row(face, (text_left, baseline), row, dir, *color, clip)
                    }
                    None => frame.text_line(face, (text_left, baseline), s, dir, *color, clip),
                };
                if ends && !dir.is_rtl() {
                    frame.text(face, (end, baseline), ell, *color, clip);
                }
            };
            if lines.len() <= 1 {
                let top = inner.y + (inner.h - line) / 2.0;
                let baseline = baseline_of(frame, top, &m, line);
                let first = lines.first().copied().unwrap_or((text.start, text.end));
                draw(frame, first, top, baseline, ellipsis);
            } else {
                let advance = metrics.advance;
                let mut baseline = baseline_of(frame, inner.y, &m, line);
                let pad = (2.0 * ctx.scale / frame.scale()).max(2.0);
                for (i, &bytes) in lines.iter().enumerate() {
                    let top = inner.y + i as f32 * advance;
                    // A line outside what is redrawn goes without shaping.
                    let row = Rect::new(clip.x, top, clip.w, line);
                    if frame.damaged(row.inset(-pad, -pad)) {
                        draw(
                            frame,
                            bytes,
                            top,
                            baseline,
                            ellipsis && i + 1 == lines.len(),
                        );
                    }
                    baseline += advance;
                }
            }
        }
        Content::Input {
            text,
            preedit,
            converting,
            selection,
            lines,
            highlights,
            caret_at,
            scroll,
            advance,
            placeholder,
            focused,
            caret,
            size,
            mono,
        } => {
            let area = clip.intersect(inner);
            let face = if *mono {
                Font::mono(*size)
            } else {
                Font::ui(*size)
            };
            let m = frame.metrics(face);
            let line = (m.ascent + m.descent).ceil();
            let color = if *placeholder {
                theme.muted_foreground
            } else {
                theme.foreground
            };
            let strings = &ctx.strings;
            let lines = &ctx.input_lines[lines.start as usize..lines.end as usize];
            let sel = text.start + selection.start..text.start + selection.end;
            let value = &strings[text.start as usize..text.end as usize];
            let mut paragraphs = crate::wrap::Paragraphs::new(value);
            for (i, &(a, b)) in lines.iter().enumerate() {
                let top = inner.y + i as f32 * advance - scroll.1;
                if top > area.bottom() {
                    break;
                }
                if top + line < area.y {
                    continue;
                }
                let baseline = baseline_of(frame, top, &m, line);
                let s = &strings[a as usize..b as usize];
                let dir = paragraphs.dir((a - text.start) as usize);
                // A line starts where its direction puts it: flush left running left to right,
                // and inset from the left when right to left, as plain text is.
                let left = match dir.is_rtl() {
                    true => {
                        let used = frame.measure_line(face, s, dir);
                        crate::wrap::align_offset(
                            crate::style::Align::Start,
                            (inner.w - used).max(0.0),
                            dir,
                        )
                    }
                    false => 0.0,
                };
                let x0 = inner.x + left - scroll.0;
                let highlights = highlights.start as usize..highlights.end as usize;
                for (range, color) in &ctx.input_highlights[highlights] {
                    let (lo, hi) = (
                        (text.start + range.start).max(a),
                        (text.start + range.end).min(b),
                    );
                    if lo >= hi {
                        continue;
                    }
                    let (bands, n) =
                        spans(frame, face, s, dir, (lo - a) as usize..(hi - a) as usize);
                    for &(x1, x2) in &bands[..n] {
                        let band = Rect::new(x0 + x1, top, x2 - x1, line);
                        frame.rect_clipped(band, 0.0, *color, area);
                    }
                }
                // A selection crossing the line end extends, to include the newline.
                let (lo, hi) = (sel.start.max(a), sel.end.min(b));
                if *focused && !sel.is_empty() && (lo < hi || (sel.start <= b && sel.end > b)) {
                    let range = (lo.min(b) - a) as usize..(hi.max(lo) - a) as usize;
                    let (bands, n) = spans(frame, face, s, dir, range);
                    for &(x1, x2) in &bands[..n] {
                        let band = Rect::new(x0 + x1, top, x2 - x1, line);
                        frame.rect_clipped(band, 0.0, theme.selection, area);
                    }
                    if sel.end > b {
                        let tail = *size * 0.3;
                        let end = x0 + frame.caret_x(face, s, dir, s.len());
                        // The newline follows the line's last character: to its right running
                        // left to right, and to its left running right to left, where it must
                        // stay inside the text area rather than fall past its left edge.
                        let x = match dir.is_rtl() {
                            true => (end - tail).max(inner.x),
                            false => end,
                        };
                        let band = Rect::new(x, top, tail, line);
                        frame.rect_clipped(band, 0.0, theme.selection, area);
                    }
                }
                frame.text_line(face, (x0, baseline), s, dir, color, area);
                // A composition is underlined, the segment being converted more heavily.
                for (range, thickness) in [(preedit, 1.0), (converting, 2.0)] {
                    let (lo, hi) = (
                        (text.start + range.start).max(a),
                        (text.start + range.end).min(b),
                    );
                    if lo >= hi {
                        continue;
                    }
                    let (bands, n) =
                        spans(frame, face, s, dir, (lo - a) as usize..(hi - a) as usize);
                    for &(x1, x2) in &bands[..n] {
                        let underline = Rect::new(x0 + x1, baseline + 2.0, x2 - x1, thickness);
                        let underline = rule(underline, frame.scale());
                        frame.rect_clipped(underline, 0.0, theme.foreground, area);
                    }
                }
            }
            if *caret {
                let y = inner.y + caret_at.1;
                let bar = Rect::new(
                    inner.x + caret_at.0,
                    y + (line - m.ascent - m.descent) / 2.0,
                    1.5,
                    line,
                );
                frame.rect_clipped(rule(bar, frame.scale()), 0.0, theme.accent, area);
            }
        }
        Content::Check {
            checked,
            mixed,
            hover,
        } => check(frame, theme, rect, clip, (*checked, *mixed, *hover)),
        Content::Radio { on, hover } => radio(frame, theme, rect, clip, *on, *hover),
        Content::Switch {
            on,
            hover,
            press,
            thumb,
        } => switch(frame, theme, rect, clip, (*on, *hover, *press), *thumb),
        Content::Drawing { cmds, .. } => {
            let paths = (&ctx.paths, ctx.replay_path);
            for cmd in &ctx.cmds[cmds.start as usize..cmds.end as usize] {
                replay(frame, cmd, &ctx.strings, paths, (rect.x, rect.y), visible);
            }
        }
        Content::Image(bitmap) => {
            // Drawn smaller, the copy averaged to the size.
            let bitmap = ctx.images.get(bitmap, inner, frame.scale()).unwrap_or(bitmap);
            frame.bitmap_scaled(inner, bitmap.pixels(), visible);
        }
        Content::Custom { key, .. } => {
            let key = *key;
            frame.within_damage(visible, |frame| app.paint(key, frame, rect));
        }
    }
    // Over what the node draws, such as a canvas's own hover fill.
    if inside && !style.has_side_borders() {
        paint_inset_ring(frame, style, rect, clip);
    }
}

/// Strokes the ring of `style` inside the box at `rect`.
fn paint_inset_ring(frame: &mut Frame<'_>, style: &Style, rect: Rect, clip: Rect) {
    if let Some((w, color)) = style.ring {
        let middle = boxed(style, rect, frame.scale()).inset(w / 2.0, w / 2.0);
        let limit = (middle.w.min(middle.h) / 2.0).max(0.0);
        let radius = style.radius.map(|r| (r - w / 2.0).clamp(0.0, limit));
        let path = Stroke::rounded_rect(middle, radius);
        frame.stroke(&path, w, color, clip);
    }
}

/// Whether node `i` draws its ring inside: where the edge of what it is shown in would cut it, the
/// window's, as around a window button in its corner, or a scroll area's, and there is room for
/// it, which a thin line has not.
pub(crate) fn ring_inside(ctx: &Context, i: usize) -> bool {
    let node = &ctx.tree.nodes[i];
    let Some((w, _)) = node.style.ring else {
        return false;
    };
    let window = ctx.tree.nodes[0].rect;
    // A floating node escapes its parent's clip, to the window or, for a popup that may leave
    // it, to the screen.
    let bounds = ctx.outer_clip(i);
    let shown = if node.floating() {
        bounds
    } else {
        window.intersect(bounds)
    };
    // Where it is laid out, which drawing may shift while scrolling.
    let t = ctx.tree.transform_of(i);
    let laid = t.rect(node.rect);
    let w = w * t.scale;
    let outer = laid.inset(-w, -w);
    let room = laid.w >= 4.0 * w && laid.h >= 4.0 * w;
    let cut = outer.x < shown.x
        || outer.y < shown.y
        || outer.right() > shown.right()
        || outer.bottom() > shown.bottom();
    room && cut
}

/// Paints the shadow and, unless it goes `inside`, the ring around the box, whose background goes
/// on beneath a solid border if `under`.
fn decorate_outer(
    frame: &mut Frame<'_>,
    style: &Style,
    rect: Rect,
    clip: Rect,
    (inside, under): (bool, bool),
) {
    let radius = style.radius;
    let solid = frame.keeps_opaque();
    // Whether the border hides what is beneath it.
    let edge = match (style.uniform_border(), style.border_style) {
        (Some((w, color)), BorderStyle::Solid) => w <= 0.0 || color.a >= 1.0,
        _ => true,
    };
    let opaque = solid && (under || edge) && style.background.is_some_and(|c| c.a >= 1.0);
    if let Some(shadow) = style.visible_shadow()
        && let Some(caster) = shadow.caster(rect)
    {
        // Keep the original box clear even if it has no background.
        let covered = Some(frame.covered(rect, radius));
        let radii = shadow.caster_radii(rect, radius);
        let draw =
            |f: &mut Frame<'_>| f.shadow(caster, radii, shadow.blur, 0.0, shadow.color, covered);
        let shaded = || {
            style.gradient.is_some_and(|gradient| {
                let (stops, n) = gradient.stops();
                stops[..n].iter().all(|stop| stop.color.a >= 1.0)
            })
        };
        // An opaque fill covers the corners next.
        let hidden = opaque || solid && edge && shaded();
        frame.within(clip, |f| match hidden {
            true => draw(f),
            false => f.around_corners(rect, radius, draw),
        });
    }
    if let Some((w, color)) = style.ring.filter(|_| !inside) {
        let outer = Rect::new(rect.x - w, rect.y - w, rect.w + 2.0 * w, rect.h + 2.0 * w);
        if opaque || radius.max() <= 0.0 {
            // Skipping the box is enough: an opaque fill covers its corners next.
            let covered = frame.covered(rect, radius);
            let around = radius.map(|r| r + w);
            frame.within(clip, |f| f.rect_except(outer, around, color, covered));
        } else {
            // One path, so a translucent ring has no darker seams where its parts meet.
            let middle = rect.inset(-w / 2.0, -w / 2.0);
            let limit = rect.w.min(rect.h) / 2.0;
            let path = Stroke::rounded_rect(middle, radius.map(|r| r.min(limit) + w / 2.0));
            frame.stroke(&path, w, color, clip);
        }
    }
}

/// Paints a border inside `rect` within an active outer rounded clip, leaving the inner rounded
/// area untouched so its inner edge antialiases directly onto the clipped children.
fn paint_clipped_border(
    frame: &mut Frame<'_>,
    rect: Rect,
    radius: Corners,
    width: f32,
    color: Color,
    clip: Rect,
) {
    let inner = rect.inset(width, width);
    if inner.w <= 0.0 || inner.h <= 0.0 {
        frame.rect_clipped(rect, 0.0, color, clip);
        return;
    }
    let covered = frame.covered(inner, 0.0);
    frame.within(clip, |f| {
        f.rect_except(rect, 0.0, color, covered);
        f.round_corners(inner, radius.map(|r| (r - width).max(0.0)), color);
    });
}

/// Paints the box's decorations, but its ring if that goes `inside`, over what the node draws,
/// and its shadow and ring around it only if `outer`.
fn decorate(
    frame: &mut Frame<'_>,
    style: &Style,
    rect: Rect,
    clip: Rect,
    (inside, outer): (bool, bool),
) {
    let radius = style.radius;
    let scale = frame.scale();
    let rect = boxed(style, rect, scale);
    let border = style.uniform_border().map(|(w, color)| (line_width(w, scale), color));
    if outer {
        decorate_outer(frame, style, rect, clip, (inside, false));
    }
    let solid = border.filter(|_| style.border_style == BorderStyle::Solid);
    match (solid, style.background) {
        (Some((w, border)), Some(bg)) if bg.a >= 1.0 => {
            frame.within(clip, |f| f.bordered_rect(rect, radius, w, border, bg));
        }
        (Some((w, border)), bg) => {
            if let Some(bg) = bg {
                frame.rect_clipped(rect, radius, bg, clip);
            }
            if radius.max() > 0.0 {
                outline(frame, rect, radius, w, border, clip);
            } else {
                let covered = frame.covered(rect.inset(w, w), 0.0);
                frame.within(clip, |f| f.rect_except(rect, 0.0, border, covered));
            }
        }
        (None, Some(bg)) => frame.rect_clipped(rect, radius, bg, clip),
        (None, None) => {}
    }
    paint_gradient(frame, style, rect, clip, false);
    if let Some((w, color)) = border.filter(|_| solid.is_none()) {
        paint_broken_border(frame, rect, radius, (w, color, style.border_style), clip);
    }
}

/// A solid border insets the gradient. Dashes and dots are drawn over it.
fn paint_gradient(frame: &mut Frame<'_>, style: &Style, rect: Rect, clip: Rect, clipped: bool) {
    let Some(gradient) = style.gradient else {
        return;
    };
    let scale = frame.scale();
    let (inner, radius) = if style.border_style != BorderStyle::Solid {
        (rect, style.radius)
    } else if style.has_side_borders() {
        let sides = side_box(style, snap(rect, scale), scale);
        (sides.inner, sides.arcs)
    } else {
        let w = style.uniform_border().map_or(0.0, |(w, _)| line_width(w, scale));
        (rect.inset(w, w), style.radius.map(|r| (r - w).max(0.0)))
    };
    let (stops, n) = gradient.stops();
    let radius = if clipped { Corners::all(0.0) } else { radius };
    frame.fill_gradient(inner, radius, gradient.shape, &stops[..n], clip);
}

struct SideBox {
    lines: [Option<(f32, Color)>; 4],
    inner: Rect,
    radii: [f32; 4],
    arcs: Corners,
}

/// Horizontal bands own square joins. Each pair of adjacent sides shares one inner arc.
fn side_box(style: &Style, rect: Rect, scale: f32) -> SideBox {
    let lines = Side::ALL.map(|side| style.edge(side).map(|(w, c)| (line_width(w, scale), c)));
    let [top, right, bottom, left] = lines.map(|line| line.map_or(0.0, |(w, _)| w));
    let (x, y, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    let t = (y + top).min(y1);
    let b = (y1 - bottom).max(t);
    let l = (x + left).min(x1);
    let r = (x1 - right).max(l);
    let inner = Rect::new(l, t, r - l, b - t);
    let limit = rect.w.min(rect.h) / 2.0;
    let radii = style.radius.map(|v| v.clamp(0.0, limit)).to_array();
    let [tl, tr, br, bl] = radii;
    let arcs = [
        tl - top.max(left),
        tr - top.max(right),
        br - bottom.max(right),
        bl - bottom.max(left),
    ]
    .map(|v| v.max(0.0));
    SideBox {
        lines,
        inner,
        radii,
        arcs: arcs.into(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidePass {
    Inherited,
    Overrides,
    Clipped,
}

fn paint_sides(
    ctx: &Context,
    frame: &mut Frame<'_>,
    i: usize,
    rect: Rect,
    clip: Rect,
    pass: SidePass,
) {
    let style = &ctx.tree.nodes[i].style;
    let rect = snap(rect, frame.scale());
    let mut sides = side_box(style, rect, frame.scale());
    if pass != SidePass::Clipped && style.border.is_some() {
        for side in Side::ALL {
            if style.border_sides.get(side).is_some() != (pass == SidePass::Overrides) {
                sides.lines[side as usize] = None;
            }
        }
    }
    let draw = |f: &mut Frame<'_>| paint_bands(f, style, rect, clip, sides);
    if pass != SidePass::Clipped
        && style.radius.max() > 0.0
        && style.border_style == BorderStyle::Solid
    {
        frame.within_rounded(rect, style.radius, (0, 0), ctx.clips_px[i], draw);
    } else {
        draw(frame);
    }
}

fn paint_bands(frame: &mut Frame<'_>, style: &Style, rect: Rect, clip: Rect, sides: SideBox) {
    let SideBox {
        lines,
        inner,
        radii,
        arcs,
    } = sides;
    let scale = frame.scale();
    let radius = style.radius;
    let (x, y, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    let (l, t, r, b) = (inner.x, inner.y, inner.right(), inner.bottom());
    let mut draw = |side: Side, band: Rect, corner: bool| {
        let Some((w, color)) = lines[side as usize] else {
            return;
        };
        if band.w <= 0.0 || band.h <= 0.0 || color.a <= 0.0 {
            return;
        }
        if !corner && style.border_style == BorderStyle::Solid {
            frame.rect_clipped(band, 0.0, color, clip);
            return;
        }
        // Clips round outward. Keep adjoining bands on opposite sides of a pixel edge.
        let nudge = 0.25 / scale;
        let part = clip.intersect(band.inset(nudge, nudge));
        if part.w <= 0.0 || part.h <= 0.0 {
            return;
        }
        match style.border_style {
            BorderStyle::Solid => frame.within(part, |f| f.round_corners(inner, arcs, color)),
            broken => paint_broken_border(frame, rect, radius, (w, color, broken), part),
        }
    };
    draw(Side::Top, Rect::new(x, y, rect.w, t - y), false);
    draw(Side::Bottom, Rect::new(x, b, rect.w, y1 - b), false);
    draw(Side::Left, Rect::new(x, t, l - x, b - t), false);
    draw(Side::Right, Rect::new(r, t, x1 - r, b - t), false);
    if radius.max() <= 0.0 || r <= l || b <= t {
        return;
    }

    let [tl, tr, br, bl] = radii;
    // Divide each corner near the midpoint of its arc, on a whole pixel boundary.
    for (rad, horizontal, vertical, u, v) in [
        (tl, Side::Top, Side::Left, x, y),
        (tr, Side::Top, Side::Right, x1 - tr, y),
        (br, Side::Bottom, Side::Right, x1 - br, y1 - br),
        (bl, Side::Bottom, Side::Left, x, y1 - bl),
    ] {
        let corner = snap(Rect::new(u, v, rad, rad), scale).intersect(inner);
        if corner.w <= 0.0 || corner.h <= 0.0 {
            continue;
        }
        let w = if horizontal == Side::Top {
            t - y
        } else {
            y1 - b
        };
        let half = rad - (rad - w / 2.0) * std::f32::consts::FRAC_1_SQRT_2;
        let step = round_half_up(half * scale) / scale;
        let (above, below, cut) = if horizontal == Side::Top {
            (horizontal, vertical, y + step)
        } else {
            (vertical, horizontal, y1 - step)
        };
        let cut = cut.clamp(corner.y, corner.bottom());
        draw(
            above,
            Rect::new(corner.x, corner.y, corner.w, cut - corner.y),
            true,
        );
        draw(
            below,
            Rect::new(corner.x, cut, corner.w, corner.bottom() - cut),
            true,
        );
    }
}

/// Draws a dashed or dotted border inside `rect`, its pattern stretched to fit the edges evenly.
fn paint_broken_border(
    frame: &mut Frame<'_>,
    rect: Rect,
    radius: Corners,
    (width, color, kind): (f32, Color, BorderStyle),
    clip: Rect,
) {
    let middle = rect.inset(width / 2.0, width / 2.0);
    if width <= 0.0 || middle.w <= 0.0 || middle.h <= 0.0 {
        return;
    }
    let limit = middle.w.min(middle.h) / 2.0;
    let radius = radius.map(|r| (r - width / 2.0).clamp(0.0, limit));
    let arcs: f32 = radius.to_array().iter().sum();
    let length = 2.0 * (middle.w + middle.h) - (2.0 - std::f32::consts::FRAC_PI_2) * arcs;
    let (period, cap) = match kind {
        BorderStyle::Dotted => (2.0 * width, LineCap::Round),
        _ => (6.0 * width, LineCap::Butt),
    };
    // A whole number of periods, so the pattern does not break where the outline starts.
    let period = length / (length / period).round().max(1.0);
    let dashes = match kind {
        BorderStyle::Dotted => [0.0, period],
        _ => [period / 2.0, period / 2.0],
    };
    let style = StrokeStyle::new(width).cap(cap).dash(&dashes, 0.0);
    frame.stroke_rounded(middle, radius, style, color, clip);
}

/// Strokes `width` inside a rounded rect, leaving the inside clear, each pixel once so that a
/// translucent border has no darker seams: the sides between the corners, and in each corner's
/// square an arc, or a square rounded outside where the radius is under `width`. The squares end
/// on whole physical pixels, where the sides start.
fn outline(
    frame: &mut Frame<'_>,
    rect: Rect,
    radius: Corners,
    width: f32,
    color: Color,
    clip: Rect,
) {
    let limit = (rect.w / 2.0).min(rect.h / 2.0);
    if width >= limit {
        return frame.rect_clipped(rect, radius, color, clip);
    }
    let radius = radius.map(|r| r.clamp(0.0, limit));
    let scale = frame.scale();
    // Toward the corner, so that a side takes over before its arc ends.
    let (before, after) = (
        |v: f32| (v * scale).floor() / scale,
        |v: f32| (v * scale).ceil() / scale,
    );
    // A quarter of a physical pixel, so a clip on a pixel edge rounds to it.
    let nudge = 0.25 / scale;
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    let [tl, tr, br, bl] = radius.to_array();
    let reach = |r: f32| r.max(width);
    let (left, right) = (before(x0 + reach(tl)), after(x1 - reach(tr)));
    let (left_b, right_b) = (before(x0 + reach(bl)), after(x1 - reach(br)));
    let (top, bottom) = (before(y0 + reach(tl)), after(y1 - reach(bl)));
    let (top_r, bottom_r) = (before(y0 + reach(tr)), after(y1 - reach(br)));
    for edge in [
        Rect::new(left, y0, right - left, width),
        Rect::new(left_b, y1 - width, right_b - left_b, width),
        Rect::new(x0, top, width, bottom - top),
        Rect::new(x1 - width, top_r, width, bottom_r - top_r),
    ] {
        frame.rect_clipped(edge, 0.0, color, clip);
    }
    let quarter = std::f32::consts::FRAC_PI_2;
    let out = width + 1.0;
    // Each corner: its radius, the arc's center and start, and its square, reaching outward.
    for (r, (cx, cy), from, (a, b, c, d), corner) in [
        (
            tl,
            (x0 + tl, y0 + tl),
            -2.0 * quarter,
            (x0 - out, y0 - out, left, top),
            0,
        ),
        (
            tr,
            (x1 - tr, y0 + tr),
            -quarter,
            (right, y0 - out, x1 + out, top_r),
            1,
        ),
        (
            br,
            (x1 - br, y1 - br),
            0.0,
            (right_b, bottom_r, x1 + out, y1 + out),
            2,
        ),
        (
            bl,
            (x0 + bl, y1 - bl),
            quarter,
            (x0 - out, bottom, left_b, y1 + out),
            3,
        ),
    ] {
        let square = Rect::new(
            a + nudge,
            b + nudge,
            c - a - 2.0 * nudge,
            d - b - 2.0 * nudge,
        );
        let square = clip.intersect(square);
        if r >= width {
            let arc = Stroke::Arc(cx, cy, r - width / 2.0, from, from + quarter);
            frame.stroke(&[arc], width, color, square);
        } else {
            // All border: the square of the corner, rounded on its outer corner only.
            let mut radii = [0.0; 4];
            radii[corner] = r;
            frame.rect_clipped(rect, radii, color, square);
        }
    }
}

/// The edge of a checkbox or radio: stronger under the pointer, then the accent as it fills.
fn choice_edge(theme: &Ink, on: f32, hover: f32) -> Color {
    let off = theme.border_strong.mix(theme.muted_foreground, 0.5 * hover);
    off.mix(theme.accent.mix(theme.accent_hover, hover), on)
}

/// `checked` (0–1) fades in the fill and mark.
fn check(
    frame: &mut Frame<'_>,
    theme: &Ink,
    rect: Rect,
    clip: Rect,
    (checked, mixed, hover): (f32, f32, f32),
) {
    let r = theme.radius_sm;
    frame.rect_clipped(rect, r, choice_edge(theme, checked, hover), clip);
    let fill = theme.accent.mix(theme.accent_hover, hover);
    frame.rect_clipped(
        rect.inset(1.0, 1.0),
        r - 1.0,
        theme.surface.mix(fill, checked),
        clip,
    );
    if checked > 0.0 {
        let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
        let mark = [
            Stroke::Line(x + 0.27 * w, y + 0.52 * h, x + 0.44 * w, y + 0.69 * h),
            Stroke::Line(x + 0.44 * w, y + 0.69 * h, x + 0.74 * w, y + 0.33 * h),
        ];
        let ink = theme.accent_foreground;
        if mixed < 1.0 {
            frame.stroke(&mark, 1.8, ink.alpha(checked * (1.0 - mixed)), clip);
        }
        if mixed > 0.0 {
            let dash = [Stroke::Line(
                x + 0.28 * w,
                y + 0.5 * h,
                x + 0.72 * w,
                y + 0.5 * h,
            )];
            frame.stroke(&dash, 1.8, ink.alpha(checked * mixed), clip);
        }
    }
}

/// `on` (0–1) fades in the fill and dot.
fn radio(frame: &mut Frame<'_>, theme: &Ink, rect: Rect, clip: Rect, on: f32, hover: f32) {
    let r = rect.h / 2.0;
    frame.rect_clipped(rect, r, choice_edge(theme, on, hover), clip);
    let fill = theme.surface.mix(theme.accent.mix(theme.accent_hover, hover), on);
    frame.rect_clipped(rect.inset(1.0, 1.0), r - 1.0, fill, clip);
    if on > 0.0 {
        let d = rect.h * 0.38 * on;
        let dot = Rect::new(
            rect.x + (rect.w - d) / 2.0,
            rect.y + (rect.h - d) / 2.0,
            d,
            d,
        );
        frame.rect_clipped(dot, d / 2.0, theme.accent_foreground, clip);
    }
}

/// `on` (0–1) moves the knob and blends the track.
fn switch(
    frame: &mut Frame<'_>,
    theme: &Ink,
    rect: Rect,
    clip: Rect,
    (on, hover, press): (f32, f32, f32),
    thumb: Color,
) {
    // The track deepens under the pointer.
    let off = theme.border_strong.mix(theme.muted_foreground, 0.3 * hover);
    let track = off.mix(theme.accent.mix(theme.accent_hover, hover), on);
    frame.rect_clipped(rect, rect.h / 2.0, track, clip);
    // Held, the knob stretches along its way, as if about to move.
    let inset = rect.h * 0.1;
    let d = rect.h - 2.0 * inset;
    let travel = rect.w - rect.h;
    let stretch = (2.0 * inset).min(travel) * press;
    let x = rect.x + inset + on * (travel - stretch);
    let knob = Rect::new(x, rect.y + inset, d + stretch, d);
    let blur = inset.min(2.0);
    frame.within(clip, |f| {
        f.shadow(
            knob,
            d / 2.0,
            blur,
            blur / 2.0,
            Color::hex(0).alpha(0.18),
            None,
        )
    });
    frame.rect_clipped(knob, d / 2.0, thumb, clip);
}

/// Replays `cmd` offset by the canvas origin.
fn replay(
    frame: &mut Frame<'_>,
    cmd: &Cmd,
    strings: &str,
    (paths, replay_path): (&PathList, Option<ReplayPath>),
    (ox, oy): (f32, f32),
    clip: Rect,
) {
    match *cmd {
        Cmd::Rect {
            rect,
            color,
            radius,
        } => {
            frame.rect_clipped(
                Rect::new(rect.x + ox, rect.y + oy, rect.w, rect.h),
                radius,
                color,
                clip,
            );
        }
        Cmd::Line {
            from,
            to,
            width,
            color,
        } => {
            frame.stroke(
                &[Stroke::Line(from.0 + ox, from.1 + oy, to.0 + ox, to.1 + oy)],
                width,
                color,
                clip,
            );
        }
        Cmd::Circle {
            center,
            radius,
            width,
            color,
        } => {
            frame.stroke(
                &[Stroke::Circle(center.0 + ox, center.1 + oy, radius)],
                width,
                color,
                clip,
            );
        }
        Cmd::Text {
            at,
            text,
            font,
            color,
        } => {
            let m = frame.metrics(font);
            let s = &strings[text.0 as usize..text.1 as usize];
            let baseline = baseline_of(frame, at.1 + oy, &m, m.ascent + m.descent);
            frame.text(font, (at.0 + ox, baseline), s, color, clip);
        }
        Cmd::Icon { name, rect, color } => {
            // Snap to physical pixels: sharper lines and one shared mask per icon.
            let scale = frame.scale();
            let snap = |v: f32| round_half_up(v * scale) / scale;
            let rect = Rect::new(snap(rect.x + ox), snap(rect.y + oy), rect.w, rect.h);
            let shapes = Shapes::of(name, rect, scale);
            frame.stroke(shapes.as_slice(), shapes.width(), color, clip);
        }
        Cmd::Path { index, .. } => {
            if let Some(draw) = replay_path {
                draw(paths, index, frame, (ox, oy), clip);
            }
        }
    }
}

/// Returns the selection's x spans in a line, at most [`SPANS`]; the rest are not drawn.
pub(crate) fn spans(
    frame: &mut Frame<'_>,
    face: Font,
    s: &str,
    dir: Direction,
    range: std::ops::Range<usize>,
) -> ([(f32, f32); SPANS], usize) {
    let mut bands = [(0.0, 0.0); SPANS];
    let mut n = 0;
    frame.selection_spans(face, s, dir, range, |x1, x2| {
        if n < SPANS {
            bands[n] = (x1, x2);
            n += 1;
        }
    });
    (bands, n)
}

/// Returns the selection's x spans in a row `row` of the paragraph `text`, at most [`SPANS`].
pub(crate) fn spans_row(
    frame: &mut Frame<'_>,
    face: Font,
    (text, row): (&str, std::ops::Range<usize>),
    dir: Direction,
    range: std::ops::Range<usize>,
) -> ([(f32, f32); SPANS], usize) {
    let mut bands = [(0.0, 0.0); SPANS];
    let mut n = 0;
    frame.selection_spans_row(face, (text, row), dir, range, |x1, x2| {
        if n < SPANS {
            bands[n] = (x1, x2);
            n += 1;
        }
    });
    (bands, n)
}

/// More direction changes in one line are very rare.
pub(crate) const SPANS: usize = 16;

/// Returns the baseline of text in a line box `line` tall that starts at `top`, on a physical
/// pixel; see [`baseline_in`].
///
/// A whole logical pixel would be sharp too, but on a dense screen it moves the text up or down
/// by half a pixel depending on where the box happens to start, and off the icon beside it.
pub(crate) fn baseline_of(frame: &Frame<'_>, top: f32, m: &cpui_render::Metrics, line: f32) -> f32 {
    let scale = frame.scale();
    round_half_up((top + baseline_in(m, line)) * scale) / scale
}

/// Rounds a position in physical pixels half up, as the renderer does: halves rounded away from
/// zero would put content one pixel off after it scrolls across the window's top or left edge.
pub(crate) fn round_half_up(v: f32) -> f32 {
    let floor = v.floor();
    if v - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// Physical pixel edges `(x0, y0, x1, y1)`.
pub(crate) type Pixels = (i32, i32, i32, i32);

/// The thickness of a line `width` logical pixels thick at `scale`, in logical pixels: whole
/// physical pixels, so that lines of one width look alike wherever they are. At least one, and
/// else rounded down, as borders are on the web.
pub(crate) fn line_width(width: f32, scale: f32) -> f32 {
    if width > 0.0 {
        // Not one less for a product a hair under a whole number.
        (width * scale + 0.001).floor().max(1.0) / scale
    } else {
        width
    }
}

/// A line as thick as the shorter side of `rect`, on whole physical pixels at `scale`.
pub(crate) fn rule(rect: Rect, scale: f32) -> Rect {
    let mut line = snap(rect, scale);
    if rect.w > rect.h {
        line.h = line_width(rect.h, scale);
    } else {
        line.w = line_width(rect.w, scale);
    }
    line
}

/// Where a box in `rect` is drawn: one with a border on whole physical pixels, so that its border
/// is as thick on every side. Layout and input keep `rect`.
pub(crate) fn boxed(style: &Style, rect: Rect, scale: f32) -> Rect {
    if style.has_border() {
        snap(rect, scale)
    } else {
        rect
    }
}

/// `rect` on the physical pixels it fills at `scale`.
fn snap(rect: Rect, scale: f32) -> Rect {
    let (x0, y0, x1, y1) = pixels(rect, scale);
    let logical = |v: i32| v as f32 / scale;
    Rect::new(logical(x0), logical(y0), logical(x1 - x0), logical(y1 - y0))
}

/// The physical pixels `rect` fills, each edge rounded as the renderer rounds them.
pub(crate) fn pixels(rect: Rect, scale: f32) -> Pixels {
    let edge = |v: f32| round_half_up(v * scale) as i32;
    (
        edge(rect.x),
        edge(rect.y),
        edge(rect.right()),
        edge(rect.bottom()),
    )
}

/// The physical pixels a clip `rect` keeps: those it covers even in part, as the renderer clips.
pub(crate) fn clip_pixels(rect: Rect, scale: f32) -> Pixels {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return (0, 0, 0, 0);
    }
    let (x0, y0) = ((rect.x * scale).floor(), (rect.y * scale).floor());
    let (x1, y1) = (
        (rect.right() * scale).ceil(),
        (rect.bottom() * scale).ceil(),
    );
    (x0 as i32, y0 as i32, x1 as i32, y1 as i32)
}

/// Returns where the baseline lies in a line box `line` tall, from its top: where the capital
/// letters are in the middle of the box.
///
/// The middle of ascent and descent is not the middle of what is seen: fonts leave more room
/// above capitals than below the baseline, each by its own amount, so text would sit low and
/// beside an icon or a checkbox look off by a pixel. Han characters land in the middle too.
pub(crate) fn baseline_in(m: &cpui_render::Metrics, line: f32) -> f32 {
    match m.cap_height > 0.0 {
        true => (line + m.cap_height) / 2.0,
        // A font without capitals: the middle of its ascent and descent.
        false => (line - m.ascent - m.descent) / 2.0 + m.ascent,
    }
}

/// Outlines the focused widget and names it by id, role and bounds, over the frame it was drawn
/// in.
pub(crate) fn inspect(ctx: &Context, frame: &mut Frame<'_>) {
    let Some(id) = ctx.focus else {
        return;
    };
    let Some((rect, _)) = ctx.rects_of(id) else {
        return;
    };
    let clip = frame.bounds();
    let rect = rect.intersect(clip);
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let accent = ctx.theme.accent;
    let width = 1.5;
    for edge in [
        Rect::new(rect.x, rect.y, rect.w, width),
        Rect::new(rect.x, rect.bottom() - width, rect.w, width),
        Rect::new(rect.x, rect.y, width, rect.h),
        Rect::new(rect.right() - width, rect.y, width, rect.h),
    ] {
        frame.rect_clipped(edge, 0.0, accent, clip);
    }
    let role = ctx.role_of(id).map_or_else(|| "unknown".to_owned(), |role| format!("{role:?}"));
    let face = Font::ui(11.0);
    let m = frame.metrics(face);
    let text = format!(
        "{id:?} {role} {:.0}×{:.0} at {:.0},{:.0}",
        rect.w, rect.h, rect.x, rect.y
    );
    let text_width = frame.measure_line(face, &text, Direction::Ltr);
    let height = m.ascent + m.descent;
    let top = (rect.y - height - 4.0).max(clip.y);
    let band = Rect::new(rect.x, top, text_width + 6.0, height + 4.0);
    frame.rect_clipped(band, 3.0, ctx.theme.foreground, clip);
    frame.text_line(
        face,
        (rect.x + 3.0, top + 2.0 + m.ascent),
        &text,
        Direction::Ltr,
        ctx.theme.background,
        clip,
    );
}
