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

//! Connection banner shown above the community shell.

use gpui::{div, prelude::*, px, App, FontWeight, RenderOnce, SharedString, Window};

use crate::{shell::ConnectionState, theme::active_theme};

/// A one-line banner describing the gateway connection.
#[derive(IntoElement)]
pub struct ConnectionBanner {
    state: ConnectionState,
    detail: Option<SharedString>,
}

impl ConnectionBanner {
    /// Builds a banner for a connection state.
    pub fn new(state: ConnectionState) -> Self {
        Self {
            state,
            detail: None,
        }
    }

    /// Adds a secondary explanation next to the label.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The connection state.
    pub fn state(&self) -> ConnectionState {
        self.state
    }

    /// The optional detail text.
    pub fn detail_text(&self) -> Option<&str> {
        self.detail.as_ref().map(SharedString::as_str)
    }

    /// Whether this banner should be inserted into the view.
    pub fn is_visible(&self) -> bool {
        self.state.is_banner_visible()
    }
}

impl RenderOnce for ConnectionBanner {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = active_theme(cx);
        let state = self.state;
        if !state.is_banner_visible() {
            return div()
                .id("huginn-connection-banner-hidden")
                .into_any_element();
        }

        let (accent, background) = match state {
            ConnectionState::Online => (theme.success, theme.surface),
            ConnectionState::Connecting | ConnectionState::Reconnecting => {
                (theme.warning, theme.surface_hover)
            }
            ConnectionState::Offline => (theme.text_muted, theme.surface_hover),
            ConnectionState::Incompatible => (theme.danger, theme.surface_hover),
        };

        let id = SharedString::from(format!("huginn-connection-banner-{}", state.label()));
        let mut row = div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .w_full()
            .min_h(px(36.0))
            .px_4()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(background)
            .text_sm()
            .child(
                div()
                    .flex_none()
                    .size(px(8.0))
                    .rounded_full()
                    .bg(accent)
                    .shadow_sm(),
            )
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(state.label()),
            );

        if let Some(detail) = self.detail {
            row = row.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.text_muted)
                    .child(detail),
            );
        }

        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_visibility_follows_the_connection_state() {
        assert!(!ConnectionBanner::new(ConnectionState::Online).is_visible());
        for state in [
            ConnectionState::Connecting,
            ConnectionState::Reconnecting,
            ConnectionState::Offline,
            ConnectionState::Incompatible,
        ] {
            assert!(ConnectionBanner::new(state).is_visible(), "{state:?}");
        }
    }

    #[test]
    fn banner_keeps_its_state_and_detail() {
        let banner = ConnectionBanner::new(ConnectionState::Offline).detail("Not connected");
        assert_eq!(banner.state(), ConnectionState::Offline);
        assert_eq!(banner.detail_text(), Some("Not connected"));
        assert_eq!(
            ConnectionBanner::new(ConnectionState::Connecting).detail_text(),
            None
        );
    }

    #[test]
    fn banner_labels_are_human_readable() {
        assert_eq!(ConnectionState::Online.label(), "Connected");
        assert_eq!(ConnectionState::Connecting.label(), "Connecting…");
        assert_eq!(ConnectionState::Reconnecting.label(), "Reconnecting…");
        assert_eq!(ConnectionState::Offline.label(), "Offline");
        assert_eq!(ConnectionState::Incompatible.label(), "Incompatible nest");
    }
}
