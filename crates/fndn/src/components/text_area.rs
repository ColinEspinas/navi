//! text area — several lines of editable text that grow with what is
//! written, following fndn's textarea: as tall as its text, from one line
//! up to a most, past which the text scrolls inside it. Growing is instant:
//! the height follows each keystroke.
//!
//! Like [`TextField`](super::text_field::TextField) it is the bare field:
//! it paints its text, its selection and its caret, and nothing around it.
//! What holds it gives it a box. The blinking caret is the focus indicator,
//! as in fndn's chat composer, where focus never recolours an edge.
//!
//! Lines wrap at the field's width. Enter adds a line, unless the area
//! sends on Enter ([`TextArea::submit_on_enter`]): then Enter asks for the
//! text to be sent, Shift+Enter adds a line, and nothing is sent while an
//! input method is still composing. Up and Down move between the lines
//! drawn; what holds the area can take them first, in the capture phase,
//! as a list of suggestions does.
//!
//! The editing keys are those of the text field, bound in this area's
//! context too. Pasted text keeps its lines.

use super::text_field::{
    Backspace, Copy, Cut, Delete, DeleteWordLeft, DeleteWordRight, End, Home, Left, Paste, Right,
    SelectAll, SelectLeft, SelectRight, SelectToEnd, SelectToStart, SelectWordLeft,
    SelectWordRight, WordLeft, WordRight,
};
use crate::ActiveTheme as _;
use gpui::{
    App, AvailableSpace, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element,
    ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    ParentElement as _, Pixels, Point, Render, ScrollEvent, SharedString, Size, Style, Styled as _,
    Task, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine, div, fill,
    point, px, relative, size,
};
use std::{
    ops::Range,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation as _;

/// The context the editing keys are bound in for a text area.
pub(crate) const KEY_CONTEXT: &str = "TextArea";
const CARET_WIDTH: Pixels = px(1.5);
const CARET_BLINK: Duration = Duration::from_millis(530);
/// The most lines shown before the text scrolls, unless another is given:
/// fndn's composer field grows to about eight lines.
const MOST_LINES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextAreaEvent {
    /// The text is no longer what it was.
    Changed,
    /// Enter was pressed in an area that sends on Enter.
    Submit,
}

/// One line of the text, between two line breaks, as it was laid out.
struct LaidLine {
    /// Where it starts in the text, in bytes.
    start: usize,
    layout: WrappedLine,
    /// The rows it is drawn on, wrapped at the area's width, each as the
    /// range of the line it holds.
    rows: Vec<Range<usize>>,
    /// The row of the whole text it starts on.
    first_row: usize,
}

impl LaidLine {
    /// The row of this line `offset` is drawn on: at a wrap, the row that
    /// starts there.
    fn row_of(&self, offset: usize) -> usize {
        self.rows
            .iter()
            .rposition(|row| row.start <= offset)
            .unwrap_or(0)
    }

    /// How far into its row `offset` is drawn.
    fn x_of(&self, offset: usize) -> Pixels {
        let row = &self.rows[self.row_of(offset)];
        let line = &self.layout.unwrapped_layout;
        line.x_for_index(offset) - line.x_for_index(row.start)
    }
}

/// The text as it was last laid out, in what it was laid out for.
#[derive(Default)]
struct Laid {
    lines: Vec<LaidLine>,
    line_height: Pixels,
    /// Where the text was drawn, in the window.
    bounds: Option<Bounds<Pixels>>,
}

impl Laid {
    fn rows(&self) -> usize {
        self.lines
            .last()
            .map_or(1, |line| line.first_row + line.rows.len())
    }

    /// The line `offset` of the text is in.
    fn line_of(&self, offset: usize) -> Option<&LaidLine> {
        self.lines
            .iter()
            .rev()
            .find(|line| line.start <= offset)
            .or(self.lines.first())
    }

    /// Where the caret at `offset` stands, from the top left of the text.
    fn point_of(&self, offset: usize) -> Point<Pixels> {
        let Some(line) = self.line_of(offset) else {
            return point(px(0.), px(0.));
        };
        let local = offset.saturating_sub(line.start).min(line.layout.len());
        let row = line.first_row + line.row_of(local);
        point(line.x_of(local), self.line_height * row as f32)
    }

    /// The place in the text closest to `at`, from the top left of the
    /// text.
    fn offset_at(&self, at: Point<Pixels>) -> usize {
        if self.lines.is_empty() || self.line_height <= px(0.) {
            return 0;
        }
        let row = (at.y / self.line_height).floor().max(0.) as usize;
        let Some(line) = self
            .lines
            .iter()
            .rev()
            .find(|line| line.first_row <= row)
            .or(self.lines.first())
        else {
            return 0;
        };
        let row_in_line = (row - line.first_row.min(row)).min(line.rows.len() - 1);
        let range = &line.rows[row_in_line];
        let layout = &line.layout.unwrapped_layout;
        let start_x = layout.x_for_index(range.start);
        let offset = layout
            .closest_index_for_x(start_x + at.x.max(px(0.)))
            .clamp(range.start, range.end);
        // The end of a row that wraps is the start of the next: a place
        // past the end of such a row is the last before it.
        let offset = if offset == range.end && row_in_line + 1 < line.rows.len() {
            previous_char(line.layout.text.as_ref(), range.end).max(range.start)
        } else {
            offset
        };
        line.start + offset
    }
}

/// The start of the character before `offset` of `text`.
fn previous_char(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())]
        .char_indices()
        .next_back()
        .map_or(0, |(at, _)| at)
}

/// The text as typed or pasted, its line breaks made `\n`.
fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// The rows a wrapped line is drawn on.
fn rows_of(layout: &WrappedLine, line_height: Pixels) -> Vec<Range<usize>> {
    let count = layout.wrap_boundaries().len() + 1;
    let len = layout.len();
    let mut starts: Vec<usize> = (0..count)
        .map(|row| {
            if row == 0 {
                return 0;
            }
            let at = point(px(0.), line_height * (row as f32 + 0.5));
            layout
                .closest_index_for_position(at, line_height)
                .unwrap_or_else(|start| start)
        })
        .collect();
    // Never backwards, whatever the shaper said.
    for at in 1..starts.len() {
        starts[at] = starts[at].max(starts[at - 1]).min(len);
    }
    starts
        .iter()
        .enumerate()
        .map(|(at, start)| *start..starts.get(at + 1).copied().unwrap_or(len))
        .collect()
}

pub struct TextArea {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    /// In bytes of `content`, always on character boundaries.
    selected_range: Range<usize>,
    /// The caret is at the start of the selection instead of its end.
    selection_reversed: bool,
    /// The text an input method is still composing.
    marked_range: Option<Range<usize>>,
    laid: Laid,
    /// How far the text is scrolled down.
    scroll: Pixels,
    /// The caret moved: the next drawing scrolls it into view.
    follow_caret: bool,
    /// Where Up and Down keep the caret across, as the user left it.
    wanted_x: Option<Pixels>,
    most_lines: usize,
    submit_on_enter: bool,
    is_selecting: bool,
    caret_shown: bool,
    /// The caret stays shown until then: it does not blink away under the
    /// user's hands.
    caret_held_until: Instant,
    _blink: Task<()>,
}

impl EventEmitter<TextAreaEvent> for TextArea {}

impl Focusable for TextArea {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextArea {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let blink = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK).await;
                let area = this.update_in(cx, |this, window, cx| {
                    if !this.focus_handle.is_focused(window) {
                        return;
                    }
                    let shown = Instant::now() < this.caret_held_until || !this.caret_shown;
                    if shown != this.caret_shown {
                        this.caret_shown = shown;
                        cx.notify();
                    }
                });
                if area.is_err() {
                    break;
                }
            }
        });
        Self {
            // Tab reaches it among the controls around it.
            focus_handle: cx.focus_handle().tab_stop(true),
            content: SharedString::default(),
            placeholder: SharedString::default(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            laid: Laid::default(),
            scroll: px(0.),
            follow_caret: false,
            wanted_x: None,
            most_lines: MOST_LINES,
            submit_on_enter: false,
            is_selecting: false,
            caret_shown: true,
            caret_held_until: Instant::now(),
            _blink: blink,
        }
    }

    /// What the empty area shows.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Changes what the empty area shows.
    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// The most lines shown before the text scrolls.
    pub fn most_lines(mut self, lines: usize) -> Self {
        self.most_lines = lines.max(1);
        self
    }

    /// Enter asks for the text to be sent, as [`TextAreaEvent::Submit`],
    /// and Shift+Enter adds a line.
    pub fn submit_on_enter(mut self, submit: bool) -> Self {
        self.submit_on_enter = submit;
        self
    }

    /// Changes the most lines shown before the text scrolls, as the room
    /// the area is given changes.
    pub fn set_most_lines(&mut self, lines: usize, cx: &mut Context<Self>) {
        let lines = lines.max(1);
        if lines != self.most_lines {
            self.most_lines = lines;
            self.follow_caret = true;
            cx.notify();
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// The place in the text, in bytes, closest to `position` in the
    /// window, as the area was last drawn: what a click there points at.
    pub fn offset_at(&self, position: Point<Pixels>) -> usize {
        self.offset_for_position(position)
    }

    /// Whether an input method is composing text in the area.
    pub fn is_composing(&self) -> bool {
        self.marked_range.is_some()
    }

    /// Replaces the text and puts the caret after it. Emits no event: the
    /// caller knows what it set.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text: SharedString = text.into();
        self.content = normalized(&text).into();
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.wanted_x = None;
        self.follow_caret = true;
        self.hold_caret();
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        self.hold_caret();
        cx.notify();
    }

    fn hold_caret(&mut self) {
        self.caret_shown = true;
        self.caret_held_until = Instant::now() + CARET_BLINK;
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.follow_caret = true;
        self.hold_caret();
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.follow_caret = true;
        self.hold_caret();
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    /// Replaces the selection, as typing does.
    fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.content.len())
    }

    /// The words of the text, without the spaces between them.
    fn words(&self) -> impl Iterator<Item = (usize, &str)> {
        self.content
            .split_word_bound_indices()
            .filter(|(_, word)| !word.trim().is_empty())
    }

    fn previous_word_start(&self, offset: usize) -> usize {
        self.words()
            .map(|(start, _)| start)
            .take_while(|start| *start < offset)
            .last()
            .unwrap_or(0)
    }

    fn next_word_end(&self, offset: usize) -> usize {
        self.words()
            .map(|(start, word)| start + word.len())
            .find(|end| *end > offset)
            .unwrap_or(self.content.len())
    }

    /// Where the line `offset` is in starts.
    fn line_start(&self, offset: usize) -> usize {
        self.content[..offset].rfind('\n').map_or(0, |at| at + 1)
    }

    /// Where the line `offset` is in ends, before its line break.
    fn line_end(&self, offset: usize) -> usize {
        self.content[offset..]
            .find('\n')
            .map_or(self.content.len(), |at| offset + at)
    }

    /// The place a row up (`rows` < 0) or down from the caret, at the
    /// column the user keeps: `None` past the first or last row.
    fn offset_rows_away(&mut self, rows: i32) -> Option<usize> {
        let caret = self.laid.point_of(self.cursor_offset());
        let x = *self.wanted_x.get_or_insert(caret.x);
        let line_height = self.laid.line_height;
        let row = (caret.y / line_height).round() as i32 + rows;
        if row < 0 || row as usize >= self.laid.rows() {
            return None;
        }
        Some(
            self.laid
                .offset_at(point(x, line_height * (row as f32 + 0.5))),
        )
    }

    /// Up, Down and Enter, which mean something in several lines: taken
    /// here rather than bound, so that what holds the area can take them
    /// first.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
            return;
        }
        match keystroke.key.as_str() {
            "enter" => {
                // The input method's own Enter ends what it composes.
                if self.marked_range.is_some() {
                    return;
                }
                if self.submit_on_enter && !modifiers.shift {
                    cx.emit(TextAreaEvent::Submit);
                } else {
                    self.insert("\n", window, cx);
                }
            }
            key @ ("up" | "down") => {
                // Moving across rows keeps the column the user was at:
                // `offset_rows_away` holds it until another key moves.
                let rows = if key == "up" { -1 } else { 1 };
                let target = self.offset_rows_away(rows).unwrap_or(if rows < 0 {
                    0
                } else {
                    self.content.len()
                });
                if modifiers.shift {
                    self.select_to(target, window, cx);
                } else {
                    self.move_to(target, window, cx);
                }
                cx.stop_propagation();
                return;
            }
            _ => return,
        }
        self.wanted_x = None;
        cx.stop_propagation();
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
        }
        self.insert("", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
        }
        self.insert("", window, cx);
    }

    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_word_start(self.cursor_offset()), window, cx);
        }
        self.insert("", window, cx);
    }

    fn delete_word_right(
        &mut self,
        _: &DeleteWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_word_end(self.cursor_offset()), window, cx);
        }
        self.insert("", window, cx);
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx);
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx);
        }
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        self.move_to(self.previous_word_start(self.cursor_offset()), window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        self.move_to(self.next_word_end(self.cursor_offset()), window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wanted_x = None;
        self.select_to(self.previous_word_start(self.cursor_offset()), window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wanted_x = None;
        self.select_to(self.next_word_end(self.cursor_offset()), window, cx);
    }

    fn select_all_action(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
    }

    /// Home and End go to the start and end of the line the caret is in.
    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        self.move_to(self.line_start(self.cursor_offset()), window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        self.move_to(self.line_end(self.cursor_offset()), window, cx);
    }

    fn select_to_start(&mut self, _: &SelectToStart, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        self.select_to(self.line_start(self.cursor_offset()), window, cx);
    }

    fn select_to_end(&mut self, _: &SelectToEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted_x = None;
        self.select_to(self.line_end(self.cursor_offset()), window, cx);
    }

    /// What was copied goes in as it is, with its lines.
    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.insert(&normalized(&text), window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.insert("", window, cx);
        }
    }

    /// The place in the text under `position`, in the window.
    fn offset_for_position(&self, position: Point<Pixels>) -> usize {
        let Some(bounds) = self.laid.bounds else {
            return 0;
        };
        if self.content.is_empty() {
            return 0;
        }
        let local = position - bounds.origin;
        self.laid.offset_at(point(local.x, local.y + self.scroll))
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wanted_x = None;
        let index = self.offset_for_position(event.position);
        match event.click_count {
            2 => {
                let word = self
                    .content
                    .split_word_bound_indices()
                    .map(|(start, word)| start..start + word.len())
                    .find(|word| word.contains(&index) || word.end == self.content.len());
                if let Some(word) = word {
                    self.move_to(word.start, window, cx);
                    self.select_to(word.end, window, cx);
                }
            }
            count if count >= 3 => {
                let (start, end) = (self.line_start(index), self.line_end(index));
                self.move_to(start, window, cx);
                self.select_to(end, window, cx);
            }
            _ => {
                self.is_selecting = true;
                if event.modifiers.shift {
                    self.select_to(index, window, cx);
                } else {
                    self.move_to(index, window, cx);
                }
            }
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to(self.offset_for_position(event.position), window, cx);
        }
    }

    /// The wheel scrolls the text when there is more than is shown.
    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bounds) = self.laid.bounds else {
            return;
        };
        let furthest =
            (self.laid.line_height * self.laid.rows() as f32 - bounds.size.height).max(px(0.));
        if furthest <= px(0.) {
            return;
        }
        let delta = event.delta.pixel_delta(window.line_height()).y;
        let scroll = (self.scroll - delta).clamp(px(0.), furthest);
        if scroll != self.scroll {
            self.scroll = scroll;
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for character in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += character.len_utf16();
            utf8_offset += character.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for character in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += character.len_utf8();
            utf16_offset += character.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }
}

impl EntityInputHandler for TextArea {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        self.follow_caret = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = normalized(new_text);
        let changed = !(range.is_empty() && new_text.is_empty());
        self.content =
            (self.content[..range.start].to_owned() + &new_text + &self.content[range.end..])
                .into();
        let caret = range.start + new_text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        self.wanted_x = None;
        self.follow_caret = true;
        self.hold_caret();
        window.notify_text_input_changed(&self.focus_handle);
        if changed {
            cx.emit(TextAreaEvent::Changed);
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.content =
            (self.content[..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.marked_range =
            (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let inserted_start = self.offset_to_utf16(range.start);
        let inserted_length = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(inserted_start + selected.start.min(inserted_length)
                        ..inserted_start + selected.end.min(inserted_length)),
                )
            })
            .unwrap_or_else(|| {
                let caret = range.start + new_text.len();
                caret..caret
            });
        self.selection_reversed = false;
        self.follow_caret = true;
        self.hold_caret();
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextAreaEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.laid.lines.is_empty() {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        let start = self.laid.point_of(range.start);
        let end = self.laid.point_of(range.end);
        let line_height = self.laid.line_height;
        let top = bounds.top() + start.y - self.scroll;
        // Across rows, the input method is given the first.
        let right = if end.y == start.y { end.x } else { start.x };
        Some(Bounds::from_corners(
            point(bounds.left() + start.x, top),
            point(bounds.left() + right.max(start.x), top + line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.laid.bounds?;
        let local = bounds.localize(&point)?;
        let offset = self
            .laid
            .offset_at(gpui::point(local.x, local.y + self.scroll));
        Some(self.offset_to_utf16(offset))
    }
}

impl Render for TextArea {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_all_action))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_to_start))
            .on_action(cx.listener(Self::select_to_end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(TextBlock { area: cx.entity() })
    }
}

/// The text itself, with its selection and caret.
struct TextBlock {
    area: Entity<TextArea>,
}

struct TextBlockPrepaint {
    laid: Option<Laid>,
    /// Where the top left of the text is drawn, scrolled.
    origin: Point<Pixels>,
    caret: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
}

/// What the area draws: its text, or its placeholder in a quieter ink, and
/// the runs that colour it, the text being composed underlined.
fn drawn(area: &TextArea, window: &Window, cx: &App) -> (SharedString, Vec<TextRun>) {
    let style = window.text_style();
    let colors = cx.theme().colors();
    let (text, color) = if area.content.is_empty() {
        (area.placeholder.clone(), colors.ink_3.into())
    } else {
        (area.content.clone(), style.color)
    };
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = match area
        .marked_range
        .as_ref()
        .filter(|_| !area.content.is_empty())
    {
        Some(marked) => vec![
            TextRun {
                len: marked.start,
                ..run.clone()
            },
            TextRun {
                len: marked.end - marked.start,
                underline: Some(UnderlineStyle {
                    color: Some(run.color),
                    thickness: px(1.),
                    wavy: false,
                }),
                ..run.clone()
            },
            TextRun {
                len: text.len() - marked.end,
                ..run
            },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect(),
        None => vec![run],
    };
    (text, runs)
}

impl Element for TextBlock {
    type RequestLayoutState = ();
    type PrepaintState = TextBlockPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let area = self.area.read(cx);
        let (text, runs) = drawn(area, window, cx);
        let most_lines = area.most_lines;
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        // As tall as the rows of the text at the width it is given, from
        // one up to the most.
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let rows = window
                .text_system()
                .shape_text(text.clone(), font_size, &runs, width, None)
                .map(|lines| {
                    lines
                        .iter()
                        .map(|line| line.wrap_boundaries().len() + 1)
                        .sum::<usize>()
                })
                .unwrap_or(1);
            Size {
                width: width.unwrap_or(px(0.)),
                height: line_height * rows.clamp(1, most_lines) as f32,
            }
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let colors = cx.theme().colors();
        let style = window.text_style();
        let line_height = window.line_height();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let area = self.area.read(cx);
        let (text, runs) = drawn(area, window, cx);
        let empty = area.content.is_empty();
        let shaped = window
            .text_system()
            .shape_text(text, font_size, &runs, Some(bounds.size.width), None)
            .unwrap_or_default();
        let mut laid = Laid {
            lines: Vec::new(),
            line_height,
            bounds: Some(bounds),
        };
        let mut start = 0;
        let mut first_row = 0;
        for layout in shaped {
            let rows = rows_of(&layout, line_height);
            let next = start + layout.len() + 1;
            let row_count = rows.len();
            laid.lines.push(LaidLine {
                // The placeholder is no text: everything of it is at 0.
                start: if empty { 0 } else { start },
                layout,
                rows,
                first_row,
            });
            start = next;
            first_row += row_count;
        }
        let selected = if empty {
            0..0
        } else {
            area.selected_range.clone()
        };
        let cursor = if empty { 0 } else { area.cursor_offset() };
        let caret_shown = area.caret_shown;

        // Scroll just enough to keep the caret in view, when it moved.
        let content_height = line_height * laid.rows() as f32;
        let furthest = (content_height - bounds.size.height).max(px(0.));
        let caret_at = laid.point_of(cursor);
        let mut scroll = area.scroll.min(furthest);
        if area.follow_caret {
            scroll = scroll
                .min(caret_at.y)
                .max(caret_at.y + line_height - bounds.size.height)
                .clamp(px(0.), furthest);
        }
        let origin = point(bounds.left(), bounds.top() - scroll);

        let caret = (selected.is_empty() && caret_shown).then(|| {
            fill(
                Bounds::new(origin + caret_at, size(CARET_WIDTH, line_height)),
                style.color,
            )
        });
        let mut selection = Vec::new();
        if !selected.is_empty() {
            let tint = gpui::Hsla::from(colors.accent).opacity(0.3);
            for line in &laid.lines {
                let line_end = line.start + line.layout.len();
                if selected.end < line.start || selected.start > line_end {
                    continue;
                }
                for (at, row) in line.rows.iter().enumerate() {
                    let from = selected.start.saturating_sub(line.start).max(row.start);
                    let to = (selected.end - line.start.min(selected.end)).min(row.end);
                    // The line break of a selected line shows as a little room.
                    let takes_break = at + 1 == line.rows.len() && selected.end > line_end;
                    if from > to || (from == to && !takes_break) {
                        continue;
                    }
                    let layout = &line.layout.unwrapped_layout;
                    let left = layout.x_for_index(from) - layout.x_for_index(row.start);
                    let mut right = layout.x_for_index(to) - layout.x_for_index(row.start);
                    if takes_break {
                        right += px(4.);
                    }
                    let top = line_height * (line.first_row + at) as f32;
                    selection.push(fill(
                        Bounds::from_corners(
                            origin + point(left, top),
                            origin + point(right, top + line_height),
                        ),
                        tint,
                    ));
                }
            }
        }
        self.area.update(cx, |area, _| {
            area.scroll = scroll;
            area.follow_caret = false;
        });
        TextBlockPrepaint {
            laid: Some(laid),
            origin,
            caret,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.area.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.area.clone()),
            cx,
        );
        let focused = focus_handle.is_focused(window);
        let line_height = window.line_height();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for selection in prepaint.selection.drain(..) {
                window.paint_quad(selection);
            }
            for line in prepaint.laid.iter().flat_map(|laid| &laid.lines) {
                let origin = prepaint.origin + point(px(0.), line_height * line.first_row as f32);
                // A line that cannot be painted is left out: nothing to
                // recover here.
                let _ = line
                    .layout
                    .paint(origin, line_height, TextAlign::Left, None, window, cx);
            }
            if focused && let Some(caret) = prepaint.caret.take() {
                window.paint_quad(caret);
            }
        });
        // What was drawn is what the pointer and the input method go by.
        if let Some(laid) = prepaint.laid.take() {
            self.area.update(cx, |area, _| area.laid = laid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_of_every_system_are_one() {
        assert_eq!(normalized("a\r\nb\rc\nd"), "a\nb\nc\nd");
    }

    #[test]
    fn the_character_before_a_place() {
        assert_eq!(previous_char("ab\u{e9}", 4), 2);
        assert_eq!(previous_char("ab", 1), 0);
        assert_eq!(previous_char("", 0), 0);
    }
}
