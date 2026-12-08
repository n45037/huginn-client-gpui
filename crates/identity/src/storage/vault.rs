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

//! Identity and session records on top of a [`SecretStore`].

use std::{fmt, sync::Arc};

use serde::{Deserialize, Serialize};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use zeroize::{Zeroize, Zeroizing};

use super::{SecretStore, StoreError};
use crate::{
    error::PhraseError,
    identity::{Identity, Seed},
    phrase::RecoveryPhrase,
};

/// Store entry holding the portable identity.
pub const IDENTITY_ENTRY: &str = "identity";

/// Store entry holding the most recent nest session.
pub const SESSION_ENTRY: &str = "session.last";

const IDENTITY_RECORD_VERSION: u8 = 1;
const IDENTITY_FLAG_RECOVERY_CONFIRMED: u8 = 1;
const MAX_CREATED_AT_LEN: usize = 64;

/// A persisted identity record.
///
/// The seed is the only secret in this record. The recovery phrase is derived
/// on demand and never stored separately.
pub struct StoredIdentity {
    seed: Seed,
    created_at: String,
    recovery_confirmed: bool,
}

impl StoredIdentity {
    /// Wraps an identity for storage.
    pub fn from_identity(identity: &Identity, recovery_confirmed: bool) -> Self {
        Self {
            seed: identity.seed(),
            created_at: now_rfc3339(),
            recovery_confirmed,
        }
    }

    /// Rebuilds the in-memory identity.
    pub fn identity(&self) -> Identity {
        Identity::from_seed_ref(&self.seed)
    }

    /// The recovery phrase for this identity.
    pub fn recovery_phrase(&self) -> Result<RecoveryPhrase, PhraseError> {
        RecoveryPhrase::from_seed(&self.seed)
    }

    /// Creation timestamp in RFC 3339 form.
    pub fn created_at(&self) -> &str {
        &self.created_at
    }

    /// Whether the user confirmed that the phrase was written down.
    pub fn recovery_confirmed(&self) -> bool {
        self.recovery_confirmed
    }

    /// Marks the phrase as confirmed.
    pub fn mark_recovery_confirmed(&mut self) {
        self.recovery_confirmed = true;
    }

    fn encode(&self) -> Result<Zeroizing<Vec<u8>>, StoreError> {
        let created = self.created_at.as_bytes();
        let created_len = u16::try_from(created.len()).map_err(|_| StoreError::InvalidIdentity)?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(4 + created.len() + 32));
        bytes.push(IDENTITY_RECORD_VERSION);
        bytes.push(if self.recovery_confirmed {
            IDENTITY_FLAG_RECOVERY_CONFIRMED
        } else {
            0
        });
        bytes.extend_from_slice(&created_len.to_le_bytes());
        bytes.extend_from_slice(created);
        bytes.extend_from_slice(self.seed.as_bytes());
        Ok(bytes)
    }

    fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() < 4 + 32 {
            return Err(StoreError::InvalidIdentity);
        }
        if bytes[0] != IDENTITY_RECORD_VERSION {
            return Err(StoreError::InvalidIdentity);
        }
        let flags = bytes[1];
        if flags & !IDENTITY_FLAG_RECOVERY_CONFIRMED != 0 {
            return Err(StoreError::InvalidIdentity);
        }
        let created_len = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
        if created_len == 0 || created_len > MAX_CREATED_AT_LEN {
            return Err(StoreError::InvalidIdentity);
        }
        let created_end = 4 + created_len;
        if bytes.len() != created_end + 32 {
            return Err(StoreError::InvalidIdentity);
        }
        let created_at =
            std::str::from_utf8(&bytes[4..created_end]).map_err(|_| StoreError::InvalidIdentity)?;
        OffsetDateTime::parse(created_at, &Rfc3339).map_err(|_| StoreError::InvalidIdentity)?;

        let mut seed = [0_u8; 32];
        seed.copy_from_slice(&bytes[created_end..]);
        Ok(Self {
            seed: Seed::from_bytes(seed),
            created_at: created_at.to_owned(),
            recovery_confirmed: flags & IDENTITY_FLAG_RECOVERY_CONFIRMED != 0,
        })
    }
}

impl fmt::Debug for StoredIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StoredIdentity")
            .field("created_at", &self.created_at)
            .field("recovery_confirmed", &self.recovery_confirmed)
            .field("seed", &"[REDACTED]")
            .finish()
    }
}

/// Reads and writes the portable identity.
#[derive(Clone)]
pub struct IdentityVault {
    store: Arc<dyn SecretStore>,
}

impl IdentityVault {
    /// Wraps a secret store.
    pub fn new(store: Arc<dyn SecretStore>) -> Self {
        Self { store }
    }

    /// Loads and validates the stored identity.
    pub fn load(&self) -> Result<Option<StoredIdentity>, StoreError> {
        let Some(bytes) = self.store.load(IDENTITY_ENTRY)? else {
            return Ok(None);
        };
        StoredIdentity::decode(&bytes).map(Some)
    }

    /// Saves an identity, replacing any existing record.
    pub fn save(
        &self,
        identity: &Identity,
        recovery_confirmed: bool,
    ) -> Result<StoredIdentity, StoreError> {
        let record = StoredIdentity::from_identity(identity, recovery_confirmed);
        self.save_record(&record)?;
        Ok(record)
    }

    /// Saves a record, for example after marking the phrase confirmed.
    pub fn save_record(&self, record: &StoredIdentity) -> Result<(), StoreError> {
        self.store.save(IDENTITY_ENTRY, &record.encode()?)
    }

    /// Removes the identity.
    pub fn clear(&self) -> Result<(), StoreError> {
        self.store.delete(IDENTITY_ENTRY)
    }
}

/// A persisted nest session.
///
/// Tokens are secrets. The type has a redacted [`fmt::Debug`] implementation and
/// zeroizes both tokens on drop.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct StoredSession {
    /// Canonical nest URL the session belongs to.
    pub nest_url: String,
    /// Display name of the nest, for the restored-session UI.
    #[serde(default)]
    pub nest_name: String,
    /// Nest ID returned by the challenge endpoint.
    pub nest_id: String,
    /// Opaque per-nest user ID.
    pub user_id: String,
    /// Portable Ed25519 public key this session belongs to, base64url.
    #[serde(default)]
    pub public_key: String,
    /// Display name returned in the token response.
    pub display_name: String,
    /// Access token. Never log or display.
    pub access_token: String,
    /// Rotating refresh token. Never log or display.
    pub refresh_token: String,
    /// RFC 3339 access-token expiry.
    pub access_expires_at: String,
    /// RFC 3339 refresh-token expiry.
    pub refresh_expires_at: String,
    /// RFC 3339 time this record was written.
    pub saved_at: String,
}

impl StoredSession {
    /// Creates a session record with the current save time.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        nest_url: impl Into<String>,
        nest_name: impl Into<String>,
        nest_id: impl Into<String>,
        user_id: impl Into<String>,
        public_key: impl Into<String>,
        display_name: impl Into<String>,
        access_token: impl Into<String>,
        refresh_token: impl Into<String>,
        access_expires_at: impl Into<String>,
        refresh_expires_at: impl Into<String>,
    ) -> Self {
        Self {
            nest_url: nest_url.into(),
            nest_name: nest_name.into(),
            nest_id: nest_id.into(),
            user_id: user_id.into(),
            public_key: public_key.into(),
            display_name: display_name.into(),
            access_token: access_token.into(),
            refresh_token: refresh_token.into(),
            access_expires_at: access_expires_at.into(),
            refresh_expires_at: refresh_expires_at.into(),
            saved_at: now_rfc3339(),
        }
    }
}

impl fmt::Debug for StoredSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StoredSession")
            .field("nest_url", &self.nest_url)
            .field("nest_name", &self.nest_name)
            .field("nest_id", &self.nest_id)
            .field("user_id", &self.user_id)
            .field("public_key", &self.public_key)
            .field("display_name", &self.display_name)
            .field("access_token", &"[REDACTED]")
            .field("refresh_token", &"[REDACTED]")
            .field("access_expires_at", &self.access_expires_at)
            .field("refresh_expires_at", &self.refresh_expires_at)
            .field("saved_at", &self.saved_at)
            .finish()
    }
}

impl Drop for StoredSession {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}

/// Reads and writes the most recent nest session.
#[derive(Clone)]
pub struct SessionVault {
    store: Arc<dyn SecretStore>,
}

impl SessionVault {
    /// Wraps a secret store.
    pub fn new(store: Arc<dyn SecretStore>) -> Self {
        Self { store }
    }

    /// Loads the saved session, if any.
    pub fn load(&self) -> Result<Option<StoredSession>, StoreError> {
        let Some(bytes) = self.store.load(SESSION_ENTRY)? else {
            return Ok(None);
        };
        serde_json::from_slice(&bytes).map_err(|_| StoreError::InvalidEntry)
    }

    /// Saves a session, replacing any previous one.
    pub fn save(&self, session: &StoredSession) -> Result<(), StoreError> {
        let encoded =
            Zeroizing::new(serde_json::to_vec(session).map_err(|_| StoreError::InvalidEntry)?);
        self.store.save(SESSION_ENTRY, &encoded)
    }

    /// Removes the saved session.
    pub fn clear(&self) -> Result<(), StoreError> {
        self.store.delete(SESSION_ENTRY)
    }
}

fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{EncryptedFileStore, KdfParams, MemoryStore};

    fn memory() -> Arc<dyn SecretStore> {
        Arc::new(MemoryStore::new())
    }

    #[test]
    fn identity_round_trips_through_the_vault() {
        let store = memory();
        let vault = IdentityVault::new(store);
        let (identity, phrase) = Identity::generate().expect("generate");
        let record = vault.save(&identity, false).expect("save");
        assert!(!record.recovery_confirmed());

        let loaded = vault.load().expect("load").expect("record");
        assert_eq!(loaded.identity().public_key(), identity.public_key());
        assert!(!loaded.recovery_confirmed());
        assert_eq!(
            loaded.recovery_phrase().expect("phrase").as_str(),
            phrase.as_str()
        );
    }

    #[test]
    fn confirmation_can_be_marked_and_saved() {
        let store = memory();
        let vault = IdentityVault::new(store);
        let (identity, _) = Identity::generate().expect("generate");
        let mut record = vault.save(&identity, false).expect("save");
        record.mark_recovery_confirmed();
        vault.save_record(&record).expect("save record");

        let loaded = vault.load().expect("load").expect("record");
        assert!(loaded.recovery_confirmed());
    }

    #[test]
    fn clearing_removes_the_identity() {
        let store = memory();
        let vault = IdentityVault::new(store);
        let (identity, _) = Identity::generate().expect("generate");
        vault.save(&identity, true).expect("save");
        vault.clear().expect("clear");
        assert!(vault.load().expect("load").is_none());
    }

    #[test]
    fn corrupt_identity_records_are_rejected() {
        let store = memory();
        store
            .save(IDENTITY_ENTRY, b"not an identity")
            .expect("save raw");
        let vault = IdentityVault::new(store);
        assert!(matches!(vault.load(), Err(StoreError::InvalidIdentity)));
    }

    #[test]
    fn identity_records_do_not_store_the_phrase() {
        let store = memory();
        let vault = IdentityVault::new(store.clone());
        let (identity, phrase) = Identity::generate().expect("generate");
        vault.save(&identity, true).expect("save");
        let raw = store
            .load(IDENTITY_ENTRY)
            .expect("load raw")
            .expect("entry");
        let phrase_bytes = phrase.as_str().as_bytes();
        assert!(!raw.windows(phrase_bytes.len()).any(|w| w == phrase_bytes));
    }

    #[test]
    fn session_round_trips_and_redacts_tokens() {
        let store = memory();
        let vault = SessionVault::new(store);
        let session = StoredSession::new(
            "https://nest.example.test",
            "Test Nest",
            "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "Ada",
            "access-token-value",
            "refresh-token-value",
            "2026-12-08T12:15:00Z",
            "2027-01-07T12:00:00Z",
        );
        vault.save(&session).expect("save");
        let loaded = vault.load().expect("load").expect("session");
        assert_eq!(loaded, session);

        let debug = format!("{loaded:?}");
        assert!(debug.contains("REDACTED"));
        assert!(!debug.contains("access-token-value"));
        assert!(!debug.contains("refresh-token-value"));

        vault.clear().expect("clear");
        assert!(vault.load().expect("load").is_none());
    }

    #[test]
    fn corrupt_session_records_are_rejected() {
        let store = memory();
        store.save(SESSION_ENTRY, b"{not json").expect("save raw");
        let vault = SessionVault::new(store);
        assert!(matches!(vault.load(), Err(StoreError::InvalidEntry)));
    }

    #[test]
    fn encrypted_store_can_hold_both_vaults() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (store, _) = EncryptedFileStore::open_or_create_with_params(
            directory.path().join("vault.bin"),
            "correct horse battery staple",
            KdfParams::new(8 * 1024, 1, 1),
        )
        .expect("vault");
        let store: Arc<dyn SecretStore> = Arc::new(store);
        let identities = IdentityVault::new(store.clone());
        let sessions = SessionVault::new(store);

        let (identity, _) = Identity::generate().expect("generate");
        identities.save(&identity, true).expect("save identity");
        sessions
            .save(&StoredSession::new(
                "https://nest.example.test",
                "Test Nest",
                "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "Ada",
                "access",
                "refresh",
                "2026-12-08T12:15:00Z",
                "2027-01-07T12:00:00Z",
            ))
            .expect("save session");

        assert_eq!(
            identities
                .load()
                .expect("load identity")
                .expect("present")
                .identity()
                .public_key(),
            identity.public_key()
        );
        assert!(sessions.load().expect("load session").is_some());
    }
}
