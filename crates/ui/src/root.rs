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

//! The root view rendered into the main application window.

use gpui::{div, prelude::*, px, Context, Render, Window};

use crate::{
    components::{
        avatar::{Avatar, AvatarSize},
        badge::{Badge, BadgeTone},
    },
    theme::Theme,
};

/// The top-level view for the application window.
///
/// C01 renders a static foundation screen. Navigation, the nest rail, and the
/// chat shell replace this body in C03.
pub struct RootView {
    theme: Theme,
}

impl RootView {
    /// Builds the root view with the resolved theme.
    pub fn new(theme: Theme) -> Self {
        Self { theme }
    }

    /// The theme currently used by the view.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Replaces the theme so a settings change can repaint without rebuilding
    /// the window.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let card = div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(420.0))
            .p_8()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(Avatar::new("Huginn").size(AvatarSize::Large))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_3xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme.text)
                                    .child("Huginn"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.text_muted)
                                    .child("A native, Discord-like client for self-hosted nests."),
                            ),
                    ),
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Badge::new("Foundation").tone(BadgeTone::Accent))
                    .child(div().text_xs().text_color(theme.text_muted).child("C01")),
            );

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.background)
            .text_color(theme.text)
            .child(card)
    }
}
