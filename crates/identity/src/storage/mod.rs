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

//! Secure storage for seeds, recovery state, and tokens.
//!
//! Two backends implement [`SecretStore`]:
//!
//! - [`KeychainStore`] wraps the operating-system keychain.
//! - [`EncryptedFileStore`] keeps one Argon2id + XChaCha20-Poly1305 vault file.
//!
//! Neither backend stores plaintext secrets. Errors never include secret bytes.

mod encrypted_file;
mod keychain;
mod vault;

use std::collections::BTreeMap;
use std::sync::Mutex;

use thiserror::Error;
use zeroize::Zeroizing;

pub use encrypted_file::{EncryptedFileStore, KdfParams};
pub use keychain::KeychainStore;
pub use vault::{
    IdentityVault, SessionVault, StoredIdentity, StoredSession, IDENTITY_ENTRY, SESSION_ENTRY,
};

/// Errors produced by a secret store or vault.
#[derive(Debug, Error)]
pub enum StoreError {
    /// No usable OS keychain backend is available.
    #[error("secret storage is unavailable")]
    Unavailable,

    /// A filesystem operation failed.
    #[error("secret storage I/O failed: {0}")]
    Io(#[from] std::io::Error),

    /// The vault file was not in the expected format.
    #[error("vault format is invalid")]
    InvalidFormat,

    /// The vault uses a version this client does not understand.
    #[error("vault version {version} is not supported")]
    UnsupportedVersion {
        /// Version byte from the file header.
        version: u8,
    },

    /// The passphrase was wrong or the file was modified.
    #[error("vault authentication failed (wrong passphrase or tampered file)")]
    AuthenticationFailed,

    /// The passphrase was too short to be useful.
    #[error("passphrase must be at least {minimum} characters")]
    WeakPassphrase {
        /// Minimum accepted length.
        minimum: usize,
    },

    /// An entry name or value was malformed.
    #[error("vault entry is invalid")]
    InvalidEntry,

    /// A stored identity record could not be decoded.
    #[error("stored identity is invalid")]
    InvalidIdentity,

    /// The OS keychain returned an error.
    #[error("keychain operation failed: {0}")]
    Keychain(String),

    /// A vault file or entry exceeded the size limits.
    #[error("secret storage value is too large")]
    TooLarge,
}

/// A named store for secret byte strings.
///
/// Implementations must be safe to call from background threads. Values are
/// returned in zeroizing buffers so callers can avoid leaving copies behind.
pub trait SecretStore: Send + Sync + 'static {
    /// Loads an entry, or `None` when it does not exist.
    fn load(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError>;

    /// Creates or replaces an entry.
    fn save(&self, name: &str, secret: &[u8]) -> Result<(), StoreError>;

    /// Deletes an entry. Deleting a missing entry succeeds.
    fn delete(&self, name: &str) -> Result<(), StoreError>;
}

/// An in-memory [`SecretStore`] for tests and non-persistent previews.
///
/// It is not a secure store: values live in ordinary process memory and vanish
/// when the value is dropped. Never use it for a real account.
#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<BTreeMap<String, Zeroizing<Vec<u8>>>>,
}

impl MemoryStore {
    /// Creates an empty memory store.
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for MemoryStore {
    fn load(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        let entries = self.entries.lock().expect("memory store lock");
        Ok(entries
            .get(name)
            .map(|value| Zeroizing::new(value.to_vec())))
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<(), StoreError> {
        let mut entries = self.entries.lock().expect("memory store lock");
        entries.insert(name.to_owned(), Zeroizing::new(secret.to_vec()));
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), StoreError> {
        let mut entries = self.entries.lock().expect("memory store lock");
        entries.remove(name);
        Ok(())
    }
}
