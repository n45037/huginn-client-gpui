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

//! OS keychain backend.
//!
//! Values are stored as unpadded base64url strings because keychain APIs
//! expose UTF-8 passwords. The keychain is the preferred backend; the
//! encrypted file is the fallback when it is unavailable or fails.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use keyring::{Entry, Error as KeyringError};
use zeroize::Zeroizing;

use super::{SecretStore, StoreError};

/// Default service name used for all client entries.
pub const KEYCHAIN_SERVICE: &str = "huginn-client";

/// A [`SecretStore`] backed by the operating-system keychain.
#[derive(Clone, Debug)]
pub struct KeychainStore {
    service: String,
}

impl Default for KeychainStore {
    fn default() -> Self {
        Self::new(KEYCHAIN_SERVICE)
    }
}

impl KeychainStore {
    /// Creates a store under a keychain service name.
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    /// The service name used for entries.
    pub fn service(&self) -> &str {
        &self.service
    }

    fn entry(&self, name: &str) -> Result<Entry, StoreError> {
        Entry::new(&self.service, name).map_err(|error| StoreError::Keychain(error.to_string()))
    }

    fn map_error(error: KeyringError) -> StoreError {
        match error {
            KeyringError::NoEntry => StoreError::Unavailable,
            other => StoreError::Keychain(other.to_string()),
        }
    }
}

impl SecretStore for KeychainStore {
    fn load(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        let entry = self.entry(name)?;
        match entry.get_password() {
            Ok(encoded) => {
                let decoded = URL_SAFE_NO_PAD
                    .decode(encoded)
                    .map_err(|_| StoreError::InvalidEntry)?;
                Ok(Some(Zeroizing::new(decoded)))
            }
            Err(KeyringError::NoEntry) => Ok(None),
            Err(error) => Err(Self::map_error(error)),
        }
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<(), StoreError> {
        let entry = self.entry(name)?;
        let encoded = URL_SAFE_NO_PAD.encode(secret);
        entry
            .set_password(&encoded)
            .map_err(|error| StoreError::Keychain(error.to_string()))
    }

    fn delete(&self, name: &str) -> Result<(), StoreError> {
        let entry = self.entry(name)?;
        match entry.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(error) => Err(Self::map_error(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_service_is_stable() {
        assert_eq!(KeychainStore::default().service(), KEYCHAIN_SERVICE);
    }

    #[test]
    #[ignore = "requires an unlocked OS keychain; run manually on each platform"]
    fn real_keychain_round_trip() {
        let store = KeychainStore::new(format!("huginn-client-test-{}", std::process::id()));
        let name = "round-trip";
        let secret = b"not-a-real-secret\0with-bytes";

        store.save(name, secret).expect("save to keychain");
        let loaded = store
            .load(name)
            .expect("load from keychain")
            .expect("entry");
        assert_eq!(loaded.as_slice(), secret);
        store.delete(name).expect("delete from keychain");
        assert!(store.load(name).expect("load after delete").is_none());
    }
}
