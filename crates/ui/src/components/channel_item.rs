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

//! A selectable channel row in the room sidebar.

use gpui::{div, prelude::*, px, App, ClickEvent, RenderOnce, SharedString, Window};

use crate::{shell::ChannelKind, theme::active_theme};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A channel name with its kind glyph and selected state.
#[derive(IntoElement)]
pub struct ChannelItem {
    key: SharedString,
    name: SharedString,
    kind: ChannelKind,
    selected: bool,
    unread: u32,
    on_click: Option<ClickHandler>,
}

impl ChannelItem {
    /// Builds an unselected channel row.
    ///
    /// `key` must be unique within the window; it is used for the element ID
    /// and for hit testing, not drawn to the user.
    pub fn new(
        key: impl Into<SharedString>,
        name: impl Into<SharedString>,
        kind: ChannelKind,
    ) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            kind,
            selected: false,
            unread: 0,
            on_click: None,
        }
    }

    /// Marks the row as the selected channel.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Sets the advisory unread badge count.
    pub fn unread(mut self, unread: u32) -> Self {
        self.unread = unread;
        self
    }

    /// Sets the click handler.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// The stable key used for the element ID.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The channel name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The channel kind.
    pub fn kind(&self) -> &ChannelKind {
        &self.kind
    }

    /// Whether the row is selected.
    pub fn is_selected(&self) -> bool {
        self.selected
    }

    /// The advisory unread count.
    pub fn unread_count(&self) -> u32 {
        self.unread
    }
}

impl RenderOnce for ChannelItem {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = active_theme(cx);
        let selected = self.selected;
        let unread = self.unread > 0;
        let background = if selected {
            theme.accent_soft
        } else {
            gpui::rgba(0x0000_0000)
        };
        let text = if selected || unread {
            theme.text
        } else {
            theme.text_muted
        };
        let glyph_color = if selected {
            theme.accent
        } else {
            theme.text_muted
        };
        let bar_color = if selected {
            theme.accent
        } else {
            gpui::rgba(0x0000_0000)
        };
        let glyph = self.kind.glyph();
        let hover_background = if selected {
            theme.accent_soft
        } else {
            theme.surface_hover
        };
        let id = SharedString::from(format!("huginn-channel-item-{}", self.key));

        let mut row = div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .h(px(34.0))
            .pl(px(6.0))
            .pr_2()
            .rounded_md()
            .bg(background)
            .cursor_pointer()
            .text_sm()
            .text_color(text)
            .when(selected || unread, |row| {
                row.font_weight(gpui::FontWeight::MEDIUM)
            })
            .hover(move |style| style.bg(hover_background))
            .child(
                div()
                    .flex_none()
                    .w(px(3.0))
                    .h(px(16.0))
                    .rounded_full()
                    .bg(bar_color),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(16.0))
                    .flex()
                    .justify_center()
                    .text_color(glyph_color)
                    .child(glyph),
            )
            .child(div().flex_1().min_w_0().truncate().child(self.name));

        if self.unread > 0 {
            let key = self.key.clone();
            row = row.child(
                div()
                    .debug_selector(move || format!("huginn-channel-unread-{key}"))
                    .flex_none()
                    .min_w(px(18.0))
                    .px_1()
                    .rounded_full()
                    .bg(theme.accent)
                    .text_color(theme.accent_text)
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_center()
                    .child(self.unread.min(99).to_string()),
            );
        }

        if let Some(handler) = self.on_click {
            row = row.on_click(handler);
        }

        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_item_defaults_to_unselected() {
        let item = ChannelItem::new("general", "general", ChannelKind::Text);
        assert!(!item.is_selected());
        assert_eq!(item.key(), "general");
        assert_eq!(item.name(), "general");
        assert_eq!(item.kind(), &ChannelKind::Text);
    }

    #[test]
    fn channel_item_keeps_the_selected_state() {
        let item = ChannelItem::new("general", "general", ChannelKind::Text).selected(true);
        assert!(item.is_selected());
    }

    #[test]
    fn channel_item_keeps_unknown_kinds() {
        let item = ChannelItem::new("forum", "forum", ChannelKind::parse("forum"));
        assert!(item.kind().is_unknown());
        assert_eq!(item.kind().glyph(), "◇");
    }

    #[test]
    fn channel_item_carries_an_unread_count() {
        let item = ChannelItem::new("general", "general", ChannelKind::Text).unread(7);
        assert_eq!(item.unread_count(), 7);
        assert_eq!(
            ChannelItem::new("x", "x", ChannelKind::Text).unread_count(),
            0
        );
    }
}
