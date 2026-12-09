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

//! A compact icon-only button.

use gpui::{div, prelude::*, px, App, ClickEvent, RenderOnce, SharedString, Window};

use crate::{components::button::ButtonVariant, theme::active_theme};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A square button that draws an icon glyph and exposes a text label to
/// accessibility tooling.
#[derive(IntoElement)]
pub struct IconButton {
    icon: SharedString,
    label: SharedString,
    variant: ButtonVariant,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    /// Creates a secondary icon button.
    pub fn new(icon: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            icon: icon.into(),
            label: label.into(),
            variant: ButtonVariant::Secondary,
            disabled: false,
            on_click: None,
        }
    }

    /// Sets the visual variant.
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Disables the button.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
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

    /// The accessible label, not drawn as text.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Whether the button is disabled.
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }
}

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = active_theme(cx);
        let style = self.variant.resolve(&theme);
        let icon = self.icon.clone();
        let element_id = SharedString::from(format!("huginn-icon-button-{}", self.label));
        let tooltip = self.label.clone();

        let mut element = div()
            .id(element_id)
            .flex()
            .items_center()
            .justify_center()
            .size(px(34.0))
            .rounded_lg()
            .border_1()
            .bg(style.background)
            .text_base()
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(style.text)
            .child(icon);

        element = match style.border {
            Some(border) => element.border_color(border),
            None => element.border_color(style.background),
        };

        if self.disabled {
            element.opacity(0.5)
        } else {
            element = element
                .cursor_pointer()
                .hover(move |style_refinement| style_refinement.bg(style.hover_background))
                .tooltip(move |_, cx| {
                    cx.new(|_| crate::components::tooltip::TooltipView::new(tooltip.clone()))
                        .into()
                });

            if let Some(handler) = self.on_click {
                element = element.on_click(handler);
            }
            element
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_button_keeps_its_accessible_label() {
        let button = IconButton::new("+", "Add a nest");
        assert_eq!(button.label(), "Add a nest");
        assert_eq!(button.icon, "+");
    }

    #[test]
    fn icon_button_defaults_to_enabled_secondary() {
        let button = IconButton::new("x", "Close");
        assert!(!button.is_disabled());
        assert_eq!(button.variant, ButtonVariant::Secondary);
    }

    #[test]
    fn disabled_state_is_preserved() {
        assert!(IconButton::new("x", "Close").disabled(true).is_disabled());
    }
}
