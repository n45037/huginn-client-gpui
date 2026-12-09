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

//! Onboarding orchestration.
//!
//! GPUI intents enter here on the foreground thread. Every operation that can
//! touch disk, do crypto, or use the network is moved to the Tokio runtime; the
//! result is applied back through the view's weak handle. Intent handlers never
//! update the view synchronously.

use std::sync::Arc;

use gpui::{App, Context, Entity, Window};
use huginn_api::{ApiError, AuthSession, NegotiatedVersions, NestClient, RegistrationProfile};
use huginn_identity::{EncryptedFileStore, Identity, KeychainStore, RecoveryPhrase, StoredSession};
use huginn_ui::{ConnectionState, OnboardingIntent, OnboardingPhase, OnboardingView, ShellView};
use zeroize::Zeroizing;

use crate::{
    config::KeyStoreMode,
    services::{AppServices, ConnectedNest},
};

/// Startup instructions for the onboarding view.
pub struct Startup {
    /// Initial phase.
    pub phase: OnboardingPhase,
    /// Whether to load the keychain state in the background.
    pub load_keychain: bool,
    /// A startup error to show on the welcome screen.
    pub error: Option<String>,
}

/// Chooses the first phase and prepares the selected backend.
pub fn prepare(services: &AppServices, mode: KeyStoreMode) -> Startup {
    match mode {
        KeyStoreMode::Keychain => {
            match services.install_store(Arc::new(KeychainStore::default())) {
                Ok(()) => Startup {
                    phase: OnboardingPhase::Working,
                    load_keychain: true,
                    error: None,
                },
                Err(error) => Startup {
                    phase: OnboardingPhase::Welcome,
                    load_keychain: false,
                    error: Some(format!(
                    "Could not open the OS keychain: {error}. Set security.key_store = \"file\" \
                     in the config to use the encrypted fallback."
                )),
                },
            }
        }
        KeyStoreMode::File => Startup {
            phase: if services.vault_exists() {
                OnboardingPhase::UnlockVault
            } else {
                OnboardingPhase::CreatePassphrase
            },
            load_keychain: false,
            error: None,
        },
    }
}

/// Installs the intent handler and starts background loading.
pub fn start(
    services: Arc<AppServices>,
    startup: Startup,
    view: Entity<OnboardingView>,
    cx: &mut App,
) {
    let Startup {
        phase: _,
        load_keychain,
        error,
    } = startup;

    let handler_services = services.clone();
    view.update(cx, |view, _| {
        view.set_intent_handler(move |intent, window, cx| {
            handle_intent(intent, handler_services.clone(), window, cx);
        });
    });

    if let Some(error) = error {
        view.update(cx, |view, cx| {
            view.fail_at(OnboardingPhase::Welcome, error, cx);
        });
    }

    if load_keychain {
        spawn_startup_load(services, view, cx);
    }
}

fn spawn_startup_load(services: Arc<AppServices>, view: Entity<OnboardingView>, cx: &mut App) {
    let weak = view.downgrade();
    cx.spawn(async move |cx| {
        let worker = services.clone();
        let result = services
            .runtime()
            .spawn_blocking(move || load_startup_state(&worker))
            .await;
        let state = match result {
            Ok(state) => state,
            Err(error) => StartupState::Error(format!("Background task failed: {error}")),
        };
        weak.update(cx, |view, cx| apply_startup_state(view, state, cx))
            .ok();
    })
    .detach();
}

fn handle_intent(
    intent: OnboardingIntent,
    services: Arc<AppServices>,
    window: &mut Window,
    cx: &mut Context<OnboardingView>,
) {
    match intent {
        OnboardingIntent::CreateIdentity => {
            let services = services.clone();
            cx.spawn(async move |this, cx| {
                let worker = services.clone();
                let result = services
                    .runtime()
                    .spawn_blocking(move || create_identity(&worker))
                    .await;
                let _ = this.update(cx, |view, cx| match flatten(result) {
                    Ok(words) => view.set_phrase(words, cx),
                    Err(message) => view.fail_at(OnboardingPhase::Welcome, message, cx),
                });
            })
            .detach();
        }

        OnboardingIntent::RecoverIdentity { phrase } => {
            let services = services.clone();
            cx.spawn(async move |this, cx| {
                let worker = services.clone();
                let phrase = Zeroizing::new(phrase);
                let result = services
                    .runtime()
                    .spawn_blocking(move || recover_identity(&worker, &phrase))
                    .await;
                let _ = this.update(cx, |view, cx| match flatten(result) {
                    Ok(()) => view.show_add_nest(cx),
                    Err(message) => view.fail_at(OnboardingPhase::Recover, message, cx),
                });
            })
            .detach();
        }

        OnboardingIntent::RecoveryConfirmed => {
            let services = services.clone();
            cx.spawn(async move |this, cx| {
                let worker = services.clone();
                let result = services
                    .runtime()
                    .spawn_blocking(move || {
                        worker
                            .confirm_recovery()
                            .map(|_| ())
                            .map_err(|error| error.to_string())
                    })
                    .await;
                let _ = this.update(cx, |view, cx| match flatten(result) {
                    Ok(()) => view.show_add_nest(cx),
                    Err(message) => view.fail_at(OnboardingPhase::ConfirmPhrase, message, cx),
                });
            })
            .detach();
        }

        OnboardingIntent::CreatePassphrase { passphrase } => {
            let services = services.clone();
            cx.spawn(async move |this, cx| {
                let worker = services.clone();
                let passphrase = Zeroizing::new(passphrase);
                let result = services
                    .runtime()
                    .spawn_blocking(move || {
                        create_encrypted_store(&worker, &passphrase)
                            .map(|()| load_startup_state(&worker))
                    })
                    .await;
                let _ = this.update(cx, |view, cx| match flatten(result) {
                    Ok(state) => apply_startup_state(view, state, cx),
                    Err(message) => view.fail_at(OnboardingPhase::CreatePassphrase, message, cx),
                });
            })
            .detach();
        }

        OnboardingIntent::UnlockVault { passphrase } => {
            let services = services.clone();
            cx.spawn(async move |this, cx| {
                let worker = services.clone();
                let passphrase = Zeroizing::new(passphrase);
                let result = services
                    .runtime()
                    .spawn_blocking(move || {
                        open_encrypted_store(&worker, &passphrase)
                            .map(|()| load_startup_state(&worker))
                    })
                    .await;
                let _ = this.update(cx, |view, cx| match flatten(result) {
                    Ok(state) => apply_startup_state(view, state, cx),
                    Err(message) => view.fail_at(OnboardingPhase::UnlockVault, message, cx),
                });
            })
            .detach();
        }

        OnboardingIntent::ConnectNest { url } => {
            let services = services.clone();
            cx.spawn(async move |this, cx| {
                let worker = services.clone();
                let result = services
                    .runtime()
                    .spawn(async move { connect_nest(worker, url).await })
                    .await;
                let _ = this.update(cx, |view, cx| match flatten(result) {
                    Ok(outcome) => apply_connect_outcome(view, outcome, cx),
                    Err(message) => view.fail_at(OnboardingPhase::AddNest, message, cx),
                });
            })
            .detach();
        }

        OnboardingIntent::Register {
            username,
            display_name,
            invite_code,
        } => {
            let services = services.clone();
            cx.spawn(async move |this, cx| {
                let worker = services.clone();
                let result = services
                    .runtime()
                    .spawn(
                        async move { register(worker, username, display_name, invite_code).await },
                    )
                    .await;
                let _ = this.update(cx, |view, cx| match flatten(result) {
                    Ok(outcome) => apply_connect_outcome(view, outcome, cx),
                    Err(message) => view.fail_at(OnboardingPhase::Account, message, cx),
                });
            })
            .detach();
        }

        OnboardingIntent::Continue { profile } => {
            let shell = window.replace_root(cx, |_, cx| {
                ShellView::from_profile(profile, ConnectionState::Offline, cx)
            });
            let focus = shell.read(cx).focus_handle().clone();
            window.focus(&focus);
            crate::gateway::start(services, shell, cx);
        }
    }
}

fn create_identity(services: &AppServices) -> Result<Vec<String>, String> {
    let (identity, phrase) = Identity::generate().map_err(|error| error.to_string())?;
    clear_previous_session(services)?;
    services
        .save_identity(&identity, false)
        .map_err(|error| format!("Could not store the identity: {error}"))?;
    Ok(phrase.words().map(str::to_owned).collect())
}

fn recover_identity(services: &AppServices, phrase: &str) -> Result<(), String> {
    let phrase = RecoveryPhrase::parse(phrase).map_err(|error| error.to_string())?;
    let identity = Identity::from_phrase(&phrase).map_err(|error| error.to_string())?;
    clear_previous_session(services)?;
    services
        .save_identity(&identity, true)
        .map_err(|error| format!("Could not store the identity: {error}"))?;
    Ok(())
}

fn clear_previous_session(services: &AppServices) -> Result<(), String> {
    services
        .clear_session()
        .map_err(|error| format!("Could not clear the previous session: {error}"))
}

fn create_encrypted_store(services: &AppServices, passphrase: &str) -> Result<(), String> {
    let (store, _created) = EncryptedFileStore::open_or_create(services.vault_path(), passphrase)
        .map_err(|error| error.to_string())?;
    services
        .install_store(Arc::new(store))
        .map_err(|error| error.to_string())
}

fn open_encrypted_store(services: &AppServices, passphrase: &str) -> Result<(), String> {
    let store =
        EncryptedFileStore::open(services.vault_path(), passphrase).map_err(
            |error| match error {
                huginn_identity::StoreError::AuthenticationFailed => {
                    "Wrong passphrase, or the vault file was modified.".to_owned()
                }
                other => other.to_string(),
            },
        )?;
    services
        .install_store(Arc::new(store))
        .map_err(|error| error.to_string())
}

async fn connect_nest(services: Arc<AppServices>, url: String) -> Result<ConnectOutcome, String> {
    let client = NestClient::new(&url).map_err(|error| error.user_message())?;
    let discovery = client
        .discover()
        .await
        .map_err(|error| error.user_message())?;
    let nest_name = discovery.well_known.nest.name.clone();
    let versions = discovery.versions;

    let record = services
        .load_identity()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "No identity is stored. Restart onboarding.".to_owned())?;
    let identity = record.identity();

    match AuthSession::authenticate(&client, &identity, None).await {
        Ok(session) => {
            let authenticated = save_authenticated(&services, &identity, session).await?;
            Ok(ConnectOutcome::Authenticated {
                display: authenticated.display,
                nest: authenticated.nest,
                versions,
            })
        }
        Err(ApiError::RegistrationRequired { .. }) => {
            services
                .set_current_nest(ConnectedNest {
                    client: Arc::new(client),
                    name: nest_name.clone(),
                    versions,
                })
                .map_err(|error| error.to_string())?;
            Ok(ConnectOutcome::RegistrationRequired {
                nest: nest_name,
                versions,
            })
        }
        Err(error) => Err(error.user_message()),
    }
}

async fn register(
    services: Arc<AppServices>,
    username: String,
    display_name: String,
    invite_code: String,
) -> Result<ConnectOutcome, String> {
    let connected = services
        .current_nest()
        .ok_or_else(|| "Connect to a nest again.".to_owned())?;

    let mut profile = RegistrationProfile::new(username);
    if !display_name.trim().is_empty() {
        profile = profile.with_display_name(display_name);
    }
    if !invite_code.trim().is_empty() {
        profile = profile.with_invite_code(invite_code);
    }

    let record = services
        .load_identity()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "No identity is stored. Restart onboarding.".to_owned())?;
    let identity = record.identity();

    let session = AuthSession::authenticate(&connected.client, &identity, Some(&profile))
        .await
        .map_err(|error| error.user_message())?;
    let authenticated = save_authenticated(&services, &identity, session).await?;
    Ok(ConnectOutcome::Authenticated {
        display: authenticated.display,
        nest: authenticated.nest,
        versions: connected.versions,
    })
}

struct AuthenticatedNest {
    display: String,
    nest: String,
}

async fn save_authenticated(
    services: &Arc<AppServices>,
    identity: &Identity,
    session: AuthSession,
) -> Result<AuthenticatedNest, String> {
    let public_key = identity.public_key().to_base64url();
    let record = session_record(&session, &public_key);
    let display = session.tokens.user.display_name.clone();
    let nest = session.discovery.well_known.nest.name.clone();

    let worker = services.clone();
    let result = services
        .runtime()
        .spawn_blocking(move || worker.save_session(&record))
        .await;
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            return Err(format!("Could not save the session: {error}"));
        }
        Err(error) => {
            return Err(format!("Could not save the session: {error}"));
        }
    }

    Ok(AuthenticatedNest { display, nest })
}

fn session_record(session: &AuthSession, public_key: &str) -> StoredSession {
    let nest = &session.discovery.well_known.nest;
    StoredSession::new(
        nest.public_url.clone(),
        nest.name.clone(),
        nest.id.clone(),
        session.tokens.user.id.clone(),
        public_key,
        session.tokens.user.display_name.clone(),
        session.tokens.access_token.clone(),
        session.tokens.refresh_token.clone(),
        session.tokens.access_expires_at.as_str(),
        session.tokens.refresh_expires_at.as_str(),
    )
}

enum ConnectOutcome {
    Authenticated {
        display: String,
        nest: String,
        versions: NegotiatedVersions,
    },
    RegistrationRequired {
        nest: String,
        versions: NegotiatedVersions,
    },
}

fn apply_connect_outcome(
    view: &mut OnboardingView,
    outcome: ConnectOutcome,
    cx: &mut Context<OnboardingView>,
) {
    match outcome {
        ConnectOutcome::Authenticated {
            display,
            nest,
            versions,
        } => {
            let versions = versions_text(versions);
            view.set_nest_context(nest.clone(), versions.clone(), cx);
            view.complete(display, nest, versions, cx);
        }
        ConnectOutcome::RegistrationRequired { nest, versions } => {
            let versions = versions_text(versions);
            view.set_nest_context(nest.clone(), versions, cx);
            view.show_account(nest, cx);
        }
    }
}

fn versions_text(versions: NegotiatedVersions) -> String {
    format!("REST v{} · gateway {}", versions.api, versions.gateway)
}

enum StartupState {
    NewIdentity,
    Unconfirmed(Vec<String>),
    Ready { session: Option<Box<StoredSession>> },
    Error(String),
}

fn load_startup_state(services: &AppServices) -> StartupState {
    match services.load_identity() {
        Ok(Some(record)) => {
            if !record.recovery_confirmed() {
                match record.recovery_phrase() {
                    Ok(phrase) => {
                        StartupState::Unconfirmed(phrase.words().map(str::to_owned).collect())
                    }
                    Err(error) => {
                        StartupState::Error(format!("Could not read the recovery phrase: {error}"))
                    }
                }
            } else {
                let expected_key = record.identity().public_key().to_base64url();
                match services.load_session() {
                    Ok(Some(session))
                        if session.public_key == expected_key || session.public_key.is_empty() =>
                    {
                        StartupState::Ready {
                            session: Some(Box::new(session)),
                        }
                    }
                    Ok(Some(_stale)) => {
                        let _ = services.clear_session();
                        StartupState::Ready { session: None }
                    }
                    Ok(None) => StartupState::Ready { session: None },
                    Err(error) => {
                        StartupState::Error(format!("Could not read the saved session: {error}"))
                    }
                }
            }
        }
        Ok(None) => {
            if services.load_session().ok().flatten().is_some() {
                let _ = services.clear_session();
            }
            StartupState::NewIdentity
        }
        Err(error) => StartupState::Error(format!("Could not read the identity: {error}")),
    }
}

fn apply_startup_state(
    view: &mut OnboardingView,
    state: StartupState,
    cx: &mut Context<OnboardingView>,
) {
    match state {
        StartupState::NewIdentity => view.show_welcome(cx),
        StartupState::Unconfirmed(words) => view.set_phrase(words, cx),
        StartupState::Ready {
            session: Some(session),
        } => {
            let nest = if session.nest_name.is_empty() {
                session.nest_url.clone()
            } else {
                session.nest_name.clone()
            };
            view.complete(session.display_name.clone(), nest, "Session restored", cx);
        }
        StartupState::Ready { session: None } => view.show_add_nest(cx),
        StartupState::Error(message) => view.fail_at(OnboardingPhase::Welcome, message, cx),
    }
}

fn flatten<T>(result: Result<Result<T, String>, tokio::task::JoinError>) -> Result<T, String> {
    match result {
        Ok(inner) => inner,
        Err(error) => Err(format!("Background task failed: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huginn_identity::MemoryStore;

    #[test]
    fn startup_state_follows_identity_and_confirmation() {
        let directory = tempfile::tempdir().expect("temp dir");
        let services = AppServices::new(directory.path()).expect("services");
        services
            .install_store(Arc::new(MemoryStore::new()))
            .expect("install store");

        assert!(matches!(
            load_startup_state(&services),
            StartupState::NewIdentity
        ));

        let (identity, _phrase) = Identity::generate().expect("identity");
        services
            .save_identity(&identity, false)
            .expect("save identity");
        match load_startup_state(&services) {
            StartupState::Unconfirmed(words) => assert_eq!(words.len(), 24),
            _ => panic!("expected an unconfirmed identity"),
        }

        services.confirm_recovery().expect("confirm");
        assert!(matches!(
            load_startup_state(&services),
            StartupState::Ready { session: None }
        ));
    }

    #[test]
    fn stale_sessions_for_another_identity_are_cleared() {
        let directory = tempfile::tempdir().expect("temp dir");
        let services = AppServices::new(directory.path()).expect("services");
        services
            .install_store(Arc::new(MemoryStore::new()))
            .expect("install store");

        let (identity, _phrase) = Identity::generate().expect("identity");
        services
            .save_identity(&identity, true)
            .expect("save identity");

        let (other, _phrase) = Identity::generate().expect("other identity");
        services
            .save_session(&StoredSession::new(
                "https://nest.example.test",
                "Test Nest",
                "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                other.public_key().to_base64url(),
                "Ada",
                "a".repeat(32),
                "r".repeat(32),
                "2099-01-01T00:00:00Z",
                "2099-01-01T00:00:00Z",
            ))
            .expect("save session");

        assert!(matches!(
            load_startup_state(&services),
            StartupState::Ready { session: None }
        ));
        assert!(services.load_session().expect("load session").is_none());
    }

    #[test]
    fn versions_text_is_human_readable() {
        assert_eq!(
            versions_text(NegotiatedVersions { api: 1, gateway: 1 }),
            "REST v1 · gateway 1"
        );
    }

    #[test]
    fn flatten_surfaces_the_inner_error() {
        let result: Result<Result<(), String>, tokio::task::JoinError> = Ok(Err("nope".to_owned()));
        assert_eq!(flatten(result), Err("nope".to_owned()));
    }

    #[gpui::test]
    fn continue_replaces_the_onboarding_root_with_the_shell(cx: &mut gpui::TestAppContext) {
        use gpui::VisualContext as _;
        use huginn_ui::SessionProfile;

        let directory = tempfile::tempdir().expect("temp dir");
        let services = Arc::new(AppServices::new(directory.path()).expect("services"));
        let (view, cx) = cx.add_window_view(|_, cx| {
            OnboardingView::new(huginn_api::spec_version(), OnboardingPhase::Done, cx)
        });
        let intent = OnboardingIntent::Continue {
            profile: SessionProfile::new("Ada", "Nest One", "REST v1 · gateway 1"),
        };

        cx.update_window_entity(&view, |_, window, cx| {
            handle_intent(intent, services, window, cx)
        });

        let root_is_shell = cx.update(|window, _| window.root::<ShellView>().flatten().is_some());
        assert!(root_is_shell);
    }
}
