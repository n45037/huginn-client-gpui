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

//! The community shell: nest rail, channel sidebar, main pane, and members.
//!
//! The view is presentational. Channel and member data arrive from the gateway
//! and cache chunks; this view never performs I/O.

use gpui::{
    div, prelude::*, px, App, Context, Div, FocusHandle, FontWeight, KeyBinding, Render,
    SharedString, Window,
};

use crate::{
    components::{
        avatar::{Avatar, AvatarSize},
        channel_item::ChannelItem,
        connection_banner::ConnectionBanner,
        icon_button::IconButton,
    },
    shell::{ChannelKind, ConnectionState, SessionProfile, ShellLayout, ShellState, ShellStatus},
    theme::{active_theme, Theme},
};

/// Moves the channel selection up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = huginn_shell, no_json)]
pub struct PreviousChannel;

/// Moves the channel selection down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = huginn_shell, no_json)]
pub struct NextChannel;

/// Moves to the previous nest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = huginn_shell, no_json)]
pub struct PreviousNest;

/// Moves to the next nest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = huginn_shell, no_json)]
pub struct NextNest;

/// Shows or hides the member column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = huginn_shell, no_json)]
pub struct ToggleMembers;

/// Installs the shell keyboard shortcuts.
///
/// The app calls this once at startup. Tests call it before simulating keys.
pub fn bind_shell_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("alt-up", PreviousChannel, None),
        KeyBinding::new("alt-down", NextChannel, None),
        KeyBinding::new("ctrl-alt-up", PreviousNest, None),
        KeyBinding::new("ctrl-alt-down", NextNest, None),
        KeyBinding::new("ctrl-shift-m", ToggleMembers, None),
    ]);
}

/// The main community window shown after onboarding.
pub struct ShellView {
    state: ShellState,
    focus_handle: FocusHandle,
}

impl ShellView {
    /// Builds a shell from explicit navigation state.
    pub fn new(state: ShellState, cx: &mut Context<Self>) -> Self {
        Self {
            state,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Builds a shell for a signed-in session with no hydrated channels yet.
    pub fn from_profile(
        profile: SessionProfile,
        connection: ConnectionState,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(ShellState::from_profile(profile, connection), cx)
    }

    /// The navigation state.
    pub fn state(&self) -> &ShellState {
        &self.state
    }

    /// The root focus handle. The app focuses it when the shell opens so the
    /// navigation key bindings work immediately.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    /// Selects a nest by index.
    pub fn select_nest(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.state.select_nest(index) {
            cx.notify();
        }
    }

    /// Selects a channel by its flattened index.
    pub fn select_channel(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.state.select_channel(index) {
            cx.notify();
        }
    }

    /// Moves to the next nest.
    pub fn next_nest(&mut self, cx: &mut Context<Self>) {
        if self.state.next_nest() {
            cx.notify();
        }
    }

    /// Moves to the previous nest.
    pub fn previous_nest(&mut self, cx: &mut Context<Self>) {
        if self.state.previous_nest() {
            cx.notify();
        }
    }

    /// Moves to the next channel.
    pub fn next_channel(&mut self, cx: &mut Context<Self>) {
        if self.state.next_channel() {
            cx.notify();
        }
    }

    /// Moves to the previous channel.
    pub fn previous_channel(&mut self, cx: &mut Context<Self>) {
        if self.state.previous_channel() {
            cx.notify();
        }
    }

    /// Toggles the member column preference.
    pub fn toggle_members(&mut self, cx: &mut Context<Self>) {
        self.state.toggle_members();
        cx.notify();
    }

    /// Replaces the nest list.
    pub fn set_nests(&mut self, nests: Vec<crate::shell::NestEntry>, cx: &mut Context<Self>) {
        if self.state.set_nests(nests) {
            cx.notify();
        }
    }

    /// Replaces the connection state.
    pub fn set_connection(&mut self, connection: ConnectionState, cx: &mut Context<Self>) {
        if self.state.set_connection(connection) {
            cx.notify();
        }
    }

    /// Replaces the main-pane status.
    pub fn set_status(&mut self, status: ShellStatus, cx: &mut Context<Self>) {
        if self.state.set_status(status) {
            cx.notify();
        }
    }

    fn render_nest_rail(
        &self,
        layout: ShellLayout,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut rail = div()
            .id("huginn-nest-rail")
            .debug_selector(|| "huginn-nest-rail".to_owned())
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .w(px(layout.rail_width))
            .h_full()
            .py_3()
            .bg(theme.rail)
            .border_r_1()
            .border_color(theme.border);

        for (index, nest) in self.state.nests().iter().enumerate() {
            let selected = index == self.state.selected_nest_index();
            let this = cx.weak_entity();
            let name = nest.name.clone();
            let hover = theme.surface_hover;
            rail = rail.child(
                div()
                    .id(SharedString::from(format!("huginn-nest-item-{index}")))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(move |_, _, cx| {
                        this.update(cx, |view, cx| view.select_nest(index, cx)).ok();
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .p(px(2.0))
                            .rounded_full()
                            .border_2()
                            .border_color(if selected {
                                theme.accent
                            } else {
                                gpui::rgba(0x0000_0000)
                            })
                            .child(Avatar::new(name).size(AvatarSize::Large)),
                    ),
            );
        }

        rail.child(
            div()
                .mt_auto()
                .child(IconButton::new("+", "Add a nest (C07)").disabled(true)),
        )
    }

    fn render_channel_sidebar(
        &self,
        layout: ShellLayout,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let profile = self.state.profile();
        let nest_name = self
            .state
            .selected_nest()
            .map(|nest| nest.name.clone())
            .unwrap_or_else(|| profile.nest.clone());

        let header = div()
            .flex()
            .flex_col()
            .gap_0p5()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .truncate()
                    .child(nest_name),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .truncate()
                    .child(profile.versions.clone()),
            );

        let mut list = div()
            .id("huginn-channel-list")
            .debug_selector(|| "huginn-channel-list".to_owned())
            .flex()
            .flex_col()
            .gap_0p5()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .px_2()
            .py_2();

        if let Some(nest) = self.state.selected_nest() {
            let mut channel_index = 0;
            for room in &nest.rooms {
                if room.channels.is_empty() {
                    continue;
                }
                list = list.child(
                    div()
                        .px_2()
                        .pt_2()
                        .pb_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child(room.name.to_uppercase()),
                );

                for channel in &room.channels {
                    let index = channel_index;
                    channel_index += 1;
                    let selected = self.state.selected_channel_index() == Some(index);
                    let this = cx.weak_entity();
                    list = list.child(
                        ChannelItem::new(
                            format!("{}-{index}", nest.name),
                            channel.name.clone(),
                            channel.kind.clone(),
                        )
                        .selected(selected)
                        .on_click(move |_, _, cx| {
                            this.update(cx, |view, cx| view.select_channel(index, cx))
                                .ok();
                        }),
                    );
                }
            }
        }

        if self.state.selected_nest_channel_count() == 0 {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_2()
                    .py_3()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.text_muted)
                            .child("No channels yet"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child("Channels appear after the first sync with this nest."),
                    ),
            );
        }

        let user_panel = div()
            .id("huginn-user-panel")
            .debug_selector(|| "huginn-user-panel".to_owned())
            .flex()
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .p_2()
            .border_t_1()
            .border_color(theme.border)
            .child(Avatar::new(profile.user.clone()).size(AvatarSize::Small))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .truncate()
                            .child(profile.user.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child(self.state.connection().label()),
                    ),
            )
            .child(IconButton::new("⚙", "Settings (C12)").disabled(true));

        div()
            .id("huginn-channel-sidebar")
            .debug_selector(|| "huginn-channel-sidebar".to_owned())
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(layout.sidebar_width))
            .h_full()
            .bg(theme.surface)
            .border_r_1()
            .border_color(theme.border)
            .child(header)
            .child(list)
            .child(user_panel)
    }

    fn render_main_pane(&self, theme: Theme) -> impl IntoElement {
        let mut pane = div()
            .id("huginn-main-pane")
            .debug_selector(|| "huginn-main-pane".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(theme.content);

        match self.state.status() {
            ShellStatus::Loading { message } => {
                pane = pane.child(
                    Self::centered_message(&theme, "Loading", message.clone(), false)
                        .id("huginn-content-loading")
                        .debug_selector(|| "huginn-content-loading".to_owned()),
                );
            }
            ShellStatus::Error { message } => {
                pane = pane.child(
                    Self::centered_message(
                        &theme,
                        "Could not load this nest",
                        message.clone(),
                        true,
                    )
                    .id("huginn-content-error")
                    .debug_selector(|| "huginn-content-error".to_owned()),
                );
            }
            ShellStatus::Ready => {
                if self.state.nests().is_empty() {
                    pane = pane.child(
                        Self::centered_message(
                            &theme,
                            "No nest yet",
                            "Add a nest to get started.",
                            false,
                        )
                        .id("huginn-empty-no-nest")
                        .debug_selector(|| "huginn-empty-no-nest".to_owned()),
                    );
                } else if let Some((room, channel)) = self.state.selected_room_and_channel() {
                    pane = pane
                        .child(Self::channel_header(room.name.clone(), channel, &theme))
                        .child(
                            Self::channel_body(&channel.kind, &theme)
                                .id("huginn-content-channel")
                                .debug_selector(|| "huginn-content-channel".to_owned()),
                        );
                } else if self.state.selected_nest_channel_count() == 0 {
                    pane = pane.child(
                        Self::centered_message(
                            &theme,
                            "No channels yet",
                            "Channels appear after the first sync with this nest.",
                            false,
                        )
                        .id("huginn-empty-no-channels")
                        .debug_selector(|| "huginn-empty-no-channels".to_owned()),
                    );
                } else {
                    pane = pane.child(
                        Self::centered_message(
                            &theme,
                            "Pick a channel",
                            "Choose a channel from the sidebar.",
                            false,
                        )
                        .id("huginn-empty-pick-channel")
                        .debug_selector(|| "huginn-empty-pick-channel".to_owned()),
                    );
                }
            }
        }

        pane
    }

    fn channel_header(
        room_name: String,
        channel: &crate::shell::ChannelEntry,
        theme: &Theme,
    ) -> impl IntoElement {
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .h(px(48.0))
            .px_4()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_none()
                    .text_color(theme.text_muted)
                    .child(channel.kind.glyph()),
            )
            .child(
                div()
                    .flex_none()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(channel.name.clone()),
            );

        if let Some(topic) = &channel.topic {
            header = header.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(theme.text_muted)
                    .child(topic.clone()),
            );
        }

        header.child(
            div()
                .ml_auto()
                .flex_none()
                .text_xs()
                .text_color(theme.text_muted)
                .child(room_name),
        )
    }

    fn channel_body(kind: &ChannelKind, theme: &Theme) -> Div {
        match kind {
            ChannelKind::Text => Self::centered_message(
                theme,
                "No messages yet",
                "Messages will appear here once this channel has synced.",
                false,
            ),
            ChannelKind::Voice => Self::centered_message(
                theme,
                "Voice channel",
                "Joining voice channels arrives in a later update.",
                false,
            ),
            ChannelKind::Video => Self::centered_message(
                theme,
                "Video channel",
                "Video channels arrive in a later update.",
                false,
            ),
            ChannelKind::Unknown(kind) => Self::centered_message(
                theme,
                "Unsupported channel",
                format!("This client does not know the channel kind \"{kind}\" yet."),
                false,
            ),
        }
    }

    fn centered_message(
        theme: &Theme,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        danger: bool,
    ) -> Div {
        let title_color = if danger { theme.danger } else { theme.text };
        div()
            .flex()
            .flex_1()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .p_6()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(title_color)
                    .child(title.into()),
            )
            .child(
                div()
                    .max_w(px(420.0))
                    .text_center()
                    .text_sm()
                    .text_color(theme.text_muted)
                    .child(description.into()),
            )
    }

    fn render_members(&self, layout: ShellLayout, theme: Theme) -> impl IntoElement {
        div()
            .id("huginn-members-panel")
            .debug_selector(|| "huginn-members-panel".to_owned())
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(layout.members_width))
            .h_full()
            .bg(theme.surface)
            .border_l_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_shrink_0()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_muted)
                    .child("MEMBERS"),
            )
            .child(
                div()
                    .px_3()
                    .py_3()
                    .text_sm()
                    .text_color(theme.text_muted)
                    .child("No members loaded yet."),
            )
    }
}

impl Render for ShellView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(cx);
        let layout = ShellLayout::for_width(f32::from(window.viewport_size().width));

        let rail = self.render_nest_rail(layout, theme, cx);
        let sidebar = self.render_channel_sidebar(layout, theme, cx);

        let mut content_area = div().flex().flex_col().flex_1().min_w_0().h_full();

        if self.state.connection().is_banner_visible() {
            content_area = content_area.child(
                ConnectionBanner::new(self.state.connection())
                    .detail(self.state.connection().detail()),
            );
        }

        let mut content_row = div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(self.render_main_pane(theme));
        if self.state.members_visible(layout) {
            content_row = content_row.child(self.render_members(layout, theme));
        }
        content_area = content_area.child(content_row);

        div()
            .id("huginn-shell")
            .debug_selector(|| "huginn-shell".to_owned())
            .flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.text)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|view, _: &PreviousChannel, _, cx| view.previous_channel(cx)))
            .on_action(cx.listener(|view, _: &NextChannel, _, cx| view.next_channel(cx)))
            .on_action(cx.listener(|view, _: &PreviousNest, _, cx| view.previous_nest(cx)))
            .on_action(cx.listener(|view, _: &NextNest, _, cx| view.next_nest(cx)))
            .on_action(cx.listener(|view, _: &ToggleMembers, _, cx| view.toggle_members(cx)))
            .child(rail)
            .child(sidebar)
            .child(content_area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{ChannelEntry, NestEntry, RoomEntry};

    fn profile() -> SessionProfile {
        SessionProfile::new("Ada", "Nest One", "REST v1 · gateway 1")
    }

    fn state() -> ShellState {
        ShellState::with_nests(
            profile(),
            vec![NestEntry::with_rooms(
                "Nest One",
                vec![RoomEntry::with_channels(
                    "General",
                    vec![
                        ChannelEntry::text("general"),
                        ChannelEntry::text("random").with_topic("Off-topic"),
                    ],
                )],
            )],
            ConnectionState::Offline,
        )
    }

    fn two_nests() -> ShellState {
        ShellState::with_nests(
            profile(),
            vec![
                NestEntry::with_rooms(
                    "Nest One",
                    vec![RoomEntry::with_channels(
                        "General",
                        vec![ChannelEntry::text("general"), ChannelEntry::text("random")],
                    )],
                ),
                NestEntry::with_rooms(
                    "Nest Two",
                    vec![RoomEntry::with_channels(
                        "Lobby",
                        vec![ChannelEntry::text("welcome")],
                    )],
                ),
            ],
            ConnectionState::Offline,
        )
    }

    #[test]
    fn from_profile_uses_the_signed_in_nest_name() {
        let mut app = gpui::TestAppContext::single();
        let view = app.new(|cx| ShellView::from_profile(profile(), ConnectionState::Offline, cx));
        let state = view.read_with(&app, |view, _| view.state().clone());
        assert_eq!(state.nests()[0].name, "Nest One");
        assert_eq!(state.profile().user, "Ada");
    }

    #[test]
    fn navigation_methods_update_the_state() {
        let mut app = gpui::TestAppContext::single();
        let view = app.new(|cx| ShellView::new(state(), cx));

        app.update(|cx| {
            view.update(cx, |view, cx| view.next_channel(cx));
        });
        let selected = view.read_with(&app, |view, _| {
            view.state()
                .selected_channel()
                .map(|channel| channel.name.clone())
        });
        assert_eq!(selected.as_deref(), Some("random"));

        app.update(|cx| {
            view.update(cx, |view, cx| view.toggle_members(cx));
        });
        assert!(!view.read_with(&app, |view, _| view.state().members_open()));

        app.update(|cx| {
            view.update(cx, |view, cx| {
                view.set_connection(ConnectionState::Online, cx)
            });
        });
        assert_eq!(
            view.read_with(&app, |view, _| view.state().connection()),
            ConnectionState::Online
        );
    }

    fn redraw(cx: &mut gpui::VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn shell_renders_the_core_panels(cx: &mut gpui::TestAppContext) {
        let (_view, cx) = cx.add_window_view(|_, cx| ShellView::new(state(), cx));
        redraw(cx);

        assert!(cx.debug_bounds("huginn-shell").is_some());
        assert!(cx.debug_bounds("huginn-nest-rail").is_some());
        assert!(cx.debug_bounds("huginn-channel-sidebar").is_some());
        assert!(cx.debug_bounds("huginn-main-pane").is_some());
        assert!(cx.debug_bounds("huginn-user-panel").is_some());
        assert!(cx.debug_bounds("huginn-content-channel").is_some());
        assert!(cx.debug_bounds("huginn-members-panel").is_some());

        let members = cx
            .debug_bounds("huginn-members-panel")
            .expect("members panel bounds");
        assert_eq!(members.size.width, px(220.0));
    }

    #[gpui::test]
    fn compact_windows_hide_the_members_and_shrink_the_rail(cx: &mut gpui::TestAppContext) {
        let (_view, cx) = cx.add_window_view(|_, cx| ShellView::new(state(), cx));
        redraw(cx);
        cx.simulate_resize(gpui::size(px(700.0), px(600.0)));
        redraw(cx);

        let viewport = cx.update(|window, _| window.viewport_size());
        assert_eq!(viewport.width, px(700.0));
        let rail = cx.debug_bounds("huginn-nest-rail").expect("rail bounds");
        assert_eq!(rail.size.width, px(56.0));
        let sidebar = cx
            .debug_bounds("huginn-channel-sidebar")
            .expect("sidebar bounds");
        assert_eq!(sidebar.size.width, px(190.0));
        let main = cx
            .debug_bounds("huginn-main-pane")
            .expect("main pane bounds");
        assert_eq!(main.size.width, px(700.0 - 56.0 - 190.0));
    }

    #[gpui::test]
    fn status_states_replace_the_main_content(cx: &mut gpui::TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| ShellView::new(state(), cx));
        redraw(cx);
        assert!(cx.debug_bounds("huginn-content-channel").is_some());

        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.set_status(ShellStatus::loading("Loading channels"), cx)
            });
        });
        redraw(cx);
        assert!(cx.debug_bounds("huginn-content-loading").is_some());

        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.set_status(ShellStatus::error("The nest is offline"), cx)
            });
        });
        redraw(cx);
        assert!(cx.debug_bounds("huginn-content-error").is_some());
    }

    #[gpui::test]
    fn keyboard_shortcuts_navigate_the_shell(cx: &mut gpui::TestAppContext) {
        cx.update(bind_shell_keys);
        let (view, cx) = cx.add_window_view(|_, cx| ShellView::new(two_nests(), cx));
        redraw(cx);
        cx.update(|window, cx| {
            let focus = view.read(cx).focus_handle().clone();
            window.focus(&focus);
        });

        cx.simulate_keystrokes("alt-down");
        assert_eq!(
            view.read_with(cx, |view, _| view.state().selected_channel_index()),
            Some(1)
        );

        cx.simulate_keystrokes("ctrl-alt-down");
        assert_eq!(
            view.read_with(cx, |view, _| view.state().selected_nest_index()),
            1
        );
        assert_eq!(
            view.read_with(cx, |view, _| view
                .state()
                .selected_channel()
                .map(|channel| channel.name.clone())),
            Some("welcome".to_owned())
        );

        cx.simulate_keystrokes("ctrl-shift-m");
        assert!(!view.read_with(cx, |view, _| view.state().members_open()));

        cx.simulate_keystrokes("alt-up");
        assert_eq!(
            view.read_with(cx, |view, _| view.state().selected_channel_index()),
            Some(0)
        );
    }

    #[gpui::test]
    fn empty_nest_shows_the_no_channels_state(cx: &mut gpui::TestAppContext) {
        let empty = ShellState::from_profile(profile(), ConnectionState::Offline);
        let (_view, cx) = cx.add_window_view(|_, cx| ShellView::new(empty, cx));
        redraw(cx);
        assert!(cx.debug_bounds("huginn-empty-no-channels").is_some());
    }
}
