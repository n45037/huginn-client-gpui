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

//! Ordered dispatch sequence tracking.
//!
//! Dispatches are applied exactly in sequence order. Duplicates are ignored;
//! a gap stops application and requires a resume or a REST resync.

/// What to do with an incoming dispatch sequence number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequenceVerdict {
    /// Apply the event and advance the gate.
    Apply,
    /// The sequence was already seen; ignore it.
    Duplicate,
    /// An event is missing; do not apply this one.
    Gap {
        /// The sequence this connection expected next.
        expected: u64,
    },
}

/// Tracks the next dispatch sequence to apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SequenceGate {
    expected: u64,
    last_processed: u64,
}

impl SequenceGate {
    /// Builds the gate after `READY`.
    ///
    /// A resumed session continues after the last acknowledged sequence. A
    /// fresh session starts after the server's current `last_seq`; state before
    /// that point must be refetched through REST.
    pub fn after_ready(last_seq: u64, resumed: bool, last_acknowledged: u64) -> Self {
        let last_processed = if resumed {
            last_acknowledged.min(last_seq)
        } else {
            last_seq
        };
        Self {
            expected: last_processed.saturating_add(1),
            last_processed,
        }
    }

    /// The sequence expected next.
    pub fn expected(&self) -> u64 {
        self.expected
    }

    /// The highest sequence applied through this gate.
    pub fn last_processed(&self) -> u64 {
        self.last_processed
    }

    /// Classifies an incoming sequence.
    pub fn observe(&mut self, seq: u64) -> SequenceVerdict {
        if seq < self.expected {
            return SequenceVerdict::Duplicate;
        }
        if seq > self.expected {
            return SequenceVerdict::Gap {
                expected: self.expected,
            };
        }
        self.last_processed = seq;
        self.expected = seq.saturating_add(1);
        SequenceVerdict::Apply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_ready_starts_after_the_server_sequence() {
        let mut gate = SequenceGate::after_ready(42, false, 0);
        assert_eq!(gate.last_processed(), 42);
        assert_eq!(gate.expected(), 43);
        assert_eq!(gate.observe(43), SequenceVerdict::Apply);
        assert_eq!(gate.last_processed(), 43);
        assert_eq!(gate.expected(), 44);
    }

    #[test]
    fn resumed_ready_starts_after_the_acknowledged_sequence() {
        let mut gate = SequenceGate::after_ready(100, true, 42);
        assert_eq!(gate.last_processed(), 42);
        assert_eq!(gate.expected(), 43);
        assert_eq!(gate.observe(43), SequenceVerdict::Apply);
    }

    #[test]
    fn resumed_ack_is_clamped_to_the_server_sequence() {
        let gate = SequenceGate::after_ready(10, true, 99);
        assert_eq!(gate.last_processed(), 10);
        assert_eq!(gate.expected(), 11);
    }

    #[test]
    fn duplicates_and_old_sequences_are_ignored() {
        let mut gate = SequenceGate::after_ready(0, false, 0);
        assert_eq!(gate.observe(0), SequenceVerdict::Duplicate);
        assert_eq!(gate.observe(1), SequenceVerdict::Apply);
        assert_eq!(gate.observe(1), SequenceVerdict::Duplicate);
        assert_eq!(gate.observe(0), SequenceVerdict::Duplicate);
        assert_eq!(gate.last_processed(), 1);
    }

    #[test]
    fn gaps_do_not_advance_the_gate() {
        let mut gate = SequenceGate::after_ready(0, false, 0);
        assert_eq!(gate.observe(3), SequenceVerdict::Gap { expected: 1 });
        assert_eq!(gate.expected(), 1);
        assert_eq!(gate.last_processed(), 0);
        assert_eq!(gate.observe(1), SequenceVerdict::Apply);
    }
}
