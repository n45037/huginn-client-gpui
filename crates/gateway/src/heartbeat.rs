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

//! Client-side liveness watchdog for server heartbeats.
//!
//! The gateway sends heartbeats on its advertised interval. If nothing arrives
//! for one interval plus one timeout, the connection is considered dead and the
//! client reconnects with resume.

use std::time::{Duration, Instant};

/// Tracks the last time the server sent any frame.
#[derive(Clone, Copy, Debug)]
pub struct HeartbeatWatchdog {
    interval: Duration,
    timeout: Duration,
    last_activity: Instant,
}

impl HeartbeatWatchdog {
    /// Starts the watchdog at `now`.
    pub fn new(interval: Duration, timeout: Duration, now: Instant) -> Self {
        Self {
            interval,
            timeout,
            last_activity: now,
        }
    }

    /// The configured server heartbeat interval.
    pub fn interval(&self) -> Duration {
        self.interval
    }

    /// The configured acknowledgement timeout.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Records activity from the server.
    pub fn refresh(&mut self, now: Instant) {
        self.last_activity = now;
    }

    /// When the connection becomes stale.
    pub fn deadline(&self) -> Instant {
        self.last_activity + self.interval + self.timeout
    }

    /// Whether the connection is stale at `now`.
    pub fn is_expired(&self, now: Instant) -> bool {
        now >= self.deadline()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_watchdog_is_alive() {
        let now = Instant::now();
        let watchdog =
            HeartbeatWatchdog::new(Duration::from_secs(45), Duration::from_secs(30), now);
        assert!(!watchdog.is_expired(now));
        assert_eq!(watchdog.interval(), Duration::from_secs(45));
        assert_eq!(watchdog.timeout(), Duration::from_secs(30));
        assert_eq!(watchdog.deadline(), now + Duration::from_secs(75));
    }

    #[test]
    fn activity_extends_the_deadline() {
        let start = Instant::now();
        let mut watchdog =
            HeartbeatWatchdog::new(Duration::from_millis(50), Duration::from_millis(50), start);
        let later = start + Duration::from_millis(40);
        watchdog.refresh(later);
        assert_eq!(watchdog.deadline(), later + Duration::from_millis(100));
        assert!(!watchdog.is_expired(later + Duration::from_millis(99)));
        assert!(watchdog.is_expired(later + Duration::from_millis(100)));
    }

    #[test]
    fn expiration_is_inclusive_at_the_deadline() {
        let start = Instant::now();
        let watchdog =
            HeartbeatWatchdog::new(Duration::from_millis(10), Duration::from_millis(10), start);
        assert!(!watchdog.is_expired(start + Duration::from_millis(19)));
        assert!(watchdog.is_expired(start + Duration::from_millis(20)));
    }
}
