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

//! App-level gateway bootstrap and shell updates.
//!
//! The GPUI task only orchestrates. Session loading, token refresh, discovery,
//! and the WebSocket live on the Tokio runtime; results are applied back to the
//! shell through a weak entity.

use std::sync::Arc;

use gpui::{App, Entity};
use huginn_api::{NestClient, Timestamp};
use huginn_gateway::{GatewayConfig, GatewayEvent, GatewayHandle, GatewayStatus};
use huginn_identity::StoredSession;
use huginn_ui::{ConnectionState, ShellStatus, ShellView};
use time::{Duration, OffsetDateTime};
use tracing::{debug, info, warn};

use crate::services::AppServices;

struct GatewayBootstrap {
    config: GatewayConfig,
}

/// Starts the gateway after the shell opens.
pub fn start(services: Arc<AppServices>, shell: Entity<ShellView>, cx: &mut App) {
    shell.update(cx, |view, cx| {
        view.set_connection(ConnectionState::Connecting, cx);
    });

    let weak = shell.downgrade();
    cx.spawn(async move |cx| {
        let worker = services.clone();
        let bootstrap = services
            .runtime()
            .spawn(async move { bootstrap_gateway(worker).await })
            .await;

        let bootstrap = match flatten(bootstrap) {
            Ok(bootstrap) => bootstrap,
            Err(message) => {
                let _ = weak.update(cx, |view, cx| {
                    view.set_connection(ConnectionState::Offline, cx);
                    view.set_status(ShellStatus::error(message), cx);
                });
                return;
            }
        };

        let (handle, mut events) =
            match huginn_gateway::start(bootstrap.config, services.runtime().handle()) {
                Ok(pair) => pair,
                Err(error) => {
                    let _ = weak.update(cx, |view, cx| {
                        view.set_connection(ConnectionState::Offline, cx);
                        view.set_status(ShellStatus::error(error.user_message()), cx);
                    });
                    return;
                }
            };

        while let Some(event) = events.recv().await {
            let alive = weak
                .update(cx, |view, cx| apply_event(view, &event, &handle, cx))
                .is_ok();
            if !alive {
                handle.stop();
                break;
            }
        }
    })
    .detach();
}

fn apply_event(
    view: &mut ShellView,
    event: &GatewayEvent,
    handle: &GatewayHandle,
    cx: &mut gpui::Context<ShellView>,
) {
    match event {
        GatewayEvent::Status(status) => {
            view.set_connection(connection_state(*status), cx);
        }
        GatewayEvent::Ready(snapshot) => {
            info!(
                session_id = %snapshot.session_id,
                resumed = snapshot.resumed,
                gateway_version = %snapshot.gateway_version,
                "gateway ready"
            );
            view.set_connection(ConnectionState::Online, cx);
            view.set_status(ShellStatus::Ready, cx);
        }
        GatewayEvent::Heartbeat { .. } => {}
        GatewayEvent::Dispatch(dispatch) => {
            debug!(
                seq = dispatch.seq,
                event = %dispatch.event,
                "gateway dispatch ignored until the cache chunk"
            );
            handle.acknowledge(dispatch.seq);
        }
        GatewayEvent::SequenceGap { expected, received } => {
            warn!(expected, received, "gateway dispatch sequence gap");
        }
        GatewayEvent::ReconnectScheduled { attempt, delay } => {
            debug!(attempt, ?delay, "gateway reconnect scheduled");
            view.set_connection(ConnectionState::Reconnecting, cx);
        }
        GatewayEvent::Closed { retryable, .. } => {
            if *retryable {
                view.set_connection(ConnectionState::Reconnecting, cx);
            } else {
                view.set_connection(ConnectionState::Offline, cx);
            }
        }
        GatewayEvent::Fatal(error) => {
            if view.state().connection() != ConnectionState::Incompatible {
                view.set_connection(ConnectionState::Offline, cx);
            }
            view.set_status(ShellStatus::error(fatal_message(error)), cx);
        }
    }
}

async fn bootstrap_gateway(services: Arc<AppServices>) -> Result<GatewayBootstrap, String> {
    let worker = services.clone();
    let session = tokio::task::spawn_blocking(move || worker.load_session())
        .await
        .map_err(|error| format!("Session load failed: {error}"))?
        .map_err(|error| format!("Could not read the saved session: {error}"))?
        .ok_or_else(|| "No saved session. Sign in again.".to_owned())?;

    let client = NestClient::new(&session.nest_url).map_err(|error| error.user_message())?;
    let discovery = client
        .discover()
        .await
        .map_err(|error| error.user_message())?;

    let session = if access_needs_refresh(&session.access_expires_at, OffsetDateTime::now_utc()) {
        let tokens = client
            .refresh(&session.refresh_token)
            .await
            .map_err(|error| error.user_message())?;
        let refreshed = StoredSession::new(
            session.nest_url.as_str(),
            session.nest_name.as_str(),
            session.nest_id.as_str(),
            session.user_id.as_str(),
            session.public_key.as_str(),
            tokens.user.display_name.clone(),
            tokens.access_token.clone(),
            tokens.refresh_token.clone(),
            tokens.access_expires_at.as_str(),
            tokens.refresh_expires_at.as_str(),
        );
        let worker = services.clone();
        let to_save = refreshed.clone();
        tokio::task::spawn_blocking(move || worker.save_session(&to_save))
            .await
            .map_err(|error| format!("Session save failed: {error}"))?
            .map_err(|error| format!("Could not save the refreshed session: {error}"))?;
        refreshed
    } else {
        session
    };

    let config = GatewayConfig::new(
        discovery.gateway_url,
        session.access_token.as_str(),
        discovery.versions.gateway.to_string(),
    )
    .map_err(|error| error.user_message().to_owned())?;

    Ok(GatewayBootstrap { config })
}

fn access_needs_refresh(expires_at: &str, now: OffsetDateTime) -> bool {
    Timestamp::new(expires_at)
        .parse()
        .map_or(true, |expiry| expiry <= now + Duration::seconds(60))
}

fn connection_state(status: GatewayStatus) -> ConnectionState {
    match status {
        GatewayStatus::Connecting => ConnectionState::Connecting,
        GatewayStatus::Online => ConnectionState::Online,
        GatewayStatus::Reconnecting => ConnectionState::Reconnecting,
        GatewayStatus::Offline => ConnectionState::Offline,
        GatewayStatus::Incompatible => ConnectionState::Incompatible,
    }
}

fn fatal_message(error: &huginn_gateway::GatewayError) -> String {
    match error.close_code() {
        Some(4002 | 4010) => "Your session expired. Sign in again.".to_owned(),
        _ => error.user_message().to_owned(),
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
    use huginn_gateway::GatewayError;
    use time::format_description::well_known::Rfc3339;

    fn now() -> OffsetDateTime {
        OffsetDateTime::parse("2026-12-09T12:00:00.000Z", &Rfc3339).expect("time")
    }

    #[test]
    fn access_token_refresh_window_is_one_minute() {
        assert!(access_needs_refresh("2026-12-09T11:59:00.000Z", now()));
        assert!(access_needs_refresh("2026-12-09T12:00:30.000Z", now()));
        assert!(access_needs_refresh("not-a-time", now()));
        assert!(!access_needs_refresh("2026-12-09T12:02:00.000Z", now()));
    }

    #[test]
    fn gateway_statuses_map_to_shell_connection_states() {
        assert_eq!(
            connection_state(GatewayStatus::Connecting),
            ConnectionState::Connecting
        );
        assert_eq!(
            connection_state(GatewayStatus::Online),
            ConnectionState::Online
        );
        assert_eq!(
            connection_state(GatewayStatus::Reconnecting),
            ConnectionState::Reconnecting
        );
        assert_eq!(
            connection_state(GatewayStatus::Offline),
            ConnectionState::Offline
        );
        assert_eq!(
            connection_state(GatewayStatus::Incompatible),
            ConnectionState::Incompatible
        );
    }

    #[test]
    fn expired_sessions_have_a_specific_message() {
        let expired = GatewayError::Closed {
            code: Some(4002),
            reason: String::new(),
        };
        assert_eq!(
            fatal_message(&expired),
            "Your session expired. Sign in again."
        );

        let revoked = GatewayError::Closed {
            code: Some(4010),
            reason: String::new(),
        };
        assert_eq!(
            fatal_message(&revoked),
            "Your session expired. Sign in again."
        );

        let transport = GatewayError::Transport("offline".to_owned());
        assert_eq!(fatal_message(&transport), transport.user_message());
    }

    #[test]
    fn flatten_surfaces_the_inner_error() {
        let result: Result<Result<(), String>, tokio::task::JoinError> = Ok(Err("nope".to_owned()));
        assert_eq!(flatten(result), Err("nope".to_owned()));
    }
}
