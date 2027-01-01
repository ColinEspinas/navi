//! text field — one line of editable text, with the caret, selection,
//! clipboard and input-method support a native field has.
//!
//! This is the bare field: it paints its text and nothing around it. What
//! holds it gives it a box, as fndn's `input` and `search` do. The blinking
//! caret is the focus indicator, as in fndn's search.
//!
//! The field takes the editing keys only. Enter, Escape and the arrows that
//! mean nothing in one line pass through to whatever holds it.
//!
//! A masked field hides what is typed, as a password field does: it draws
//! a bullet for each character and never shapes the text itself, tells the
//! text to no input method, and neither copies nor cuts it. It gives no
//! hint of what the text is made of either: there are no words in it to
//! move by or to select. The field has no accessibility text of its own,
//! masked or not.
//!
//! A field asks for a menu as a native one has it, with the pointer's other
//! button or from the keyboard, and shows none itself: an application has
//! one way to show its menus, and says so with [`on_text_field_menu`]. The
//! field tells what its menu can do now, and does what was chosen: see
//! [`TextField::can`] and [`TextField::edit`].

use crate::{ActiveTheme as _, MenuPanel};
use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Global,
    GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    ParentElement as _, Pixels, Point, Render, ShapedLine, SharedString, Style, Styled as _, Task,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, WeakEntity, Window, actions, div, fill,
    point, prelude::FluentBuilder as _, px, relative, size,
};
use std::{
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation as _;

actions!(
    text_field,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Left,
        Right,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectAll,
        Home,
        End,
        SelectToStart,
        SelectToEnd,
        Paste,
        Cut,
        Copy,
        AskMenu,
    ]
);

/// What a field's menu does to its text, or with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEdit {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// A field asks for its menu.
pub struct TextFieldMenu {
    pub field: Entity<TextField>,
    /// Where in the window: under the pointer, or under the caret when the
    /// menu is asked for from the keyboard.
    pub at: Point<Pixels>,
    pub with_keys: bool,
}

type MenuAsked = Rc<dyn Fn(TextFieldMenu, &mut Window, &mut App)>;

/// What shows the menus of the application's text fields.
struct Menus(MenuAsked);

impl Global for Menus {}

/// Has every text field ask `on_ask` for its menu. Until this is called the
/// fields have none.
pub fn on_text_field_menu(
    cx: &mut App,
    on_ask: impl Fn(TextFieldMenu, &mut Window, &mut App) + 'static,
) {
    cx.set_global(Menus(Rc::new(on_ask)));
}

/// Asks for the menu of `field`. Not from inside an update of the field:
/// what shows the menu reads it.
fn ask_menu(
    field: &WeakEntity<TextField>,
    at: Point<Pixels>,
    with_keys: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let on_ask = cx.try_global::<Menus>().map(|menus| menus.0.clone());
    if let (Some(field), Some(on_ask)) = (field.upgrade(), on_ask) {
        on_ask(
            TextFieldMenu {
                field,
                at,
                with_keys,
            },
            window,
            cx,
        );
    }
}

pub(crate) const KEY_CONTEXT: &str = "TextField";
const CARET_WIDTH: Pixels = px(1.5);
const CARET_BLINK: Duration = Duration::from_millis(530);
/// What a masked field draws in place of each character.
const MASK: &str = "\u{2022}";

/// What a masked field draws for `text`: a bullet for each character, as
/// the user counts them.
fn mask(text: &str) -> String {
    MASK.repeat(text.graphemes(true).count())
}

/// Where `offset` of `text` is in its mask.
fn masked_offset(text: &str, offset: usize) -> usize {
    let before = text
        .grapheme_indices(true)
        .take_while(|(start, _)| *start < offset)
        .count();
    before * MASK.len()
}

/// Where `offset` of the mask of `text` is in `text`.
fn unmasked_offset(text: &str, offset: usize) -> usize {
    text.grapheme_indices(true)
        .nth(offset / MASK.len())
        .map_or(text.len(), |(start, _)| start)
}

/// What was typed of `text`: all of it, but for a completion from
/// `completion` on that is still selected, and so still to be taken or not.
fn typed_part<'a>(text: &'a str, selected: &Range<usize>, completion: Option<usize>) -> &'a str {
    match completion {
        Some(start) if *selected == (start..text.len()) => &text[..start],
        _ => text,
    }
}

/// What copying takes from a field: the selection, and nothing of a text
/// that is hidden.
fn copied(text: &str, selected: &Range<usize>, masked: bool) -> Option<String> {
    (!masked && !selected.is_empty()).then(|| text[selected.clone()].to_string())
}

/// Binds the editing keys of every text field and text area, as the
/// platform has them.
pub(crate) fn bind_keys(cx: &mut App) {
    bind_keys_in(KEY_CONTEXT, cx);
    bind_keys_in(super::text_area::KEY_CONTEXT, cx);
}

fn bind_keys_in(context: &'static str, cx: &mut App) {
    let mac = cfg!(target_os = "macos");
    // The chord on this platform, of the two a binding is written with:
    // elsewhere, then on macOS.
    let on = |elsewhere: &'static str, macos: &'static str| if mac { macos } else { elsewhere };
    let context = Some(context);
    let mut bindings = vec![
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("shift-home", SelectToStart, context),
        KeyBinding::new("shift-end", SelectToEnd, context),
        KeyBinding::new(
            on("ctrl-backspace", "alt-backspace"),
            DeleteWordLeft,
            context,
        ),
        KeyBinding::new(on("ctrl-delete", "alt-delete"), DeleteWordRight, context),
        KeyBinding::new(on("ctrl-left", "alt-left"), WordLeft, context),
        KeyBinding::new(on("ctrl-right", "alt-right"), WordRight, context),
        KeyBinding::new(
            on("ctrl-shift-left", "alt-shift-left"),
            SelectWordLeft,
            context,
        ),
        KeyBinding::new(
            on("ctrl-shift-right", "alt-shift-right"),
            SelectWordRight,
            context,
        ),
        KeyBinding::new(on("ctrl-a", "cmd-a"), SelectAll, context),
        KeyBinding::new(on("ctrl-v", "cmd-v"), Paste, context),
        KeyBinding::new(on("ctrl-c", "cmd-c"), Copy, context),
        KeyBinding::new(on("ctrl-x", "cmd-x"), Cut, context),
    ];
    if !mac {
        // The keys that ask for a menu, where keyboards and habits have them.
        bindings.extend([
            KeyBinding::new("shift-f10", AskMenu, context),
            KeyBinding::new("menu", AskMenu, context),
        ]);
    }
    if mac {
        bindings.extend([
            KeyBinding::new("cmd-left", Home, context),
            KeyBinding::new("cmd-right", End, context),
            KeyBinding::new("cmd-shift-left", SelectToStart, context),
            KeyBinding::new("cmd-shift-right", SelectToEnd, context),
        ]);
    }
    cx.bind_keys(bindings);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextFieldEvent {
    /// The text is no longer what it was.
    Changed,
}

/// Whether what is on the clipboard is taken by who has the field, and not
/// written in it.
type TakesPasted = fn(&ClipboardItem) -> bool;
type OnPasted = Rc<dyn Fn(ClipboardItem, &mut Window, &mut App)>;
type OnBackspaceAtStart = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct TextField {
    focus_handle: FocusHandle,
    /// Who takes some of what is pasted: see [`TextField::on_pasted`].
    pasted: Option<(TakesPasted, OnPasted)>,
    /// See [`TextField::on_backspace_at_start`].
    backspace_at_start: Option<OnBackspaceAtStart>,
    content: SharedString,
    placeholder: SharedString,
    /// The text is hidden: bullets are drawn in its place.
    masked: bool,
    /// In bytes of `content`, always on character boundaries.
    selected_range: Range<usize>,
    /// The caret is at the start of the selection instead of its end.
    selection_reversed: bool,
    /// The text an input method is still composing.
    marked_range: Option<Range<usize>>,
    /// Where the completion of what was typed starts, since the text last
    /// changed: see [`TextField::complete`].
    completion: Option<usize>,
    /// The last change of the text typed something, rather than took away,
    /// pasted or set it.
    wrote: bool,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// How far the text is scrolled to keep the caret in view.
    scroll: Pixels,
    is_selecting: bool,
    caret_shown: bool,
    /// The caret stays shown until then: it does not blink away under the user's hands.
    caret_held_until: Instant,
    _blink: Task<()>,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextField {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let blink = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK).await;
                let field = this.update_in(cx, |this, window, cx| {
                    if !this.focus_handle.is_focused(window) {
                        return;
                    }
                    let shown = Instant::now() < this.caret_held_until || !this.caret_shown;
                    if shown != this.caret_shown {
                        this.caret_shown = shown;
                        cx.notify();
                    }
                });
                if field.is_err() {
                    break;
                }
            }
        });
        Self {
            // Tab reaches it among the controls around it.
            focus_handle: cx.focus_handle().tab_stop(true),
            pasted: None,
            backspace_at_start: None,
            content: SharedString::default(),
            placeholder: SharedString::default(),
            masked: false,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            completion: None,
            wrote: false,
            last_layout: None,
            last_bounds: None,
            scroll: px(0.),
            is_selecting: false,
            caret_shown: true,
            caret_held_until: Instant::now(),
            _blink: blink,
        }
    }

    /// Has `handler` given what is pasted when `takes` says it is for it:
    /// an image, in a field that holds more than text. All else is pasted
    /// as text.
    pub fn on_pasted(
        mut self,
        takes: TakesPasted,
        handler: impl Fn(ClipboardItem, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.pasted = Some((takes, Rc::new(handler)));
        self
    }

    /// Called when Backspace is pressed with the caret at the start and
    /// nothing selected: it takes away what stands before the text, in a
    /// field that has something there.
    pub fn on_backspace_at_start(
        mut self,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.backspace_at_start = Some(Rc::new(handler));
        self
    }

    /// Takes the first `length` bytes off the text, which stand for
    /// something shown another way now. The caret stays where it is among
    /// the rest. Nothing is told: who asks knows.
    pub fn take_start(&mut self, length: usize, cx: &mut Context<Self>) {
        let Some(rest) = self.content.get(length..) else {
            return;
        };
        self.content = rest.to_string().into();
        self.completion = None;
        self.selected_range = self.selected_range.start.saturating_sub(length)
            ..self.selected_range.end.saturating_sub(length);
        self.marked_range = None;
        self.scroll = px(0.);
        self.hold_caret();
        cx.notify();
    }

    /// What the empty field shows.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Changes what the empty field shows.
    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// Hides what is typed, as a password field does: the field draws a
    /// bullet for each character and never the text, tells the text to no
    /// input method, and neither copies nor cuts it.
    pub fn masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    /// Hides what is typed, or shows it again.
    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        if self.masked != masked {
            self.masked = masked;
            self.hold_caret();
            cx.notify();
        }
    }

    /// Whether what is typed is hidden.
    pub fn is_masked(&self) -> bool {
        self.masked
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// What was typed: the text, without the completion offered after it
    /// while the user has done nothing with it.
    pub fn typed(&self) -> &str {
        typed_part(&self.content, &self.selected_range, self.completion)
    }

    /// Whether what was typed may be completed now: the user just typed at
    /// the end of the text. Taking some of it away is how they refuse a
    /// completion, so it gets no other.
    pub fn takes_completion(&self) -> bool {
        let end = self.typed().len();
        self.wrote
            && self.marked_range.is_none()
            && self.selected_range == (end..self.content.len())
    }

    /// Writes `rest` after what was typed, selected, in place of the
    /// completion there: typing goes over it, Backspace takes it away, and
    /// moving to the end keeps it. With nothing in `rest`, there is no
    /// completion any more. Nothing is told: who asks knows.
    pub fn complete(&mut self, rest: &str, cx: &mut Context<Self>) {
        let typed = self.typed().len();
        if typed == self.content.len() && rest.is_empty() || !self.takes_completion() {
            return;
        }
        self.content = format!("{}{rest}", &self.content[..typed]).into();
        self.selected_range = typed..self.content.len();
        self.selection_reversed = false;
        self.completion = (!rest.is_empty()).then_some(typed);
        self.hold_caret();
        cx.notify();
    }

    /// What the field draws for its text: the text, or its mask.
    fn shown(&self) -> SharedString {
        if self.masked {
            mask(&self.content).into()
        } else {
            self.content.clone()
        }
    }

    /// Where `offset` of the text is in what is drawn for it.
    fn shown_offset(&self, offset: usize) -> usize {
        if self.masked {
            masked_offset(&self.content, offset)
        } else {
            offset
        }
    }

    /// Where `offset` of what is drawn is in the text.
    fn offset_of_shown(&self, offset: usize) -> usize {
        if self.masked {
            unmasked_offset(&self.content, offset)
        } else {
            offset
        }
    }

    /// Replaces the text and puts the caret after it. Emits no event: the
    /// caller knows what it set.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = text.into();
        self.completion = None;
        self.wrote = false;
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.scroll = px(0.);
        self.hold_caret();
        cx.notify();
    }

    /// Puts the caret at the start: a text longer than the field shows its
    /// beginning rather than its end, in a field that comes filled.
    pub fn show_start(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.scroll = px(0.);
        self.hold_caret();
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        self.hold_caret();
        cx.notify();
    }

    /// Whether `edit` would do something now: what a menu offers, and what
    /// it shows as not to be had.
    pub fn can(&self, edit: TextEdit, cx: &App) -> bool {
        match edit {
            TextEdit::Cut | TextEdit::Copy => {
                copied(&self.content, &self.selected_range, self.masked).is_some()
            }
            TextEdit::Paste => cx.read_from_clipboard().is_some_and(|item| {
                item.text().is_some() || self.pasted.as_ref().is_some_and(|(takes, _)| takes(&item))
            }),
            TextEdit::SelectAll => !self.content.is_empty(),
        }
    }

    /// Does what was chosen in the field's menu.
    pub fn edit(&mut self, edit: TextEdit, window: &mut Window, cx: &mut Context<Self>) {
        match edit {
            TextEdit::Cut => self.cut(&Cut, window, cx),
            TextEdit::Copy => self.copy(&Copy, window, cx),
            TextEdit::Paste => self.paste(&Paste, window, cx),
            TextEdit::SelectAll => self.select_all(cx),
        }
    }

    /// The menu is asked for from the keyboard: it opens under the caret.
    fn ask_menu_action(&mut self, _: &AskMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bounds) = self.last_bounds else {
            return;
        };
        // A hidden text gives no hint of where in it the caret is.
        let caret = self
            .last_layout
            .as_ref()
            .filter(|_| !self.masked)
            .map_or(px(0.), |line| line.x_for_index(self.cursor_offset()));
        let across = (caret - self.scroll).clamp(px(0.), bounds.size.width);
        let at = point(bounds.left() + across, bounds.bottom());
        let field = cx.weak_entity();
        // Once the field is no longer being changed: see [`ask_menu`].
        window.defer(cx, move |window, cx| ask_menu(&field, at, true, window, cx));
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
        // A hidden text is one word: where its words end is not told.
        if self.masked {
            return 0;
        }
        self.words()
            .map(|(start, _)| start)
            .take_while(|start| *start < offset)
            .last()
            .unwrap_or(0)
    }

    fn next_word_end(&self, offset: usize) -> usize {
        if self.masked {
            return self.content.len();
        }
        self.words()
            .map(|(start, word)| start + word.len())
            .find(|end| *end > offset)
            .unwrap_or(self.content.len())
    }

    fn index_for_position(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if self.content.is_empty() {
            return 0;
        }
        self.offset_of_shown(line.closest_index_for_x(position.x - bounds.left() + self.scroll))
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

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range == (0..0)
            && let Some(at_start) = self.backspace_at_start.clone()
        {
            // Once the field is no longer being changed: the handler may
            // read it.
            window.defer(cx, move |window, cx| at_start(window, cx));
            return;
        }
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
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx);
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx);
        }
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.previous_word_start(self.cursor_offset()), window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.next_word_end(self.cursor_offset()), window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.previous_word_start(self.cursor_offset()), window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.next_word_end(self.cursor_offset()), window, cx);
    }

    fn select_all_action(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn select_to_start(&mut self, _: &SelectToStart, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, window, cx);
    }

    fn select_to_end(&mut self, _: &SelectToEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.content.len(), window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            self.paste_item(item, window, cx);
        }
    }

    /// Pastes `item`, as if it had been on the clipboard.
    pub fn paste_item(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, handler)) = self.pasted.as_ref().filter(|(takes, _)| takes(&item)) {
            let handler = handler.clone();
            window.defer(cx, move |window, cx| handler(item, window, cx));
            return;
        }
        if let Some(text) = item.text() {
            // One line: what was copied over several lines is joined.
            let line = text
                .split(['\r', '\n'])
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ");
            self.insert(line.trim(), window, cx);
            // Before who listens hears of the change.
            self.wrote = false;
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(selected) = copied(&self.content, &self.selected_range, self.masked) {
            cx.write_to_clipboard(ClipboardItem::new_string(selected));
        }
    }

    /// Cutting a hidden text does nothing: it is neither copied nor removed.
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(selected) = copied(&self.content, &self.selected_range, self.masked) {
            cx.write_to_clipboard(ClipboardItem::new_string(selected));
            self.insert("", window, cx);
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = self.index_for_position(event.position);
        match event.click_count {
            2 if self.masked => self.select_all(cx),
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
            count if count >= 3 => self.select_all(cx),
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
            self.select_to(self.index_for_position(event.position), window, cx);
        }
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        let actual = self.range_to_utf16(&range);
        // An input method is told how long a hidden text is, as it must
        // be, and not what it is.
        let text = if self.masked {
            MASK.repeat(actual.len())
        } else {
            self.content[range].to_string()
        };
        actual_range.replace(actual);
        Some(text)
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
        let changed = !(range.is_empty() && new_text.is_empty());

        self.content =
            (self.content[..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        let caret = range.start + new_text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        self.completion = None;
        self.wrote = !new_text.is_empty();
        self.hold_caret();
        window.notify_text_input_changed(&self.focus_handle);
        if changed {
            cx.emit(TextFieldEvent::Changed);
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
        self.completion = None;
        self.wrote = !new_text.is_empty();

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
        self.hold_caret();
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextFieldEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.last_layout.as_ref()?;
        if line.text != self.shown() {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        let (start, end) = (self.shown_offset(range.start), self.shown_offset(range.end));
        Some(Bounds::from_corners(
            point(
                bounds.left() + line.x_for_index(start) - self.scroll,
                bounds.top(),
            ),
            point(
                bounds.left() + line.x_for_index(end) - self.scroll,
                bounds.bottom(),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let local = self.last_bounds?.localize(&point)?;
        let line = self.last_layout.as_ref()?;
        if line.text != self.shown() {
            return None;
        }
        let shown = line.closest_index_for_x(local.x + self.scroll);
        Some(self.offset_to_utf16(self.offset_of_shown(shown)))
    }
}

impl Render for TextField {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .size_full()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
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
            .on_action(cx.listener(Self::ask_menu_action))
            // The other button asks for the field's menu, at the moment the
            // system's own fields do. Going down, it gives the field the
            // keys, as any press in it does.
            .map(|field| {
                let asking = cx.weak_entity();
                if MenuPanel::ASKED_ON_PRESS {
                    field.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                        ask_menu(&asking, event.position, false, window, cx)
                    })
                } else {
                    field.on_mouse_up(MouseButton::Right, move |event, window, cx| {
                        ask_menu(&asking, event.position, false, window, cx)
                    })
                }
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextLine { field: cx.entity() })
    }
}

/// The line of text itself, with its selection and caret.
struct TextLine {
    field: Entity<TextField>,
}

struct TextLinePrepaint {
    line: ShapedLine,
    scroll: Pixels,
    caret: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl Element for TextLine {
    type RequestLayoutState = ();
    type PrepaintState = TextLinePrepaint;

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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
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
        let field = self.field.read(cx);
        // Everything below is in what the field draws: the text, or the
        // bullets that stand for it. A hidden text is never shaped.
        let shown = field.shown();
        let selected_range = field.shown_offset(field.selected_range.start)
            ..field.shown_offset(field.selected_range.end);
        let cursor = field.shown_offset(field.cursor_offset());
        let marked_range = field
            .marked_range
            .as_ref()
            .map(|marked| field.shown_offset(marked.start)..field.shown_offset(marked.end));
        let caret_shown = field.caret_shown;
        let style = window.text_style();

        let (text, color) = if shown.is_empty() {
            (field.placeholder.clone(), colors.ink_3.into())
        } else {
            (shown, style.color)
        };
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // The text being composed by an input method is underlined.
        let runs = match marked_range.as_ref() {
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
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        // Scroll just enough to keep the caret in view.
        let caret_x = line.x_for_index(cursor);
        let room = bounds.size.width - CARET_WIDTH;
        let furthest = (line.width - room).max(px(0.));
        let scroll = field
            .scroll
            .min(caret_x)
            .max(caret_x - room)
            .clamp(px(0.), furthest);
        self.field.update(cx, |field, _| field.scroll = scroll);

        let left = bounds.left() - scroll;
        let (selection, caret) = if selected_range.is_empty() {
            let caret = fill(
                Bounds::new(
                    point(left + caret_x, bounds.top()),
                    size(CARET_WIDTH, bounds.size.height),
                ),
                style.color,
            );
            (None, caret_shown.then_some(caret))
        } else {
            let selection = fill(
                Bounds::from_corners(
                    point(left + line.x_for_index(selected_range.start), bounds.top()),
                    point(left + line.x_for_index(selected_range.end), bounds.bottom()),
                ),
                gpui::Hsla::from(colors.accent).opacity(0.3),
            );
            (Some(selection), None)
        };
        TextLinePrepaint {
            line,
            scroll,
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
        let focus_handle = self.field.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.field.clone()),
            cx,
        );
        let focused = focus_handle.is_focused(window);
        let origin = point(bounds.left() - prepaint.scroll, bounds.top());
        let line_height = window.line_height();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection);
            }
            // A line that cannot be painted is left out: nothing to recover here.
            let _ = prepaint
                .line
                .paint(origin, line_height, TextAlign::Left, None, window, cx);
            if focused && let Some(caret) = prepaint.caret.take() {
                window.paint_quad(caret);
            }
        });
        let line = prepaint.line.clone();
        self.field.update(cx, |field, _| {
            field.last_layout = Some(line);
            field.last_bounds = Some(bounds);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_masked_text_is_drawn_as_a_bullet_for_each_character() {
        assert_eq!(mask(""), "");
        assert_eq!(mask("abc"), "\u{2022}\u{2022}\u{2022}");
        // As the user counts them: a letter with its accent is one, and so
        // is a family of four.
        assert_eq!(mask("e\u{301}"), "\u{2022}");
        assert_eq!(
            mask("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"),
            "\u{2022}"
        );
    }

    #[test]
    fn nothing_of_a_masked_text_is_in_what_is_drawn() {
        let secret = "correct horse \u{e9}";
        let drawn = mask(secret);
        assert!(drawn.chars().all(|character| character == '\u{2022}'));
        assert_eq!(drawn.chars().count(), secret.chars().count());
    }

    #[test]
    fn the_caret_stands_in_the_mask_where_it_stands_in_the_text() {
        // One byte, two bytes, four bytes: three characters.
        let text = "a\u{e9}\u{1F600}";
        let ends = [0, 1, 3, 7];
        for (count, end) in ends.into_iter().enumerate() {
            assert_eq!(masked_offset(text, end), count * MASK.len());
            assert_eq!(unmasked_offset(text, count * MASK.len()), end);
        }
    }

    #[test]
    fn a_place_past_the_mask_is_the_end_of_the_text() {
        assert_eq!(unmasked_offset("abc", 99), 3);
        assert_eq!(unmasked_offset("", 0), 0);
    }

    #[test]
    fn a_place_inside_a_character_counts_the_character() {
        // An input method may name a place between the parts of what the
        // user sees as one character.
        let text = "e\u{301}x";
        assert_eq!(masked_offset(text, 1), MASK.len());
        assert_eq!(masked_offset(text, 3), MASK.len());
        assert_eq!(masked_offset(text, 4), 2 * MASK.len());
    }

    #[test]
    fn a_completion_is_typed_once_it_is_no_longer_selected() {
        let text = "github.com";
        assert_eq!(typed_part(text, &(2..10), Some(2)), "gi");
        // Kept, moved into, or selected with the rest.
        assert_eq!(typed_part(text, &(10..10), Some(2)), text);
        assert_eq!(typed_part(text, &(2..2), Some(2)), text);
        assert_eq!(typed_part(text, &(0..10), Some(2)), text);
        // A selection the user made completes nothing.
        assert_eq!(typed_part(text, &(2..10), None), text);
    }

    #[test]
    fn copying_takes_the_selection() {
        assert_eq!(
            copied("hello there", &(6..11), false).as_deref(),
            Some("there")
        );
        assert_eq!(copied("hello there", &(3..3), false), None);
    }

    #[test]
    fn nothing_of_a_masked_text_is_copied() {
        assert_eq!(copied("correct horse", &(0..13), true), None);
        assert_eq!(copied("correct horse", &(0..7), true), None);
    }
}
