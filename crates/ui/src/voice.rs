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

//! Pure voice roster, self-state, and speaking-indicator model.
//!
//! The view renders this state and emits intents. REST, gateway signaling,
//! WebRTC, and audio stay in the app and media crates. Speaking is advisory;
//! the model expires it locally so a missed `voice.speaking false` cannot leave
//! a ring on screen forever.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// How long a speaking indicator stays on without another event.
pub const SPEAKING_TTL: Duration = Duration::from_secs(1);

/// Voice session/connection state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum VoiceStatus {
    /// Not connected to a voice channel.
    #[default]
    Idle,
    /// A join request is in flight.
    Joining,
    /// The voice session is established.
    Connected,
    /// The last operation failed; the message is safe to show.
    Error {
        /// User-presentable error text.
        message: String,
    },
}

impl VoiceStatus {
    /// Builds an error status.
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
        }
    }

    /// Whether a join or connected session is active.
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Joining | Self::Connected)
    }
}

/// One voice roster participant.
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceParticipant {
    /// Member user ID.
    pub user_id: String,
    /// Display name resolved from the member list.
    pub display_name: String,
    /// Whether the member muted their own microphone.
    pub self_mute: bool,
    /// Whether the member deafened incoming audio.
    pub self_deaf: bool,
    /// Whether a moderator muted the member.
    pub server_mute: bool,
    /// Whether a moderator deafened the member.
    pub server_deaf: bool,
    /// Whether the member is publishing a camera track.
    pub self_video: bool,
    /// Whether the member is publishing a screen track.
    pub self_stream: bool,
    /// Advisory speaking indicator.
    pub speaking: bool,
    /// Per-user playback volume, clamped to 0.0–2.0.
    pub volume: f32,
}

impl VoiceParticipant {
    /// Builds a participant with neutral flags and full volume.
    pub fn new(user_id: impl Into<String>, display_name: impl Into<String>) -> Self {
        Self {
            user_id: user_id.into(),
            display_name: display_name.into(),
            self_mute: false,
            self_deaf: false,
            server_mute: false,
            server_deaf: false,
            self_video: false,
            self_stream: false,
            speaking: false,
            volume: 1.0,
        }
    }

    /// Whether audio from this member is currently suppressed.
    pub fn is_muted(&self) -> bool {
        self.self_mute || self.server_mute
    }

    /// Whether this member cannot hear other participants.
    pub fn is_deafened(&self) -> bool {
        self.self_deaf || self.server_deaf
    }
}

/// The parts of a `VoiceSession` the view needs.
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceSessionView {
    /// Joined channel.
    pub channel_id: String,
    /// Opaque session ID.
    pub session_id: String,
    /// Authenticated user ID.
    pub own_user_id: String,
    /// Local mute flag.
    pub self_mute: bool,
    /// Local deafen flag.
    pub self_deaf: bool,
    /// Local camera flag.
    pub self_video: bool,
    /// Local screen-share flag.
    pub self_stream: bool,
    /// Roster after the join.
    pub participants: Vec<VoiceParticipant>,
}

/// Voice UI state shared by the sidebar and main pane.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceModel {
    supported: bool,
    status: VoiceStatus,
    active_channel: Option<String>,
    session_id: Option<String>,
    own_user_id: Option<String>,
    self_mute: bool,
    self_deaf: bool,
    rosters: BTreeMap<String, Vec<VoiceParticipant>>,
    speaking_until: BTreeMap<String, Instant>,
}

impl VoiceModel {
    /// Creates an empty model. Voice starts hidden until a feature flag enables it.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enables or disables the voice surface.
    pub fn set_supported(&mut self, supported: bool) {
        self.supported = supported;
    }

    /// Whether the nest advertises voice.
    pub fn is_supported(&self) -> bool {
        self.supported
    }

    /// The current status.
    pub fn status(&self) -> &VoiceStatus {
        &self.status
    }

    /// The channel this client has joined or is joining.
    pub fn active_channel(&self) -> Option<&str> {
        self.active_channel.as_deref()
    }

    /// The opaque active session ID.
    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    /// The authenticated user ID.
    pub fn own_user_id(&self) -> Option<&str> {
        self.own_user_id.as_deref()
    }

    /// Whether the local microphone is muted.
    pub fn self_mute(&self) -> bool {
        self.self_mute
    }

    /// Whether the local playback is deafened.
    pub fn self_deaf(&self) -> bool {
        self.self_deaf
    }

    /// Whether a join or connected session is active.
    pub fn is_active(&self) -> bool {
        self.status.is_active()
    }

    /// One channel's roster.
    pub fn participants(&self, channel_id: &str) -> &[VoiceParticipant] {
        self.rosters
            .get(channel_id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// One channel's participant count.
    pub fn participant_count(&self, channel_id: &str) -> usize {
        self.participants(channel_id).len()
    }

    /// One participant in any roster.
    pub fn participant(&self, user_id: &str) -> Option<&VoiceParticipant> {
        self.rosters
            .values()
            .flat_map(|participants| participants.iter())
            .find(|participant| participant.user_id == user_id)
    }

    /// Sets the authenticated user ID used to recognize self events.
    pub fn set_own_user_id(&mut self, user_id: impl Into<String>) {
        self.own_user_id = Some(user_id.into());
    }

    /// Begins a join or move. Clears the previous session immediately.
    pub fn begin_join(&mut self, channel_id: impl Into<String>) {
        self.status = VoiceStatus::Joining;
        self.active_channel = Some(channel_id.into());
        self.session_id = None;
        self.self_mute = false;
        self.self_deaf = false;
    }

    /// Applies a successful `VoiceSession`.
    pub fn apply_session(
        &mut self,
        channel_id: impl Into<String>,
        session_id: impl Into<String>,
        own_user_id: impl Into<String>,
        self_mute: bool,
        self_deaf: bool,
        participants: Vec<VoiceParticipant>,
    ) {
        let channel_id = channel_id.into();
        self.status = VoiceStatus::Connected;
        self.active_channel = Some(channel_id.clone());
        self.session_id = Some(session_id.into());
        self.own_user_id = Some(own_user_id.into());
        self.self_mute = self_mute;
        self.self_deaf = self_deaf;
        self.set_roster(&channel_id, participants);
    }

    /// Marks the local session as ended after leave, disconnect, or a fatal error.
    pub fn end_session(&mut self) {
        self.status = VoiceStatus::Idle;
        self.active_channel = None;
        self.session_id = None;
        self.self_mute = false;
        self.self_deaf = false;
        self.speaking_until.clear();
        for participants in self.rosters.values_mut() {
            for participant in participants {
                participant.speaking = false;
            }
        }
    }

    /// Stores a safe operation error and ends the active session.
    pub fn fail(&mut self, message: impl Into<String>) {
        self.end_session();
        self.status = VoiceStatus::error(message);
    }

    /// Replaces one channel's roster, preserving speaking and volume by user.
    pub fn set_roster(&mut self, channel_id: &str, participants: Vec<VoiceParticipant>) {
        let existing = self.rosters.remove(channel_id).unwrap_or_default();
        let merged = participants
            .into_iter()
            .map(|mut participant| {
                if let Some(previous) = existing
                    .iter()
                    .find(|previous| previous.user_id == participant.user_id)
                {
                    participant.speaking = previous.speaking;
                    participant.volume = previous.volume;
                    if participant.display_name.is_empty() {
                        participant.display_name = previous.display_name.clone();
                    }
                }
                participant
            })
            .collect();
        self.rosters.insert(channel_id.to_owned(), merged);
    }

    /// Inserts or replaces one participant in a channel.
    pub fn upsert_participant(&mut self, channel_id: &str, mut participant: VoiceParticipant) {
        let roster = self.rosters.entry(channel_id.to_owned()).or_default();
        if let Some(existing) = roster
            .iter_mut()
            .find(|existing| existing.user_id == participant.user_id)
        {
            participant.volume = existing.volume;
            participant.speaking = existing.speaking;
            *existing = participant;
        } else {
            roster.push(participant);
        }
    }

    /// Removes one participant from a channel.
    pub fn remove_participant(&mut self, channel_id: &str, user_id: &str) {
        if let Some(roster) = self.rosters.get_mut(channel_id) {
            roster.retain(|participant| participant.user_id != user_id);
        }
        self.speaking_until.remove(user_id);
    }

    /// Removes a participant from every roster and clears self state if it is us.
    pub fn mark_left(&mut self, user_id: &str) {
        for roster in self.rosters.values_mut() {
            roster.retain(|participant| participant.user_id != user_id);
        }
        self.speaking_until.remove(user_id);
        if self.own_user_id.as_deref() == Some(user_id) {
            self.end_session();
        }
    }

    /// Applies a speaking transition and arms its local expiry.
    pub fn set_speaking(&mut self, user_id: &str, speaking: bool, now: Instant) {
        if speaking {
            self.speaking_until
                .insert(user_id.to_owned(), now + SPEAKING_TTL);
        } else {
            self.speaking_until.remove(user_id);
        }
        set_speaking_flag(&mut self.rosters, user_id, speaking);
    }

    /// Clears speaking flags whose expiry has passed.
    pub fn expire_speaking(&mut self, now: Instant) {
        let expired: Vec<String> = self
            .speaking_until
            .iter()
            .filter(|(_, until)| **until <= now)
            .map(|(user_id, _)| user_id.clone())
            .collect();
        for user_id in expired {
            self.speaking_until.remove(&user_id);
            set_speaking_flag(&mut self.rosters, &user_id, false);
        }
    }

    /// Sets the local mute flag and mirrors it on the own participant.
    pub fn set_self_mute(&mut self, muted: bool) {
        self.self_mute = muted;
        if let Some(own) = self.own_user_id.clone() {
            set_self_flag(&mut self.rosters, &own, true, muted);
        }
    }

    /// Sets the local deafen flag and mirrors it on the own participant.
    pub fn set_self_deaf(&mut self, deafened: bool) {
        self.self_deaf = deafened;
        if let Some(own) = self.own_user_id.clone() {
            set_self_flag(&mut self.rosters, &own, false, deafened);
        }
    }

    /// Refreshes display names from the member list.
    pub fn refresh_names(&mut self, names: &std::collections::BTreeMap<String, String>) {
        for roster in self.rosters.values_mut() {
            for participant in roster {
                if let Some(name) = names.get(&participant.user_id) {
                    participant.display_name = name.clone();
                }
            }
        }
    }

    /// Sets one participant's playback volume, clamped to 0.0–2.0.
    pub fn set_volume(&mut self, user_id: &str, volume: f32) {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 2.0)
        } else {
            1.0
        };
        for roster in self.rosters.values_mut() {
            if let Some(participant) = roster
                .iter_mut()
                .find(|participant| participant.user_id == user_id)
            {
                participant.volume = volume;
            }
        }
    }
}

fn set_speaking_flag(
    rosters: &mut BTreeMap<String, Vec<VoiceParticipant>>,
    user_id: &str,
    speaking: bool,
) {
    for roster in rosters.values_mut() {
        if let Some(participant) = roster
            .iter_mut()
            .find(|participant| participant.user_id == user_id)
        {
            participant.speaking = speaking;
        }
    }
}

fn set_self_flag(
    rosters: &mut BTreeMap<String, Vec<VoiceParticipant>>,
    user_id: &str,
    mute: bool,
    value: bool,
) {
    for roster in rosters.values_mut() {
        if let Some(participant) = roster
            .iter_mut()
            .find(|participant| participant.user_id == user_id)
        {
            if mute {
                participant.self_mute = value;
            } else {
                participant.self_deaf = value;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHANNEL: &str = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const OTHER_CHANNEL: &str = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAW";
    const USER: &str = "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const OTHER: &str = "usr_01ARZ3NDEKTSV4RRFFQ69G5FAW";

    fn participant(user: &str, name: &str) -> VoiceParticipant {
        VoiceParticipant::new(user, name)
    }

    #[test]
    fn roster_upserts_removes_and_keeps_volume() {
        let mut voice = VoiceModel::new();
        voice.set_supported(true);
        voice.set_roster(
            CHANNEL,
            vec![participant(USER, "Ada"), participant(OTHER, "Grace")],
        );
        assert_eq!(voice.participant_count(CHANNEL), 2);
        voice.set_volume(OTHER, 1.8);

        let mut updated = participant(OTHER, "Grace");
        updated.self_mute = true;
        voice.upsert_participant(CHANNEL, updated);
        assert_eq!(voice.participant_count(CHANNEL), 2);
        let other = voice.participant(OTHER).expect("participant");
        assert!(other.self_mute);
        assert!((other.volume - 1.8).abs() < f32::EPSILON);

        voice.remove_participant(CHANNEL, OTHER);
        assert_eq!(voice.participant_count(CHANNEL), 1);
        assert!(voice.participant(OTHER).is_none());
    }

    #[test]
    fn move_and_leave_clear_the_old_session() {
        let mut voice = VoiceModel::new();
        voice.begin_join(CHANNEL);
        voice.apply_session(
            CHANNEL,
            "test-only-voice-session-0001",
            USER,
            false,
            false,
            vec![participant(USER, "Ada")],
        );
        assert_eq!(voice.status(), &VoiceStatus::Connected);
        assert_eq!(voice.active_channel(), Some(CHANNEL));

        voice.begin_join(OTHER_CHANNEL);
        assert_eq!(voice.status(), &VoiceStatus::Joining);
        assert_eq!(voice.active_channel(), Some(OTHER_CHANNEL));
        assert!(voice.session_id().is_none());

        voice.mark_left(USER);
        assert_eq!(voice.status(), &VoiceStatus::Idle);
        assert!(voice.active_channel().is_none());
    }

    #[test]
    fn speaking_expires_and_ignores_unknown_users() {
        let now = Instant::now();
        let mut voice = VoiceModel::new();
        voice.set_roster(CHANNEL, vec![participant(USER, "Ada")]);
        voice.set_speaking(USER, true, now);
        assert!(voice.participant(USER).expect("self").speaking);
        voice.set_speaking("usr_01ARZ3NDEKTSV4RRFFQ69G5FAX", true, now);
        voice.expire_speaking(now + SPEAKING_TTL / 2);
        assert!(voice.participant(USER).expect("self").speaking);
        voice.expire_speaking(now + SPEAKING_TTL);
        assert!(!voice.participant(USER).expect("self").speaking);
    }

    #[test]
    fn self_flags_mirror_onto_the_own_participant() {
        let mut voice = VoiceModel::new();
        voice.apply_session(
            CHANNEL,
            "test-only-voice-session-0001",
            USER,
            false,
            false,
            vec![participant(USER, "Ada")],
        );
        voice.set_self_mute(true);
        voice.set_self_deaf(true);
        assert!(voice.self_mute());
        assert!(voice.self_deaf());
        let own = voice.participant(USER).expect("self");
        assert!(own.self_mute);
        assert!(own.self_deaf);
        assert!(own.is_muted());
        assert!(own.is_deafened());
    }

    #[test]
    fn volume_is_clamped_and_non_finite_values_reset() {
        let mut voice = VoiceModel::new();
        voice.set_roster(CHANNEL, vec![participant(USER, "Ada")]);
        voice.set_volume(USER, 5.0);
        assert_eq!(voice.participant(USER).expect("self").volume, 2.0);
        voice.set_volume(USER, -1.0);
        assert_eq!(voice.participant(USER).expect("self").volume, 0.0);
        voice.set_volume(USER, f32::NAN);
        assert_eq!(voice.participant(USER).expect("self").volume, 1.0);
    }

    #[test]
    fn errors_end_the_session_and_feature_gating_is_explicit() {
        let mut voice = VoiceModel::new();
        assert!(!voice.is_supported());
        voice.set_supported(true);
        assert!(voice.is_supported());
        voice.fail("Voice is unavailable.");
        assert!(matches!(voice.status(), VoiceStatus::Error { .. }));
        assert!(!voice.is_active());
    }
}
