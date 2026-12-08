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

//! The 24-word BIP39 recovery phrase.
//!
//! The Ed25519 seed is exactly 256 bits, which BIP39 encodes as 24 English
//! words. The phrase is a secret: it is never formatted, logged, or included in
//! an error. Callers must display it only when the user explicitly asks for it.

use std::fmt;

use bip39::{Language, Mnemonic};
use zeroize::Zeroizing;

use crate::{error::PhraseError, identity::Seed};

/// Number of words in a recovery phrase for a 256-bit seed.
pub const RECOVERY_WORD_COUNT: usize = 24;

/// A validated 24-word BIP39 English recovery phrase.
///
/// The value zeroizes its backing allocation on drop and has a redacted
/// [`fmt::Debug`] implementation.
pub struct RecoveryPhrase {
    phrase: Zeroizing<String>,
}

impl RecoveryPhrase {
    /// Encodes a 32-byte identity seed as a 24-word English phrase.
    pub fn from_seed(seed: &Seed) -> Result<Self, PhraseError> {
        let mnemonic = Mnemonic::from_entropy(seed.as_bytes()).map_err(|_| PhraseError::Invalid)?;
        Ok(Self {
            phrase: Zeroizing::new(mnemonic.to_string()),
        })
    }

    /// Parses a user-supplied phrase.
    ///
    /// Parsing accepts mixed case and any amount of surrounding or repeated
    /// whitespace, then validates the English word list and BIP39 checksum. A
    /// phrase from another language is rejected as an unknown word.
    pub fn parse(input: &str) -> Result<Self, PhraseError> {
        let normalized = normalize(input);
        let word_count = normalized
            .split(' ')
            .filter(|word| !word.is_empty())
            .count();
        if word_count != RECOVERY_WORD_COUNT {
            return Err(PhraseError::WordCount { found: word_count });
        }

        let mnemonic = Mnemonic::parse_in_normalized(Language::English, &normalized)
            .map_err(map_bip39_error)?;
        Ok(Self {
            phrase: Zeroizing::new(mnemonic.to_string()),
        })
    }

    /// Returns the seed encoded by a valid phrase.
    pub fn seed(&self) -> Result<Seed, PhraseError> {
        let mnemonic = Mnemonic::parse_in_normalized(Language::English, &self.phrase)
            .map_err(map_bip39_error)?;
        let entropy = Zeroizing::new(mnemonic.to_entropy());
        if entropy.len() != 32 {
            return Err(PhraseError::Invalid);
        }
        let mut bytes = [0_u8; 32];
        bytes.copy_from_slice(&entropy);
        Ok(Seed::from_bytes(bytes))
    }

    /// Iterates over the words in order.
    pub fn words(&self) -> impl Iterator<Item = &str> {
        self.phrase.split(' ')
    }

    /// Returns the zero-based word at `index`.
    pub fn word(&self, index: usize) -> Option<&str> {
        self.phrase.split(' ').nth(index)
    }

    /// Number of words in the phrase.
    pub fn len(&self) -> usize {
        RECOVERY_WORD_COUNT
    }

    /// A valid recovery phrase is never empty.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The canonical single-space phrase.
    ///
    /// This is secret material. Use it only to display the phrase to the user
    /// or to hand it to a key-storage backend.
    pub fn as_str(&self) -> &str {
        &self.phrase
    }
}

impl fmt::Debug for RecoveryPhrase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("RecoveryPhrase")
            .field(&"[REDACTED]")
            .finish()
    }
}

fn normalize(input: &str) -> String {
    input
        .split_whitespace()
        .map(|word| word.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

fn map_bip39_error(error: bip39::Error) -> PhraseError {
    match error {
        bip39::Error::BadWordCount(found) => PhraseError::WordCount { found },
        bip39::Error::UnknownWord(word) => PhraseError::UnknownWord { word: word + 1 },
        bip39::Error::InvalidChecksum => PhraseError::InvalidChecksum,
        _ => PhraseError::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZERO_SEED_PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

    fn zero_seed() -> Seed {
        Seed::from_bytes([0_u8; 32])
    }

    #[test]
    fn known_256_bit_vector_is_encoded_with_24_words() {
        let phrase = RecoveryPhrase::from_seed(&zero_seed()).expect("encode known vector");
        assert_eq!(phrase.as_str(), ZERO_SEED_PHRASE);
        assert_eq!(phrase.len(), 24);
        assert_eq!(phrase.words().count(), 24);
    }

    #[test]
    fn phrase_round_trips_back_to_the_same_seed() {
        let phrase = RecoveryPhrase::from_seed(&zero_seed()).expect("encode");
        let decoded = phrase.seed().expect("decode");
        assert_eq!(decoded.as_bytes(), zero_seed().as_bytes());
    }

    #[test]
    fn parsing_normalizes_case_and_whitespace() {
        let phrase = RecoveryPhrase::parse(&format!(
            "  {}  ",
            ZERO_SEED_PHRASE.to_ascii_uppercase().replace(' ', "   ")
        ))
        .expect("normalized phrase");
        assert_eq!(phrase.as_str(), ZERO_SEED_PHRASE);
    }

    #[test]
    fn wrong_word_count_is_rejected_without_leaking_words() {
        let short = ZERO_SEED_PHRASE
            .split(' ')
            .take(23)
            .collect::<Vec<_>>()
            .join(" ");
        let error = RecoveryPhrase::parse(&short).expect_err("23 words must fail");
        assert_eq!(error, PhraseError::WordCount { found: 23 });
        assert!(!error.to_string().contains("abandon"));
    }

    #[test]
    fn unknown_word_is_rejected() {
        let mut words: Vec<&str> = ZERO_SEED_PHRASE.split(' ').collect();
        words[5] = "huginn";
        let error = RecoveryPhrase::parse(&words.join(" ")).expect_err("unknown word");
        assert_eq!(error, PhraseError::UnknownWord { word: 6 });
        assert!(!error.to_string().contains("huginn"));
    }

    #[test]
    fn bad_checksum_is_rejected() {
        let mut words: Vec<&str> = ZERO_SEED_PHRASE.split(' ').collect();
        words[23] = "abandon";
        let error = RecoveryPhrase::parse(&words.join(" ")).expect_err("bad checksum");
        assert_eq!(error, PhraseError::InvalidChecksum);
    }

    #[test]
    fn words_can_be_read_by_position() {
        let phrase = RecoveryPhrase::from_seed(&zero_seed()).expect("encode");
        assert_eq!(phrase.word(0), Some("abandon"));
        assert_eq!(phrase.word(23), Some("art"));
        assert_eq!(phrase.word(24), None);
    }

    #[test]
    fn debug_output_is_redacted() {
        let phrase = RecoveryPhrase::from_seed(&zero_seed()).expect("encode");
        let debug = format!("{phrase:?}");
        assert!(debug.contains("REDACTED"));
        assert!(!debug.contains("abandon"));
    }
}
