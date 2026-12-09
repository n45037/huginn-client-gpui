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

//! Exponential reconnect backoff with jitter.
//!
//! The protocol requires starting at 1 second and capping at 60 seconds.

use std::time::Duration;

use rand::Rng as _;

use crate::error::GatewayError;

/// Reconnect timing for a gateway session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReconnectPolicy {
    /// First retry delay.
    pub base: Duration,
    /// Maximum retry delay.
    pub cap: Duration,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            base: Duration::from_secs(1),
            cap: Duration::from_secs(60),
        }
    }
}

impl ReconnectPolicy {
    /// Validates a policy.
    pub fn new(base: Duration, cap: Duration) -> Result<Self, GatewayError> {
        if base.is_zero() {
            return Err(GatewayError::InvalidConfig {
                reason: "reconnect base delay must be positive".to_owned(),
            });
        }
        if cap < base {
            return Err(GatewayError::InvalidConfig {
                reason: "reconnect cap must not be below the base delay".to_owned(),
            });
        }
        Ok(Self { base, cap })
    }
}

/// Stateful exponential backoff.
#[derive(Clone, Debug)]
pub struct Backoff {
    policy: ReconnectPolicy,
    attempt: u32,
}

impl Backoff {
    /// Creates a backoff at attempt zero.
    pub fn new(policy: ReconnectPolicy) -> Self {
        Self { policy, attempt: 0 }
    }

    /// The policy in use.
    pub fn policy(&self) -> ReconnectPolicy {
        self.policy
    }

    /// The next attempt number, starting at zero.
    pub fn attempt(&self) -> u32 {
        self.attempt
    }

    /// Resets after a successful connection.
    pub fn reset(&mut self) {
        self.attempt = 0;
    }

    /// The unjittered delay for an attempt: base, 2x base, 4x base, capped.
    pub fn delay_for_attempt(policy: ReconnectPolicy, attempt: u32) -> Duration {
        let base_ms = u64::try_from(policy.base.as_millis()).unwrap_or(u64::MAX);
        let cap_ms = u64::try_from(policy.cap.as_millis()).unwrap_or(u64::MAX);
        let mut millis = base_ms;
        for _ in 0..attempt.min(32) {
            millis = millis.saturating_mul(2).min(cap_ms);
        }
        Duration::from_millis(millis.min(cap_ms))
    }

    /// Returns a jittered delay and advances the attempt counter.
    ///
    /// Jitter is ±20%, clamped to `[base, cap]`.
    pub fn next_delay(&mut self) -> Duration {
        let base_ms = u64::try_from(self.policy.base.as_millis()).unwrap_or(u64::MAX);
        let cap_ms = u64::try_from(self.policy.cap.as_millis()).unwrap_or(u64::MAX);
        let delay_ms =
            u64::try_from(Self::delay_for_attempt(self.policy, self.attempt).as_millis())
                .unwrap_or(cap_ms);
        let percent = rand::rng().random_range(80u64..=120);
        let jittered = delay_ms
            .saturating_mul(percent)
            .checked_div(100)
            .unwrap_or(delay_ms)
            .clamp(base_ms, cap_ms);
        self.attempt = self.attempt.saturating_add(1);
        Duration::from_millis(jittered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> ReconnectPolicy {
        ReconnectPolicy::default()
    }

    #[test]
    fn delays_double_until_the_cap() {
        let policy = policy();
        let delays: Vec<u64> = (0..8)
            .map(|attempt| Backoff::delay_for_attempt(policy, attempt).as_secs())
            .collect();
        assert_eq!(delays, vec![1, 2, 4, 8, 16, 32, 60, 60]);
    }

    #[test]
    fn jitter_stays_within_the_bounds_and_never_drops_below_base() {
        let mut backoff = Backoff::new(policy());
        for _ in 0..32 {
            let delay = backoff.next_delay();
            assert!(delay >= policy().base, "{delay:?}");
            assert!(delay <= policy().cap, "{delay:?}");
        }
        assert_eq!(backoff.attempt(), 32);
    }

    #[test]
    fn reset_restarts_the_sequence() {
        let mut backoff = Backoff::new(policy());
        let _ = backoff.next_delay();
        let _ = backoff.next_delay();
        assert_eq!(backoff.attempt(), 2);
        backoff.reset();
        assert_eq!(backoff.attempt(), 0);
        let delay = backoff.next_delay();
        assert!(delay >= Duration::from_secs(1) && delay <= Duration::from_millis(1200));
    }

    #[test]
    fn invalid_policies_are_rejected() {
        assert!(ReconnectPolicy::new(Duration::ZERO, Duration::from_secs(1)).is_err());
        assert!(ReconnectPolicy::new(Duration::from_secs(2), Duration::from_secs(1)).is_err());
        assert!(ReconnectPolicy::new(Duration::from_secs(1), Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn custom_policies_cap_at_the_configured_value() {
        let policy = ReconnectPolicy::new(Duration::from_millis(10), Duration::from_millis(50))
            .expect("policy");
        assert_eq!(
            Backoff::delay_for_attempt(policy, 10),
            Duration::from_millis(50)
        );
        let mut backoff = Backoff::new(policy);
        for _ in 0..10 {
            let delay = backoff.next_delay();
            assert!(delay >= Duration::from_millis(10));
            assert!(delay <= Duration::from_millis(50));
        }
    }
}
