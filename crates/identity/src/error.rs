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

//! Identity errors that never contain secret material.
//!
//! Error messages name a word position at most. They must not echo the
//! recovery phrase, a seed, a private key, or a signature.

use thiserror::Error;

/// A recovery phrase could not be created or parsed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PhraseError {
    /// The phrase did not contain exactly 24 words.
    #[error("recovery phrase must contain 24 words, found {found}")]
    WordCount {
        /// Number of whitespace-separated words that were supplied.
        found: usize,
    },

    /// A word was not in the BIP39 English word list.
    #[error("recovery phrase word {word} is not in the BIP39 English list")]
    UnknownWord {
        /// One-based position of the offending word.
        word: usize,
    },

    /// The BIP39 checksum did not match.
    #[error("recovery phrase checksum is invalid")]
    InvalidChecksum,

    /// The phrase failed validation for another reason.
    #[error("recovery phrase is invalid")]
    Invalid,
}

/// A public key could not be decoded or had the wrong length.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PublicKeyError {
    /// The key was not valid unpadded base64url.
    #[error("public key is not valid unpadded base64url")]
    InvalidEncoding,

    /// The decoded key was not exactly 32 bytes.
    #[error("public key must be 32 bytes, found {found}")]
    WrongLength {
        /// Decoded byte length.
        found: usize,
    },
}
