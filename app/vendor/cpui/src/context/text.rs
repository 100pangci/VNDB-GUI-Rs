//! Label text: line wrapping, selection, copying and position mapping.

use cpui_render::{Direction, Font, FontSystem, Rect, Renderer};

use super::Context;
use super::labels::Source;
use super::touch::{End, move_end};
use crate::edit::Cursor;
use crate::element::Content;
use crate::id::Id;
use crate::input::{CursorIcon, Key, KeySet};
use crate::rich::{Laid, Line};
use crate::wrap::{Cut, Fit, LineBox};

/// A command of the edit menu of a text input or selectable text, which touch or a right click
/// shows, in the menu's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditCommand {
    /// Copies the selection and deletes it.
    Cut,
    /// Copies the selection.
    Copy,
    /// Replaces the selection with clipboard text.
    Paste,
    /// Selects all text.
    SelectAll,
}

impl Context {
    pub(crate) fn copy_text(&mut self, text: String, id: Option<Id>) {
        (self.clipboard, self.clipboard_image) = (Some((text, id)), None);
    }

    /// A window that can acknowledge a cut writes it before the input removes the text.
    /// Other hosts receive the request with the frame as they do for Copy.
    pub(crate) fn cut_text(&mut self, text: &str) -> bool {
        let native = self.native.as_deref().filter(|_| cfg!(any(windows, target_os = "macos")));
        let written = native.map(|window| {
            crate::platform::set_clipboard_text(window, text, true) == crate::CopyOutcome::Copied
        });
        #[cfg(test)]
        let written = written.or_else(|| self.write_cut.map(|write| write(text)));
        match written {
            Some(false) => return false,
            // An earlier copy in this frame must not overwrite the cut.
            Some(true) => (self.clipboard, self.clipboard_image) = (None, None),
            None => self.copy_text(text.to_owned(), None),
        }
        true
    }

    /// Wraps text to its laid-out width, up to its line clamp, or ellipsizes unwrapped overflow, and
    /// writes back heights.
    pub(super) fn wrap_texts(&mut self, renderer: &Renderer) {
        self.lines.clear();
        self.pieces.clear();
        for i in 0..self.elements.len() {
            if let Content::Rich { .. } = self.elements[i] {
                self.wrap_rich(renderer, i);
                continue;
            }
            let Content::Text {
                text,
                font,
                fit,
                metrics,
                lines,
                cut,
                ..
            } = &mut self.elements[i]
            else {
                continue;
            };
            let wrap = matches!(fit, Fit::Wrap(_));
            let node = &self.tree.nodes[i];
            let width = node.rect.w - node.style.padding.left - node.style.padding.right;
            if !wrap && node.content.0 <= width + 0.5 {
                continue;
            }
            let fonts = renderer.font_system();
            let s = &self.strings[text.start as usize..text.end as usize];
            let source = Source {
                font: *font,
                text: s,
                runs: &[],
            };
            let start = self.lines.len() as u32;
            *cut = self.labels.fit(
                source,
                (width, *fit),
                fonts,
                || crate::wrap::LabelMeasure::new(fonts, *font, s),
                text.start,
                &mut self.lines,
            );
            if let Cut::Middle { left, right, .. } = *cut {
                // Keep the original bytes for copying and accessibility.
                let from = self.strings.len() as u32;
                self.strings
                    .extend_from_within(text.start as usize..(text.start + left) as usize);
                self.strings.push_str(crate::wrap::ELLIPSIS);
                self.strings
                    .extend_from_within((text.start + right) as usize..text.end as usize);
                self.lines.push((from, self.strings.len() as u32));
            }
            *lines = start..self.lines.len() as u32;
            if wrap {
                self.tree.nodes[i].content.1 = metrics.height(lines.len());
            }
        }
    }

    /// Breaks the paragraph of runs at node `i` into lines, or truncates it, and lays out the
    /// pieces of each line.
    fn wrap_rich(&mut self, renderer: &Renderer, i: usize) {
        let Content::Rich {
            text,
            font,
            wrap,
            line_clamp,
            runs,
            metrics,
            align,
            ..
        } = &self.elements[i]
        else {
            return;
        };
        let (range, face, wrap, runs, align) = (text.clone(), *font, *wrap, runs.clone(), *align);
        let (clamp, metrics) = (*line_clamp, *metrics);
        let node = &self.tree.nodes[i];
        let width = node.rect.w - node.style.padding.left - node.style.padding.right;
        let fonts = renderer.font_system();
        let s = &self.strings[range.start as usize..range.end as usize];
        let own = &self.runs[runs.start as usize..runs.end as usize];
        let first_line = self.lines.len();
        let ellipsis = if !wrap && node.content.0 <= width + 0.5 {
            self.lines.push((range.start, range.end));
            None
        } else {
            let source = Source {
                font: face,
                text: s,
                runs: own,
            };
            let fit = if wrap { Fit::Wrap(clamp) } else { Fit::Cut };
            let cut = self.labels.fit(
                source,
                (width, fit),
                fonts,
                || source.run_widths(fonts, range.start, true),
                range.start,
                &mut self.lines,
            );
            (cut == Cut::End).then(|| fonts.measure(face, crate::wrap::ELLIPSIS))
        };
        let layout = Line {
            fonts,
            strings: &self.strings,
            runs: own,
            first_run: runs.start,
            font: face,
        };
        let first_piece = self.pieces.len();
        let mut paragraphs = crate::wrap::Paragraphs::new(s);
        let mut ellipsis_at = None;
        for row in first_line..self.lines.len() {
            let (a, b) = self.lines[row];
            let dir = paragraphs.dir((a - range.start) as usize);
            let from = self.pieces.len();
            let order = &mut self.line_order;
            let row_index = (row - first_line) as u32;
            let mut w = layout.lay_out((a, b), dir, row_index, order, &mut self.pieces);
            let mut end = None;
            if let Some(room) = ellipsis.filter(|_| row + 1 == self.lines.len()) {
                // The ellipsis ends the text: on the left of a right-to-left line.
                if dir.is_rtl() {
                    self.pieces[from..].iter_mut().for_each(|p| p.x += room);
                    end = Some(0.0);
                } else {
                    end = Some(w);
                }
                w += room;
            }
            let shift = crate::wrap::align_offset(align, (width - w).max(0.0), dir);
            self.pieces[from..].iter_mut().for_each(|p| p.x += shift);
            ellipsis_at = end.map(|x| x + shift).or(ellipsis_at);
        }
        let count = self.lines.len() - first_line;
        if wrap {
            self.tree.nodes[i].content.1 = metrics.height(count);
        }
        let (all_lines, all_pieces) = (self.lines.len() as u32, self.pieces.len() as u32);
        if let Content::Rich {
            lines,
            pieces,
            ellipsis,
            ..
        } = &mut self.elements[i]
        {
            *lines = first_line as u32..all_lines;
            *pieces = first_piece as u32..all_pieces;
            *ellipsis = ellipsis_at;
        }
    }

    /// Records where the links and tags of the paragraph at `node` can be pointed at, when `id`,
    /// the widget at `at`, is the first of them. Returns how many widgets they are, all in a row.
    pub(super) fn link_hits(&mut self, at: usize, id: Id, node: u32) -> Option<usize> {
        let laid = self.link_layout(node)?;
        if !self.links[laid.links.clone()].iter().any(|&(link, _)| link == id) {
            return None;
        }
        let (clip, layer) = (self.clips[node as usize], self.layers[node as usize]);
        let t = self.tree.transform_of(node as usize);
        for k in laid.pieces.clone() {
            if let Some((id, full)) = self.link_piece(&laid, k) {
                self.hits.push((id, clip.intersect(t.rect(full)), layer));
            }
        }
        // The paragraph's links are its last widgets.
        let rest = self.widgets[at + 1..].iter().take_while(|&&(_, n)| n == node).count();
        Some(1 + rest)
    }

    /// Records the visible and full rects of every link and tag shown, interactive or not. One
    /// with no piece, such as one cut off by an ellipsis, gets none.
    pub(super) fn link_rects(&mut self) {
        for node in 0..self.elements.len() as u32 {
            let Some(laid) = self.link_layout(node) else {
                continue;
            };
            let clip = self.clips[node as usize];
            let t = self.tree.transform_of(node as usize);
            for k in laid.pieces.clone() {
                let Some((id, full)) = self.link_piece(&laid, k) else {
                    continue;
                };
                let full = t.rect(full);
                let seen = clip.intersect(full);
                let seen = (seen.w > 0.0 && seen.h > 0.0).then_some(seen);
                let both = self.rects.entry(id).or_insert((Rect::new(0.0, 0.0, 0.0, 0.0), full));
                both.1 = union(both.1, full);
                if let Some(seen) = seen {
                    let empty = both.0.w <= 0.0 || both.0.h <= 0.0;
                    both.0 = if empty { seen } else { union(both.0, seen) };
                }
            }
        }
    }

    /// Drops focus from a link or tag that has no piece left, such as one an ellipsis now cuts
    /// off: nothing shows it, so nothing should act on it.
    pub(super) fn drop_focus_from_cut_links(&mut self) {
        let Some(focus) = self.focus else {
            return;
        };
        let on_link = (self.focusables.iter())
            .find(|&&(id, _)| id == focus)
            .is_some_and(|&(_, node)| matches!(self.elements[node as usize], Content::Rich { .. }));
        if on_link && !self.rects.contains_key(&focus) {
            self.focus = None;
        }
    }

    /// The visible (window) and full (node-local) bounds of a focus target, using the link's
    /// bounds for rich text.
    pub(super) fn focus_rects(&self, id: Id, node: u32) -> Option<(Rect, Rect)> {
        let i = node as usize;
        let t = self.tree.transform_of(i);
        if matches!(self.elements[i], Content::Rich { .. }) {
            // Offscreen links have full bounds; a link removed by ellipsis has none.
            let (seen, full) = self.rects.get(&id).copied()?;
            Some((seen, t.inverse_rect(full)))
        } else {
            let local = self.tree.nodes[i].rect;
            Some((self.clips[i].intersect(t.rect(local)), local))
        }
    }

    /// Where the links and tags of the paragraph at `node` are; `None` without any.
    fn link_layout(&self, node: u32) -> Option<LinkLayout> {
        let Content::Rich {
            links,
            pieces,
            lines,
            metrics,
            ..
        } = &self.elements[node as usize]
        else {
            return None;
        };
        if links.is_empty() {
            return None;
        }
        let inner = self.content_box(node);
        Some(LinkLayout {
            links: links.start as usize..links.end as usize,
            pieces: pieces.start as usize..pieces.end as usize,
            left: inner.x,
            top: crate::rich::first_top(inner, lines.len(), metrics.line),
            metrics: *metrics,
        })
    }

    /// The link or tag that piece `k` belongs to, and its rect with its padding.
    fn link_piece(&self, laid: &LinkLayout, k: usize) -> Option<(Id, Rect)> {
        let piece = &self.pieces[k];
        let links = &self.links[laid.links.clone()];
        let found = links.binary_search_by_key(&piece.run, |&(_, run)| run).ok()?;
        let (x0, x1) = piece.span();
        let m = laid.metrics;
        let y = laid.top + piece.row as f32 * m.advance + m.glyph_top();
        Some((
            links[found].0,
            Rect::new(laid.left + x0, y, x1 - x0, m.glyphs),
        ))
    }

    /// The box inside the padding of `node`.
    fn content_box(&self, node: u32) -> Rect {
        let node = &self.tree.nodes[node as usize];
        node.content_in(node.rect)
    }

    /// The lines of the paragraph of runs at `node`, for mapping bytes and positions.
    fn laid(&self, node: u32) -> Option<Laid<'_>> {
        let Content::Rich {
            text,
            runs,
            lines,
            pieces,
            metrics,
            ..
        } = &self.elements[node as usize]
        else {
            return None;
        };
        let inner = self.content_box(node);
        Some(Laid {
            strings: &self.strings,
            runs: &self.runs[runs.start as usize..runs.end as usize],
            first_run: runs.start,
            pieces: &self.pieces[pieces.start as usize..pieces.end as usize],
            lines: &self.lines[lines.start as usize..lines.end as usize],
            start: text.start as usize,
            left: inner.x,
            top: crate::rich::first_top(inner, lines.len(), metrics.line),
            line: metrics.line,
            advance: metrics.advance,
        })
    }

    /// Plain and rich labels share selection and the edit menu.
    pub(crate) fn register_selectable(&mut self, id: Id, node: u32) {
        self.widgets.push((id, node));
        self.selectables.push((id, node));
        if self.secondary == Some(id) {
            self.text_menu = Some(crate::ui::TextMenu::label(id, self.theme));
        }
        if self.hot == Some(id) || self.active == Some(id) {
            self.cursor = CursorIcon::Text;
        }
    }

    /// Updates label selection and handles copy.
    pub(super) fn select_text(&mut self, renderer: &Renderer) {
        let node_of = |id| self.selectables.iter().find(|(i, _)| *i == id).map(|&(_, n)| n);
        let hit = |target: Option<Id>| {
            let id = target?;
            Some((id, node_of(id)?, self.input.pointer?))
        };
        // Keep the selection when pressing its handles or menu.
        if self.input.pressed
            && !self.text_menu_pressed
            && !self.hot.is_some_and(|id| self.touch.contains(id))
        {
            self.text_selection = hit(self.hot).map(|(id, node, at)| {
                let pos = self.text_offset(renderer, node, at);
                let s = self.text_of_node(node);
                let cursor = match self.clicks {
                    2 => Cursor::word(s, pos),
                    n if n >= 3 => Cursor::all(s),
                    _ => {
                        let same = self.text_selection.filter(|(i, _)| *i == id);
                        let mut cursor = same.map_or(Cursor::at(pos), |(_, c)| c);
                        cursor.move_to(pos, self.input.shift && same.is_some());
                        cursor
                    }
                };
                (id, cursor)
            });
        }
        // Long press selects the word.
        if let Some((id, node, at)) = hit(self.touch.long_press) {
            let pos = self.text_offset(renderer, node, at);
            let cursor = Cursor::word(self.text_of_node(node), pos);
            (self.text_selection, self.touch.owner) = (Some((id, cursor)), Some(id));
        }
        // A right click outside the selection selects the word there on Apple platforms, as
        // their text does, for the edit menu it opens.
        if let Some((id, node, at)) = hit(self.secondary)
            && crate::platform::apple_keys()
        {
            let pos = self.text_offset(renderer, node, at);
            let selected = |&(s, c): &(Id, Cursor)| {
                let range = c.selection();
                s == id && c.has_selection() && (range.start..=range.end).contains(&pos)
            };
            if !self.text_selection.as_ref().is_some_and(selected) {
                self.text_selection = Some((id, Cursor::word(self.text_of_node(node), pos)));
            }
        }
        if let Some((id, EditCommand::SelectAll)) = self.edit_command
            && let Some(node) = node_of(id)
        {
            self.text_selection = Some((id, Cursor::all(self.text_of_node(node))));
            self.edit_command = None;
        }
        // A right click can open another label's menu without selecting a word.
        // Until Select All, a Copy must not pick up the previous label's selection.
        let menu = self.label_menu_target();
        if let Some(id) = menu
            && self.input.widget_keys().contains(&Key::SelectAll)
            && self.text_selection.is_none_or(|(selected, _)| selected != id)
            && node_of(id).is_some()
        {
            self.text_selection = Some((id, Cursor::at(0)));
        }
        let Some((id, mut cursor)) = self.text_selection else {
            return;
        };
        let Some(node) =
            node_of(id).filter(|&node| self.layers[node as usize] >= self.modal_floor())
        else {
            self.text_selection = None;
            return;
        };
        if self.active == Some(id)
            && self.dragged()
            && let Some(at) = self.input.pointer
        {
            cursor.move_to(self.text_offset(renderer, node, at), true);
        }
        cursor = cursor.clamp(self.text_of_node(node));
        if self.touch.owner == Some(id)
            && let Some((end, at)) = self.touch.drag
        {
            cursor = move_end(cursor, end, self.text_offset(renderer, node, at));
        }
        let mut copy = None;
        if self.edit_command.take_if(|c| *c == (id, EditCommand::Copy)).is_some()
            && cursor.has_selection()
        {
            copy = Some(cursor.selection());
            self.touch.owner = None;
        }
        let keyboard = match menu {
            Some(target) => target == id,
            None => self.focus.is_none() && cursor.has_selection(),
        };
        if cursor.has_selection() {
            self.claim_keys(KeySet::of(&[Key::Escape]));
            if keyboard && menu.is_none() {
                self.claim_keys(KeySet::of(&[Key::Copy, Key::SelectAll]));
            }
        }
        for &key in self.input.widget_keys() {
            match key {
                Key::Escape => cursor = Cursor::at(cursor.caret),
                Key::SelectAll if keyboard => cursor = Cursor::all(self.text_of_node(node)),
                Key::Copy if keyboard && cursor.has_selection() => copy = Some(cursor.selection()),
                _ => {}
            }
        }
        if let Some(range) = copy {
            self.copy_text(self.text_of_node(node)[range].to_owned(), None);
        }
        let range = cursor.selection();
        if self.touch.owner == Some(id) && !range.is_empty() {
            let ends = [(range.start, false), (range.end, true)]
                .map(|(pos, end)| Some(self.text_point(renderer, node, pos, end)));
            let theme = self.theme_of(node as usize);
            self.touch.write(theme, false, ends, false);
        }
        self.text_selection = Some((id, cursor));
        if !range.is_empty() {
            match &mut self.elements[node as usize] {
                Content::Text { selection, cut, .. } => {
                    *selection = cut.display_offset(range.start, false) as u32
                        ..cut.display_offset(range.end, true) as u32;
                }
                Content::Rich { selection, .. } => {
                    *selection = range.start as u32..range.end as u32
                }
                _ => {}
            }
        }
    }

    pub(crate) fn text_of_node(&self, node: u32) -> &str {
        match &self.elements[node as usize] {
            Content::Text { text, .. } | Content::Rich { text, .. } => {
                &self.strings[text.start as usize..text.end as usize]
            }
            _ => "",
        }
    }

    /// Window x, line top and bottom of a byte position. At a line break, `end` picks the earlier
    /// line.
    fn text_point(&self, renderer: &Renderer, node: u32, pos: usize, end: bool) -> End {
        let t = self.tree.transform_of(node as usize);
        let (x, top, bottom) = if let Some(laid) = self.laid(node) {
            laid.point(renderer.font_system(), pos, end)
        } else if let Some(rows) = self.text_rows(node) {
            let lines = rows.lines();
            let at = rows.start + rows.cut.display_offset(pos, end);
            let index = (lines.iter())
                .position(|&(_, b)| {
                    if end {
                        at <= b as usize
                    } else {
                        at < b as usize
                    }
                })
                .unwrap_or(lines.len() - 1);
            let x = rows.row(renderer, index).caret_x(renderer.font_system(), at);
            let y = rows.top + index as f32 * rows.advance;
            (x, y, y + rows.line)
        } else {
            return (0.0, 0.0, 0.0);
        };
        (
            t.x + x * t.scale,
            t.y + top * t.scale,
            t.y + bottom * t.scale,
        )
    }

    /// Nearest byte position to a window point.
    fn text_offset(&self, renderer: &Renderer, node: u32, at: (f32, f32)) -> usize {
        let (x, y) = self.tree.transform_of(node as usize).inverse_point(at);
        if let Some(laid) = self.laid(node) {
            return laid.offset(renderer.font_system(), (x, y));
        }
        let Some(rows) = self.text_rows(node) else {
            return 0;
        };
        // Negative becomes 0: above the top is the first line.
        let last = rows.lines().len() - 1;
        let index = (((y - rows.top) / rows.advance).floor() as usize).min(last);
        let at = rows.row(renderer, index).offset(renderer.font_system(), x) - rows.start;
        rows.cut.source_offset(at)
    }

    /// `None` if not a text node.
    fn text_rows(&self, node: u32) -> Option<TextRows<'_>> {
        let Content::Text {
            text,
            font,
            lines,
            metrics,
            align,
            cut,
            ..
        } = &self.elements[node as usize]
        else {
            return None;
        };
        let face = *font;
        let n = &self.tree.nodes[node as usize];
        let lines = &self.lines[lines.start as usize..lines.end as usize];
        let (text, direction) = cut.display(text, lines);
        Some(TextRows {
            strings: &self.strings,
            start: text.start as usize,
            whole: (text.start, text.end),
            lines,
            face,
            align: *align,
            cut: *cut,
            direction,
            left: n.rect.x + n.style.padding.left,
            top: n.rect.y + n.style.padding.top,
            inner: n.rect.w - n.style.padding.left - n.style.padding.right,
            line: metrics.line,
            advance: metrics.advance,
        })
    }
}

/// Laid-out lines of a text node, for mapping bytes and coordinates.
struct TextRows<'c> {
    strings: &'c str,
    /// Start of the text in `strings`.
    start: usize,
    /// Range of the whole text: the only line when unwrapped.
    whole: (u32, u32),
    /// Line ranges in `strings`, empty when unwrapped.
    lines: &'c [(u32, u32)],
    face: Font,
    align: crate::style::Align,
    cut: Cut,
    direction: Option<Direction>,
    /// Content top left and width, in window coordinates.
    left: f32,
    top: f32,
    inner: f32,
    /// Line height and gap.
    line: f32,
    advance: f32,
}

impl TextRows<'_> {
    fn lines(&self) -> &[(u32, u32)] {
        if self.lines.is_empty() {
            std::slice::from_ref(&self.whole)
        } else {
            self.lines
        }
    }

    /// A row's range in `strings`, direction and starting x.
    fn row(&self, renderer: &Renderer, row: usize) -> Row<'_> {
        let (a, b) = self.lines()[row];
        let (a, b) = (a as usize, b as usize);
        let whole_end = self.whole.1 as usize;
        let text = &self.strings[self.start..whole_end];
        let mut paragraphs = crate::wrap::Paragraphs::new(text);
        let prose = paragraphs.range(a - self.start);
        let dir = self.direction.unwrap_or_else(|| paragraphs.dir(a - self.start));
        let prose = self.start + prose.start..self.start + prose.end;
        let fonts = renderer.font_system();
        let shaped =
            a >= prose.start && b <= prose.end && prose.len() <= crate::wrap::PARAGRAPH_LIMIT;
        let marker = match self.cut == Cut::End && row + 1 == self.lines().len() {
            true => fonts.measure(self.face, crate::wrap::ELLIPSIS),
            false => 0.0,
        };
        let (_, offset) = crate::wrap::label_offsets(
            self.align,
            self.inner,
            dir,
            || match shaped {
                true => {
                    let text = &self.strings[prose.clone()];
                    fonts.measure_row(self.face, text, a - prose.start..b - prose.start, dir)
                }
                false => match (self.face.letter_spacing != 0.0).then_some(dir) {
                    Some(dir) => fonts.measure_line(self.face, &self.strings[a..b], dir),
                    None => fonts.measure(self.face, &self.strings[a..b]),
                },
            },
            marker,
        );
        Row {
            strings: self.strings,
            a,
            b,
            dir,
            x: self.left + offset,
            face: self.face,
            start: prose.start,
            end: prose.end,
            shaped,
        }
    }
}

/// A row of a text node, and the paragraph it is drawn in.
struct Row<'s> {
    /// All the strings the text is in.
    strings: &'s str,
    /// The row's byte range in the strings.
    a: usize,
    b: usize,
    dir: Direction,
    /// Window x of the row's left edge.
    x: f32,
    face: Font,
    /// The range of the paragraph the row belongs to, in the strings.
    start: usize,
    end: usize,
    /// Whether the paragraph is shaped as one line for its rows.
    shaped: bool,
}

impl Row<'_> {
    /// The window x of byte `at`, cut to the row.
    fn caret_x(&self, fonts: &FontSystem, at: usize) -> f32 {
        let at = at.clamp(self.a, self.b);
        let x = match self.shaped {
            true => {
                let text = &self.strings[self.start..self.end];
                let range = self.a - self.start..self.b - self.start;
                fonts.caret_x_row(self.face, text, range, self.dir, at - self.start)
            }
            false => fonts.caret_x(
                self.face,
                &self.strings[self.a..self.b],
                self.dir,
                at - self.a,
            ),
        };
        self.x + x
    }

    /// The byte nearest to window x, in the row's part of the strings.
    fn offset(&self, fonts: &FontSystem, x: f32) -> usize {
        match self.shaped {
            true => {
                let text = &self.strings[self.start..self.end];
                let range = self.a - self.start..self.b - self.start;
                self.start + fonts.index_at_row(self.face, text, range, self.dir, x - self.x)
            }
            false => {
                self.a
                    + fonts.index_at(
                        self.face,
                        &self.strings[self.a..self.b],
                        self.dir,
                        x - self.x,
                    )
            }
        }
    }
}

/// The smallest rect holding `a` and `b`.
pub(super) fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}

/// Where the pieces of a paragraph's links and tags lie, for their rects.
struct LinkLayout {
    /// The paragraph's links in `Context::links` and pieces in `Context::pieces`.
    links: std::ops::Range<usize>,
    pieces: std::ops::Range<usize>,
    /// Content left and first line top, in window coordinates.
    left: f32,
    top: f32,
    metrics: LineBox,
}
