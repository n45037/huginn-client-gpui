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

//! Close-code handling policy.
//!
//! The protocol catalog is in `spec/docs/errors.md` §5. Unknown `4xxx` codes
//! are treated as non-retryable until the client re-authenticates or upgrades.

use std::time::Duration;

/// How the client should react to a closed connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseDisposition {
    /// Whether to reconnect automatically.
    pub retry: bool,
    /// Whether the next attempt may present the latest resume token.
    pub resume: bool,
    /// The session must be re-authenticated through REST before retrying.
    pub requires_reauth: bool,
    /// The client and gateway share no supported version.
    pub incompatible: bool,
    /// A minimum delay before the next attempt.
    pub min_backoff: Option<Duration>,
}

impl CloseDisposition {
    const RETRY_RESUME: Self = Self {
        retry: true,
        resume: true,
        requires_reauth: false,
        incompatible: false,
        min_backoff: None,
    };

    const STOP: Self = Self {
        retry: false,
        resume: false,
        requires_reauth: false,
        incompatible: false,
        min_backoff: None,
    };

    const REAUTH: Self = Self {
        retry: false,
        resume: false,
        requires_reauth: true,
        incompatible: false,
        min_backoff: None,
    };
}

/// Classifies a WebSocket close code.
///
/// `None` means the transport ended without a close frame, which is retried.
pub fn classify_close(code: Option<u16>) -> CloseDisposition {
    match code {
        None => CloseDisposition::RETRY_RESUME,
        Some(1000) => CloseDisposition::STOP,
        Some(1009) => CloseDisposition::STOP,
        Some(1001 | 1011) => CloseDisposition::RETRY_RESUME,
        Some(4000 | 4003) => CloseDisposition::STOP,
        Some(4001) => CloseDisposition {
            incompatible: true,
            ..CloseDisposition::STOP
        },
        Some(4002 | 4010) => CloseDisposition::REAUTH,
        Some(4004 | 4008 | 4011) => CloseDisposition::RETRY_RESUME,
        Some(4009) => CloseDisposition {
            min_backoff: Some(Duration::from_secs(10)),
            ..CloseDisposition::RETRY_RESUME
        },
        Some(code) if (4000..=4999).contains(&code) => CloseDisposition::STOP,
        Some(_) => CloseDisposition::RETRY_RESUME,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_and_bug_closes_do_not_retry() {
        for code in [Some(1000), Some(1009), Some(4000), Some(4003)] {
            let disposition = classify_close(code);
            assert!(!disposition.retry, "{code:?}");
            assert!(!disposition.requires_reauth);
        }
    }

    #[test]
    fn transient_closes_retry_with_resume() {
        for code in [
            None,
            Some(1001),
            Some(1011),
            Some(4004),
            Some(4008),
            Some(4011),
        ] {
            let disposition = classify_close(code);
            assert!(disposition.retry, "{code:?}");
            assert!(disposition.resume, "{code:?}");
            assert!(disposition.min_backoff.is_none(), "{code:?}");
        }
    }

    #[test]
    fn auth_and_version_closes_are_terminal() {
        let incompatible = classify_close(Some(4001));
        assert!(!incompatible.retry);
        assert!(incompatible.incompatible);

        for code in [Some(4002), Some(4010)] {
            let disposition = classify_close(code);
            assert!(!disposition.retry);
            assert!(disposition.requires_reauth);
        }
    }

    #[test]
    fn rate_limits_wait_at_least_ten_seconds() {
        let disposition = classify_close(Some(4009));
        assert!(disposition.retry);
        assert_eq!(disposition.min_backoff, Some(Duration::from_secs(10)));
    }

    #[test]
    fn unknown_application_codes_are_not_hot_looped() {
        for code in [4005, 4007, 4012, 4999] {
            let disposition = classify_close(Some(code));
            assert!(!disposition.retry, "{code}");
        }
        assert!(classify_close(Some(1006)).retry);
        assert!(classify_close(Some(1012)).retry);
    }
}
