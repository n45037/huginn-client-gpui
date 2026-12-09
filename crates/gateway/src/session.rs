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

//! In-memory gateway session state used for resume and heartbeat acks.
//!
//! Cross-restart persistence belongs to the local cache chunk. This store keeps
//! the latest resume token and the highest acknowledged sequence for the life
//! of the process.

use std::sync::{Arc, Mutex};

use huginn_api::{GatewayToken, ReadyPayload, Timestamp, UserSummary};

use crate::error::GatewayError;

/// Safe, non-secret summary of the active gateway session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionSnapshot {
    /// Negotiated gateway version.
    pub gateway_version: String,
    /// Opaque session identifier for diagnostics. Not a credential.
    pub session_id: String,
    /// Whether the session resumed an earlier stream.
    pub resumed: bool,
    /// Expiry of the current resume token.
    pub resume_expires_at: Timestamp,
    /// Heartbeat interval fixed for this connection.
    pub heartbeat_interval_ms: u64,
    /// Heartbeat timeout fixed for this connection.
    pub heartbeat_timeout_ms: u64,
    /// Highest sequence at `READY`.
    pub last_seq: u64,
    /// Authenticated user.
    pub user: UserSummary,
}

#[derive(Clone, Debug)]
struct SessionState {
    snapshot: SessionSnapshot,
    resume_token: GatewayToken,
    last_acknowledged: u64,
}

/// Shared gateway session state.
#[derive(Clone, Debug, Default)]
pub struct GatewaySessionStore {
    inner: Arc<Mutex<Option<SessionState>>>,
}

impl GatewaySessionStore {
    /// Creates an empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies a validated `READY`, replacing the resume token.
    ///
    /// The last acknowledged sequence is preserved and clamped to the new
    /// session's `last_seq`.
    pub fn apply_ready(&self, ready: &ReadyPayload) -> Result<SessionSnapshot, GatewayError> {
        ready
            .validate()
            .map_err(|error| GatewayError::Decode(error.to_string()))?;

        let mut guard = self
            .inner
            .lock()
            .map_err(|_| GatewayError::Internal("session store lock is poisoned".to_owned()))?;
        let previous_ack = guard
            .as_ref()
            .map(|state| state.last_acknowledged)
            .unwrap_or(0)
            .min(ready.last_seq);

        let snapshot = SessionSnapshot {
            gateway_version: ready.gateway_version.clone(),
            session_id: ready.session_id.clone(),
            resumed: ready.resumed,
            resume_expires_at: ready.resume_expires_at.clone(),
            heartbeat_interval_ms: ready.heartbeat_interval_ms,
            heartbeat_timeout_ms: ready.heartbeat_timeout_ms,
            last_seq: ready.last_seq,
            user: ready.user.clone(),
        };
        *guard = Some(SessionState {
            snapshot: snapshot.clone(),
            resume_token: ready.resume_token.clone(),
            last_acknowledged: previous_ack,
        });
        Ok(snapshot)
    }

    /// The latest resume token, if a session is active.
    pub fn resume_token(&self) -> Option<GatewayToken> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|state| state.resume_token.clone()))
    }

    /// Records a processed sequence, never moving backwards.
    pub fn acknowledge(&self, seq: u64) -> Result<(), GatewayError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| GatewayError::Internal("session store lock is poisoned".to_owned()))?;
        let state = guard
            .as_mut()
            .ok_or_else(|| GatewayError::Protocol("acknowledged before READY".to_owned()))?;
        state.last_acknowledged = state.last_acknowledged.max(seq);
        Ok(())
    }

    /// The highest acknowledged sequence.
    pub fn last_acknowledged(&self) -> u64 {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|state| state.last_acknowledged))
            .unwrap_or(0)
    }

    /// The active session summary, if any.
    pub fn snapshot(&self) -> Option<SessionSnapshot> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|state| state.snapshot.clone()))
    }

    /// Clears the session and resume token.
    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            *guard = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(last_seq: u64, resumed: bool) -> ReadyPayload {
        ReadyPayload {
            gateway_version: "1".to_owned(),
            session_id: "session_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            resumed,
            resume_token: GatewayToken::new("resume-token-0123456789"),
            resume_expires_at: Timestamp::new("2026-12-09T12:05:00.000Z"),
            heartbeat_interval_ms: 45_000,
            heartbeat_timeout_ms: 30_000,
            last_seq,
            user: UserSummary {
                id: "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
                display_name: "Ada".to_owned(),
                avatar_url: None,
                created_at: Timestamp::new("2026-12-09T12:00:00.000Z"),
            },
        }
    }

    #[test]
    fn ready_stores_the_snapshot_and_resume_token() {
        let store = GatewaySessionStore::new();
        assert!(store.resume_token().is_none());
        let snapshot = store.apply_ready(&ready(42, false)).expect("ready");
        assert_eq!(snapshot.last_seq, 42);
        assert!(!snapshot.resumed);
        assert_eq!(store.snapshot(), Some(snapshot));
        assert!(store.resume_token().is_some());
        assert_eq!(store.last_acknowledged(), 0);
    }

    #[test]
    fn acknowledgements_are_monotonic() {
        let store = GatewaySessionStore::new();
        assert!(store.acknowledge(1).is_err());
        store.apply_ready(&ready(42, false)).expect("ready");
        store.acknowledge(3).expect("ack");
        store.acknowledge(1).expect("ack");
        assert_eq!(store.last_acknowledged(), 3);
        store.acknowledge(7).expect("ack");
        assert_eq!(store.last_acknowledged(), 7);
    }

    #[test]
    fn a_new_ready_preserves_a_valid_ack_and_replaces_the_token() {
        let store = GatewaySessionStore::new();
        store.apply_ready(&ready(42, false)).expect("ready");
        store.acknowledge(40).expect("ack");
        let snapshot = store.apply_ready(&ready(100, true)).expect("resume");
        assert!(snapshot.resumed);
        assert_eq!(store.last_acknowledged(), 40);
    }

    #[test]
    fn invalid_ready_is_rejected_without_changing_state() {
        let store = GatewaySessionStore::new();
        store.apply_ready(&ready(42, false)).expect("ready");
        let mut invalid = ready(99, true);
        invalid.session_id = "short".to_owned();
        assert!(store.apply_ready(&invalid).is_err());
        assert_eq!(store.snapshot().expect("snapshot").last_seq, 42);
    }

    #[test]
    fn clearing_removes_the_session_and_token() {
        let store = GatewaySessionStore::new();
        store.apply_ready(&ready(1, false)).expect("ready");
        store.clear();
        assert!(store.snapshot().is_none());
        assert!(store.resume_token().is_none());
        assert_eq!(store.last_acknowledged(), 0);
    }

    #[test]
    fn debug_output_redacts_the_resume_token() {
        let store = GatewaySessionStore::new();
        store.apply_ready(&ready(1, false)).expect("ready");
        assert!(!format!("{store:?}").contains("resume-token-0123456789"));
    }
}
