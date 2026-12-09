// Huginn Client — the native, Discord-like desktop client for the Huginn network.
// Copyright (C) 2026 Artemii Fedotov (n45037)
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Affero General Public License as published
// by the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Affero General Public License for more details.
//
// You should have received a copy of the GNU Affero General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! An editable single-line text input.
//!
//! C02 needs real editing for onboarding. This component is deliberately
//! small: it handles insertion, backspace/delete, cursor movement, paste,
//! masking, and a character limit. Selection, IME composition, mouse-position
//! caret placement, and horizontal scrolling arrive with the shell chunk.
//!
//! The editing model is split into [`TextBuffer`] so most behavior is testable
//! without a GPUI window.

use gpui::{
    div, prelude::*, px, App, Context, CursorStyle, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, Render, SharedString, Window,
};

use crate::theme::active_theme;

/// Pure editing state for a single-line input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextBuffer {
    value: String,
    cursor: usize,
    max_chars: Option<usize>,
    lowercase_ascii: bool,
}

impl TextBuffer {
    /// Creates an empty buffer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Limits the number of characters that may be stored.
    pub fn with_max_chars(mut self, max: usize) -> Self {
        self.max_chars = Some(max);
        self
    }

    /// Lowercases typed ASCII letters.
    pub fn with_lowercase_ascii(mut self) -> Self {
        self.lowercase_ascii = true;
        self
    }

    /// The current text.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// The caret byte offset, always on a character boundary.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Number of characters in the buffer.
    pub fn char_count(&self) -> usize {
        self.value.chars().count()
    }

    /// Whether the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    /// Replaces the text and moves the caret to the end.
    pub fn set_value(&mut self, value: impl Into<String>) {
        self.value = value.into();
        if let Some(max) = self.max_chars {
            self.value = self.value.chars().take(max).collect();
        }
        self.cursor = self.value.len();
    }

    /// Clears the text.
    pub fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
    }

    /// Inserts text at the caret, skipping control characters.
    ///
    /// Pasted newlines and tabs become spaces, matching a single-line field.
    pub fn insert(&mut self, text: &str) {
        for character in text.chars() {
            let character = match character {
                '\n' | '\r' | '\t' => ' ',
                character if character.is_control() => continue,
                character => character,
            };
            let character = if self.lowercase_ascii {
                character.to_ascii_lowercase()
            } else {
                character
            };
            if let Some(max) = self.max_chars {
                if self.char_count() >= max {
                    break;
                }
            }
            self.value.insert(self.cursor, character);
            self.cursor += character.len_utf8();
        }
    }

    /// Removes the character before the caret.
    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let previous = previous_boundary(&self.value, self.cursor);
        self.value.replace_range(previous..self.cursor, "");
        self.cursor = previous;
    }

    /// Removes the character after the caret.
    pub fn delete(&mut self) {
        if self.cursor >= self.value.len() {
            return;
        }
        let next = next_boundary(&self.value, self.cursor);
        self.value.replace_range(self.cursor..next, "");
    }

    /// Moves the caret one character left.
    pub fn move_left(&mut self) {
        self.cursor = previous_boundary(&self.value, self.cursor);
    }

    /// Moves the caret one character right.
    pub fn move_right(&mut self) {
        self.cursor = next_boundary(&self.value, self.cursor);
    }

    /// Moves the caret to the start.
    pub fn home(&mut self) {
        self.cursor = 0;
    }

    /// Moves the caret to the end.
    pub fn end(&mut self) {
        self.cursor = self.value.len();
    }

    /// Text before the caret for painting.
    pub fn before_caret(&self, masked: bool) -> String {
        let before = &self.value[..self.cursor];
        if masked {
            "•".repeat(before.chars().count())
        } else {
            before.to_owned()
        }
    }

    /// Text after the caret for painting.
    pub fn after_caret(&self, masked: bool) -> String {
        let after = &self.value[self.cursor..];
        if masked {
            "•".repeat(after.chars().count())
        } else {
            after.to_owned()
        }
    }

    /// The full display text, with bullets when masked.
    pub fn display_text(&self, masked: bool) -> String {
        if masked {
            "•".repeat(self.char_count())
        } else {
            self.value.clone()
        }
    }
}

fn previous_boundary(value: &str, cursor: usize) -> usize {
    value[..cursor]
        .char_indices()
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next_boundary(value: &str, cursor: usize) -> usize {
    value[cursor..]
        .char_indices()
        .nth(1)
        .map_or(value.len(), |(index, _)| cursor + index)
}

/// A focusable, editable single-line input.
pub struct TextInput {
    focus_handle: FocusHandle,
    buffer: TextBuffer,
    placeholder: SharedString,
    masked: bool,
    bare: bool,
    on_submit: Option<SubmitHandler>,
    on_change: Option<ChangeHandler>,
}

type SubmitHandler = Box<dyn Fn(&str, &mut Window, &mut App) -> bool + 'static>;
type ChangeHandler = Box<dyn Fn(&str, &mut Window, &mut App) + 'static>;

impl TextInput {
    /// Creates an empty input with a placeholder.
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            buffer: TextBuffer::new(),
            placeholder: placeholder.into(),
            masked: false,
            bare: false,
            on_submit: None,
            on_change: None,
        }
    }

    /// Draws the input without its own border or background.
    ///
    /// This is used inside composite controls such as the chat composer.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Calls the handler when Enter is pressed (without Shift).
    ///
    /// The handler returns `true` when the value was accepted; the input then
    /// clears itself. Returning `false` keeps the text so a rejected submit
    /// (for example, an unfinished upload) can be corrected.
    pub fn on_submit(
        mut self,
        handler: impl Fn(&str, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.on_submit = Some(Box::new(handler));
        self
    }

    /// Calls the handler after user edits change the value. Programmatic
    /// `set_value` and `clear` do not call it.
    pub fn on_change(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }

    fn changed(&self, window: &mut Window, cx: &mut App) {
        if let Some(handler) = &self.on_change {
            handler(self.buffer.value(), window, cx);
        }
    }

    /// Limits the number of characters.
    pub fn max_chars(mut self, max: usize) -> Self {
        self.buffer = self.buffer.with_max_chars(max);
        self
    }

    /// Lowercases typed ASCII letters.
    pub fn lowercase_ascii(mut self) -> Self {
        self.buffer = self.buffer.with_lowercase_ascii();
        self
    }

    /// Masks the value with bullets.
    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    /// The current value.
    pub fn value(&self) -> &str {
        self.buffer.value()
    }

    /// The editing model.
    pub fn buffer(&self) -> &TextBuffer {
        &self.buffer
    }

    /// Replaces the placeholder text.
    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// Replaces the value and moves the caret to the end.
    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.buffer.set_value(value);
        cx.notify();
    }

    /// Clears the value.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.buffer.clear();
        cx.notify();
    }

    /// Focuses the input.
    pub fn focus(&self, window: &mut Window) {
        self.focus_handle.focus(window);
    }

    fn on_mouse_down(
        &mut self,
        _event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window);
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.secondary() {
            if keystroke.key.eq_ignore_ascii_case("v") {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.buffer.insert(&text);
                    self.changed(window, cx);
                    cx.notify();
                }
            }
            return;
        }
        if keystroke.modifiers.control || keystroke.modifiers.alt || keystroke.modifiers.platform {
            return;
        }

        match keystroke.key.as_str() {
            "backspace" => self.buffer.backspace(),
            "delete" => self.buffer.delete(),
            "left" => self.buffer.move_left(),
            "right" => self.buffer.move_right(),
            "home" => self.buffer.home(),
            "end" => self.buffer.end(),
            "tab" => {
                if keystroke.modifiers.shift {
                    window.focus_prev();
                } else {
                    window.focus_next();
                }
                return;
            }
            "enter" | "return" => {
                if !keystroke.modifiers.shift {
                    let submitted = if let Some(handler) = &self.on_submit {
                        let value = self.buffer.value().to_owned();
                        handler(&value, window, cx)
                    } else {
                        false
                    };
                    if submitted {
                        self.buffer.clear();
                        cx.notify();
                    }
                }
                return;
            }
            _ => {
                if let Some(text) = &keystroke.key_char {
                    self.buffer.insert(text);
                }
            }
        }
        self.changed(window, cx);
        cx.notify();
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(cx);
        let focused = self.focus_handle.is_focused(window);
        let border = if focused { theme.accent } else { theme.border };
        let empty = self.buffer.is_empty();
        let text_color = if empty { theme.text_muted } else { theme.text };

        let content = if empty {
            div().flex().items_center().child(self.placeholder.clone())
        } else {
            div()
                .flex()
                .items_center()
                .child(self.buffer.before_caret(self.masked))
                .when(focused, |element| {
                    element.child(
                        div()
                            .flex_shrink_0()
                            .w(px(1.0))
                            .h(px(16.0))
                            .bg(theme.accent),
                    )
                })
                .child(self.buffer.after_caret(self.masked))
        };

        let bare = self.bare;
        div()
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .flex()
            .items_center()
            .h(px(36.0))
            .w_full()
            .when(bare, |element| element.px_1())
            .when(!bare, |element| element.px_3())
            .rounded_lg()
            .border_1()
            .border_color(if bare {
                gpui::rgba(0x0000_0000)
            } else {
                border
            })
            .bg(if bare {
                gpui::rgba(0x0000_0000)
            } else {
                theme.elevated
            })
            .when(focused && !bare, |element| element.shadow_sm())
            .overflow_hidden()
            .whitespace_nowrap()
            .text_sm()
            .text_color(text_color)
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_at_the_caret() {
        let mut buffer = TextBuffer::new();
        buffer.insert("hullo");
        buffer.move_left();
        buffer.insert("e");
        assert_eq!(buffer.value(), "hulleo");
    }

    #[test]
    fn backspace_and_delete_respect_character_boundaries() {
        let mut buffer = TextBuffer::new();
        buffer.insert("aé日");
        buffer.backspace();
        assert_eq!(buffer.value(), "aé");
        buffer.home();
        buffer.delete();
        assert_eq!(buffer.value(), "é");
    }

    #[test]
    fn cursor_movement_stops_at_the_edges() {
        let mut buffer = TextBuffer::new();
        buffer.set_value("abc");
        buffer.move_right();
        buffer.move_right();
        buffer.end();
        buffer.move_left();
        assert_eq!(buffer.cursor(), 2);
        buffer.home();
        buffer.move_left();
        assert_eq!(buffer.cursor(), 0);
        buffer.set_value("日");
        buffer.home();
        buffer.move_right();
        assert_eq!(buffer.cursor(), "日".len());
    }

    #[test]
    fn max_chars_is_enforced_for_typing_and_paste() {
        let mut buffer = TextBuffer::new().with_max_chars(4);
        buffer.insert("abcdef");
        assert_eq!(buffer.value(), "abcd");
        buffer.insert("e");
        assert_eq!(buffer.value(), "abcd");
    }

    #[test]
    fn lowercase_ascii_applies_to_inserted_text() {
        let mut buffer = TextBuffer::new().with_lowercase_ascii();
        buffer.insert("AdA");
        assert_eq!(buffer.value(), "ada");
    }

    #[test]
    fn control_characters_are_skipped_and_newlines_become_spaces() {
        let mut buffer = TextBuffer::new();
        buffer.insert("a\nb\tc\u{0007}d");
        assert_eq!(buffer.value(), "a b cd");
    }

    #[test]
    fn masked_display_uses_one_bullet_per_character() {
        let mut buffer = TextBuffer::new();
        buffer.insert("aé日");
        assert_eq!(buffer.display_text(true), "•••");
        buffer.home();
        buffer.move_right();
        assert_eq!(buffer.before_caret(true), "•");
        assert_eq!(buffer.after_caret(true), "••");
    }

    #[test]
    fn set_value_clamps_to_max_and_moves_cursor() {
        let mut buffer = TextBuffer::new().with_max_chars(3);
        buffer.set_value("abcdef");
        assert_eq!(buffer.value(), "abc");
        assert_eq!(buffer.cursor(), 3);
    }

    #[gpui::test]
    fn enter_invokes_the_submit_handler(cx: &mut gpui::TestAppContext) {
        let submitted = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = submitted.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| {
            let captured = captured.clone();
            TextInput::new("Message", cx).on_submit(move |text, _, _| {
                captured.lock().expect("submitted").push(text.to_owned());
                true
            })
        });
        cx.update_window_entity(&view, |input, window, _| input.focus(window));
        cx.simulate_input("hello");
        cx.simulate_keystrokes("enter");
        assert_eq!(
            submitted.lock().expect("submitted").as_slice(),
            ["hello".to_owned()]
        );
        cx.update_window_entity(&view, |input, _, _| {
            assert_eq!(input.value(), "", "accepted submit clears the input");
        });
    }

    #[gpui::test]
    fn rejected_submit_keeps_the_text(cx: &mut gpui::TestAppContext) {
        let (view, cx) =
            cx.add_window_view(|_, cx| TextInput::new("Message", cx).on_submit(|_, _, _| false));
        cx.update_window_entity(&view, |input, window, _| input.focus(window));
        cx.simulate_input("keep me");
        cx.simulate_keystrokes("enter");
        cx.update_window_entity(&view, |input, _, _| {
            assert_eq!(input.value(), "keep me");
        });
    }
}
