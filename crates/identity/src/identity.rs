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

//! The portable Ed25519 identity.
//!
//! A user identity is one Ed25519 key pair that can be used with any nest. The
//! wire form of the public key is the raw 32-byte key encoded as unpadded
//! base64url. The private key never leaves this crate except through the
//! encrypted storage backend.

use std::fmt;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ed25519_dalek::{Signer as _, SigningKey, VerifyingKey};
use rand_core::{OsRng, RngCore as _};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{
    auth::canonical_auth_bytes,
    error::{PhraseError, PublicKeyError},
    phrase::RecoveryPhrase,
};

/// Length of the Ed25519 private seed in bytes.
pub const SEED_LEN: usize = 32;

/// Length of a raw Ed25519 public key in bytes.
pub const PUBLIC_KEY_LEN: usize = 32;

/// Length of a raw Ed25519 signature in bytes.
pub const SIGNATURE_LEN: usize = 64;

/// A 32-byte Ed25519 seed.
///
/// The seed is secret material. It zeroizes on drop, does not implement `Clone`,
/// and prints only a placeholder in [`fmt::Debug`].
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct Seed([u8; SEED_LEN]);

impl Seed {
    /// Generates a fresh seed from the operating system random source.
    pub fn generate() -> Self {
        let mut bytes = [0_u8; SEED_LEN];
        OsRng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    /// Wraps existing seed bytes.
    pub fn from_bytes(bytes: [u8; SEED_LEN]) -> Self {
        Self(bytes)
    }

    /// The raw seed bytes.
    ///
    /// This is secret material. Only the signing code and the storage backend
    /// may read it.
    pub fn as_bytes(&self) -> &[u8; SEED_LEN] {
        &self.0
    }
}

impl fmt::Debug for Seed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("Seed").field(&"[REDACTED]").finish()
    }
}

/// A raw Ed25519 public key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicKey([u8; PUBLIC_KEY_LEN]);

impl PublicKey {
    /// Wraps raw public-key bytes.
    pub fn from_bytes(bytes: [u8; PUBLIC_KEY_LEN]) -> Self {
        Self(bytes)
    }

    /// Parses the unpadded base64url wire form.
    pub fn from_base64url(encoded: &str) -> Result<Self, PublicKeyError> {
        let decoded = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| PublicKeyError::InvalidEncoding)?;
        let bytes: [u8; PUBLIC_KEY_LEN] =
            decoded
                .try_into()
                .map_err(|decoded: Vec<u8>| PublicKeyError::WrongLength {
                    found: decoded.len(),
                })?;
        Ok(Self(bytes))
    }

    /// The raw public-key bytes.
    pub fn as_bytes(&self) -> &[u8; PUBLIC_KEY_LEN] {
        &self.0
    }

    /// The unpadded base64url wire form.
    pub fn to_base64url(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }

    /// Verifies a signature over `message`.
    pub fn verify(&self, message: &[u8], signature: &Signature) -> bool {
        let Ok(verifying_key) = VerifyingKey::from_bytes(&self.0) else {
            return false;
        };
        verifying_key
            .verify_strict(message, &ed25519_dalek::Signature::from_bytes(&signature.0))
            .is_ok()
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_base64url())
    }
}

/// A raw Ed25519 signature.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Signature([u8; SIGNATURE_LEN]);

impl Signature {
    /// Wraps raw signature bytes.
    pub fn from_bytes(bytes: [u8; SIGNATURE_LEN]) -> Self {
        Self(bytes)
    }

    /// The raw signature bytes.
    pub fn as_bytes(&self) -> &[u8; SIGNATURE_LEN] {
        &self.0
    }

    /// The unpadded base64url wire form.
    pub fn to_base64url(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }
}

impl fmt::Debug for Signature {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("Signature")
            .field(&"[REDACTED]")
            .finish()
    }
}

/// A portable Ed25519 identity.
///
/// The private key is held in zeroizing memory. The [`fmt::Debug`]
/// implementation prints only the public key.
pub struct Identity {
    signing_key: SigningKey,
}

impl Identity {
    /// Generates a fresh identity and the recovery phrase that encodes its
    /// seed.
    pub fn generate() -> Result<(Self, RecoveryPhrase), PhraseError> {
        let seed = Seed::generate();
        let phrase = RecoveryPhrase::from_seed(&seed)?;
        Ok((Self::from_seed(seed), phrase))
    }

    /// Builds an identity from seed bytes.
    pub fn from_seed(seed: Seed) -> Self {
        Self {
            signing_key: SigningKey::from_bytes(seed.as_bytes()),
        }
    }

    /// Builds an identity from a borrowed seed, leaving the original intact.
    pub(crate) fn from_seed_ref(seed: &Seed) -> Self {
        Self {
            signing_key: SigningKey::from_bytes(seed.as_bytes()),
        }
    }

    /// Recovers an identity from a validated 24-word phrase.
    pub fn from_phrase(phrase: &RecoveryPhrase) -> Result<Self, PhraseError> {
        Ok(Self::from_seed(phrase.seed()?))
    }

    /// The public half of this identity.
    pub fn public_key(&self) -> PublicKey {
        PublicKey(self.signing_key.verifying_key().to_bytes())
    }

    /// Signs arbitrary bytes with this identity.
    pub fn sign(&self, message: &[u8]) -> Signature {
        Signature(self.signing_key.sign(message).to_bytes())
    }

    /// Signs the canonical v1 authentication byte string.
    pub fn sign_auth_challenge(&self, nest_id: &str, challenge: &str) -> Signature {
        self.sign(&canonical_auth_bytes(nest_id, challenge))
    }

    /// Exports the seed for the storage backend.
    ///
    /// Not public: only the vault in this crate may persist seed material.
    pub(crate) fn seed(&self) -> Seed {
        let secret = Zeroizing::new(self.signing_key.to_bytes());
        let mut bytes = [0_u8; SEED_LEN];
        bytes.copy_from_slice(secret.as_slice());
        Seed::from_bytes(bytes)
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Identity")
            .field("public_key", &self.public_key().to_base64url())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RFC8032_SEED: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
    const RFC8032_PUBLIC: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
    const RFC8032_SIGNATURE: &str =
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
         5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b";

    const NEST_ID: &str = "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const CHALLENGE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    fn seed_from_hex(value: &str) -> Seed {
        let bytes = hex::decode(value).expect("valid hex");
        let mut seed = [0_u8; SEED_LEN];
        seed.copy_from_slice(&bytes);
        Seed::from_bytes(seed)
    }

    #[test]
    fn rfc8032_vector_one_matches() {
        let identity = Identity::from_seed(seed_from_hex(RFC8032_SEED));
        let expected_public = hex::decode(RFC8032_PUBLIC).expect("public hex");
        assert_eq!(identity.public_key().as_bytes().as_slice(), expected_public);

        let signature = identity.sign(b"");
        let expected_signature = hex::decode(RFC8032_SIGNATURE.replace(' ', "")).expect("sig hex");
        assert_eq!(signature.as_bytes().as_slice(), expected_signature);
        assert!(identity.public_key().verify(b"", &signature));
    }

    #[test]
    fn generated_identity_signs_and_verifies() {
        let (identity, phrase) = Identity::generate().expect("generate identity");
        let recovered = Identity::from_phrase(&phrase).expect("recover identity");
        assert_eq!(identity.public_key(), recovered.public_key());

        let signature = identity.sign(b"hello huginn");
        assert!(identity.public_key().verify(b"hello huginn", &signature));
        assert!(!identity
            .public_key()
            .verify(b"different message", &signature));
    }

    #[test]
    fn auth_signature_verifies_over_the_canonical_bytes() {
        let identity = Identity::from_seed(seed_from_hex(RFC8032_SEED));
        let signature = identity.sign_auth_challenge(NEST_ID, CHALLENGE);
        let message = canonical_auth_bytes(NEST_ID, CHALLENGE);
        assert!(identity.public_key().verify(&message, &signature));
        assert!(!identity.public_key().verify(
            canonical_auth_bytes("nst_other", CHALLENGE).as_slice(),
            &signature
        ));
    }

    #[test]
    fn public_key_wire_encoding_is_unpadded_base64url() {
        let identity = Identity::from_seed(seed_from_hex(RFC8032_SEED));
        let encoded = identity.public_key().to_base64url();
        assert_eq!(encoded.len(), 43);
        assert!(!encoded.contains('='));
        assert_eq!(
            PublicKey::from_base64url(&encoded).expect("decode"),
            identity.public_key()
        );
    }

    #[test]
    fn signature_wire_encoding_is_86_characters() {
        let identity = Identity::from_seed(seed_from_hex(RFC8032_SEED));
        let encoded = identity.sign(b"message").to_base64url();
        assert_eq!(encoded.len(), 86);
        assert!(!encoded.contains('='));
    }

    #[test]
    fn invalid_public_key_encodings_are_rejected() {
        assert_eq!(
            PublicKey::from_base64url("not base64!").expect_err("bad encoding"),
            PublicKeyError::InvalidEncoding
        );
        let short = URL_SAFE_NO_PAD.encode([0_u8; 31]);
        assert_eq!(
            PublicKey::from_base64url(&short).expect_err("short key"),
            PublicKeyError::WrongLength { found: 31 }
        );
    }

    #[test]
    fn secret_material_is_redacted_from_debug_output() {
        let identity = Identity::from_seed(seed_from_hex(RFC8032_SEED));
        let debug = format!("{identity:?}");
        assert!(debug.contains("public_key"));
        assert!(!debug.contains(RFC8032_SEED));

        let signature = identity.sign(b"message");
        assert!(!format!("{signature:?}").contains(&signature.to_base64url()));

        let seed = seed_from_hex(RFC8032_SEED);
        assert!(!format!("{seed:?}").contains(RFC8032_SEED));
    }
}
