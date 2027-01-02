//! Editing a text input: where characters are, and what the pointer, touch and keys do to the
//! text and its caret.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;

use cpui_render::{Color, Direction, Font, FontKind, FontSystem, Rect};
use unicode_bidi::BidiClass;
use unicode_segmentation::UnicodeSegmentation as _;

use crate::context::Context;
use crate::context::EditCommand;
use crate::context::touch::move_end;
use crate::edit::{self, Affinity, Cursor, History, Join};
use crate::element::Content;
use crate::id::Id;
use crate::input::Key;
use crate::ui::{Response, Ui};
use crate::wrap::{LabelMeasure, LineBox, Wrapped};

pub(super) const DOT: &str = "•";

/// The room the caret takes after its position.
pub(super) const CARET: f32 = 2.0;

/// Keeps hit testing and caret movement within the current text.
fn clamp_scroll((x, y): (f32, f32), view: (f32, f32), extent: (f32, f32)) -> (f32, f32) {
    let clamp = |offset: f32, view: f32, extent: f32| offset.min((extent - view).max(0.0)).max(0.0);
    (clamp(x, view.0, extent.0), clamp(y, view.1, extent.1))
}

/// Runs `f` on one dot per character of `value`. The dots are kept between calls, so a value
/// that stays allocates nothing, unless it is longer than any password.
// Clippy asks for the `const` that is there when it builds for Android.
#[allow(clippy::missing_const_for_thread_local)]
pub(super) fn masked<R>(value: &str, f: impl FnOnce(&str) -> R) -> R {
    const KEPT: usize = 4096;
    thread_local! {
        static DOTS: RefCell<String> = const { RefCell::new(String::new()) };
    }
    let len = value.chars().count() * DOT.len();
    if len > KEPT {
        return f(&DOT.repeat(len / DOT.len()));
    }
    DOTS.with_borrow_mut(|dots| {
        while dots.len() < len {
            dots.push_str(DOT);
        }
    });
    DOTS.with_borrow(|dots| f(&dots[..len]))
}

/// Whether `text[start..end]` is drawn in bidi order: in a right-to-left paragraph, or with
/// right-to-left letters. Elsewhere visual and logical order agree.
fn bidi(text: &str, (start, end): (usize, usize)) -> bool {
    let line = &text[start..end];
    crate::wrap::paragraph_dir(text, start).is_rtl()
        || (!line.is_ascii()
            && line.chars().any(|c| {
                matches!(
                    unicode_bidi::bidi_class(c),
                    BidiClass::R | BidiClass::AL | BidiClass::RLE | BidiClass::RLO | BidiClass::RLI
                )
            }))
}

pub(super) struct Layout<'r> {
    pub(super) fonts: &'r FontSystem,
    pub(super) face: Font,
    pub(super) line_box: LineBox,
    /// Width of the text area a line is placed in, in logical pixels.
    pub(super) area_width: f32,
    /// Measured as dots; positions remain byte positions in the real text.
    pub(super) password: bool,
    /// Lines wrap between any two characters.
    pub(super) anywhere: bool,
}

impl Layout<'_> {
    /// The line `pos` is on: the last one starting at or before it.
    fn line_of(lines: &[(usize, usize)], pos: usize) -> usize {
        lines.partition_point(|&(start, _)| start <= pos).saturating_sub(1)
    }

    /// The row a caret at `pos` is drawn on, where a soft wrap shares `pos` between two rows: the
    /// earlier one for an `affinity` of `RowEnd`, otherwise the later one as `line_of`.
    fn row_of(lines: &[(usize, usize)], pos: usize, affinity: Affinity) -> usize {
        let row = Self::line_of(lines, pos);
        match affinity == Affinity::RowEnd && row > 0 && lines[row - 1].1 == pos {
            true => row - 1,
            false => row,
        }
    }

    fn shown_width(&self, text: &str) -> f32 {
        let measure = |s: &str| self.fonts.measure(self.face, s);
        if self.password {
            masked(text, measure)
        } else {
            measure(text)
        }
    }

    /// How far `line`, drawn in `dir`, is inset from the text area's left edge: nothing running
    /// left to right, and the room its line leaves when it runs right to left.
    fn align_left(&self, line: &str, dir: Direction) -> f32 {
        if !dir.is_rtl() {
            return 0.0;
        }
        let used = self.fonts.measure_line(self.face, line, dir);
        crate::wrap::align_offset(
            crate::style::Align::Start,
            (self.area_width - used).max(0.0),
            dir,
        )
    }

    /// Moves to the next visual grapheme or word in the direction of the key, from `pos` drawn
    /// against its `affinity` side. Returns the new position and the side its caret is drawn
    /// against.
    fn horizontal(
        &self,
        text: &str,
        lines: &[(usize, usize)],
        (pos, affinity): (usize, Affinity),
        right: bool,
        word: bool,
    ) -> (usize, Affinity) {
        let mut row = Self::row_of(lines, pos, affinity);
        // A row drawn in logical order moves logically, as long as the caret stays on it or lands
        // on another such row; otherwise it must enter that row by its painted edge.
        let visual = |row: usize| bidi(text, lines[row]);
        if self.password || !visual(row) {
            let next = match (right, word) {
                (true, true) => edit::next_word(text, pos),
                (false, true) => edit::prev_word(text, pos),
                (true, false) => edit::next_grapheme(text, pos),
                (false, false) => edit::prev_grapheme(text, pos),
            };
            let landed = Self::line_of(lines, next);
            if self.password || landed == row || !visual(landed) {
                return (next, Affinity::Before);
            }
        }

        // Whether a line break, not a soft wrap, separates row `r` from the next.
        let broken = |r: usize| text[lines[r].1..lines[r + 1].0].contains(['\n', '\r']);
        // The first and last rows of the paragraph row `r` is in.
        let paragraph = |r: usize| {
            let (mut first, mut last) = (r, r);
            while first > 0 && !broken(first - 1) {
                first -= 1;
            }
            while last + 1 < lines.len() && !broken(last) {
                last += 1;
            }
            (first, last)
        };
        // Right moves down the text when the text starts left to right, and up otherwise.
        let ahead = right != crate::wrap::paragraph_dir(text, 0).is_rtl();
        // On the caret's row, start from where it is painted; on the next rows, from the edge
        // the caret enters by, so that the nearest stop is the one painted closest to that edge.
        let mut from = None;
        loop {
            let (start, end) = lines[row];
            let line = &text[start..end];
            let dir = crate::wrap::paragraph_dir(text, start);
            let at = pos.clamp(start, end) - start;
            let x = from.unwrap_or_else(|| self.caret_x(line, dir, at, affinity));
            // A soft wrap shares its offset between two rows, and the caret there is painted on
            // the following one, wherever that row's bidi order puts it: reach it only by entering
            // that row. Nor does entering a row land on the caret's own offset.
            let shared = lines.get(row + 1).is_some_and(|next| next.0 == end);
            let skip =
                |i: usize| (shared && i == line.len()) || (from.is_some() && start + i == pos);
            if let Some((next, side)) = self.visual_neighbor(line, dir, x, right, word, skip) {
                return (start + next, side);
            }
            // An empty line has no stops to compare but its start.
            if from.is_some() && line.is_empty() && start != pos {
                return (start, Affinity::Before);
            }
            // Within a paragraph the key goes on to the row its direction leads to.
            let down = right != dir.is_rtl();
            let within = if down {
                (row + 1 < lines.len() && !broken(row)).then(|| row + 1)
            } else {
                (row > 0 && !broken(row - 1)).then(|| row - 1)
            };
            row = match within {
                Some(next) => next,
                // At the paragraph's end it moves to the next paragraph in the text's direction,
                // whatever that paragraph's own direction, so paragraphs of both directions
                // cannot send the caret back and forth. It enters by the end from which the key
                // crosses that paragraph.
                None => {
                    let (first, last) = paragraph(row);
                    let next = if ahead {
                        Some(last + 1)
                    } else {
                        first.checked_sub(1)
                    };
                    let Some(next) = next.filter(|&next| next < lines.len()) else {
                        return (pos, affinity);
                    };
                    let (first, last) = paragraph(next);
                    let dir = crate::wrap::paragraph_dir(text, lines[next].0);
                    if right != dir.is_rtl() { first } else { last }
                }
            };
            from = Some(if right {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            });
        }
    }

    /// The stop nearest `from` in the direction of the key, and the side its caret is drawn
    /// against.
    ///
    /// Each boundary of `line` is a stop against the character before it and one against the
    /// character after it. They are drawn apart where those characters are, as where the
    /// direction changes, and there every place on screen is a stop. Where two stops share a
    /// place, the key stops against the character it just crossed, on that character's far side.
    fn visual_neighbor(
        &self,
        line: &str,
        dir: Direction,
        from: f32,
        right: bool,
        word: bool,
        skip: impl Fn(usize) -> bool,
    ) -> Option<(usize, Affinity)> {
        const SAME: f32 = 1.0 / 1024.0;
        let mut stops = if word {
            let mut stops = vec![0];
            stops.extend(
                line.split_word_bound_indices()
                    .filter(|(_, part)| part.chars().any(char::is_alphanumeric))
                    .map(|(i, part)| {
                        if right != Direction::of(part).is_rtl() {
                            i + part.len()
                        } else {
                            i
                        }
                    }),
            );
            stops.sort_unstable();
            stops.dedup();
            stops
        } else {
            line.grapheme_indices(true).map(|(i, _)| i).collect()
        };
        stops.push(line.len());
        stops.retain(|&i| !skip(i));
        // The nearest stop: its x, whether it is on the far side of its character, and itself.
        let mut best: Option<(f32, bool, usize, Affinity)> = None;
        self.fonts.clusters(self.face, line, dir, |cluster| {
            let (a, b) = (cluster.range.start, cluster.range.end);
            let first = stops.partition_point(|&i| i < a);
            let last = stops.partition_point(|&i| i <= b);
            let count = line[a..b].graphemes(true).count().max(1);
            for &i in &stops[first..last] {
                // A cluster's start is against it, its end and inner boundaries before them.
                let side = if i == a && a < b {
                    Affinity::After
                } else {
                    Affinity::Before
                };
                // Split it as the shaper does, by grapheme cluster, so a caret inside a
                // multi-codepoint cluster lands where the cluster's own edge puts it.
                let fraction = line[a..i].graphemes(true).count() as f32 / count as f32;
                let fraction = if cluster.rtl {
                    1.0 - fraction
                } else {
                    fraction
                };
                let x = cluster.x + cluster.width * fraction;
                if (if right { x - from } else { from - x }) <= SAME {
                    continue;
                }
                let far = if right {
                    x >= cluster.x + cluster.width - SAME
                } else {
                    x <= cluster.x + SAME
                };
                let better = best.is_none_or(|(best_x, best_far, ..)| {
                    let nearer = if right {
                        x < best_x - SAME
                    } else {
                        x > best_x + SAME
                    };
                    nearer || ((x - best_x).abs() <= SAME && far && !best_far)
                });
                if better {
                    best = Some((x, far, i, side));
                }
            }
        });
        best.map(|(.., i, side)| (i, side))
    }

    /// The caret x at byte `at` of `line`, drawn against its `affinity` side.
    fn caret_x(&self, line: &str, dir: Direction, at: usize, affinity: Affinity) -> f32 {
        if affinity == Affinity::After && at < line.len() {
            let mut after = None;
            self.fonts.clusters(self.face, line, dir, |cluster| {
                if cluster.range.start == at {
                    after = Some(match cluster.rtl {
                        true => cluster.x + cluster.width,
                        false => cluster.x,
                    });
                }
            });
            if let Some(x) = after {
                return x;
            }
        }
        self.fonts.caret_x(self.face, line, dir, at)
    }

    /// The position of `pos`, drawn against its `affinity` side, from the text area's top left,
    /// before scrolling.
    fn point(
        &self,
        text: &str,
        lines: &[(usize, usize)],
        (pos, affinity): (usize, Affinity),
    ) -> (f32, f32) {
        if self.password {
            let at = text[..pos.min(text.len())].chars().count() * DOT.len();
            let x = masked(text, |dots| {
                self.fonts.caret_x(self.face, dots, crate::wrap::paragraph_dir(dots, 0), at)
            });
            return (x, 0.0);
        }
        let i = Self::row_of(lines, pos, affinity);
        let (start, end) = lines[i];
        let dir = crate::wrap::paragraph_dir(text, start);
        let at = pos.clamp(start, end) - start;
        let line = &text[start..end];
        let left = self.align_left(line, dir);
        (
            left + self.caret_x(line, dir, at, affinity),
            i as f32 * self.line_box.advance,
        )
    }

    /// The byte position nearest `(x, y)`, from the text area's top left, before scrolling, and
    /// the side whose caret is drawn nearer.
    fn offset(
        &self,
        text: &str,
        lines: &[(usize, usize)],
        (x, y): (f32, f32),
    ) -> (usize, Affinity) {
        if self.password {
            let pos = masked(text, |dots| {
                let dir = crate::wrap::paragraph_dir(dots, 0);
                let at = self.fonts.index_at(self.face, dots, dir, x);
                let mut remaining = at / DOT.len();
                // Several dots can represent one grapheme. At the middle dot boundary,
                // use the pointer's actual side of it, before rounding to a dot.
                for (start, grapheme) in text.grapheme_indices(true) {
                    let count = grapheme.chars().count();
                    if remaining < count {
                        let left = remaining * 2 < count
                            || remaining * 2 == count
                                && x < self.fonts.caret_x(self.face, dots, dir, at);
                        return if left { start } else { start + grapheme.len() };
                    }
                    remaining -= count;
                }
                text.len()
            });
            return (pos, Affinity::Before);
        }
        let i = ((y / self.line_box.advance).floor().max(0.0) as usize).min(lines.len() - 1);
        let (start, end) = lines[i];
        let (line, dir) = (&text[start..end], crate::wrap::paragraph_dir(text, start));
        // A right-to-left line is drawn inset from the left edge; measure from where it starts.
        let x = x - self.align_left(line, dir);
        let at = self.fonts.index_at(self.face, line, dir, x);
        // Past the end of a row that a soft wrap continues, the caret stays on that row.
        let wrapped = at == line.len() && lines.get(i + 1).is_some_and(|next| next.0 == end);
        // Where the direction changes, the position nearest `x` may be drawn against the
        // character after it.
        let side = if wrapped {
            Affinity::RowEnd
        } else if bidi(text, (start, end)) {
            let before = self.caret_x(line, dir, at, Affinity::Before);
            let after = self.caret_x(line, dir, at, Affinity::After);
            if (x - after).abs() < (x - before).abs() {
                Affinity::After
            } else {
                Affinity::Before
            }
        } else {
            Affinity::Before
        };
        (start + at, side)
    }
}

/// Returns `text` as typed or pasted into the input: line breaks become spaces in a single line.
fn flatten(text: &str, multiline: bool) -> Cow<'_, str> {
    if multiline || !text.contains(['\n', '\r']) {
        text.into()
    } else {
        text.replace(['\n', '\r'], " ").into()
    }
}

/// An input method's composition in the text laid out with it, in bytes of that text.
pub(super) struct Composition {
    pub(super) range: Range<usize>,
    /// The segment being converted, empty where there is none; the caret is at its end.
    pub(super) converting: Range<usize>,
}

/// The text, caret and layout of an input being edited this frame.
pub(super) struct Editor<'v, 'r> {
    pub(super) id: Id,
    pub(super) value: &'v mut String,
    pub(super) cursor: Cursor,
    /// The column a run of Up and Down keys keeps, in logical pixels; `None` until one is pressed
    /// and after any other move or edit.
    pub(super) goal: Option<f32>,
    /// Byte ranges of the lines; one without wrapping.
    pub(super) lines: Vec<(usize, usize)>,
    /// What a multiline input's `lines` were wrapped from, kept between frames.
    pub(super) wrapped: Wrapped,
    pub(super) layout: Layout<'r>,
    /// The width lines wrap at, for a multiline input.
    pub(super) wrap: Option<f32>,
    pub(super) multiline: bool,
    pub(super) reject_multiline_paste: bool,
    /// Scrolls across: a single line, or lines that are not wrapped.
    pub(super) across: bool,
    pub(super) read_only: bool,
    pub(super) max_length: Option<usize>,
}

impl<'v> Editor<'v, '_> {
    /// Lays out the composition `preedit`, with the input method's cursor in it, in the text as
    /// committing it would leave it, so that it wraps and scrolls with the rest. That text goes
    /// in `shown`, which the editor shows from here on instead of its value.
    pub(super) fn compose(
        &mut self,
        shown: &'v mut String,
        (preedit, cursor): (&str, Option<(usize, usize)>),
        highlights: &mut [(Range<u32>, Color)],
    ) -> Composition {
        let replaced = self.cursor.selection();
        shown.clear();
        shown.push_str(&self.value[..replaced.start]);
        shown.push_str(preedit);
        shown.push_str(&self.value[replaced.end..]);
        // Without a valid cursor of its own, the caret follows the composition.
        let (from, to) = cursor
            .filter(|&(a, b)| a <= b && preedit.is_char_boundary(a) && preedit.is_char_boundary(b))
            .unwrap_or((preedit.len(), preedit.len()));
        let (start, end) = (replaced.start, replaced.end);
        // Highlights after the composition move with the text they mark.
        let moved = |pos: u32| match pos as usize {
            at if at <= start => pos,
            at if at >= end => (at - end + start + preedit.len()) as u32,
            _ => start as u32,
        };
        for (range, _) in highlights {
            *range = moved(range.start)..moved(range.end);
        }
        self.value = shown;
        self.cursor = Cursor::at(start + to);
        self.goal = None;
        self.relayout();
        Composition {
            range: start..start + preedit.len(),
            converting: start + from..start + to,
        }
    }

    /// Splits the text into lines again, after it changed. A multiline input wraps again only
    /// the paragraphs that changed since its last frame.
    pub(super) fn relayout(&mut self) {
        let Some(width) = self.wrap else {
            self.lines.clear();
            self.lines.push((0, self.value.len()));
            return;
        };
        // An edit or a new value from the app can join CR and LF around a caret.
        // Put it where the row ends, leaving explicit byte selections untouched.
        let at = self.cursor.caret;
        if !self.cursor.has_selection()
            && at > 0
            && self.value.as_bytes().get(at - 1..=at) == Some(b"\r\n")
        {
            self.cursor = Cursor::at(at - 1);
        }
        let layout = &self.layout;
        // The size, which is positive, with the font in its sign.
        let face = layout.face.size.to_bits() | u32::from(layout.face.kind == FontKind::Mono) << 31;
        let fonts = layout.fonts;
        let measure = (face, fonts.revision());
        let mut width_of = LabelMeasure::new(fonts, layout.face, self.value);
        width_of.anywhere = layout.anywhere;
        self.wrapped.measured = self.across;
        (self.wrapped).rewrap(self.value, width, measure, width_of, &mut self.lines);
    }

    /// The position of `pos` from the text area's top left, before scrolling.
    pub(super) fn point(&self, pos: usize) -> (f32, f32) {
        self.inside(self.layout.point(self.value, &self.lines, (pos, Affinity::Before)))
    }

    /// The position of the caret, drawn against its side, from the text area's top left.
    pub(super) fn caret_point(&self) -> (f32, f32) {
        let Cursor {
            caret, affinity, ..
        } = self.cursor;
        self.inside(self.layout.point(self.value, &self.lines, (caret, affinity)))
    }

    /// Keeps a position of a wrapped input at its right edge, which spaces at the end of a line
    /// hang past.
    fn inside(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let edge = self.wrap.map_or(f32::INFINITY, |width| (width - CARET).max(0.0));
        (x.min(edge), y)
    }

    /// The byte position nearest `at`, from the text area's top left, before scrolling, and the
    /// side its caret is drawn against.
    fn offset(&self, at: (f32, f32)) -> (usize, Affinity) {
        self.layout.offset(self.value, &self.lines, at)
    }

    /// Replaces `range` of the text with `insert`, puts the caret after it and records the change
    /// in the input's undo history.
    pub(super) fn replace(
        &mut self,
        ctx: &mut Context,
        range: Range<usize>,
        insert: &str,
        join: Join,
    ) {
        self.goal = None;
        let (now, frame) = (ctx.now(), ctx.frames);
        let (history, _) =
            (ctx.histories.entry(self.id)).or_insert_with(|| (History::default(), frame));
        history.replace(self.value, &mut self.cursor, range, insert, join, now);
    }

    /// The prefix that fits after replacing `range`. Rejecting all of a nonempty value
    /// must not turn a replacement into a deletion.
    fn fitting<'a>(&self, range: &Range<usize>, text: &'a str) -> Option<&'a str> {
        let Some(limit) = self.max_length else {
            return Some(text);
        };
        let kept =
            self.value[..range.start].chars().count() + self.value[range.end..].chars().count();
        match text.char_indices().nth(limit.saturating_sub(kept)) {
            Some((0, _)) => None,
            Some((end, _)) => Some(&text[..end]),
            None => Some(text),
        }
    }

    /// Pasting nothing keeps the selection.
    fn insert(&mut self, ctx: &mut Context, text: &str, join: Join) -> bool {
        if text.is_empty() {
            return false;
        }
        let selection = self.cursor.selection();
        let Some(text) = self.fitting(&selection, text) else {
            return false;
        };
        self.replace(ctx, selection, text, join);
        true
    }

    /// Deletes `range`. Returns whether it held any text.
    fn delete(&mut self, ctx: &mut Context, range: Range<usize>, join: Join) -> bool {
        let deletes = !range.is_empty();
        if deletes {
            self.replace(ctx, range, "", join);
        }
        deletes
    }

    /// Selects the word at `pos`. A password is one word, so word boundaries stay hidden.
    fn select_word(&mut self, pos: usize) {
        self.cursor = match self.layout.password {
            true => Cursor::all(self.value),
            false => Cursor::word(self.value, pos),
        };
        self.goal = None;
    }

    /// Replaces the text with one set by assistive technology, within the limits of typing and
    /// pasting. Returns whether the text changed.
    pub(super) fn set(&mut self, ctx: &mut Context, text: String) -> bool {
        let text = crate::platform::unix_newlines(text);
        let text = flatten(&text, self.multiline);
        let all = 0..self.value.len();
        let Some(text) = self.fitting(&all, &text) else {
            return false;
        };
        if self.value.as_str() == text {
            return false;
        }
        self.replace(ctx, all, text, Join::Never);
        true
    }

    /// A press or drop may arrive as the value shrinks, before layout updates the scroll
    /// state. Hit test within the current text, measuring only for a scrolled input.
    fn hit(&self, (x, y): (f32, f32), scroll: (f32, f32), view: (f32, f32)) -> (usize, Affinity) {
        let (dx, dy) = if scroll == (0.0, 0.0) {
            scroll
        } else {
            clamp_scroll(scroll, view, self.extent())
        };
        self.offset((x + dx, y + dy))
    }

    /// Places the caret, selects or drops text at the pointer in the input's viewport.
    pub(super) fn pointer(
        &mut self,
        ctx: &mut Context,
        response: &mut Response,
        at: (f32, f32),
        scroll: (f32, f32),
        view: (f32, f32),
    ) {
        let press = ctx.input.pressed && ctx.hot == Some(self.id);
        let drag = ctx.active == Some(self.id) && ctx.dragged();
        let long_press = ctx.touch.long_press == Some(self.id);
        let placed = press || response.secondary_clicked || long_press;
        let dropped = !self.read_only && response.hovered && ctx.input.dropped_text.is_some();
        if !placed && !drag && !dropped {
            return;
        }
        // A composition would jump to the new caret. Tell the input method to abandon it.
        if placed && !ctx.input.preedit.is_empty() {
            ctx.input.clear_preedit();
            ctx.ime_reset = true;
        }
        if press || response.secondary_clicked || dropped {
            (ctx.focus, ctx.focus_claimed, ctx.focus_visible) = (Some(self.id), true, false);
        }
        let (pos, side) = self.hit(at, scroll, view);
        if press || drag {
            self.goal = None;
            match (press, ctx.clicks) {
                (true, 2) => self.select_word(pos),
                (true, n) if n >= 3 => self.cursor = Cursor::all(self.value),
                _ => self.cursor.move_to_side(pos, side, !press || ctx.input.shift),
            }
        }
        if response.secondary_clicked {
            self.secondary(pos, side);
        }
        // The drop is its own undo step. Leave the text available to the app.
        if dropped && let Some(text) = ctx.input.dropped_text.take() {
            self.cursor.move_to_side(pos, side, false);
            self.goal = None;
            if self.insert(ctx, &flatten(&text, self.multiline), Join::Never) {
                self.relayout();
                response.changed = true;
            }
            ctx.input.dropped_text = Some(text);
        }
        if long_press {
            self.select_word(pos);
            (ctx.focus, ctx.touch.owner) = (Some(self.id), Some(self.id));
        }
    }

    /// A right click outside the selection selects the word there on Apple platforms, as their
    /// text fields do, and puts the caret there elsewhere, for the edit menu it opens.
    fn secondary(&mut self, pos: usize, side: Affinity) {
        let selection = self.cursor.selection();
        if self.cursor.has_selection() && (selection.start..=selection.end).contains(&pos) {
            return;
        }
        self.goal = None;
        match crate::platform::apple_keys() {
            true => self.select_word(pos),
            false => self.cursor.move_to_side(pos, side, false),
        }
    }

    /// Follows a selection handle dragged to `at` in the input's viewport.
    pub(super) fn touch(
        &mut self,
        end: usize,
        at: (f32, f32),
        scroll: (f32, f32),
        view: (f32, f32),
    ) {
        self.cursor = move_end(self.cursor, end, self.hit(at, scroll, view).0);
        self.goal = None;
    }

    /// Which commands of the edit menu apply, in its order: cut, copy, paste and select all.
    pub(super) fn commands(&self) -> [bool; 4] {
        let (password, read_only) = (self.layout.password, self.read_only);
        let selected = self.cursor.has_selection();
        let all = self.cursor.selection() == (0..self.value.len());
        [
            selected && !password && !read_only,
            selected && !password,
            !read_only,
            !all,
        ]
    }

    fn cut(&mut self, ctx: &mut Context) -> bool {
        let range = self.cursor.selection();
        ctx.cut_text(&self.value[range.clone()]) && self.delete(ctx, range, Join::Never)
    }

    fn paste(&mut self, ctx: &mut Context, text: &str, response: &mut Response) -> bool {
        response.pasted = true;
        if self.reject_multiline_paste && text.contains(['\r', '\n']) {
            response.paste_rejected = true;
            return false;
        }
        self.insert(ctx, &flatten(text, self.multiline), Join::Never)
    }

    /// Runs a command of the edit menu, which only does what [`Self::commands`] allows.
    pub(super) fn command(
        &mut self,
        ctx: &mut Context,
        command: EditCommand,
        response: &mut Response,
    ) {
        if !self.commands()[command as usize] {
            return;
        }
        let edited = match command {
            EditCommand::Cut => {
                if !self.cut(ctx) {
                    return;
                }
                true
            }
            EditCommand::Paste => {
                let text = crate::platform::clipboard_text().unwrap_or_default();
                self.paste(ctx, &text, response)
            }
            EditCommand::SelectAll => {
                self.cursor = Cursor::all(self.value);
                self.goal = None;
                false
            }
            EditCommand::Copy => {
                ctx.copy_text(self.value[self.cursor.selection()].to_owned(), None);
                false
            }
        };
        if command != EditCommand::SelectAll {
            ctx.touch.owner = None;
        }
        if edited {
            self.relayout();
        }
        response.changed |= edited;
    }

    /// Applies what was typed and the keys pressed this frame, and records a change or a
    /// submission in `response`.
    pub(super) fn keys(&mut self, ctx: &mut Context, response: &mut Response) {
        let (multiline, read_only, password) =
            (self.multiline, self.read_only, self.layout.password);
        let mut changed = false;
        if !read_only {
            let text = std::mem::take(ctx.input.widget_text_mut());
            let mut start = 0;
            for i in 0..ctx.input.widget_pastes().len() {
                let range = ctx.input.widget_pastes()[i].clone();
                let typed = &text[start..range.start];
                changed |= self.insert(ctx, &flatten(typed, multiline), Join::Typing);
                start = range.end;
                changed |= self.paste(ctx, &text[range], response);
            }
            if start < text.len() {
                changed |= self.insert(ctx, &flatten(&text[start..], multiline), Join::Typing);
            }
            if changed {
                self.relayout();
            }
            *ctx.input.widget_text_mut() = text;
        }
        let shift = ctx.input.shift;
        let mut i = 0;
        while let Some(&key) = ctx.input.widget_keys().get(i) {
            i += 1;
            let edited = match key {
                Key::Backspace | Key::Delete | Key::Cut | Key::Undo | Key::Redo if read_only => {
                    false
                }
                Key::Enter if multiline && read_only => false,
                Key::Backspace | Key::Delete => {
                    // Consecutive deletes already share an undo step. Move the text
                    // and lay it out once, stopping at any other key.
                    let start = i - 1;
                    while ctx.input.widget_keys().get(i) == Some(&key) {
                        i += 1;
                    }
                    let range =
                        edit::deletion(self.value, self.cursor, key == Key::Backspace, i - start);
                    self.delete(ctx, range, Join::Deleting)
                }
                Key::Cut if self.cursor.has_selection() && !password => self.cut(ctx),
                Key::Enter if multiline => self.insert(ctx, "\n", Join::Typing),
                Key::Undo | Key::Redo => {
                    let (value, cursor) = (&mut *self.value, &mut self.cursor);
                    ctx.histories.get_mut(&self.id).is_some_and(|(history, _)| match key {
                        Key::Undo => history.undo(value, cursor),
                        _ => history.redo(value, cursor),
                    })
                }
                _ => false,
            };
            if edited {
                changed = true;
                self.goal = None;
                self.relayout();
                continue;
            }
            self.navigate(ctx, key, shift, response);
        }
        response.changed |= changed;
    }

    /// Moves the caret or the selection for `key`, or runs the key's command.
    fn navigate(&mut self, ctx: &mut Context, key: Key, shift: bool, response: &mut Response) {
        let (value, password) = (&*self.value, self.layout.password);
        let caret = self.cursor.caret;
        let row = Layout::row_of(&self.lines, caret, self.cursor.affinity);
        let line = self.lines[row];
        // Only a vertical move keeps the preferred column; any other move sets it aside.
        let vertical = self.multiline && matches!(key, Key::Up | Key::Down);
        let moving = matches!(
            key,
            Key::Left
                | Key::Right
                | Key::WordLeft
                | Key::WordRight
                | Key::Home
                | Key::End
                | Key::Up
                | Key::Down
                | Key::SelectAll
        );
        if moving && !vertical {
            self.goal = None;
        }
        match key {
            Key::Left | Key::Right if self.cursor.has_selection() && !shift => {
                // Each end is drawn against the selected text, at the edge of the selection.
                let range = self.cursor.selection();
                let (x0, y0) =
                    self.layout.point(value, &self.lines, (range.start, Affinity::After));
                let (x1, y1) = self.layout.point(value, &self.lines, (range.end, Affinity::Before));
                let left_is_start = if y0 == y1 {
                    x0 <= x1
                } else {
                    !crate::wrap::paragraph_dir(value, range.start).is_rtl()
                };
                let (pos, side) = match left_is_start == (key == Key::Left) {
                    true => (range.start, Affinity::After),
                    false => (range.end, Affinity::Before),
                };
                self.cursor.move_to_side(pos, side, false);
            }
            Key::WordLeft if password => self.cursor.move_to(0, shift),
            Key::WordRight if password => self.cursor.move_to(value.len(), shift),
            Key::Left | Key::Right | Key::WordLeft | Key::WordRight => {
                let right = matches!(key, Key::Right | Key::WordRight);
                let word = matches!(key, Key::WordLeft | Key::WordRight);
                let from = (caret, self.cursor.affinity);
                let (next, side) = self.layout.horizontal(value, &self.lines, from, right, word);
                self.cursor.move_to_side(next, side, shift);
            }
            Key::Home => self.cursor.move_to(line.0, shift),
            Key::End => {
                // A soft wrap shares its index between two rows: stay at the end of this one.
                let wrapped = self.lines.get(row + 1).is_some_and(|next| next.0 == line.1);
                let side = if wrapped {
                    Affinity::RowEnd
                } else {
                    Affinity::Before
                };
                self.cursor.move_to_side(line.1, side, shift);
            }
            Key::Up | Key::Down if self.multiline => {
                let (x, y) = self.caret_point();
                // A short row clamps the caret, not the column the next row is entered at.
                let x = *self.goal.get_or_insert(x);
                let dy = if key == Key::Up { -1.0 } else { 1.0 };
                let advance = self.layout.line_box.advance;
                let target = y + advance * (dy + 0.5);
                let (pos, side) = if target < 0.0 {
                    (0, Affinity::Before)
                } else if target >= self.lines.len() as f32 * advance {
                    (value.len(), Affinity::Before)
                } else {
                    self.offset((x, target))
                };
                self.cursor.move_to_side(pos, side, shift);
            }
            Key::Up => self.cursor.move_to(0, shift),
            Key::Down => self.cursor.move_to(value.len(), shift),
            Key::SelectAll => self.cursor = Cursor::all(value),
            Key::Copy if self.cursor.has_selection() && !password => {
                ctx.copy_text(value[self.cursor.selection()].to_owned(), None);
            }
            // A multiline Enter that could not insert a newline submits nothing.
            Key::Enter => response.submitted |= !self.multiline,
            // With something open to close, such as a list under the text, Escape is for that.
            Key::Escape if !ctx.has_closer() => ctx.focus = None,
            _ => {}
        }
    }

    /// How far the text scrolls, across and down, with room for the caret at the end of a line. A
    /// wrapped input scrolls only down, so a long text is not measured across.
    pub(super) fn extent(&self) -> (f32, f32) {
        let width = if !self.across {
            0.0
        } else if self.multiline {
            self.wrapped.widest() + CARET
        } else {
            self.layout.shown_width(self.value) + CARET
        };
        (width, self.layout.line_box.height(self.lines.len()))
    }

    /// Scrolls just enough to keep the caret inside the view.
    pub(super) fn scroll_to(
        &self,
        caret: (f32, f32),
        scroll: (f32, f32),
        view: (f32, f32),
        extent: (f32, f32),
    ) -> (f32, f32) {
        if view.0 <= 0.0 || view.1 <= 0.0 {
            return scroll;
        }
        let fit =
            |pos: f32, len: f32, scroll: f32, view: f32| scroll.min(pos).max(pos + len - view);
        let x = match self.across {
            // Moved to the left out of view, among lines, to where the start of the line shows
            // it: from the start, rather than with the line scrolled away before it.
            true if self.multiline && caret.0 < scroll.0 && caret.0 + CARET <= view.0 => 0.0,
            true => fit(caret.0, CARET, scroll.0, view.0),
            false => 0.0,
        };
        let y = if self.multiline {
            fit(caret.1, self.layout.line_box.line, scroll.1, view.1)
        } else {
            0.0
        };
        clamp_scroll((x, y), view, extent)
    }

    /// Returns what the input draws: its text or `placeholder`, the composition of an input
    /// method, the lines, the caret and the selection. Also returns the text shown, whether it is
    /// the placeholder, and the caret in the text area. The lines go back to the context for the
    /// next input.
    pub(super) fn element(
        &mut self,
        ui: &mut Ui<'_>,
        (placeholder, highlights): (Range<u32>, Range<u32>),
        (focused, caret, composition): (bool, bool, Option<&Composition>),
        caret_point: (f32, f32),
        scroll: (f32, f32),
    ) -> (Content, Range<u32>, bool, Rect) {
        // The input method places candidates at the start of a composition.
        let start = composition.map(|c| self.point(c.range.start));
        let (value, password) = (self.value.as_str(), self.layout.password);
        let lines = std::mem::take(&mut self.lines);
        let placeholder_shown = value.is_empty();
        // A password shows a dot per character: positions count dots.
        let shown = |pos: usize| match password {
            true => value[..pos].chars().count() * DOT.len(),
            false => pos,
        };
        let text = if placeholder_shown {
            placeholder
        } else if password {
            masked(value, |dots| ui.push_text(dots))
        } else {
            ui.push_text(value)
        };
        let within = |r: &Range<usize>| shown(r.start) as u32..shown(r.end) as u32;
        let (preedit, converting) =
            composition.map_or((0..0, 0..0), |c| (within(&c.range), within(&c.converting)));
        let ctx = &mut *ui.ctx;
        let first = ctx.input_lines.len() as u32;
        if placeholder_shown {
            ctx.input_lines.push((text.start, text.end));
        } else {
            let base = text.start;
            let absolute =
                lines.iter().map(|&(a, b)| (base + shown(a) as u32, base + shown(b) as u32));
            ctx.input_lines.extend(absolute);
        }
        let line_range = first..ctx.input_lines.len() as u32;
        match self.wrap {
            Some(_) => {
                let wrapped = std::mem::take(&mut self.wrapped);
                ctx.wraps.insert(self.id, (wrapped, lines, ctx.frames));
            }
            None => ctx.scratch_lines = lines,
        }
        let selection = if placeholder_shown {
            0..0
        } else {
            within(&self.cursor.selection())
        };
        let caret_at = if placeholder_shown {
            (0.0, 0.0)
        } else {
            (caret_point.0 - scroll.0, caret_point.1 - scroll.1)
        };
        let (x, y) = start.map_or(caret_at, |(x, y)| {
            ((x - scroll.0).max(0.0), (y - scroll.1).max(0.0))
        });
        let caret_rect = Rect::new(x, y, 1.0, self.layout.line_box.line);
        let element = Content::Input {
            text: text.clone(),
            preedit,
            converting,
            selection,
            lines: line_range,
            // Over a password's dots, they would tell where its characters are.
            highlights: match placeholder_shown || password {
                true => 0..0,
                false => highlights,
            },
            caret_at,
            scroll,
            advance: self.layout.line_box.advance,
            placeholder: placeholder_shown,
            focused,
            caret,
            size: self.layout.face.size,
            mono: self.layout.face.kind == FontKind::Mono,
        };
        (element, text, placeholder_shown, caret_rect)
    }
}
