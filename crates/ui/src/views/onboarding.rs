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

//! First-run onboarding.
//!
//! The view is presentational. It owns text fields and step transitions, emits
//! [`OnboardingIntent`] values for work that needs identity, storage, or
//! network access, and receives results through its public setters. It never
//! performs I/O itself.
//!
//! Intent handlers must not update this view synchronously. They should spawn
//! background work and apply the result later through a weak entity.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, AnyElement, Context, Entity,
    FontWeight, IntoElement, Render, SharedString, Window,
};

use crate::{
    components::{
        badge::{Badge, BadgeTone},
        button::Button,
        text_input::TextInput,
    },
    discovery::{
        filter_values, DiscoveryResult, DiscoverySort, DiscoveryState, DiscoveryStatus, FlockHealth,
    },
    shell::SessionProfile,
    theme::{active_theme, Theme},
};

/// Positions asked during recovery-phrase confirmation. Zero-based.
pub const CONFIRMATION_POSITIONS: [usize; 3] = [2, 10, 18];

/// A step in the onboarding flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingPhase {
    /// Identity creation or recovery choice.
    Welcome,
    /// The 24-word phrase is visible.
    ShowPhrase,
    /// Three words must be re-entered.
    ConfirmPhrase,
    /// A phrase is being imported.
    Recover,
    /// An existing encrypted vault needs its passphrase.
    UnlockVault,
    /// A new encrypted vault needs a passphrase.
    CreatePassphrase,
    /// Nest URL and invite entry.
    AddNest,
    /// Multi-flock discovery and search.
    Discover,
    /// New-account profile.
    Account,
    /// A background operation is running.
    Working,
    /// Authenticated and ready for the shell.
    Done,
}

/// Work emitted by the onboarding view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnboardingIntent {
    /// Generate a seed, recovery phrase, and identity.
    CreateIdentity,
    /// Import a 24-word recovery phrase.
    RecoverIdentity {
        /// User-supplied phrase.
        phrase: String,
    },
    /// The user confirmed the written phrase.
    RecoveryConfirmed,
    /// Open the encrypted vault.
    UnlockVault {
        /// Local vault passphrase.
        passphrase: String,
    },
    /// Create the encrypted vault.
    CreatePassphrase {
        /// Local vault passphrase.
        passphrase: String,
    },
    /// Validate a nest URL and fetch discovery metadata.
    ConnectNest {
        /// User-entered URL.
        url: String,
        /// Optional invite code carried into registration.
        invite_code: String,
    },
    /// Search every configured flock.
    SearchFlocks {
        /// Case-insensitive text query.
        query: String,
        /// Tag filters; every tag must match.
        tags: Vec<String>,
        /// Feature filters; every flag must be true.
        features: Vec<String>,
        /// Result ordering.
        sort: DiscoverySort,
    },
    /// Validate and persist one flock URL.
    AddFlock {
        /// User-entered flock URL.
        url: String,
    },
    /// Remove one configured flock.
    RemoveFlock {
        /// Flock URL.
        url: String,
    },
    /// Register the identity on the current nest.
    Register {
        /// Requested username.
        username: String,
        /// Optional display name.
        display_name: String,
        /// Optional invite code.
        invite_code: String,
    },
    /// The signed-in screen's continue action.
    Continue {
        /// The authenticated session summary to hand to the shell.
        profile: SessionProfile,
    },
}

type IntentHandler =
    Box<dyn Fn(OnboardingIntent, &mut Window, &mut Context<OnboardingView>) + 'static>;

/// A full-screen onboarding view.
pub struct OnboardingView {
    phase: OnboardingPhase,
    spec_version: SharedString,
    phrase_words: Vec<SharedString>,
    challenge_indexes: [usize; 3],
    confirm_inputs: [Entity<TextInput>; 3],
    recover_input: Entity<TextInput>,
    passphrase_input: Entity<TextInput>,
    passphrase_confirm_input: Entity<TextInput>,
    nest_input: Entity<TextInput>,
    flock_input: Entity<TextInput>,
    discovery_query: Entity<TextInput>,
    tag_filter_input: Entity<TextInput>,
    feature_filter_input: Entity<TextInput>,
    username_input: Entity<TextInput>,
    display_input: Entity<TextInput>,
    invite_input: Entity<TextInput>,
    discovery: DiscoveryState,
    error: Option<SharedString>,
    status: Option<SharedString>,
    nest_name: Option<SharedString>,
    versions: Option<SharedString>,
    done_user: Option<SharedString>,
    done_nest: Option<SharedString>,
    on_intent: Option<IntentHandler>,
}

impl OnboardingView {
    /// Builds the onboarding view at an initial phase.
    pub fn new(
        spec_version: impl Into<SharedString>,
        initial_phase: OnboardingPhase,
        cx: &mut Context<Self>,
    ) -> Self {
        let confirm_inputs = [
            cx.new(|cx| TextInput::new("Word 3", cx).max_chars(32).lowercase_ascii()),
            cx.new(|cx| {
                TextInput::new("Word 11", cx)
                    .max_chars(32)
                    .lowercase_ascii()
            }),
            cx.new(|cx| {
                TextInput::new("Word 19", cx)
                    .max_chars(32)
                    .lowercase_ascii()
            }),
        ];

        Self {
            phase: initial_phase,
            spec_version: spec_version.into(),
            phrase_words: Vec::new(),
            challenge_indexes: CONFIRMATION_POSITIONS,
            confirm_inputs,
            recover_input: cx.new(|cx| TextInput::new("word word word …", cx).max_chars(400)),
            passphrase_input: cx.new(|cx| {
                TextInput::new("Local passphrase", cx)
                    .masked()
                    .max_chars(256)
            }),
            passphrase_confirm_input: cx.new(|cx| {
                TextInput::new("Repeat passphrase", cx)
                    .masked()
                    .max_chars(256)
            }),
            nest_input: cx.new(|cx| TextInput::new("https://nest.example", cx).max_chars(2048)),
            flock_input: cx.new(|cx| TextInput::new("https://flock.example", cx).max_chars(2048)),
            discovery_query: cx.new(|cx| TextInput::new("Search public nests", cx).max_chars(200)),
            tag_filter_input: cx
                .new(|cx| TextInput::new("Tags (comma separated)", cx).max_chars(320)),
            feature_filter_input: cx
                .new(|cx| TextInput::new("Features (comma separated)", cx).max_chars(320)),
            username_input: cx.new(|cx| {
                TextInput::new("username", cx)
                    .max_chars(32)
                    .lowercase_ascii()
            }),
            display_input: cx.new(|cx| TextInput::new("Display name (optional)", cx).max_chars(64)),
            invite_input: cx.new(|cx| TextInput::new("Invite code (optional)", cx).max_chars(128)),
            discovery: DiscoveryState::new(),
            error: None,
            status: None,
            nest_name: None,
            versions: None,
            done_user: None,
            done_nest: None,
            on_intent: None,
        }
    }

    /// Installs the intent handler.
    pub fn set_intent_handler(
        &mut self,
        handler: impl Fn(OnboardingIntent, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.on_intent = Some(Box::new(handler));
    }

    /// The current step.
    pub fn phase(&self) -> OnboardingPhase {
        self.phase
    }

    /// The phrase words currently displayed, if any.
    pub fn phrase_words(&self) -> &[SharedString] {
        &self.phrase_words
    }

    /// Shows a phase without changing data.
    pub fn set_phase(&mut self, phase: OnboardingPhase, cx: &mut Context<Self>) {
        self.phase = phase;
        self.error = None;
        self.status = None;
        cx.notify();
    }

    /// Displays a generated recovery phrase.
    pub fn set_phrase(&mut self, words: Vec<String>, cx: &mut Context<Self>) {
        self.phrase_words = words.into_iter().map(SharedString::from).collect();
        self.error = None;
        self.status = None;
        self.phase = OnboardingPhase::ShowPhrase;
        cx.notify();
    }

    /// Returns to the identity choice.
    pub fn show_welcome(&mut self, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::Welcome;
        self.error = None;
        self.status = None;
        cx.notify();
    }

    /// Shows the phrase confirmation challenge.
    pub fn show_confirm(&mut self, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::ConfirmPhrase;
        self.error = None;
        for input in &self.confirm_inputs {
            input.update(cx, |input, cx| input.clear(cx));
        }
        cx.notify();
    }

    /// Moves to the phrase confirmation step and clears the answers.
    pub fn show_recover(&mut self, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::Recover;
        self.error = None;
        self.recover_input.update(cx, |input, cx| input.clear(cx));
        cx.notify();
    }

    /// Shows the encrypted-vault unlock step.
    pub fn show_unlock_vault(&mut self, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::UnlockVault;
        self.error = None;
        self.passphrase_input
            .update(cx, |input, cx| input.clear(cx));
        cx.notify();
    }

    /// Shows the encrypted-vault creation step.
    pub fn show_create_passphrase(&mut self, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::CreatePassphrase;
        self.error = None;
        self.passphrase_input
            .update(cx, |input, cx| input.clear(cx));
        self.passphrase_confirm_input
            .update(cx, |input, cx| input.clear(cx));
        cx.notify();
    }

    /// Shows the nest URL step.
    pub fn show_add_nest(&mut self, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::AddNest;
        self.error = None;
        self.status = None;
        cx.notify();
    }

    /// Shows the multi-flock discovery step.
    pub fn show_discovery(&mut self, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::Discover;
        self.error = None;
        self.status = None;
        cx.notify();
    }

    /// The discovery and search state.
    pub fn discovery(&self) -> &DiscoveryState {
        &self.discovery
    }

    /// Replaces the configured flock URLs.
    pub fn set_discovery_flocks(&mut self, flocks: Vec<String>, cx: &mut Context<Self>) {
        self.discovery.set_flock_urls(flocks);
        cx.notify();
    }

    /// Replaces merged search results and returns to the discovery step.
    pub fn set_discovery_results(&mut self, results: Vec<DiscoveryResult>, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::Discover;
        self.discovery.set_results(results);
        self.error = None;
        self.status = None;
        cx.notify();
    }

    /// Shows a search in progress.
    pub fn begin_discovery_search(&mut self, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::Discover;
        self.discovery.begin_search();
        self.error = None;
        cx.notify();
    }

    /// Shows a discovery failure while keeping the page usable.
    pub fn fail_discovery(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        let message = message.into();
        self.phase = OnboardingPhase::Discover;
        self.discovery.fail_search(message.to_string());
        self.error = Some(message);
        cx.notify();
    }

    /// Updates one flock's display name and health.
    pub fn set_discovery_flock(
        &mut self,
        url: &str,
        name: Option<&str>,
        health: FlockHealth,
        cx: &mut Context<Self>,
    ) {
        if let Some(name) = name {
            self.discovery.set_flock_name(url, name);
        }
        self.discovery.set_flock_health(url, health);
        cx.notify();
    }

    /// Shows the new-account profile step.
    pub fn show_account(&mut self, nest_name: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.nest_name = Some(nest_name.into());
        self.phase = OnboardingPhase::Account;
        self.error = None;
        self.status = None;
        cx.notify();
    }

    /// Records the connected nest's display name and negotiated versions.
    pub fn set_nest_context(
        &mut self,
        name: impl Into<SharedString>,
        versions: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.nest_name = Some(name.into());
        self.versions = Some(versions.into());
        cx.notify();
    }

    /// Shows an error on a specific step.
    pub fn fail_at(
        &mut self,
        phase: OnboardingPhase,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.phase = phase;
        self.status = None;
        self.error = Some(message.into());
        cx.notify();
    }

    /// Shows a non-error status while work runs.
    pub fn set_working(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.phase = OnboardingPhase::Working;
        self.error = None;
        self.status = Some(message.into());
        cx.notify();
    }

    /// Shows the signed-in state and clears secret fields.
    pub fn complete(
        &mut self,
        user: impl Into<SharedString>,
        nest: impl Into<SharedString>,
        versions: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.phase = OnboardingPhase::Done;
        self.error = None;
        self.status = None;
        self.done_user = Some(user.into());
        self.done_nest = Some(nest.into());
        self.versions = Some(versions.into());
        self.phrase_words.clear();
        self.recover_input.update(cx, |input, cx| input.clear(cx));
        self.passphrase_input
            .update(cx, |input, cx| input.clear(cx));
        self.passphrase_confirm_input
            .update(cx, |input, cx| input.clear(cx));
        cx.notify();
    }

    /// The session summary shown by the signed-in screen.
    fn done_profile(&self) -> SessionProfile {
        let user = self
            .done_user
            .as_ref()
            .map(SharedString::as_str)
            .unwrap_or("your identity");
        let nest = self
            .done_nest
            .as_ref()
            .map(SharedString::as_str)
            .unwrap_or("the nest");
        let versions = self
            .versions
            .as_ref()
            .map(SharedString::as_str)
            .unwrap_or("");
        SessionProfile::new(user, nest, versions)
    }

    fn emit(&self, intent: OnboardingIntent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = &self.on_intent {
            handler(intent, window, cx);
        }
    }

    fn emit_io(
        &mut self,
        intent: OnboardingIntent,
        status: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.phase = OnboardingPhase::Working;
        self.error = None;
        self.status = Some(status.into());
        cx.notify();
        self.emit(intent, window, cx);
    }

    fn io_button(
        &self,
        label: impl Into<SharedString>,
        intent: OnboardingIntent,
        status: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Button {
        let this = cx.weak_entity();
        let status = status.into();
        Button::new(label).on_click(move |_, window, cx| {
            this.update(cx, |view, cx| {
                view.emit_io(intent.clone(), status.clone(), window, cx)
            })
            .ok();
        })
    }

    fn local_button(
        label: impl Into<SharedString>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Button {
        let this = cx.weak_entity();
        Button::new(label).on_click(move |_, _, cx| {
            this.update(cx, |view, cx| action(view, cx)).ok();
        })
    }

    /// A secondary action that should not compete with the primary button.
    fn quiet_button(
        label: impl Into<SharedString>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Button {
        Self::local_button(label, action, cx)
            .variant(crate::components::button::ButtonVariant::Secondary)
    }

    fn local_window_button(
        label: impl Into<SharedString>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Button {
        let this = cx.weak_entity();
        Button::new(label).on_click(move |_, window, cx| {
            this.update(cx, |view, cx| action(view, window, cx)).ok();
        })
    }

    fn confirm_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answers: Vec<String> = self
            .confirm_inputs
            .iter()
            .map(|input| input.read(cx).value().trim().to_ascii_lowercase())
            .collect();
        if confirmation_matches(&self.phrase_words, &answers) {
            self.phrase_words.clear();
            for input in &self.confirm_inputs {
                input.update(cx, |input, cx| input.clear(cx));
            }
            self.emit_io(
                OnboardingIntent::RecoveryConfirmed,
                "Securing your identity…",
                window,
                cx,
            );
        } else {
            self.error = Some("Those words do not match your phrase.".into());
            cx.notify();
        }
    }

    fn submit_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let phrase = self.recover_input.read(cx).value().trim().to_owned();
        if phrase.is_empty() {
            self.error = Some("Enter your 24-word recovery phrase.".into());
            cx.notify();
            return;
        }
        self.emit_io(
            OnboardingIntent::RecoverIdentity { phrase },
            "Recovering your identity…",
            window,
            cx,
        );
    }

    fn submit_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let passphrase = self.passphrase_input.read(cx).value().to_owned();
        if passphrase.is_empty() {
            self.error = Some("Enter your vault passphrase.".into());
            cx.notify();
            return;
        }
        self.emit_io(
            OnboardingIntent::UnlockVault { passphrase },
            "Unlocking your vault…",
            window,
            cx,
        );
    }

    fn submit_create_passphrase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let passphrase = self.passphrase_input.read(cx).value().to_owned();
        let confirmation = self.passphrase_confirm_input.read(cx).value().to_owned();
        match validate_passphrase_pair(&passphrase, &confirmation) {
            Ok(()) => self.emit_io(
                OnboardingIntent::CreatePassphrase { passphrase },
                "Creating your encrypted vault…",
                window,
                cx,
            ),
            Err(message) => {
                self.error = Some(message.into());
                cx.notify();
            }
        }
    }

    fn submit_nest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.nest_input.read(cx).value().trim().to_owned();
        if url.is_empty() {
            self.error = Some("Enter a nest URL.".into());
            cx.notify();
            return;
        }
        let invite_code = self.invite_input.read(cx).value().trim().to_owned();
        self.emit_io(
            OnboardingIntent::ConnectNest { url, invite_code },
            "Looking up the nest…",
            window,
            cx,
        );
    }

    fn submit_discovery_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.discovery.has_flocks() {
            self.error = Some("Add at least one flock URL first.".into());
            cx.notify();
            return;
        }
        let query = self.discovery_query.read(cx).value().trim().to_owned();
        let tags = filter_values(self.tag_filter_input.read(cx).value());
        let features = filter_values(self.feature_filter_input.read(cx).value());
        let sort = self.discovery.sort();
        self.begin_discovery_search(cx);
        self.emit(
            OnboardingIntent::SearchFlocks {
                query,
                tags,
                features,
                sort,
            },
            window,
            cx,
        );
    }

    fn submit_add_flock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.flock_input.read(cx).value().trim().to_owned();
        if url.is_empty() {
            self.error = Some("Enter a flock URL.".into());
            cx.notify();
            return;
        }
        self.error = None;
        cx.notify();
        self.emit(OnboardingIntent::AddFlock { url }, window, cx);
    }

    fn remove_discovery_flock(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.discovery.remove_flock(url) {
            self.discovery.remove_flock_results(url);
            cx.notify();
            self.emit(
                OnboardingIntent::RemoveFlock {
                    url: url.to_owned(),
                },
                window,
                cx,
            );
        }
    }

    fn select_discovery_result(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.discovery.select(index) {
            return;
        }
        let Some(result) = self.discovery.selected_result().cloned() else {
            return;
        };
        let invite_code = self.invite_input.read(cx).value().trim().to_owned();
        self.emit_io(
            OnboardingIntent::ConnectNest {
                url: result.url,
                invite_code,
            },
            "Looking up the nest…",
            window,
            cx,
        );
    }

    fn set_discovery_sort(&mut self, sort: DiscoverySort, cx: &mut Context<Self>) {
        self.discovery.set_sort(sort);
        cx.notify();
    }

    fn submit_registration(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = self.username_input.read(cx).value().trim().to_owned();
        if username.is_empty() {
            self.error = Some("Choose a username.".into());
            cx.notify();
            return;
        }
        let display_name = self.display_input.read(cx).value().trim().to_owned();
        let invite_code = self.invite_input.read(cx).value().trim().to_owned();
        self.emit_io(
            OnboardingIntent::Register {
                username,
                display_name,
                invite_code,
            },
            "Creating your account…",
            window,
            cx,
        );
    }

    fn header(&self, theme: &Theme) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap_3()
            .pb_4()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(46.0))
                    .rounded_lg()
                    .bg(linear_gradient(
                        135.0,
                        linear_color_stop(theme.accent, 0.0),
                        linear_color_stop(theme.accent_alt, 1.0),
                    ))
                    .shadow_sm()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.accent_text)
                    .child("H"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .ml_2()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Huginn"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.text_muted)
                            .child("One identity across self-hosted nests."),
                    ),
            )
            .child(
                div()
                    .ml_auto()
                    .flex_none()
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .bg(theme.accent_soft)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.accent)
                    .child("SELF-HOSTED"),
            )
            .into_any_element()
    }

    fn heading(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        theme: &Theme,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.into()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.text_muted)
                    .child(subtitle.into()),
            )
            .into_any_element()
    }

    fn field(
        label: impl Into<SharedString>,
        input: &Entity<TextInput>,
        theme: &Theme,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_muted)
                    .child(label.into()),
            )
            .child(input.clone())
            .into_any_element()
    }

    fn error_banner(&self, theme: &Theme) -> Option<AnyElement> {
        self.error.clone().map(|error| {
            div()
                .flex()
                .items_start()
                .gap_2()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(theme.danger)
                .bg(theme.elevated)
                .text_sm()
                .text_color(theme.danger)
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(18.0))
                        .rounded_full()
                        .bg(theme.danger)
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.accent_text)
                        .child("!"),
                )
                .child(div().min_w_0().child(error))
                .into_any_element()
        })
    }

    fn phrase_grid(&self, theme: &Theme) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(self.phrase_words.chunks(4).enumerate().map(|(row, chunk)| {
                div()
                    .flex()
                    .gap_2()
                    .children(chunk.iter().enumerate().map(|(column, word)| {
                        let number = row * 4 + column + 1;
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .w(px(122.0))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.elevated)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.accent)
                                    .child(format!("{number:02}")),
                            )
                            .child(div().text_sm().child(word.clone()))
                    }))
            }))
            .into_any_element()
    }

    fn phase_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = active_theme(cx);
        match self.phase {
            OnboardingPhase::Welcome => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.heading(
                    "Welcome",
                    "Create a portable identity, then connect it to a nest.",
                    &theme,
                ))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text_muted)
                        .child(
                            "The identity is an Ed25519 key pair. Only you hold the private key; \
                             the 24-word recovery phrase is the only backup.",
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(self.io_button(
                            "Create a new identity",
                            OnboardingIntent::CreateIdentity,
                            "Generating your identity…",
                            cx,
                        ))
                        .child(Self::quiet_button(
                            "I have a recovery phrase",
                            |view, cx| view.show_recover(cx),
                            cx,
                        )),
                )
                .into_any_element(),

            OnboardingPhase::ShowPhrase => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.heading(
                    "Write down your recovery phrase",
                    "These 24 words are the only way to recover this identity.",
                    &theme,
                ))
                .child(self.phrase_grid(&theme))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.danger)
                        .child(
                            "Never share this phrase. Anyone who has it can use your identity. \
                             Store it offline.",
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Self::quiet_button(
                            "Back",
                            |view, cx| view.show_welcome(cx),
                            cx,
                        ))
                        .child(Self::local_button(
                            "I wrote it down",
                            |view, cx| view.show_confirm(cx),
                            cx,
                        )),
                )
                .into_any_element(),

            OnboardingPhase::ConfirmPhrase => {
                let mut fields = div().flex().flex_col().gap_2();
                for (slot, input) in self.confirm_inputs.iter().enumerate() {
                    let index = self.challenge_indexes[slot];
                    fields = fields.child(Self::field(
                        format!("Word {}", index + 1),
                        input,
                        &theme,
                    ));
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.heading(
                        "Confirm your phrase",
                        "Type the requested words to prove you wrote them down.",
                        &theme,
                    ))
                    .child(fields)
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Self::quiet_button(
                                "Back to phrase",
                                |view, cx| view.set_phase(OnboardingPhase::ShowPhrase, cx),
                                cx,
                            ))
                            .child(Self::local_window_button(
                                "Confirm",
                                |view, window, cx| view.confirm_recovery(window, cx),
                                cx,
                            )),
                    )
                    .into_any_element()
            }

            OnboardingPhase::Recover => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.heading(
                    "Recover an identity",
                    "Enter the 24-word BIP39 phrase you saved. It never leaves this device.",
                    &theme,
                ))
                .child(Self::field(
                    "Recovery phrase",
                    &self.recover_input,
                    &theme,
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Self::quiet_button(
                            "Back",
                            |view, cx| view.show_welcome(cx),
                            cx,
                        ))
                        .child(Self::local_window_button(
                            "Recover identity",
                            |view, window, cx| view.submit_recovery(window, cx),
                            cx,
                        )),
                )
                .into_any_element(),

            OnboardingPhase::UnlockVault => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.heading(
                    "Unlock your vault",
                    "The OS keychain was not used. Enter the local vault passphrase.",
                    &theme,
                ))
                .child(Self::field(
                    "Vault passphrase",
                    &self.passphrase_input,
                    &theme,
                ))
                .child(Self::local_window_button(
                    "Unlock",
                    |view, window, cx| view.submit_unlock(window, cx),
                    cx,
                ))
                .into_any_element(),

            OnboardingPhase::CreatePassphrase => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.heading(
                    "Choose a vault passphrase",
                    "Your identity will be encrypted with Argon2id and XChaCha20-Poly1305.",
                    &theme,
                ))
                .child(Self::field(
                    "Passphrase (at least 8 characters)",
                    &self.passphrase_input,
                    &theme,
                ))
                .child(Self::field(
                    "Repeat passphrase",
                    &self.passphrase_confirm_input,
                    &theme,
                ))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text_muted)
                        .child(
                            "Keep this passphrase somewhere safe. Your 24-word recovery phrase \
                             still recovers the identity if you forget it.",
                        ),
                )
                .child(Self::local_window_button(
                    "Create vault",
                    |view, window, cx| view.submit_create_passphrase(window, cx),
                    cx,
                ))
                .into_any_element(),

            OnboardingPhase::AddNest => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.heading(
                    "Join a nest",
                    "Connect directly by URL and invite, or search public flocks. Direct URLs work without any flock.",
                    &theme,
                ))
                .child(Self::field("Nest URL", &self.nest_input, &theme))
                .child(Self::field("Invite code (optional)", &self.invite_input, &theme))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("The client verifies /.well-known/huginn and negotiates versions directly with the nest."),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Self::local_window_button(
                            "Connect",
                            |view, window, cx| view.submit_nest(window, cx),
                            cx,
                        ))
                        .child(Self::quiet_button(
                            "Search public flocks",
                            |view, cx| view.show_discovery(cx),
                            cx,
                        )),
                )
                .into_any_element(),

            OnboardingPhase::Discover => {
                let mut card = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.heading(
                        "Discover nests",
                        "Search every configured flock. Listings are hints: the client verifies the nest directly before connecting.",
                        &theme,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().child(Self::field(
                                "Search by name or description",
                                &self.discovery_query,
                                &theme,
                            )))
                            .child(Self::local_window_button(
                                "Search",
                                |view, window, cx| view.submit_discovery_search(window, cx),
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().child(Self::field(
                                "Tags (comma separated)",
                                &self.tag_filter_input,
                                &theme,
                            )))
                            .child(div().flex_1().child(Self::field(
                                "Features (comma separated)",
                                &self.feature_filter_input,
                                &theme,
                            ))),
                    );

                let mut sort_row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child("Sort"),
                    );
                for sort in [DiscoverySort::Name, DiscoverySort::LastSeen, DiscoverySort::Created] {
                    let selected = self.discovery.sort() == sort;
                    let this = cx.weak_entity();
                    sort_row = sort_row.child(
                        div()
                            .id(SharedString::from(format!("huginn-sort-{}", sort.label())))
                            .cursor_pointer()
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .text_xs()
                            .text_color(if selected {
                                theme.accent
                            } else {
                                theme.text_muted
                            })
                            .bg(if selected {
                                theme.surface_hover
                            } else {
                                gpui::rgba(0x0000_0000)
                            })
                            .child(sort.label())
                            .on_click(move |_, _, cx| {
                                this.update(cx, |view, cx| view.set_discovery_sort(sort, cx))
                                    .ok();
                            }),
                    );
                }
                card = card.child(sort_row);

                card = card.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().child(Self::field(
                            "Add a flock URL",
                            &self.flock_input,
                            &theme,
                        )))
                        .child(Self::local_window_button(
                            "Add flock",
                            |view, window, cx| view.submit_add_flock(window, cx),
                            cx,
                        )),
                );

                let mut flocks = div()
                    .id("huginn-discovery-flocks")
                    .debug_selector(|| "huginn-discovery-flocks".to_owned())
                    .flex()
                    .flex_wrap()
                    .gap_2();
                if self.discovery.flocks().is_empty() {
                    flocks = flocks.child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child("No flocks configured. Direct nest URLs still work."),
                    );
                }
                for flock in self.discovery.flocks() {
                    let (health, tone) = match &flock.health {
                        FlockHealth::Unknown => ("Not searched", BadgeTone::Neutral),
                        FlockHealth::Ready => ("Ready", BadgeTone::Accent),
                        FlockHealth::Failed(_) => ("Failed", BadgeTone::Danger),
                    };
                    let url = flock.url.clone();
                    let this = cx.weak_entity();
                    flocks = flocks.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(theme.surface_hover)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text)
                                    .child(flock.label().to_owned()),
                            )
                            .child(Badge::new(health).tone(tone))
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "huginn-remove-flock-{}",
                                        flock.url
                                    )))
                                    .cursor_pointer()
                                    .px_1()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child("×")
                                    .on_click(move |_, window, cx| {
                                        let url = url.clone();
                                        this.update(cx, |view, cx| {
                                            view.remove_discovery_flock(&url, window, cx)
                                        })
                                        .ok();
                                    }),
                            ),
                    );
                }
                card = card.child(flocks);

                let mut results = div()
                    .id("huginn-discovery-results")
                    .debug_selector(|| "huginn-discovery-results".to_owned())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .max_h(px(240.0))
                    .overflow_hidden();
                if self.discovery.is_searching() {
                    results = results.child(
                        div()
                            .text_sm()
                            .text_color(theme.text_muted)
                            .child("Searching configured flocks…"),
                    );
                } else if self.discovery.results().is_empty() {
                    results = results.child(
                        div()
                            .text_sm()
                            .text_color(theme.text_muted)
                            .child("No public nests yet. Search or add another flock."),
                    );
                } else {
                    for (index, result) in self.discovery.results().iter().enumerate() {
                        let this = cx.weak_entity();
                        let mut row = div()
                            .id(SharedString::from(format!("huginn-discovery-result-{index}")))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .cursor_pointer()
                            .hover(move |style| style.bg(theme.surface_hover))
                            .on_click(move |_, window, cx| {
                                this.update(cx, |view, cx| {
                                    view.select_discovery_result(index, window, cx)
                                })
                                .ok();
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(result.name.clone()),
                                    )
                                    .child(Badge::new(match result.status {
                                        DiscoveryStatus::Listed => "Listed",
                                        DiscoveryStatus::Unreachable => "Unreachable",
                                    })
                                    .tone(match result.status {
                                        DiscoveryStatus::Listed => BadgeTone::Accent,
                                        DiscoveryStatus::Unreachable => BadgeTone::Danger,
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .truncate()
                                    .child(result.url.clone()),
                            );
                        if let Some(description) = &result.description {
                            row = row.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .truncate()
                                    .child(description.clone()),
                            );
                        }
                        let mut meta = div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child(format!("from {}", result.source_flock));
                        for tag in &result.tags {
                            meta = meta.child(format!("#{tag}"));
                        }
                        row = row.child(meta);
                        results = results.child(row);
                    }
                }
                card = card.child(results);

                card.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Self::quiet_button(
                            "Back to direct URL",
                            |view, cx| view.show_add_nest(cx),
                            cx,
                        )),
                )
                .into_any_element()
            }

            OnboardingPhase::Account => {
                let nest = self
                    .nest_name
                    .clone()
                    .unwrap_or_else(|| SharedString::from("this nest"));
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.heading(
                        "Create your account",
                        "This identity is new on this nest. Pick a username.",
                        &theme,
                    ))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.text_muted)
                            .child(format!("Nest: {nest}")),
                    )
                    .child(Self::field("Username", &self.username_input, &theme))
                    .child(Self::field(
                        "Display name",
                        &self.display_input,
                        &theme,
                    ))
                    .child(Self::field("Invite code", &self.invite_input, &theme))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Self::quiet_button(
                                "Use a different nest",
                                |view, cx| view.show_add_nest(cx),
                                cx,
                            ))
                            .child(Self::local_window_button(
                                "Create account",
                                |view, window, cx| view.submit_registration(window, cx),
                                cx,
                            )),
                    )
                    .into_any_element()
            }

            OnboardingPhase::Working => {
                let status = self
                    .status
                    .clone()
                    .unwrap_or_else(|| SharedString::from("Contacting the nest…"));
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.heading("Working", status, &theme))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.text_muted)
                            .child("This can take a moment. Keep the window open."),
                    )
                    .into_any_element()
            }

            OnboardingPhase::Done => {
                let user = self
                    .done_user
                    .clone()
                    .unwrap_or_else(|| SharedString::from("your identity"));
                let nest = self
                    .done_nest
                    .clone()
                    .unwrap_or_else(|| SharedString::from("the nest"));
                let versions = self
                    .versions
                    .clone()
                    .unwrap_or_else(|| SharedString::from(""));
                let this = cx.weak_entity();
                let continue_intent = OnboardingIntent::Continue {
                    profile: self.done_profile(),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.heading(
                        "You're in",
                        "Your identity is stored and the nest accepted it.",
                        &theme,
                    ))
                    .child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(theme.surface_hover)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(user),
                            )
                            .child(div().text_sm().text_color(theme.text_muted).child(nest))
                            .child(div().text_xs().text_color(theme.text_muted).child(versions)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.text_muted)
                            .child("Open the community shell to see your nest."),
                    )
                    .child(Button::new("Open shell").on_click(move |_, window, cx| {
                        this.update(cx, |view, cx| {
                            view.emit(continue_intent.clone(), window, cx)
                        })
                        .ok();
                    }))
                    .into_any_element()
            }
        }
    }
}

impl Render for OnboardingView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(cx);
        let body = self.phase_body(cx);
        let error = self.error_banner(&theme);

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(linear_gradient(
                160.0,
                linear_color_stop(theme.background, 0.0),
                linear_color_stop(theme.rail, 1.0),
            ))
            .text_color(theme.text)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w(px(600.0))
                    .p_8()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .shadow_lg()
                    .child(self.header(&theme))
                    .child(body)
                    .when_some(error, |card, error| card.child(error))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .pt_3()
                            .border_t_1()
                            .border_color(theme.border)
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child(format!("Huginn client · protocol {}", self.spec_version))
                            .child("AGPL-3.0-or-later"),
                    ),
            )
    }
}

/// Whether the supplied answers match the challenge positions.
///
/// Answers are trimmed and compared case-insensitively.
pub fn confirmation_matches(words: &[SharedString], answers: &[String]) -> bool {
    if words.len() <= CONFIRMATION_POSITIONS.iter().copied().max().unwrap_or(0) {
        return false;
    }
    if answers.len() != CONFIRMATION_POSITIONS.len() {
        return false;
    }
    CONFIRMATION_POSITIONS
        .iter()
        .zip(answers)
        .all(|(index, answer)| {
            let answer = answer.trim();
            !answer.is_empty() && words[*index].eq_ignore_ascii_case(answer)
        })
}

/// Validates a new local vault passphrase.
pub fn validate_passphrase_pair(passphrase: &str, confirmation: &str) -> Result<(), &'static str> {
    if passphrase.chars().count() < 8 {
        return Err("Use at least 8 characters.");
    }
    if passphrase != confirmation {
        return Err("The passphrases do not match.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> Vec<SharedString> {
        (0..24)
            .map(|index| SharedString::from(format!("word{index}")))
            .collect()
    }

    #[test]
    fn confirmation_accepts_the_requested_words_with_normalization() {
        let words = words();
        let answers = vec![
            " Word2 ".to_owned(),
            "WORD10".to_owned(),
            "word18".to_owned(),
        ];
        assert!(confirmation_matches(&words, &answers));
    }

    #[test]
    fn confirmation_rejects_wrong_or_missing_words() {
        let words = words();
        assert!(!confirmation_matches(
            &words,
            &["word2".to_owned(), "word10".to_owned(), "wrong".to_owned()]
        ));
        assert!(!confirmation_matches(&words, &["word2".to_owned()]));
        assert!(!confirmation_matches(&words, &[]));
        assert!(!confirmation_matches(
            &words[..18],
            &["word2".to_owned(), "word10".to_owned(), "word18".to_owned()]
        ));
    }

    #[test]
    fn passphrase_pair_requires_length_and_a_match() {
        assert!(validate_passphrase_pair("long enough", "long enough").is_ok());
        assert_eq!(
            validate_passphrase_pair("short", "short"),
            Err("Use at least 8 characters.")
        );
        assert_eq!(
            validate_passphrase_pair("long enough", "different"),
            Err("The passphrases do not match.")
        );
    }

    #[test]
    fn phases_are_distinct() {
        assert_ne!(OnboardingPhase::Welcome, OnboardingPhase::Done);
        assert_ne!(OnboardingPhase::Account, OnboardingPhase::AddNest);
        assert_ne!(OnboardingPhase::Discover, OnboardingPhase::AddNest);
    }

    fn discovery_result(index: usize) -> DiscoveryResult {
        DiscoveryResult {
            nest_id: format!("nst_01ARZ3NDEKTSV4RRFFQ69G5FA{index}"),
            url: format!("https://nest{index}.example.test"),
            name: format!("Nest {index}"),
            description: Some("A public nest.".to_owned()),
            icon_url: None,
            tags: vec!["gaming".to_owned()],
            features: vec!["voice".to_owned()],
            status: DiscoveryStatus::Listed,
            source_flock: "https://flock.example.test/".to_owned(),
        }
    }

    fn redraw(cx: &mut gpui::VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn discovery_search_emits_filters_and_carries_the_invite(cx: &mut gpui::TestAppContext) {
        let intents = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = intents.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| {
            let mut view = OnboardingView::new("1.0.0", OnboardingPhase::AddNest, cx);
            view.set_intent_handler(move |intent, _, _| {
                captured.lock().expect("intents").push(intent);
            });
            view
        });

        cx.update_window_entity(&view, |view, window, cx| {
            view.set_discovery_flocks(
                vec![
                    "https://flock.example.test/".to_owned(),
                    "https://flock2.example.test/".to_owned(),
                ],
                cx,
            );
            view.show_discovery(cx);
            view.discovery_query
                .update(cx, |input, cx| input.set_value("void", cx));
            view.tag_filter_input
                .update(cx, |input, cx| input.set_value("gaming, community", cx));
            view.feature_filter_input
                .update(cx, |input, cx| input.set_value("voice", cx));
            view.set_discovery_sort(DiscoverySort::LastSeen, cx);
            view.submit_discovery_search(window, cx);

            view.invite_input
                .update(cx, |input, cx| input.set_value("invite-code", cx));
            view.nest_input.update(cx, |input, cx| {
                input.set_value("https://nest.example.test", cx)
            });
            view.submit_nest(window, cx);
        });

        let intents = intents.lock().expect("intents");
        assert!(intents.iter().any(|intent| matches!(
            intent,
            OnboardingIntent::SearchFlocks { query, tags, features, sort }
                if query == "void"
                    && tags == &vec!["gaming".to_owned(), "community".to_owned()]
                    && features == &vec!["voice".to_owned()]
                    && *sort == DiscoverySort::LastSeen
        )));
        assert!(intents.iter().any(|intent| matches!(
            intent,
            OnboardingIntent::ConnectNest { url, invite_code }
                if url == "https://nest.example.test" && invite_code == "invite-code"
        )));
    }

    #[gpui::test]
    fn discovery_results_render_and_select_a_connect_intent(cx: &mut gpui::TestAppContext) {
        let intents = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = intents.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| {
            let mut view = OnboardingView::new("1.0.0", OnboardingPhase::AddNest, cx);
            view.set_intent_handler(move |intent, _, _| {
                captured.lock().expect("intents").push(intent);
            });
            view
        });

        cx.update_window_entity(&view, |view, _window, cx| {
            view.set_discovery_flocks(vec!["https://flock.example.test/".to_owned()], cx);
            view.set_discovery_results(vec![discovery_result(1), discovery_result(2)], cx);
            view.set_discovery_flock(
                "https://flock.example.test/",
                Some("Example Flock"),
                FlockHealth::Ready,
                cx,
            );
        });
        redraw(cx);
        assert!(cx.debug_bounds("huginn-discovery-flocks").is_some());
        assert!(cx.debug_bounds("huginn-discovery-results").is_some());

        cx.update_window_entity(&view, |view, window, cx| {
            view.select_discovery_result(0, window, cx);
        });
        let intents = intents.lock().expect("intents");
        assert!(intents.iter().any(|intent| matches!(
            intent,
            OnboardingIntent::ConnectNest { url, .. } if url == "https://nest1.example.test"
        )));
    }

    #[gpui::test]
    fn flock_controls_and_failures_keep_the_page_usable(cx: &mut gpui::TestAppContext) {
        let intents = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = intents.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| {
            let mut view = OnboardingView::new("1.0.0", OnboardingPhase::Discover, cx);
            view.set_intent_handler(move |intent, _, _| {
                captured.lock().expect("intents").push(intent);
            });
            view
        });

        cx.update_window_entity(&view, |view, window, cx| {
            view.flock_input.update(cx, |input, cx| {
                input.set_value("https://flock.example.test", cx)
            });
            view.submit_add_flock(window, cx);

            view.set_discovery_flocks(vec!["https://flock.example.test/".to_owned()], cx);
            view.set_discovery_flock(
                "https://flock.example.test/",
                Some("Example Flock"),
                FlockHealth::Failed("offline".to_owned()),
                cx,
            );
            view.fail_discovery("Every flock failed.", cx);
            view.remove_discovery_flock("https://flock.example.test/", window, cx);
        });

        assert_eq!(
            view.read_with(cx, |view, _| view.phase()),
            OnboardingPhase::Discover
        );
        let discovery = view.read_with(cx, |view, _| view.discovery().clone());
        assert!(discovery.flocks().is_empty());
        assert_eq!(discovery.error(), Some("Every flock failed."));

        let intents = intents.lock().expect("intents");
        assert!(intents
            .iter()
            .any(|intent| matches!(intent, OnboardingIntent::AddFlock { .. })));
        assert!(intents
            .iter()
            .any(|intent| matches!(intent, OnboardingIntent::RemoveFlock { .. })));
    }

    #[test]
    fn done_profile_carries_the_signed_in_summary() {
        let app = gpui::TestAppContext::single();
        let view = app.update(|cx| {
            cx.new(|cx| {
                let mut view = OnboardingView::new("1.0.0", OnboardingPhase::Welcome, cx);
                view.complete("Ada", "Nest One", "REST v1 · gateway 1", cx);
                view
            })
        });
        let profile = view.read_with(&app, |view, _| view.done_profile());
        assert_eq!(
            profile,
            SessionProfile::new("Ada", "Nest One", "REST v1 · gateway 1")
        );
    }
}
