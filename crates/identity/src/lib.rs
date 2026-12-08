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

//! Identity generation, recovery phrase, secure storage, and request signing.
//!
//! A user identity is one Ed25519 key pair. The raw 32-byte public key is the
//! portable identifier on the wire; nests map it to a per-nest opaque `usr_`
//! ULID. No private key material may ever be logged, printed, or committed.

pub mod auth;
pub mod error;
pub mod identity;
pub mod phrase;
pub mod storage;

pub use auth::{canonical_auth_bytes, AUTH_PREFIX};
pub use error::{PhraseError, PublicKeyError};
pub use identity::{Identity, PublicKey, Seed, Signature, PUBLIC_KEY_LEN, SEED_LEN, SIGNATURE_LEN};
pub use phrase::{RecoveryPhrase, RECOVERY_WORD_COUNT};
pub use storage::{
    EncryptedFileStore, IdentityVault, KdfParams, KeychainStore, MemoryStore, SecretStore,
    SessionVault, StoreError, StoredIdentity, StoredSession, IDENTITY_ENTRY, SESSION_ENTRY,
};
