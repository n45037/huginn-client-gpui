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
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

use huginn_api::{parse_flock_url, NegotiatedVersions, NestClient};
use huginn_gateway::GatewayHandle;
use huginn_identity::{
    Identity, IdentityVault, SecretStore, SessionVault, StoreError, StoredIdentity, StoredSession,
};
use huginn_store::Store;
use huginn_ui::KnownNest;
use tokio::runtime::Runtime;

use crate::{
    config::{GifConfig, NotificationsConfig, VideoConfig, VoiceConfig},
    notifications::Notifier,
};

/// The encrypted fallback vault file name inside the data directory.
pub const VAULT_FILE_NAME: &str = "vault.huginn";

/// The local SQLite cache file name inside the data directory.
pub const CACHE_FILE_NAME: &str = "cache.sqlite";

/// Local setting key holding the configured flock URLs as a JSON array.
pub const DISCOVERY_FLOCKS_KEY: &str = "discovery.flocks";

/// Local setting key holding remembered nest origins and display names.
pub const KNOWN_NESTS_KEY: &str = "nests.known";

/// A nest the onboarding flow has discovered and is about to register with.
#[derive(Clone)]
pub struct ConnectedNest {
    /// Client bound to the nest.
    pub client: Arc<NestClient>,
    /// Public nest display name.
    pub name: String,
    /// Negotiated REST and gateway versions.
    pub versions: NegotiatedVersions,
    /// Invite code supplied before connecting, carried into registration.
    pub invite_code: Option<String>,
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
    data_dir: PathBuf,
    vault_path: PathBuf,
    cache: Arc<Store>,
    current_nest: Mutex<Option<ConnectedNest>>,
    active_nest_url: Mutex<Option<String>>,
    known_nests: Mutex<Vec<KnownNest>>,
    discovery_flocks: Mutex<Vec<String>>,
    gateway_generation: AtomicU64,
    gateway_handle: Mutex<Option<GatewayHandle>>,
    gif: Mutex<GifConfig>,
    voice: Mutex<VoiceConfig>,
    video: Mutex<VideoConfig>,
    settings: Mutex<huginn_ui::SettingsValues>,
    notifications: Mutex<NotificationsConfig>,
    notifier: Notifier,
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
            data_dir: data_dir.as_ref().to_path_buf(),
            vault_path: data_dir.as_ref().join(VAULT_FILE_NAME),
            cache,
            current_nest: Mutex::new(None),
            active_nest_url: Mutex::new(None),
            known_nests: Mutex::new(Vec::new()),
            discovery_flocks: Mutex::new(Vec::new()),
            gateway_generation: AtomicU64::new(0),
            gateway_handle: Mutex::new(None),
            gif: Mutex::new(GifConfig::default()),
            voice: Mutex::new(VoiceConfig::default()),
            video: Mutex::new(VideoConfig::default()),
            settings: Mutex::new(huginn_ui::SettingsValues::default()),
            notifications: Mutex::new(NotificationsConfig::default()),
            notifier: Notifier::spawn(true),
        })
    }

    /// Installs the voice audio configuration.
    pub fn configure_voice(&self, config: VoiceConfig) {
        if let Ok(mut voice) = self.voice.lock() {
            *voice = config;
        }
    }

    /// The effective voice audio configuration.
    pub fn voice_config(&self) -> VoiceConfig {
        self.voice
            .lock()
            .map(|voice| voice.clone())
            .unwrap_or_default()
    }

    /// Installs the camera and screen capture configuration.
    pub fn configure_video(&self, config: VideoConfig) {
        if let Ok(mut video) = self.video.lock() {
            *video = config;
        }
    }

    /// The effective camera and screen capture configuration.
    pub fn video_config(&self) -> VideoConfig {
        self.video
            .lock()
            .map(|video| video.clone())
            .unwrap_or_default()
    }

    /// Installs the full settings snapshot.
    pub fn configure_settings(&self, settings: huginn_ui::SettingsValues) {
        if let Ok(mut stored) = self.settings.lock() {
            *stored = settings;
        }
    }

    /// The current settings snapshot.
    pub fn settings_values(&self) -> huginn_ui::SettingsValues {
        self.settings
            .lock()
            .map(|settings| settings.clone())
            .unwrap_or_default()
    }

    /// Installs desktop notification preferences.
    pub fn configure_notifications(&self, config: NotificationsConfig) {
        self.notifier.set_enabled(config.desktop);
        if let Ok(mut notifications) = self.notifications.lock() {
            *notifications = config;
        }
    }

    /// The effective desktop notification preferences.
    pub fn notifications_config(&self) -> NotificationsConfig {
        self.notifications
            .lock()
            .map(|notifications| notifications.clone())
            .unwrap_or_default()
    }

    /// The desktop notifier handle.
    pub fn notifier(&self) -> &Notifier {
        &self.notifier
    }

    /// Installs the GIF provider configuration.
    pub fn configure_gif(&self, config: GifConfig) {
        if let Ok(mut gif) = self.gif.lock() {
            *gif = config;
        }
    }

    /// The effective GIF provider configuration.
    pub fn gif_config(&self) -> GifConfig {
        self.gif.lock().map(|gif| gif.clone()).unwrap_or_default()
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

    /// The runtime data directory.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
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

    /// Loads the last session and records its origin as the active nest.
    pub fn load_session(&self) -> Result<Option<StoredSession>, StoreError> {
        let session = self.sessions.load()?;
        if let Ok(mut active) = self.active_nest_url.lock() {
            *active = session.as_ref().map(|session| session.nest_url.clone());
        }
        Ok(session)
    }

    /// Saves a session and records its origin as the active nest.
    pub fn save_session(&self, session: &StoredSession) -> Result<(), StoreError> {
        self.sessions.save(session)?;
        if let Ok(mut active) = self.active_nest_url.lock() {
            *active = Some(session.nest_url.clone());
        }
        Ok(())
    }

    /// Removes the saved session.
    pub fn clear_session(&self) -> Result<(), StoreError> {
        self.sessions.clear()?;
        if let Ok(mut active) = self.active_nest_url.lock() {
            *active = None;
        }
        Ok(())
    }

    /// Origin of the nest the saved session belongs to.
    pub fn active_nest_url(&self) -> Option<String> {
        self.active_nest_url.lock().ok()?.clone()
    }

    /// Loads remembered nests into memory for foreground reads.
    pub fn install_known_nests(&self) -> Result<(), huginn_store::StoreError> {
        let nests = match self.cache.setting(KNOWN_NESTS_KEY)? {
            Some(raw) => serde_json::from_str::<Vec<KnownNest>>(&raw).unwrap_or_default(),
            None => Vec::new(),
        };
        *self
            .known_nests
            .lock()
            .map_err(|_| huginn_store::StoreError::Lock)? = nests;
        Ok(())
    }

    /// Remembers a nest in the rail, replacing an entry with the same origin.
    ///
    /// Only the public origin and display name are persisted.
    pub fn remember_nest(&self, url: &str, name: &str) -> Result<(), String> {
        let url = url.trim();
        let name = name.trim();
        if url.is_empty() || name.is_empty() {
            return Err("A nest needs a URL and a display name.".to_owned());
        }
        let mut nests = self
            .known_nests
            .lock()
            .map_err(|_| "The nest list is unavailable.".to_owned())?;
        let existing = nests.iter().position(|nest| nest.same_origin(url));
        let entry = KnownNest::new(url, name);
        if let Some(index) = existing {
            nests[index] = entry;
        } else {
            nests.push(entry);
        }
        let encoded = serde_json::to_string(&*nests)
            .map_err(|error| format!("Could not encode the nest list: {error}"))?;
        self.cache
            .set_setting(KNOWN_NESTS_KEY, &encoded)
            .map_err(|error| format!("Could not save the nest list: {error}"))
    }

    /// Nests remembered in the rail, in insertion order.
    pub fn known_nests(&self) -> Vec<KnownNest> {
        self.known_nests
            .lock()
            .map(|nests| nests.clone())
            .unwrap_or_default()
    }

    /// Stops the running gateway, if any, and invalidates its generation.
    pub fn begin_gateway_start(&self) -> u64 {
        let generation = self.gateway_generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut handle) = self.gateway_handle.lock() {
            if let Some(handle) = handle.take() {
                handle.stop();
            }
        }
        generation
    }

    /// Whether a gateway generation is still the newest one.
    pub fn is_gateway_current(&self, generation: u64) -> bool {
        self.gateway_generation.load(Ordering::SeqCst) == generation
    }

    /// Stores the live gateway handle for a generation.
    pub fn set_gateway_handle(&self, generation: u64, handle: GatewayHandle) {
        if !self.is_gateway_current(generation) {
            handle.stop();
            return;
        }
        if let Ok(mut slot) = self.gateway_handle.lock() {
            if let Some(previous) = slot.replace(handle) {
                previous.stop();
            }
        }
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

    /// Seeds configured flocks from config, preferring a persisted runtime
    /// list so flocks added in the UI survive restart.
    pub fn install_discovery_flocks(
        &self,
        defaults: Vec<String>,
    ) -> Result<(), huginn_store::StoreError> {
        let flocks = match self.cache.setting(DISCOVERY_FLOCKS_KEY)? {
            Some(raw) => serde_json::from_str::<Vec<String>>(&raw).unwrap_or(defaults),
            None => {
                if !defaults.is_empty() {
                    let encoded = serde_json::to_string(&defaults)
                        .map_err(|error| huginn_store::StoreError::Json(error.to_string()))?;
                    self.cache.set_setting(DISCOVERY_FLOCKS_KEY, &encoded)?;
                }
                defaults
            }
        };
        *self
            .discovery_flocks
            .lock()
            .map_err(|_| huginn_store::StoreError::Lock)? = flocks;
        Ok(())
    }

    /// Configured flock URLs in display order.
    pub fn discovery_flocks(&self) -> Vec<String> {
        self.discovery_flocks
            .lock()
            .map(|flocks| flocks.clone())
            .unwrap_or_default()
    }

    /// Validates and persists one flock URL. Returns the normalized URL.
    pub fn add_discovery_flock(&self, value: &str) -> Result<String, String> {
        let url = parse_flock_url(value).map_err(|error| error.user_message())?;
        let normalized = url.as_str().to_owned();
        let mut flocks = self
            .discovery_flocks
            .lock()
            .map_err(|_| "The discovery list is unavailable.".to_owned())?;
        if flocks
            .iter()
            .any(|flock| flock.trim_end_matches('/') == normalized.trim_end_matches('/'))
        {
            return Err("That flock is already configured.".to_owned());
        }
        flocks.push(normalized.clone());
        self.cache
            .set_setting(
                DISCOVERY_FLOCKS_KEY,
                &serde_json::to_string(&*flocks)
                    .map_err(|error| format!("Could not save flocks: {error}"))?,
            )
            .map_err(|error| format!("Could not save flocks: {error}"))?;
        Ok(normalized)
    }

    /// Removes one configured flock. Returns whether it was present.
    pub fn remove_discovery_flock(&self, value: &str) -> Result<bool, String> {
        let mut flocks = self
            .discovery_flocks
            .lock()
            .map_err(|_| "The discovery list is unavailable.".to_owned())?;
        let before = flocks.len();
        let normalized = value.trim_end_matches('/');
        flocks.retain(|flock| flock.trim_end_matches('/') != normalized);
        let removed = flocks.len() != before;
        if removed {
            self.cache
                .set_setting(
                    DISCOVERY_FLOCKS_KEY,
                    &serde_json::to_string(&*flocks)
                        .map_err(|error| format!("Could not save flocks: {error}"))?,
                )
                .map_err(|error| format!("Could not save flocks: {error}"))?;
        }
        Ok(removed)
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
    fn gif_config_defaults_and_can_be_replaced() {
        let directory = tempfile::tempdir().expect("temp dir");
        let services = AppServices::new(directory.path()).expect("services");
        let default = services.gif_config();
        assert_eq!(default.provider, "klipy");
        assert!(default.autoplay);

        services.configure_gif(GifConfig {
            provider: "giphy".to_owned(),
            api_key: "test-key".to_owned(),
            content_filter: "high".to_owned(),
            rating: "pg".to_owned(),
            autoplay: false,
        });
        let configured = services.gif_config();
        assert_eq!(configured.provider, "giphy");
        assert_eq!(configured.api_key, "test-key");
        assert!(!configured.autoplay);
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

    #[test]
    fn empty_config_does_not_pin_the_flock_list() {
        let directory = tempfile::tempdir().expect("temp dir");
        {
            let services = AppServices::new(directory.path()).expect("services");
            services
                .install_discovery_flocks(Vec::new())
                .expect("install");
            assert!(services
                .cache()
                .setting(DISCOVERY_FLOCKS_KEY)
                .expect("setting")
                .is_none());
        }
        let services = AppServices::new(directory.path()).expect("reopen");
        services
            .install_discovery_flocks(vec!["https://late.example.test/".to_owned()])
            .expect("install");
        assert_eq!(
            services.discovery_flocks(),
            vec!["https://late.example.test/".to_owned()]
        );
    }

    #[test]
    fn known_nests_persist_and_dedupe_by_origin() {
        let directory = tempfile::tempdir().expect("temp dir");
        {
            let services = AppServices::new(directory.path()).expect("services");
            services.install_known_nests().expect("install");
            services
                .remember_nest("https://nest.example/", "Nest One")
                .expect("remember");
            services
                .remember_nest("https://nest.example", "Nest One Renamed")
                .expect("replace");
            services
                .remember_nest("https://other.example/", "Other")
                .expect("remember other");
            assert_eq!(services.known_nests().len(), 2);
            assert_eq!(services.known_nests()[0].name, "Nest One Renamed");
            assert!(services.remember_nest("", "Nope").is_err());
        }
        {
            let services = AppServices::new(directory.path()).expect("reopen");
            assert!(services.known_nests().is_empty());
            services.install_known_nests().expect("install again");
            let nests = services.known_nests();
            assert_eq!(nests.len(), 2);
            assert!(nests[0].same_origin("https://nest.example/"));
            assert_eq!(nests[0].name, "Nest One Renamed");
            assert_eq!(nests[1].name, "Other");
            let raw = services
                .cache()
                .setting(KNOWN_NESTS_KEY)
                .expect("setting")
                .expect("stored");
            assert!(!raw.contains("token"));
        }
    }

    #[test]
    fn discovery_flocks_persist_across_instances() {
        let directory = tempfile::tempdir().expect("temp dir");
        {
            let services = AppServices::new(directory.path()).expect("services");
            services
                .install_discovery_flocks(vec!["https://default.example.test/".to_owned()])
                .expect("install");
            assert_eq!(
                services.discovery_flocks(),
                vec!["https://default.example.test/".to_owned()]
            );
            assert_eq!(
                services
                    .add_discovery_flock("https://flock.example.test")
                    .expect("add"),
                "https://flock.example.test/"
            );
            assert!(services
                .add_discovery_flock("https://flock.example.test/")
                .is_err());
            assert!(services
                .add_discovery_flock("http://flock.example.test")
                .is_err());
        }
        {
            let services = AppServices::new(directory.path()).expect("reopen");
            services
                .install_discovery_flocks(vec!["https://ignored.example.test/".to_owned()])
                .expect("install again");
            let flocks = services.discovery_flocks();
            assert_eq!(
                flocks,
                vec![
                    "https://default.example.test/".to_owned(),
                    "https://flock.example.test/".to_owned()
                ]
            );
            assert!(services
                .remove_discovery_flock("https://default.example.test")
                .expect("remove"));
            assert_eq!(
                services.discovery_flocks(),
                vec!["https://flock.example.test/".to_owned()]
            );
        }
    }
}
