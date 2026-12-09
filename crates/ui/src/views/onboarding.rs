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
    div, prelude::*, px, AnyElement, Context, Entity, FontWeight, IntoElement, Render,
    SharedString, Window,
};

use crate::{
    components::{
        avatar::{Avatar, AvatarSize},
        button::Button,
        text_input::TextInput,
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
    /// Nest URL entry.
    AddNest,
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
    username_input: Entity<TextInput>,
    display_input: Entity<TextInput>,
    invite_input: Entity<TextInput>,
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
            username_input: cx.new(|cx| {
                TextInput::new("username", cx)
                    .max_chars(32)
                    .lowercase_ascii()
            }),
            display_input: cx.new(|cx| TextInput::new("Display name (optional)", cx).max_chars(64)),
            invite_input: cx.new(|cx| TextInput::new("Invite code (optional)", cx).max_chars(128)),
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
        self.emit_io(
            OnboardingIntent::ConnectNest { url },
            "Looking up the nest…",
            window,
            cx,
        );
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
            .child(Avatar::new("Huginn").size(AvatarSize::Large))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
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
                    .text_color(theme.text_muted)
                    .child(label.into()),
            )
            .child(input.clone())
            .into_any_element()
    }

    fn error_banner(&self, theme: &Theme) -> Option<AnyElement> {
        self.error.clone().map(|error| {
            div()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(theme.danger)
                .text_sm()
                .text_color(theme.danger)
                .child(error)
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
                            .bg(theme.surface_hover)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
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
                        .child(Self::local_button(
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
                        .child(Self::local_button(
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
                            .child(Self::local_button(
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
                        .child(Self::local_button(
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
                    "Connect to a nest",
                    "Enter the URL of a self-hosted Huginn nest. Plain HTTP is allowed only on loopback.",
                    &theme,
                ))
                .child(Self::field("Nest URL", &self.nest_input, &theme))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("Discovery uses /.well-known/huginn and version negotiation."),
                )
                .child(Self::local_window_button(
                    "Connect",
                    |view, window, cx| view.submit_nest(window, cx),
                    cx,
                ))
                .into_any_element(),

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
                            .child(Self::local_button(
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
            .bg(theme.background)
            .text_color(theme.text)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w(px(580.0))
                    .p_8()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .child(self.header(&theme))
                    .child(body)
                    .when_some(error, |card, error| card.child(error))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child(format!("Huginn client · protocol {}", self.spec_version)),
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
