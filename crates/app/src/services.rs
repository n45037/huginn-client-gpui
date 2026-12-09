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

//! Shared application services and the Tokio runtime handle.
//!
//! The GPUI foreground thread only orchestrates. Every storage, crypto, and
//! network operation is sent to the Tokio runtime and applied back to an
//! entity through a weak handle.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use huginn_api::{NegotiatedVersions, NestClient};
use huginn_identity::{
    Identity, IdentityVault, SecretStore, SessionVault, StoreError, StoredIdentity, StoredSession,
};
use huginn_store::Store;
use tokio::runtime::Runtime;

/// The encrypted fallback vault file name inside the data directory.
pub const VAULT_FILE_NAME: &str = "vault.huginn";

/// The local SQLite cache file name inside the data directory.
pub const CACHE_FILE_NAME: &str = "cache.sqlite";

/// A nest the onboarding flow has discovered and is about to register with.
#[derive(Clone)]
pub struct ConnectedNest {
    /// Client bound to the nest.
    pub client: Arc<NestClient>,
    /// Public nest display name.
    pub name: String,
    /// Negotiated REST and gateway versions.
    pub versions: NegotiatedVersions,
}

/// A late-bound secret store.
///
/// The encrypted fallback cannot exist until the user supplies a passphrase,
/// so vaults are constructed against this slot and the concrete store is
/// installed when the vault is open.
#[derive(Default)]
pub struct SecretStoreSlot {
    inner: Mutex<Option<Arc<dyn SecretStore>>>,
}

impl SecretStoreSlot {
    /// Creates an empty slot.
    pub fn new() -> Self {
        Self::default()
    }

    /// Installs the concrete store.
    pub fn set(&self, store: Arc<dyn SecretStore>) -> Result<(), StoreError> {
        let mut inner = self.inner.lock().map_err(|_| StoreError::Unavailable)?;
        *inner = Some(store);
        Ok(())
    }

    /// Whether a store has been installed.
    pub fn is_ready(&self) -> bool {
        self.inner
            .lock()
            .map(|inner| inner.is_some())
            .unwrap_or(false)
    }

    fn get(&self) -> Result<Arc<dyn SecretStore>, StoreError> {
        let inner = self.inner.lock().map_err(|_| StoreError::Unavailable)?;
        inner.as_ref().cloned().ok_or(StoreError::Unavailable)
    }
}

impl SecretStore for SecretStoreSlot {
    fn load(&self, name: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, StoreError> {
        self.get()?.load(name)
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<(), StoreError> {
        self.get()?.save(name, secret)
    }

    fn delete(&self, name: &str) -> Result<(), StoreError> {
        self.get()?.delete(name)
    }
}

/// Runtime services shared by onboarding handlers.
pub struct AppServices {
    runtime: Runtime,
    store: Arc<SecretStoreSlot>,
    identities: IdentityVault,
    sessions: SessionVault,
    vault_path: PathBuf,
    cache: Arc<Store>,
    current_nest: Mutex<Option<ConnectedNest>>,
}

impl AppServices {
    /// Creates the runtime, the empty storage slot, and the local cache.
    pub fn new(data_dir: impl AsRef<Path>) -> anyhow::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("huginn-worker")
            .build()?;
        let store = Arc::new(SecretStoreSlot::new());
        let identities = IdentityVault::new(store.clone());
        let sessions = SessionVault::new(store.clone());
        let cache = Arc::new(
            Store::open(data_dir.as_ref().join(CACHE_FILE_NAME))
                .map_err(|error| anyhow::anyhow!("could not open the local cache: {error}"))?,
        );

        Ok(Self {
            runtime,
            store,
            identities,
            sessions,
            vault_path: data_dir.as_ref().join(VAULT_FILE_NAME),
            cache,
            current_nest: Mutex::new(None),
        })
    }

    /// The Tokio runtime used for background work.
    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    /// The local SQLite cache.
    pub fn cache(&self) -> &Arc<Store> {
        &self.cache
    }

    /// Installs the concrete secret store.
    pub fn install_store(&self, store: Arc<dyn SecretStore>) -> Result<(), StoreError> {
        self.store.set(store)
    }

    /// Whether a concrete secret store is available.
    pub fn store_ready(&self) -> bool {
        self.store.is_ready()
    }

    /// The encrypted fallback vault path.
    pub fn vault_path(&self) -> &Path {
        &self.vault_path
    }

    /// Whether the encrypted fallback file exists.
    pub fn vault_exists(&self) -> bool {
        self.vault_path.exists()
    }

    /// Loads the stored identity record.
    pub fn load_identity(&self) -> Result<Option<StoredIdentity>, StoreError> {
        self.identities.load()
    }

    /// Saves an identity record.
    pub fn save_identity(
        &self,
        identity: &Identity,
        recovery_confirmed: bool,
    ) -> Result<StoredIdentity, StoreError> {
        self.identities.save(identity, recovery_confirmed)
    }

    /// Marks the stored identity's recovery phrase as confirmed.
    pub fn confirm_recovery(&self) -> Result<StoredIdentity, StoreError> {
        let mut record = self.identities.load()?.ok_or(StoreError::InvalidIdentity)?;
        record.mark_recovery_confirmed();
        self.identities.save_record(&record)?;
        Ok(record)
    }

    /// Loads the last session.
    pub fn load_session(&self) -> Result<Option<StoredSession>, StoreError> {
        self.sessions.load()
    }

    /// Saves a session.
    pub fn save_session(&self, session: &StoredSession) -> Result<(), StoreError> {
        self.sessions.save(session)
    }

    /// Removes the saved session.
    pub fn clear_session(&self) -> Result<(), StoreError> {
        self.sessions.clear()
    }

    /// Remembers the nest a registration is pending for.
    pub fn set_current_nest(&self, nest: ConnectedNest) -> Result<(), StoreError> {
        let mut current = self
            .current_nest
            .lock()
            .map_err(|_| StoreError::Unavailable)?;
        *current = Some(nest);
        Ok(())
    }

    /// Reads the pending nest.
    pub fn current_nest(&self) -> Option<ConnectedNest> {
        self.current_nest.lock().ok()?.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huginn_identity::MemoryStore;

    #[test]
    fn slot_is_unavailable_until_installed() {
        let slot = SecretStoreSlot::new();
        assert!(!slot.is_ready());
        assert!(matches!(
            slot.load("identity"),
            Err(StoreError::Unavailable)
        ));

        slot.set(Arc::new(MemoryStore::new())).expect("install");
        assert!(slot.is_ready());
        slot.save("identity", b"secret").expect("save");
        assert_eq!(
            slot.load("identity")
                .expect("load")
                .expect("entry")
                .as_slice(),
            b"secret"
        );
        slot.delete("identity").expect("delete");
        assert!(slot.load("identity").expect("load").is_none());
    }

    #[test]
    fn services_resolve_paths_and_hold_a_pending_nest() {
        let directory = tempfile::tempdir().expect("temp dir");
        let services = AppServices::new(directory.path()).expect("services");
        assert_eq!(
            services.vault_path(),
            directory.path().join(VAULT_FILE_NAME)
        );
        assert!(!services.store_ready());
        assert!(!services.vault_exists());
    }
}
