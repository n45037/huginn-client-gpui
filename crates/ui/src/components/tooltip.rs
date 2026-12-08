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

//! Hover tooltip wrapper.

use gpui::{
    div, prelude::*, AnyElement, App, IntoElement, Render, RenderOnce, SharedString, Window,
};

use crate::theme::active_theme;

/// Wraps a child element and shows `text` when the pointer hovers it.
#[derive(IntoElement)]
pub struct Tooltip {
    text: SharedString,
    child: AnyElement,
}

impl Tooltip {
    /// Wraps an element with a tooltip.
    pub fn new(text: impl Into<SharedString>, child: impl IntoElement) -> Self {
        Self {
            text: text.into(),
            child: child.into_any_element(),
        }
    }

    /// The tooltip text.
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl RenderOnce for Tooltip {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let text = self.text.clone();
        let element_id = SharedString::from(format!("huginn-tooltip-{text}"));
        div()
            .id(element_id)
            .child(self.child)
            .tooltip(move |_, cx| cx.new(|_| TooltipView::new(text.clone())).into())
    }
}

/// The view GPUI builds for an open tooltip.
pub struct TooltipView {
    text: SharedString,
}

impl TooltipView {
    /// Creates the tooltip view.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl Render for TooltipView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(cx);
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .text_xs()
            .text_color(theme.text)
            .child(self.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_keeps_its_label() {
        let tooltip = Tooltip::new("Mute", div());
        assert_eq!(tooltip.text(), "Mute");
    }

    #[test]
    fn tooltip_view_keeps_its_label() {
        let view = TooltipView::new("Deafen");
        assert_eq!(view.text, "Deafen");
    }
}
