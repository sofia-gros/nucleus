use crate::input::{EditorLineNumberRenderer, InputModeKind};
use crate::input::{
    Indent, IndentInline, InputBaseState, Outdent, OutdentInline, RopeExt, cursor::CursorSelection,
    element::TextElement, layout::LastLayout, mode::LayoutMode,
};
use gpui::{
    Bounds, Context, Hsla, Path, PathBuilder, Pixels, SharedString, TextRun, TextStyle, Window,
    point, px, size,
};
use ropey::RopeSlice;

#[derive(Debug, Copy, Clone)]
pub struct TabSize {
    /// Default is 2
    pub tab_size: usize,
    /// Set true to use `\t` as tab indent, default is false
    pub hard_tabs: bool,
}

impl Default for TabSize {
    fn default() -> Self {
        Self {
            tab_size: 2,
            hard_tabs: false,
        }
    }
}

impl TabSize {
    pub(super) fn to_string(&self) -> SharedString {
        if self.hard_tabs {
            "\t".into()
        } else {
            " ".repeat(self.tab_size).into()
        }
    }

    /// Count the indent size of the line in spaces.
    pub fn indent_count(&self, line: &RopeSlice) -> usize {
        let mut count = 0;
        for ch in line.chars() {
            match ch {
                '\t' => {
                    if self.tab_size > 0 {
                        count += self.tab_size - count % self.tab_size;
                    }
                }
                ' ' => count += 1,
                _ => break,
            }
        }
        count
    }
}

impl LayoutMode {
    /// Whether this layout indents blocks.
    ///
    /// Callers gate this on the input being multi-line: indenting a one-line
    /// text field has nothing to indent.
    #[inline]
    pub(super) fn is_indentable(&self) -> bool {
        matches!(
            self,
            LayoutMode::PlainText { .. } | LayoutMode::CodeEditor { .. }
        )
    }

    #[inline]
    pub(super) fn has_indent_guides(&self) -> bool {
        match self {
            LayoutMode::CodeEditor { indent_guides, .. } => *indent_guides,
            _ => false,
        }
    }

    #[inline]
    pub(super) fn tab_size(&self) -> TabSize {
        match self {
            LayoutMode::PlainText { tab, .. } => *tab,
            LayoutMode::CodeEditor { tab, .. } => *tab,
            _ => TabSize::default(),
        }
    }
}

impl<M: InputModeKind, R: EditorLineNumberRenderer> TextElement<M, R> {
    /// Measure the indent width in pixels for given column count.
    fn measure_indent_width(&self, style: &TextStyle, column: usize, window: &Window) -> Pixels {
        let font_size = style.font_size.to_pixels(window.rem_size());
        let layout = window.text_system().shape_line(
            SharedString::from(" ".repeat(column)),
            font_size,
            &[TextRun {
                len: column,
                font: style.font(),
                color: Hsla::default(),
                background_color: None,
                strikethrough: None,
                underline: None,
            }],
            None,
        );

        layout.width
    }

    /// Nucleus: vertical rulers at the columns in `state.rulers` (like VS Code's `editor.rulers`).
    pub(super) fn layout_rulers(
        &self,
        state: &InputBaseState<M>,
        bounds: &Bounds<Pixels>,
        last_layout: &LastLayout,
        text_style: &TextStyle,
        window: &mut Window,
    ) -> Option<Path> {
        if !state.is_multi_line() || state.rulers.is_empty() {
            return None;
        }
        let rows: usize = last_layout.lines.iter().map(|l| l.wrapped_lines.len()).sum();
        let top = last_layout.local_row_y(0);
        let bottom = last_layout.local_row_y(rows.max(1) as isize).max(top + bounds.size.height);
        let mut builder = PathBuilder::stroke(px(1.));
        for &column in &state.rulers {
            let x = self.measure_indent_width(text_style, column, window) + last_layout.line_number_width;
            builder.move_to(point(x, top));
            builder.line_to(point(x, bottom));
        }
        builder.translate(bounds.origin);
        builder.build().ok()
    }

    /// Indent guides (Nucleus: colored by `state.indent_style`: the guide of the block the
    /// cursor is in, colors by level, or filled indentation).
    pub(super) fn layout_indent_guides(
        &self,
        state: &InputBaseState<M>,
        bounds: &Bounds<Pixels>,
        last_layout: &LastLayout,
        text_style: &TextStyle,
        window: &mut Window,
    ) -> IndentGuidesLayout {
        let mut out = IndentGuidesLayout::default();
        if !state.is_multi_line() || !state.mode.has_indent_guides() {
            return out;
        }

        let tab_size = state.mode.tab_size();
        let tab = tab_size.tab_size.max(1);
        let indent_width = self.measure_indent_width(text_style, tab, window);
        let line_height = last_layout.line_height;
        let style = &state.indent_style;

        // Guides per visible line. Nucleus: blank lines take the fewer guides of the lines
        // around them (like VS Code), so a block's guides stop at its last line.
        let mut levels: Vec<(Option<usize>, bool)> = last_layout
            .visible_buffer_lines
            .iter()
            .map(|&buffer_line| {
                let line = state.text.slice_line(buffer_line);
                let blank = line.chars().all(|c| c == ' ' || c == '\t' || c == '\r' || c == '\n');
                let n = (!blank).then(|| tab_size.indent_count(&line).div_ceil(tab));
                (n, blank)
            })
            .collect();
        let mut below = None;
        for l in levels.iter_mut().rev() {
            match l.0 {
                Some(n) => below = Some(n),
                None => l.0 = below,
            }
        }
        let mut above = 0usize;
        let levels: Vec<(usize, bool)> = levels
            .into_iter()
            .map(|(n, blank)| {
                let n = n.unwrap_or(0);
                if blank {
                    (n.min(above), true)
                } else {
                    above = n;
                    (n, false)
                }
            })
            .collect();

        let active = style
            .active_guide
            .and_then(|_| active_guide(&levels, &last_layout.visible_buffer_lines, state.cursor_position().line as usize));

        let guide_color = style.guide.unwrap_or(state.editor_style.border.opacity(0.85));
        let mut builders: Vec<(Hsla, PathBuilder)> = Vec::new();
        let mut stroke = |color: Hsla, x: Pixels, y: Pixels| {
            let b = match builders.iter_mut().find(|(c, _)| *c == color) {
                Some((_, b)) => b,
                None => {
                    builders.push((color, PathBuilder::stroke(px(1.))));
                    &mut builders.last_mut().expect("just pushed").1
                }
            };
            b.move_to(point(x, y));
            b.line_to(point(x, y + line_height));
        };

        let mut row_offset: isize = 0;
        for (i, line_layout) in last_layout.lines.iter().enumerate() {
            let offset_y = last_layout.local_row_y(row_offset);
            let rows = line_layout.wrapped_lines.len().max(1);
            let (n, _) = levels.get(i).copied().unwrap_or((0, true));
            for level in 0..n {
                let x = indent_width * level as f32 + last_layout.line_number_width;
                let rainbow = (!style.levels.is_empty()).then(|| style.levels[level % style.levels.len()]);
                if let (Some(color), true) = (rainbow, style.fill) {
                    let origin = point(x, offset_y) + bounds.origin;
                    out.fills.push((Bounds::new(origin, size(indent_width, line_height * rows as f32)), color));
                }
                let color = match (&active, rainbow) {
                    (Some((lvl, range)), _) if *lvl == level && range.contains(&i) => match rainbow {
                        // Rainbow lines: the active one is the same color, fully opaque.
                        Some(color) if !style.fill => Hsla { a: 1.0, ..color },
                        _ => style.active_guide.unwrap_or(guide_color),
                    },
                    (_, Some(color)) if !style.fill => color,
                    _ => guide_color,
                };
                for r in 0..rows {
                    stroke(color, x, offset_y + line_height * r as f32);
                }
            }
            row_offset += line_layout.wrapped_lines.len() as isize;
        }

        for (color, mut builder) in builders {
            builder.translate(bounds.origin);
            if let Ok(path) = builder.build() {
                out.paths.push((path, color));
            }
        }
        out
    }
}

/// Nucleus: indent guides to paint (fills under the guides).
#[derive(Default)]
pub(crate) struct IndentGuidesLayout {
    pub(crate) paths: Vec<(Path, Hsla)>,
    pub(crate) fills: Vec<(Bounds<Pixels>, Hsla)>,
}

/// Nucleus: the guide of the block the cursor is in (like VS Code): its level, and the visible
/// line indexes it spans. `levels` is (guides, blank) per visible line.
fn active_guide(levels: &[(usize, bool)], lines: &[usize], cursor_line: usize) -> Option<(usize, std::ops::Range<usize>)> {
    let at = lines.iter().position(|&l| l == cursor_line)?;
    let (n, _) = levels[at];
    // On a line that opens a block (the next line is deeper), the block's guide is active.
    let next = levels[at + 1..].iter().find(|(_, blank)| !blank).map(|(n, _)| *n);
    let level = match next {
        Some(next) if next > n => n,
        _ => n.checked_sub(1)?,
    };
    let inside = |i: usize| levels[i].0 > level;
    let mut start = at;
    while start > 0 && inside(start - 1) {
        start -= 1;
    }
    let mut end = at + 1;
    while end < levels.len() && inside(end) {
        end += 1;
    }
    if !inside(at) {
        // The cursor is on the line that opens the block: the guide starts below it.
        start = at + 1;
    }
    // Blank lines at the end of the block do not belong to it.
    while end > start && levels[end - 1].1 {
        end -= 1;
    }
    (start < end).then_some((level, start..end))
}

#[cfg(test)]
mod active_guide_tests {
    use super::active_guide;

    #[test]
    fn the_guide_of_the_block_around_the_cursor() {
        // def f():      0
        //     a = 1     1
        //               (blank)
        //     if x:     1
        //         b     2
        // c             0
        let levels = [(0, false), (1, false), (1, true), (1, false), (2, false), (0, false)];
        let lines: Vec<usize> = (0..6).collect();
        assert_eq!(active_guide(&levels, &lines, 1), Some((0, 1..5)));
        assert_eq!(active_guide(&levels, &lines, 0), Some((0, 1..5)));
        assert_eq!(active_guide(&levels, &lines, 4), Some((1, 4..5)));
        assert_eq!(active_guide(&levels, &lines, 3), Some((1, 4..5)));
        assert_eq!(active_guide(&levels, &lines, 5), None);
    }
}

/// Indent guides are a code-editor affordance.
impl InputBaseState<crate::input::EditorMode> {
    /// Set whether to show indent guides, default is true.
    #[doc(hidden)]
    pub fn indent_guides(mut self, indent_guides: bool) -> Self {
        if let LayoutMode::CodeEditor {
            indent_guides: l, ..
        } = &mut self.mode
        {
            *l = indent_guides;
        }
        self
    }

    /// Nucleus: the syntax colors for `range` (bytes), the same runs the editor paints.
    /// Text without a syntax style comes back with the default style (paint it in [`Self::foreground`]).
    pub fn syntax_styles(&self, range: std::ops::Range<usize>) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
        let Some(h) = self.mode.highlighter() else {
            return vec![(range, gpui::HighlightStyle::default())];
        };
        let h = h.borrow();
        let Some(h) = h.as_ref() else {
            return vec![(range, gpui::HighlightStyle::default())];
        };
        h.styles(&range, self.editor_style.highlight_styles.as_ref())
    }

    /// Nucleus: the color of text without a syntax style.
    pub fn foreground(&self) -> Hsla {
        self.editor_style.foreground
    }

    /// Nucleus: vertical rulers at these columns (empty for none).
    pub fn set_rulers(&mut self, rulers: Vec<usize>, cx: &mut Context<Self>) {
        if self.rulers != rulers {
            self.rulers = rulers;
            cx.notify();
        }
    }

    /// Nucleus: add cursors with Ctrl/Cmd+click instead of Alt+click (VS Code's
    /// `editor.multiCursorModifier: ctrlCmd`); Alt+click then does what Ctrl+click did.
    pub fn set_multi_cursor_with_ctrl(&mut self, ctrl: bool) {
        self.multi_cursor_with_ctrl = ctrl;
    }

    /// Set indent guides at runtime.
    pub fn set_indent_guides(
        &mut self,
        indent_guides: bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let LayoutMode::CodeEditor {
            indent_guides: l, ..
        } = &mut self.mode
        {
            *l = indent_guides;
        }
        cx.notify();
    }
}

impl<M: InputModeKind> InputBaseState<M> {
    pub(super) fn indent_inline(
        &mut self,
        _: &IndentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // First, try to accept inline completion if present
        if M::accept_inline_completion(self, window, cx) {
            return;
        }
        self.indent(false, window, cx);
    }

    pub(super) fn indent_block(&mut self, _: &Indent, window: &mut Window, cx: &mut Context<Self>) {
        self.indent(true, window, cx);
    }

    pub(super) fn outdent_inline(
        &mut self,
        _: &OutdentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.outdent(false, window, cx);
    }

    pub(super) fn outdent_block(
        &mut self,
        _: &Outdent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.outdent(true, window, cx);
    }

    pub(super) fn indent(&mut self, block: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_indent(IndentDirection::Indent, block, window, cx);
    }

    pub(super) fn outdent(&mut self, block: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_indent(IndentDirection::Outdent, block, window, cx);
    }

    /// Apply an indent or outdent across all selections as one batch edit.
    ///
    /// A batch keeps the whole operation a single undo transaction (instead of
    /// one push per line) and restores the correct multi-selection extents on
    /// undo/redo.
    fn apply_indent(
        &mut self,
        direction: IndentDirection,
        block: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_editable() || !self.is_multi_line() || !self.mode.is_indentable() {
            cx.propagate();
            return;
        }

        let tab_indent = self.mode.tab_size().to_string();
        let tab_len = tab_indent.len();

        // Non-collapsed selections and explicit block operations indent whole lines.
        let has_non_collapsed = self.selections.iter().any(|sel| !sel.is_collapsed());
        let use_block = has_non_collapsed || block;

        let before: Vec<CursorSelection> = self.selections.iter().copied().collect();

        let (edits, new_selections) = if use_block {
            self.compute_block_indent(direction, &tab_indent, tab_len)
        } else {
            self.compute_inline_indent(direction, tab_len)
        };

        if edits.is_empty() {
            return;
        }

        self.undo_manager.begin_transaction();
        self.replace_text_in_ranges(&edits, window, cx);
        self.selections.replace_all(new_selections);
        let after: Vec<CursorSelection> = self.selections.iter().copied().collect();
        self.undo_manager.record_selections(before, after);
        self.undo_manager.commit_transaction();

        self.scroll_to(self.cursor(), None, cx);
        cx.notify();
    }

    /// Build the per-line edits and resulting selections for a block
    /// indent/outdent across every selection.
    fn compute_block_indent(
        &self,
        direction: IndentDirection,
        tab_indent: &str,
        tab_len: usize,
    ) -> (Vec<(std::ops::Range<usize>, String)>, Vec<CursorSelection>) {
        let mut rows: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for sel in self.selections.iter() {
            let start_row = self.text.offset_to_point(sel.start).row;
            let end_row = self.text.offset_to_point(sel.end).row;
            for row in start_row..=end_row {
                rows.insert(row);
            }
        }

        let mut rows: Vec<usize> = rows.into_iter().collect();
        rows.sort_unstable();

        let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for row in rows {
            let line_start = self.text.line_start_offset(row);
            match direction {
                IndentDirection::Indent => {
                    edits.push((line_start..line_start, tab_indent.to_string()));
                }
                IndentDirection::Outdent => {
                    if self
                        .text
                        .slice(line_start..)
                        .chars()
                        .take(tab_indent.chars().count())
                        .eq(tab_indent.chars())
                    {
                        edits.push((line_start..line_start + tab_len, String::new()));
                    }
                }
            }
        }

        // Map both endpoints through every earlier edit, including edits belonging
        // to other cursors. A point inside removed indentation stays on its line.
        let map_offset = |offset: usize| match direction {
            IndentDirection::Indent => {
                offset + edits.partition_point(|(range, _)| range.start <= offset) * tab_len
            }
            IndentDirection::Outdent => {
                let preceding = edits.partition_point(|(range, _)| range.end <= offset);
                let partial = edits
                    .get(preceding)
                    .map_or(0, |(range, _)| offset.saturating_sub(range.start));
                offset - preceding * tab_len - partial
            }
        };
        let new_selections = self
            .selections
            .iter()
            .map(|sel| {
                let mut selection = *sel;
                selection.start = map_offset(sel.start);
                selection.end = map_offset(sel.end);
                selection.column_anchor = None;
                selection
            })
            .collect();

        (edits, new_selections)
    }

    /// Build the per-cursor edits and resulting cursors for a collapsed inline
    /// indent/outdent.
    fn compute_inline_indent(
        &self,
        direction: IndentDirection,
        tab_len: usize,
    ) -> (Vec<(std::ops::Range<usize>, String)>, Vec<CursorSelection>) {
        let tab_indent = self.mode.tab_size().to_string();

        // The edit range for each cursor: an insertion point for indent, the
        // removed range for a removable outdent.
        let mut ranges: Vec<std::ops::Range<usize>> = Vec::with_capacity(self.selections.len());
        for sel in self.selections.iter() {
            let cursor = sel.cursor_offset();
            match direction {
                IndentDirection::Indent => ranges.push(cursor..cursor),
                IndentDirection::Outdent => {
                    let row = self.text.offset_to_point(cursor).row;
                    let start = self.text.line_start_offset(row);
                    if self
                        .text
                        .slice(start..)
                        .chars()
                        .take(tab_indent.chars().count())
                        .eq(tab_indent.chars())
                    {
                        ranges.push(start..start + tab_len);
                    }
                }
            }
        }

        // Build disjoint edits, dropping any that would overlap a previous one.
        ranges.sort_by_key(|range| range.start);
        let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let mut last_end: Option<usize> = None;
        for range in ranges {
            if let Some(last_end) = last_end {
                if range.start < last_end {
                    continue;
                }
            }
            last_end = Some(range.end);
            let text = match direction {
                IndentDirection::Indent => tab_indent.to_string(),
                IndentDirection::Outdent => String::new(),
            };
            edits.push((range, text));
        }

        // Shift every cursor by the surviving edits before (or at) it. Cursors
        // whose own edit was dropped or not applicable keep their position.
        let mut new_selections: Vec<CursorSelection> = Vec::with_capacity(self.selections.len());
        for sel in self.selections.iter() {
            let cursor = sel.cursor_offset();
            let new_offset = match direction {
                IndentDirection::Indent => {
                    let inserted_before = edits
                        .iter()
                        .filter(|(range, _)| range.start <= cursor)
                        .count();
                    cursor + inserted_before * tab_len
                }
                IndentDirection::Outdent => {
                    let removed_before: usize = edits
                        .iter()
                        .map(|(range, _)| range.end.min(cursor) - range.start.min(cursor))
                        .sum();
                    cursor - removed_before
                }
            };
            let mut selection = CursorSelection::new(sel.id, new_offset, new_offset);
            selection.column_anchor = None;
            new_selections.push(selection);
        }

        (edits, new_selections)
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
enum IndentDirection {
    Indent,
    Outdent,
}

#[cfg(test)]
mod tests {
    use ropey::RopeSlice;

    use super::TabSize;

    #[test]
    fn test_tab_size() {
        let tab = TabSize {
            tab_size: 2,
            hard_tabs: false,
        };
        assert_eq!(tab.to_string(), "  ");
        let tab = TabSize {
            tab_size: 4,
            hard_tabs: false,
        };
        assert_eq!(tab.to_string(), "    ");

        let tab = TabSize {
            tab_size: 2,
            hard_tabs: true,
        };
        assert_eq!(tab.to_string(), "\t");
        let tab = TabSize {
            tab_size: 4,
            hard_tabs: true,
        };
        assert_eq!(tab.to_string(), "\t");
    }

    #[test]
    fn test_tab_size_indent_count() {
        let tab = TabSize {
            tab_size: 4,
            hard_tabs: false,
        };
        assert_eq!(tab.indent_count(&RopeSlice::from("abc")), 0);
        assert_eq!(tab.indent_count(&RopeSlice::from("  abc")), 2);
        assert_eq!(tab.indent_count(&RopeSlice::from("    abc")), 4);
        assert_eq!(tab.indent_count(&RopeSlice::from("\tabc")), 4);
        assert_eq!(tab.indent_count(&RopeSlice::from("  \tabc")), 4);
        assert_eq!(tab.indent_count(&RopeSlice::from(" \t abc  ")), 5);
        assert_eq!(tab.indent_count(&RopeSlice::from(" \t \tabc")), 8);
        assert_eq!(tab.indent_count(&RopeSlice::from("    \tabc")), 8);
        assert_eq!(tab.indent_count(&RopeSlice::from("abc")), 0);
    }
}

/// Tab size only means something where there is more than one line to indent.
impl<M: crate::input::MultiLineMode> InputBaseState<M> {
    /// Set the tab size for the input.
    #[doc(hidden)]
    pub fn tab_size(mut self, tab: TabSize) -> Self {
        match &mut self.mode {
            LayoutMode::PlainText { tab: t, .. } => *t = tab,
            LayoutMode::CodeEditor { tab: t, .. } => *t = tab,
            _ => {}
        }
        self
    }

    pub fn set_tab_size(&mut self, tab: TabSize, cx: &mut Context<Self>) {
        match &mut self.mode {
            LayoutMode::PlainText { tab: value, .. }
            | LayoutMode::CodeEditor { tab: value, .. } => *value = tab,
            _ => {}
        }
        cx.notify();
    }
}
