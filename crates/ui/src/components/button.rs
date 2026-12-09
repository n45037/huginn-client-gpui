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

//! The base button component.

use gpui::{div, prelude::*, px, App, ClickEvent, RenderOnce, Rgba, SharedString, Window};

use crate::theme::active_theme;

/// Visual weight of a button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// The primary action in a view.
    #[default]
    Primary,
    /// A secondary action on a surface.
    Secondary,
    /// A low-emphasis action without a background.
    Ghost,
    /// A destructive action.
    Danger,
}

/// Resolved colors for one button variant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonStyle {
    /// Resting background.
    pub background: Rgba,
    /// Background under the pointer.
    pub hover_background: Rgba,
    /// Label color.
    pub text: Rgba,
    /// Optional border color.
    pub border: Option<Rgba>,
}

impl ButtonVariant {
    /// Resolves this variant against a theme.
    pub fn resolve(self, theme: &crate::theme::Theme) -> ButtonStyle {
        match self {
            Self::Primary => ButtonStyle {
                background: theme.accent,
                hover_background: theme.accent_hover,
                text: theme.accent_text,
                border: None,
            },
            Self::Secondary => ButtonStyle {
                background: theme.surface,
                hover_background: theme.surface_hover,
                text: theme.text,
                border: Some(theme.border),
            },
            Self::Ghost => ButtonStyle {
                background: gpui::rgba(0x0000_0000),
                hover_background: theme.surface_hover,
                text: theme.text_muted,
                border: None,
            },
            Self::Danger => ButtonStyle {
                background: theme.danger_solid,
                hover_background: theme.danger_solid_hover,
                text: theme.accent_text,
                border: None,
            },
        }
    }
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A text button.
#[derive(IntoElement)]
pub struct Button {
    label: SharedString,
    variant: ButtonVariant,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    /// Creates a primary button.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            variant: ButtonVariant::Primary,
            disabled: false,
            on_click: None,
        }
    }

    /// Sets the visual variant.
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Disables the button and drops its click handler.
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

    /// The button label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Whether the button is disabled.
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    fn style(&self, theme: &crate::theme::Theme) -> ButtonStyle {
        self.variant.resolve(theme)
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = active_theme(cx);
        let style = self.style(&theme);
        let label = self.label.clone();
        let element_id =
            SharedString::from(format!("huginn-button-{}-{}", label, self.variant as u8));

        let mut element = div()
            .id(element_id)
            .flex()
            .items_center()
            .justify_center()
            .h(px(34.0))
            .px_3()
            .rounded_lg()
            .border_1()
            .bg(style.background)
            .text_sm()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(style.text)
            .child(label);

        if matches!(self.variant, ButtonVariant::Primary | ButtonVariant::Danger) {
            element = element.shadow_sm();
        }

        element = match style.border {
            Some(border) => element.border_color(border),
            None => element.border_color(style.background),
        };

        if self.disabled {
            element.opacity(0.5)
        } else {
            element = element
                .cursor_pointer()
                .hover(move |style_refinement| style_refinement.bg(style.hover_background));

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
    use crate::theme::Theme;

    #[test]
    fn button_variants_map_to_distinct_roles() {
        let theme = Theme::dark();
        let primary = ButtonVariant::Primary.resolve(&theme);
        let secondary = ButtonVariant::Secondary.resolve(&theme);
        let ghost = ButtonVariant::Ghost.resolve(&theme);
        let danger = ButtonVariant::Danger.resolve(&theme);

        assert_eq!(primary.background, theme.accent);
        assert_eq!(secondary.background, theme.surface);
        assert_eq!(ghost.background.a, 0.0);
        assert_eq!(danger.background, theme.danger_solid);
        assert_ne!(primary.text, secondary.text);
    }

    #[test]
    fn every_variant_has_a_distinct_hover_background() {
        let theme = Theme::dark();
        for variant in [
            ButtonVariant::Primary,
            ButtonVariant::Secondary,
            ButtonVariant::Ghost,
            ButtonVariant::Danger,
        ] {
            let style = variant.resolve(&theme);
            assert_ne!(
                style.background, style.hover_background,
                "{variant:?} has no visible hover state"
            );
        }
    }

    #[test]
    fn button_builder_preserves_disabled_state() {
        let button = Button::new("Send").disabled(true);
        assert!(button.is_disabled());
        assert_eq!(button.label(), "Send");
    }

    #[test]
    fn default_button_is_primary() {
        let button = Button::new("Join");
        assert_eq!(button.variant, ButtonVariant::Primary);
        assert!(!button.is_disabled());
    }

    #[test]
    fn labels_and_text_colors_are_accessible_on_every_solid_variant() {
        for theme in [Theme::dark(), Theme::light()] {
            for variant in [
                ButtonVariant::Primary,
                ButtonVariant::Secondary,
                ButtonVariant::Danger,
            ] {
                let style = variant.resolve(&theme);
                assert!(
                    Theme::contrast_ratio(style.text, style.background) >= 4.5,
                    "{variant:?} fails contrast in {:?}",
                    theme.mode
                );
            }
        }
    }
}
