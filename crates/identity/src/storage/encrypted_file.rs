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

//! Encrypted-file fallback for secret storage.
//!
//! One file holds a small map of named entries. Every write uses a fresh
//! XChaCha20-Poly1305 nonce; the header with the Argon2id parameters, salt, and
//! nonce is authenticated as associated data. Files are replaced atomically and
//! are created with `0600` permissions on Unix.

use std::{
    collections::BTreeMap,
    fmt, fs,
    io::Write as _,
    path::{Path, PathBuf},
    sync::Mutex,
};

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead as _, KeyInit as _, Payload},
    XChaCha20Poly1305, XNonce,
};
use rand_core::{OsRng, RngCore as _};
use zeroize::Zeroizing;

use super::{SecretStore, StoreError};

const MAGIC: [u8; 9] = *b"HUGNVAULT";
const FORMAT_VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;
const HEADER_LEN: usize = MAGIC.len() + 1 + 4 + 4 + 4 + SALT_LEN + NONCE_LEN;
const MIN_PASSPHRASE_LEN: usize = 8;
const MAX_FILE_LEN: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 64;
const MAX_NAME_LEN: usize = 64;
const MAX_VALUE_LEN: usize = 64 * 1024;

/// Argon2id cost parameters stored in the vault header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KdfParams {
    /// Memory cost in kibibytes.
    pub m_cost_kib: u32,
    /// Iterations.
    pub t_cost: u32,
    /// Parallelism.
    pub p_cost: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            m_cost_kib: 64 * 1024,
            t_cost: 3,
            p_cost: 1,
        }
    }
}

impl KdfParams {
    /// Creates a parameter set.
    pub fn new(m_cost_kib: u32, t_cost: u32, p_cost: u32) -> Self {
        Self {
            m_cost_kib,
            t_cost,
            p_cost,
        }
    }

    /// Cheap parameters for unit tests only.
    #[cfg(test)]
    fn fast() -> Self {
        Self::new(8 * 1024, 1, 1)
    }

    fn validate(self) -> Result<(), StoreError> {
        if self.m_cost_kib < 8 * self.p_cost.max(1)
            || self.m_cost_kib > 256 * 1024
            || self.t_cost == 0
            || self.t_cost > 10
            || self.p_cost == 0
            || self.p_cost > 8
        {
            return Err(StoreError::InvalidFormat);
        }
        Ok(())
    }
}

/// An encrypted vault file implementing [`SecretStore`].
pub struct EncryptedFileStore {
    path: PathBuf,
    params: KdfParams,
    salt: [u8; SALT_LEN],
    key: Zeroizing<[u8; KEY_LEN]>,
    lock: Mutex<()>,
}

impl fmt::Debug for EncryptedFileStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EncryptedFileStore")
            .field("path", &self.path)
            .field("params", &self.params)
            .field("key", &"[REDACTED]")
            .finish()
    }
}

impl EncryptedFileStore {
    /// Opens an existing vault and verifies the passphrase.
    pub fn open(path: impl Into<PathBuf>, passphrase: &str) -> Result<Self, StoreError> {
        validate_passphrase(passphrase)?;
        let path = path.into();
        let bytes = fs::read(&path)?;
        Self::from_bytes(path, passphrase, &bytes)
    }

    /// Opens a vault, or prepares a new one when the file does not exist.
    ///
    /// The returned flag is true when a new vault was prepared. A new vault is
    /// written on the first `save`.
    pub fn open_or_create(
        path: impl Into<PathBuf>,
        passphrase: &str,
    ) -> Result<(Self, bool), StoreError> {
        Self::open_or_create_with_params(path, passphrase, KdfParams::default())
    }

    /// Like [`Self::open_or_create`] but with explicit KDF parameters.
    ///
    /// This exists for tests and tools; normal clients use the default cost.
    pub fn open_or_create_with_params(
        path: impl Into<PathBuf>,
        passphrase: &str,
        params: KdfParams,
    ) -> Result<(Self, bool), StoreError> {
        validate_passphrase(passphrase)?;
        params.validate()?;
        let path = path.into();

        if path.exists() {
            let bytes = fs::read(&path)?;
            let store = Self::from_bytes(path, passphrase, &bytes)?;
            return Ok((store, false));
        }

        let mut salt = [0_u8; SALT_LEN];
        OsRng.fill_bytes(&mut salt);
        let key = derive_key(passphrase, &salt, params)?;
        Ok((
            Self {
                path,
                params,
                salt,
                key,
                lock: Mutex::new(()),
            },
            true,
        ))
    }

    /// The file backing this vault.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The KDF parameters used for this vault.
    pub fn params(&self) -> KdfParams {
        self.params
    }

    fn from_bytes(path: PathBuf, passphrase: &str, bytes: &[u8]) -> Result<Self, StoreError> {
        let header = Header::parse(bytes)?;
        header.params.validate()?;
        let key = derive_key(passphrase, &header.salt, header.params)?;
        let store = Self {
            path,
            params: header.params,
            salt: header.salt,
            key,
            lock: Mutex::new(()),
        };
        store.decrypt(bytes)?;
        Ok(store)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, ()>, StoreError> {
        self.lock.lock().map_err(|_| StoreError::Unavailable)
    }

    fn load_unlocked(&self) -> Result<BTreeMap<String, Zeroizing<Vec<u8>>>, StoreError> {
        if !self.path.exists() {
            return Ok(BTreeMap::new());
        }
        let bytes = fs::read(&self.path)?;
        self.decrypt(&bytes)
    }

    fn decrypt(&self, bytes: &[u8]) -> Result<BTreeMap<String, Zeroizing<Vec<u8>>>, StoreError> {
        if bytes.len() < HEADER_LEN + 16 {
            return Err(StoreError::InvalidFormat);
        }
        let header = Header::parse(bytes)?;
        if header.params != self.params || header.salt != self.salt {
            return Err(StoreError::AuthenticationFailed);
        }

        let ciphertext = &bytes[HEADER_LEN..];
        let cipher = self.cipher();
        let plaintext = Zeroizing::new(
            cipher
                .decrypt(
                    XNonce::from_slice(&header.nonce),
                    Payload {
                        msg: ciphertext,
                        aad: &bytes[..HEADER_LEN],
                    },
                )
                .map_err(|_| StoreError::AuthenticationFailed)?,
        );
        decode_entries(&plaintext)
    }

    fn write_entry(&self, name: &str, secret: Option<&[u8]>) -> Result<(), StoreError> {
        validate_name(name)?;
        if let Some(secret) = secret {
            if secret.len() > MAX_VALUE_LEN {
                return Err(StoreError::TooLarge);
            }
        }

        let _guard = self.lock()?;
        let mut entries = self.load_unlocked()?;
        match secret {
            Some(secret) => {
                entries.insert(name.to_owned(), Zeroizing::new(secret.to_vec()));
            }
            None => {
                entries.remove(name);
            }
        }
        let bytes = self.encrypt(&entries)?;
        self.write_atomic(&bytes)
    }

    fn encrypt(
        &self,
        entries: &BTreeMap<String, Zeroizing<Vec<u8>>>,
    ) -> Result<Vec<u8>, StoreError> {
        if entries.len() > MAX_ENTRIES {
            return Err(StoreError::TooLarge);
        }
        let plaintext = encode_entries(entries)?;

        let mut nonce = [0_u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce);
        let mut header = Vec::with_capacity(HEADER_LEN);
        header.extend_from_slice(&MAGIC);
        header.push(FORMAT_VERSION);
        header.extend_from_slice(&self.params.m_cost_kib.to_le_bytes());
        header.extend_from_slice(&self.params.t_cost.to_le_bytes());
        header.extend_from_slice(&self.params.p_cost.to_le_bytes());
        header.extend_from_slice(&self.salt);
        header.extend_from_slice(&nonce);

        let ciphertext = self
            .cipher()
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &plaintext,
                    aad: &header,
                },
            )
            .map_err(|_| StoreError::InvalidFormat)?;

        let mut bytes = header;
        bytes.extend_from_slice(&ciphertext);
        if bytes.len() as u64 > MAX_FILE_LEN {
            return Err(StoreError::TooLarge);
        }
        Ok(bytes)
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        // The key length is fixed by the type; construction cannot fail here.
        XChaCha20Poly1305::new_from_slice(self.key.as_slice())
            .expect("XChaCha20Poly1305 accepts 32-byte keys")
    }

    fn write_atomic(&self, bytes: &[u8]) -> Result<(), StoreError> {
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }

        let mut temporary = tempfile::Builder::new()
            .prefix(".huginn-vault-")
            .tempfile_in(parent)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            temporary
                .as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))?;
        }

        temporary.as_file_mut().write_all(bytes)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(&self.path)
            .map_err(|error| StoreError::Io(error.error))?;
        Ok(())
    }
}

impl SecretStore for EncryptedFileStore {
    fn load(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        validate_name(name)?;
        let _guard = self.lock()?;
        Ok(self.load_unlocked()?.remove(name))
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<(), StoreError> {
        self.write_entry(name, Some(secret))
    }

    fn delete(&self, name: &str) -> Result<(), StoreError> {
        self.write_entry(name, None)
    }
}

struct Header {
    params: KdfParams,
    salt: [u8; SALT_LEN],
    nonce: [u8; NONCE_LEN],
}

impl Header {
    fn parse(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() < HEADER_LEN {
            return Err(StoreError::InvalidFormat);
        }
        if bytes[..MAGIC.len()] != MAGIC {
            return Err(StoreError::InvalidFormat);
        }
        let version = bytes[MAGIC.len()];
        if version != FORMAT_VERSION {
            return Err(StoreError::UnsupportedVersion { version });
        }

        let mut offset = MAGIC.len() + 1;
        let m_cost_kib = read_u32(bytes, &mut offset)?;
        let t_cost = read_u32(bytes, &mut offset)?;
        let p_cost = read_u32(bytes, &mut offset)?;
        let mut salt = [0_u8; SALT_LEN];
        salt.copy_from_slice(
            bytes
                .get(offset..offset + SALT_LEN)
                .ok_or(StoreError::InvalidFormat)?,
        );
        offset += SALT_LEN;
        let mut nonce = [0_u8; NONCE_LEN];
        nonce.copy_from_slice(
            bytes
                .get(offset..offset + NONCE_LEN)
                .ok_or(StoreError::InvalidFormat)?,
        );

        Ok(Self {
            params: KdfParams::new(m_cost_kib, t_cost, p_cost),
            salt,
            nonce,
        })
    }
}

fn read_u32(bytes: &[u8], offset: &mut usize) -> Result<u32, StoreError> {
    let slice = bytes
        .get(*offset..*offset + 4)
        .ok_or(StoreError::InvalidFormat)?;
    let mut value = [0_u8; 4];
    value.copy_from_slice(slice);
    *offset += 4;
    Ok(u32::from_le_bytes(value))
}

fn derive_key(
    passphrase: &str,
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>, StoreError> {
    let argon_params = Params::new(
        params.m_cost_kib,
        params.t_cost,
        params.p_cost,
        Some(KEY_LEN),
    )
    .map_err(|_| StoreError::InvalidFormat)?;
    let mut key = Zeroizing::new([0_u8; KEY_LEN]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, argon_params)
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|_| StoreError::InvalidFormat)?;
    Ok(key)
}

fn validate_passphrase(passphrase: &str) -> Result<(), StoreError> {
    if passphrase.chars().count() < MIN_PASSPHRASE_LEN {
        return Err(StoreError::WeakPassphrase {
            minimum: MIN_PASSPHRASE_LEN,
        });
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<(), StoreError> {
    if name.is_empty()
        || name.len() > MAX_NAME_LEN
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(StoreError::InvalidEntry);
    }
    Ok(())
}

fn encode_entries(
    entries: &BTreeMap<String, Zeroizing<Vec<u8>>>,
) -> Result<Zeroizing<Vec<u8>>, StoreError> {
    let mut output = Zeroizing::new(Vec::new());
    output.extend_from_slice(
        &u32::try_from(entries.len())
            .map_err(|_| StoreError::TooLarge)?
            .to_le_bytes(),
    );
    for (name, value) in entries {
        validate_name(name)?;
        if value.len() > MAX_VALUE_LEN {
            return Err(StoreError::TooLarge);
        }
        let name_len = u16::try_from(name.len()).map_err(|_| StoreError::TooLarge)?;
        output.extend_from_slice(&name_len.to_le_bytes());
        output.extend_from_slice(name.as_bytes());
        output.extend_from_slice(
            &u32::try_from(value.len())
                .map_err(|_| StoreError::TooLarge)?
                .to_le_bytes(),
        );
        output.extend_from_slice(value);
    }
    Ok(output)
}

fn decode_entries(bytes: &[u8]) -> Result<BTreeMap<String, Zeroizing<Vec<u8>>>, StoreError> {
    let mut offset = 0_usize;
    let count = read_u32(bytes, &mut offset)? as usize;
    if count > MAX_ENTRIES {
        return Err(StoreError::TooLarge);
    }

    let mut entries = BTreeMap::new();
    for _ in 0..count {
        let name_len = read_u16(bytes, &mut offset)? as usize;
        if name_len == 0 || name_len > MAX_NAME_LEN {
            return Err(StoreError::InvalidFormat);
        }
        let name_bytes = bytes
            .get(offset..offset + name_len)
            .ok_or(StoreError::InvalidFormat)?;
        offset += name_len;
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| StoreError::InvalidFormat)?
            .to_owned();
        validate_name(&name)?;

        let value_len = read_u32(bytes, &mut offset)? as usize;
        if value_len > MAX_VALUE_LEN {
            return Err(StoreError::TooLarge);
        }
        let value = bytes
            .get(offset..offset + value_len)
            .ok_or(StoreError::InvalidFormat)?;
        offset += value_len;

        if entries
            .insert(name, Zeroizing::new(value.to_vec()))
            .is_some()
        {
            return Err(StoreError::InvalidFormat);
        }
    }

    if offset != bytes.len() {
        return Err(StoreError::InvalidFormat);
    }
    Ok(entries)
}

fn read_u16(bytes: &[u8], offset: &mut usize) -> Result<u16, StoreError> {
    let slice = bytes
        .get(*offset..*offset + 2)
        .ok_or(StoreError::InvalidFormat)?;
    let mut value = [0_u8; 2];
    value.copy_from_slice(slice);
    *offset += 2;
    Ok(u16::from_le_bytes(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSPHRASE: &str = "correct horse battery staple";
    const SEED: [u8; 32] = [7_u8; 32];

    fn store(directory: &Path) -> EncryptedFileStore {
        let (store, created) = EncryptedFileStore::open_or_create_with_params(
            directory.join("vault.bin"),
            PASSPHRASE,
            KdfParams::fast(),
        )
        .expect("create vault");
        assert!(created);
        store
    }

    #[test]
    fn round_trips_entries_and_reopens() {
        let directory = tempfile::tempdir().expect("temp dir");
        let store = store(directory.path());
        store.save("identity", &SEED).expect("save");
        store.save("session.last", b"tokens").expect("save");
        assert_eq!(
            store
                .load("identity")
                .expect("load")
                .expect("present")
                .as_slice(),
            SEED
        );

        let (reopened, created) = EncryptedFileStore::open_or_create_with_params(
            directory.path().join("vault.bin"),
            PASSPHRASE,
            KdfParams::fast(),
        )
        .expect("reopen");
        assert!(!created);
        assert_eq!(
            reopened
                .load("session.last")
                .expect("load")
                .expect("present")
                .as_slice(),
            b"tokens"
        );

        reopened.delete("identity").expect("delete");
        assert!(reopened.load("identity").expect("load").is_none());
    }

    #[test]
    fn wrong_passphrase_is_rejected() {
        let directory = tempfile::tempdir().expect("temp dir");
        let store = store(directory.path());
        store.save("identity", &SEED).expect("save");
        let error = EncryptedFileStore::open(
            directory.path().join("vault.bin"),
            "this is the wrong passphrase",
        )
        .expect_err("wrong passphrase");
        assert!(matches!(error, StoreError::AuthenticationFailed));
    }

    #[test]
    fn tampering_is_detected() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("vault.bin");
        let store = store(directory.path());
        store.save("identity", &SEED).expect("save");

        let mut bytes = fs::read(&path).expect("read");
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        fs::write(&path, &bytes).expect("write tampered");

        let error = EncryptedFileStore::open(&path, PASSPHRASE).expect_err("tampered");
        assert!(matches!(error, StoreError::AuthenticationFailed));
    }

    #[test]
    fn truncation_is_rejected() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("vault.bin");
        let store = store(directory.path());
        store.save("identity", &SEED).expect("save");

        let bytes = fs::read(&path).expect("read");
        fs::write(&path, &bytes[..HEADER_LEN]).expect("write truncated");
        let error = EncryptedFileStore::open(&path, PASSPHRASE).expect_err("truncated");
        assert!(matches!(error, StoreError::InvalidFormat));
    }

    #[test]
    fn file_contains_no_plaintext_secret() {
        let directory = tempfile::tempdir().expect("temp dir");
        let store = store(directory.path());
        store.save("identity", &SEED).expect("save");
        let bytes = fs::read(store.path()).expect("read");
        assert!(!bytes.windows(SEED.len()).any(|window| window == SEED));
        assert!(!bytes
            .windows(b"identity".len())
            .any(|window| window == b"identity"));
    }

    #[cfg(unix)]
    #[test]
    fn file_permissions_are_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let directory = tempfile::tempdir().expect("temp dir");
        let store = store(directory.path());
        store.save("identity", &SEED).expect("save");
        let mode = fs::metadata(store.path())
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn short_passphrase_is_rejected() {
        let directory = tempfile::tempdir().expect("temp dir");
        let error = EncryptedFileStore::open_or_create(directory.path().join("vault.bin"), "short")
            .expect_err("short passphrase");
        assert!(matches!(error, StoreError::WeakPassphrase { minimum: 8 }));
    }

    #[test]
    fn invalid_entry_names_are_rejected() {
        let directory = tempfile::tempdir().expect("temp dir");
        let store = store(directory.path());
        assert!(matches!(
            store.save("../escape", b"x"),
            Err(StoreError::InvalidEntry)
        ));
        assert!(matches!(
            store.load("has space"),
            Err(StoreError::InvalidEntry)
        ));
    }

    #[test]
    fn debug_output_redacts_the_key() {
        let directory = tempfile::tempdir().expect("temp dir");
        let store = store(directory.path());
        let debug = format!("{store:?}");
        assert!(debug.contains("REDACTED"));
        assert!(!debug.contains("key: ["));
    }
}
