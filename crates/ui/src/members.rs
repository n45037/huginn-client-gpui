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

//! Pure member, role, presence, and typing state.
//!
//! The view renders this model and never performs I/O. Presence and typing are
//! advisory: an unknown presence status is preserved rather than treated as an
//! error, and typing entries expire against a caller-supplied clock so the
//! rules stay deterministic in tests.

use std::collections::{BTreeMap, HashMap};

use time::{format_description::well_known::Rfc3339, OffsetDateTime};

/// Presence state shown beside a member.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    /// Connected and active.
    Online,
    /// Connected but idle.
    Idle,
    /// Do not disturb.
    Dnd,
    /// Not connected; also the default when no event was received.
    #[default]
    Offline,
    /// A status this client version does not know.
    Unknown(String),
}

impl Presence {
    /// Parses a wire status. Unknown values are preserved.
    pub fn parse(value: &str) -> Self {
        match value {
            "online" => Self::Online,
            "idle" => Self::Idle,
            "dnd" => Self::Dnd,
            "offline" => Self::Offline,
            other => Self::Unknown(other.to_owned()),
        }
    }

    /// Human-readable status.
    pub fn label(&self) -> &str {
        match self {
            Self::Online => "Online",
            Self::Idle => "Idle",
            Self::Dnd => "Do not disturb",
            Self::Offline => "Offline",
            Self::Unknown(value) => value,
        }
    }

    /// Whether the member belongs in the online group.
    pub fn is_online(&self) -> bool {
        matches!(self, Self::Online | Self::Idle | Self::Dnd)
    }

    /// Whether the status is known.
    pub fn is_known(&self) -> bool {
        !matches!(self, Self::Unknown(_))
    }
}

/// A member of the nest, as received from REST or a gateway event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberProfile {
    /// User ID with the `usr_` prefix.
    pub user_id: String,
    /// Account display name.
    pub display_name: String,
    /// Per-nest nickname, or null when unset.
    pub nickname: Option<String>,
    /// Avatar URL, or null when unset.
    pub avatar_url: Option<String>,
    /// Assigned role IDs.
    pub roles: Vec<String>,
    /// Join timestamp, RFC 3339.
    pub joined_at: String,
    /// Active timeout end, or null.
    pub timeout_until: Option<String>,
    /// Whether the member owns the nest.
    pub is_owner: bool,
}

impl MemberProfile {
    /// Nickname first, then the account display name.
    pub fn label(&self) -> &str {
        self.nickname
            .as_deref()
            .unwrap_or(self.display_name.as_str())
    }
}

/// A nest role used for display grouping and colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleInfo {
    /// Role ID with the `role_` prefix.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `#RRGGBB` color, or null.
    pub color: Option<String>,
    /// Display position; higher roles sort first.
    pub position: u32,
    /// Whether the role is hoisted.
    pub hoist: bool,
    /// Whether this is the default role.
    pub is_default: bool,
}

/// One resolved member row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberRow {
    /// Member data.
    pub member: MemberProfile,
    /// Current presence.
    pub presence: Presence,
    /// Highest-position role color, if any.
    pub color: Option<String>,
}

/// A titled group of member rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberGroup {
    /// Group heading.
    pub label: &'static str,
    /// Rows ordered by role position then name.
    pub members: Vec<MemberRow>,
}

/// One unexpired typing entry.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TypingEntry {
    user_id: String,
    expires_at: String,
}

/// Cached member, role, presence, and typing state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MembersState {
    members: BTreeMap<String, MemberProfile>,
    roles: BTreeMap<String, RoleInfo>,
    presence: HashMap<String, Presence>,
    typing: HashMap<String, Vec<TypingEntry>>,
}

impl MembersState {
    /// Builds an empty state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether any member has been loaded.
    pub fn has_members(&self) -> bool {
        !self.members.is_empty()
    }

    /// Number of loaded members.
    pub fn member_count(&self) -> usize {
        self.members.len()
    }

    /// Replaces all members while preserving presence and typing for members
    /// that still exist.
    pub fn set_members(&mut self, members: Vec<MemberProfile>) {
        let mut next = BTreeMap::new();
        for member in members {
            next.insert(member.user_id.clone(), member);
        }
        self.presence
            .retain(|user_id, _| next.contains_key(user_id));
        for entries in self.typing.values_mut() {
            entries.retain(|entry| next.contains_key(&entry.user_id));
        }
        self.members = next;
    }

    /// Inserts or replaces a member.
    pub fn upsert_member(&mut self, member: MemberProfile) {
        self.members.insert(member.user_id.clone(), member);
    }

    /// Removes a member and their presence and typing entries.
    pub fn remove_member(&mut self, user_id: &str) {
        self.members.remove(user_id);
        self.presence.remove(user_id);
        for entries in self.typing.values_mut() {
            entries.retain(|entry| entry.user_id != user_id);
        }
    }

    /// Looks up a member.
    pub fn member(&self, user_id: &str) -> Option<&MemberProfile> {
        self.members.get(user_id)
    }

    /// Members in stable user-ID order.
    pub fn members(&self) -> impl Iterator<Item = &MemberProfile> {
        self.members.values()
    }

    /// Replaces all roles.
    pub fn set_roles(&mut self, roles: Vec<RoleInfo>) {
        self.roles = roles
            .into_iter()
            .map(|role| (role.id.clone(), role))
            .collect();
    }

    /// Inserts or replaces a role.
    pub fn upsert_role(&mut self, role: RoleInfo) {
        self.roles.insert(role.id.clone(), role);
    }

    /// Removes a role and strips it from every member.
    pub fn remove_role(&mut self, role_id: &str) {
        self.roles.remove(role_id);
        for member in self.members.values_mut() {
            member.roles.retain(|id| id != role_id);
        }
    }

    /// Looks up a role.
    pub fn role(&self, role_id: &str) -> Option<&RoleInfo> {
        self.roles.get(role_id)
    }

    /// Roles ordered by descending position.
    pub fn roles(&self) -> Vec<&RoleInfo> {
        let mut roles: Vec<_> = self.roles.values().collect();
        roles.sort_by(|left, right| {
            right
                .position
                .cmp(&left.position)
                .then_with(|| left.name.cmp(&right.name))
                .then_with(|| left.id.cmp(&right.id))
        });
        roles
    }

    /// Replaces a member's presence. A later event always wins.
    pub fn set_presence(&mut self, user_id: impl Into<String>, status: Presence) {
        self.presence.insert(user_id.into(), status);
    }

    /// A member's presence; no event means offline.
    pub fn presence(&self, user_id: &str) -> Presence {
        self.presence
            .get(user_id)
            .cloned()
            .unwrap_or(Presence::Offline)
    }

    /// Clears every presence after a full resync. Members default to offline
    /// until the gateway resends their status.
    pub fn clear_presence(&mut self) {
        self.presence.clear();
    }

    /// Highest-position role color for a member.
    pub fn role_color(&self, member: &MemberProfile) -> Option<String> {
        self.top_role(member)
            .and_then(|role| role.color.clone())
            .or_else(|| {
                member
                    .roles
                    .iter()
                    .filter_map(|id| self.roles.get(id))
                    .filter(|role| role.color.is_some())
                    .max_by_key(|role| (role.position, role.id.clone()))
                    .and_then(|role| role.color.clone())
            })
    }

    /// Highest-position assigned role.
    pub fn top_role(&self, member: &MemberProfile) -> Option<&RoleInfo> {
        member
            .roles
            .iter()
            .filter_map(|id| self.roles.get(id))
            .max_by(|left, right| {
                left.position
                    .cmp(&right.position)
                    .then_with(|| right.id.cmp(&left.id))
            })
    }

    /// Roles assigned to a member, highest position first.
    pub fn member_roles(&self, member: &MemberProfile) -> Vec<&RoleInfo> {
        let mut roles: Vec<_> = member
            .roles
            .iter()
            .filter_map(|id| self.roles.get(id))
            .collect();
        roles.sort_by(|left, right| {
            right
                .position
                .cmp(&left.position)
                .then_with(|| left.name.cmp(&right.name))
        });
        roles
    }

    /// Resolved rows grouped as online, unknown, and offline.
    pub fn groups(&self) -> Vec<MemberGroup> {
        let mut online = Vec::new();
        let mut unknown = Vec::new();
        let mut offline = Vec::new();
        for member in self.members.values() {
            let presence = self.presence(&member.user_id);
            let row = MemberRow {
                color: self.role_color(member),
                presence: presence.clone(),
                member: member.clone(),
            };
            match presence {
                Presence::Online | Presence::Idle | Presence::Dnd => online.push(row),
                Presence::Unknown(_) => unknown.push(row),
                Presence::Offline => offline.push(row),
            }
        }
        for rows in [&mut online, &mut unknown, &mut offline] {
            rows.sort_by(|left, right| {
                let left_position = self
                    .top_role(&left.member)
                    .map(|role| role.position)
                    .unwrap_or(0);
                let right_position = self
                    .top_role(&right.member)
                    .map(|role| role.position)
                    .unwrap_or(0);
                right_position
                    .cmp(&left_position)
                    .then_with(|| {
                        left.member
                            .label()
                            .to_lowercase()
                            .cmp(&right.member.label().to_lowercase())
                    })
                    .then_with(|| left.member.user_id.cmp(&right.member.user_id))
            });
        }
        let mut groups = Vec::new();
        for (label, rows) in [
            ("Online", online),
            ("Unknown", unknown),
            ("Offline", offline),
        ] {
            if !rows.is_empty() {
                groups.push(MemberGroup {
                    label,
                    members: rows,
                });
            }
        }
        groups
    }

    /// Records a typing event. Returns false when the event is expired or its
    /// timestamp is malformed.
    pub fn apply_typing(
        &mut self,
        channel_id: &str,
        user_id: impl Into<String>,
        expires_at: &str,
        now: OffsetDateTime,
    ) -> bool {
        let Ok(expiry) = OffsetDateTime::parse(expires_at, &Rfc3339) else {
            return false;
        };
        if expiry <= now {
            return false;
        }
        let user_id = user_id.into();
        let entries = self.typing.entry(channel_id.to_owned()).or_default();
        if let Some(existing) = entries.iter_mut().find(|entry| entry.user_id == user_id) {
            let existing_expiry =
                OffsetDateTime::parse(&existing.expires_at, &Rfc3339).unwrap_or(expiry);
            if existing_expiry >= expiry {
                return false;
            }
            existing.expires_at = expires_at.to_owned();
        } else {
            entries.push(TypingEntry {
                user_id,
                expires_at: expires_at.to_owned(),
            });
        }
        true
    }

    /// Removes expired typing entries. Returns whether anything changed.
    pub fn expire_typing(&mut self, now: OffsetDateTime) -> bool {
        let mut changed = false;
        for entries in self.typing.values_mut() {
            let before = entries.len();
            entries.retain(|entry| {
                OffsetDateTime::parse(&entry.expires_at, &Rfc3339).is_ok_and(|expiry| expiry > now)
            });
            changed |= entries.len() != before;
        }
        self.typing.retain(|_, entries| !entries.is_empty());
        changed
    }

    /// Clears every typing entry after a full resync.
    pub fn clear_typing(&mut self) {
        self.typing.clear();
    }

    /// Unexpired typing user IDs for a channel, sorted by name.
    pub fn typing_users(&self, channel_id: &str, now: OffsetDateTime) -> Vec<String> {
        let mut users: Vec<_> = self
            .typing
            .get(channel_id)
            .into_iter()
            .flatten()
            .filter(|entry| {
                OffsetDateTime::parse(&entry.expires_at, &Rfc3339).is_ok_and(|expiry| expiry > now)
            })
            .map(|entry| entry.user_id.clone())
            .collect();
        users.sort_by_key(|user_id| {
            self.members
                .get(user_id)
                .map(|member| member.label().to_lowercase())
                .unwrap_or_else(|| user_id.clone())
        });
        users.dedup();
        users
    }

    /// The one-line typing label for a channel.
    pub fn typing_label(&self, channel_id: &str, now: OffsetDateTime) -> Option<String> {
        self.typing_label_for(&self.typing_users(channel_id, now))
    }

    /// The one-line typing label for an already-filtered user list.
    pub fn typing_label_for(&self, users: &[String]) -> Option<String> {
        let mut users: Vec<&String> = users.iter().collect();
        users.sort_by_key(|user_id| self.typing_name(user_id).to_lowercase());
        users.dedup();
        match users.as_slice() {
            [] => None,
            [one] => Some(format!("{} is typing…", self.typing_name(one))),
            [one, two] => Some(format!(
                "{} and {} are typing…",
                self.typing_name(one),
                self.typing_name(two)
            )),
            _ => Some("Several people are typing…".to_owned()),
        }
    }

    fn typing_name(&self, user_id: &str) -> String {
        self.members
            .get(user_id)
            .map(|member| member.label().to_owned())
            .unwrap_or_else(|| "Someone".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn now() -> OffsetDateTime {
        OffsetDateTime::parse("2026-12-09T12:00:00.000Z", &Rfc3339).expect("time")
    }

    fn member(id: &str, name: &str, roles: &[&str]) -> MemberProfile {
        MemberProfile {
            user_id: id.to_owned(),
            display_name: name.to_owned(),
            nickname: None,
            avatar_url: None,
            roles: roles.iter().map(|role| (*role).to_owned()).collect(),
            joined_at: "2026-12-09T12:00:00.000Z".to_owned(),
            timeout_until: None,
            is_owner: false,
        }
    }

    fn role(id: &str, name: &str, color: Option<&str>, position: u32) -> RoleInfo {
        RoleInfo {
            id: id.to_owned(),
            name: name.to_owned(),
            color: color.map(str::to_owned),
            position,
            hoist: false,
            is_default: false,
        }
    }

    #[test]
    fn members_upsert_and_remove_without_duplicates() {
        let mut state = MembersState::new();
        state.set_members(vec![
            member("usr_1", "Ada", &[]),
            member("usr_2", "Grace", &[]),
        ]);
        assert_eq!(state.member_count(), 2);

        state.upsert_member(member("usr_1", "Ada Lovelace", &[]));
        assert_eq!(state.member_count(), 2);
        assert_eq!(
            state.member("usr_1").expect("member").label(),
            "Ada Lovelace"
        );

        state.set_presence("usr_1", Presence::Online);
        state.apply_typing("chn_1", "usr_1", "2026-12-09T12:00:10.000Z", now());
        state.remove_member("usr_1");
        assert!(state.member("usr_1").is_none());
        assert_eq!(state.presence("usr_1"), Presence::Offline);
        assert!(state.typing_users("chn_1", now()).is_empty());
    }

    #[test]
    fn role_color_uses_the_highest_colored_role() {
        let mut state = MembersState::new();
        state.set_roles(vec![
            role("role_low", "Low", Some("#111111"), 1),
            role("role_high", "High", None, 10),
            role("role_mid", "Mid", Some("#333333"), 5),
        ]);
        let member = member("usr_1", "Ada", &["role_low", "role_high", "role_mid"]);
        state.upsert_member(member.clone());
        assert_eq!(state.role_color(&member).as_deref(), Some("#333333"));
        assert_eq!(
            state.top_role(&member).map(|role| role.name.as_str()),
            Some("High")
        );

        state.remove_role("role_mid");
        let member = state.member("usr_1").expect("member");
        assert_eq!(state.role_color(member).as_deref(), Some("#111111"));
        assert!(!member.roles.contains(&"role_mid".to_owned()));
    }

    #[test]
    fn groups_split_online_unknown_and_offline_and_sort_by_role() {
        let mut state = MembersState::new();
        state.set_roles(vec![
            role("role_mod", "Moderator", None, 10),
            role("role_member", "Member", None, 1),
        ]);
        state.set_members(vec![
            member("usr_1", "Zoe", &["role_member"]),
            member("usr_2", "Ada", &["role_mod"]),
            member("usr_3", "Grace", &[]),
            member("usr_4", "Linus", &[]),
        ]);
        state.set_presence("usr_1", Presence::Online);
        state.set_presence("usr_2", Presence::Online);
        state.set_presence("usr_3", Presence::parse("away"));
        state.set_presence("usr_3", Presence::Unknown("away".to_owned()));

        let groups = state.groups();
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].label, "Online");
        assert_eq!(
            groups[0]
                .members
                .iter()
                .map(|row| row.member.label())
                .collect::<Vec<_>>(),
            vec!["Ada", "Zoe"]
        );
        assert_eq!(groups[1].label, "Unknown");
        assert_eq!(groups[2].label, "Offline");
        assert_eq!(groups[2].members[0].presence, Presence::Offline);
    }

    #[test]
    fn presence_replacement_and_unknown_statuses_are_preserved() {
        let mut state = MembersState::new();
        state.upsert_member(member("usr_1", "Ada", &[]));
        assert_eq!(state.presence("usr_1"), Presence::Offline);

        state.set_presence("usr_1", Presence::Online);
        state.set_presence("usr_1", Presence::Idle);
        assert_eq!(state.presence("usr_1"), Presence::Idle);
        state.set_presence("usr_1", Presence::parse("in_voice"));
        assert_eq!(
            state.presence("usr_1"),
            Presence::Unknown("in_voice".to_owned())
        );
        assert!(!state.presence("usr_1").is_known());
        assert!(!state.presence("usr_1").is_online());

        state.clear_presence();
        assert_eq!(state.presence("usr_1"), Presence::Offline);
    }

    #[test]
    fn set_members_preserves_presence_for_survivors() {
        let mut state = MembersState::new();
        state.set_members(vec![member("usr_1", "Ada", &[])]);
        state.set_presence("usr_1", Presence::Online);
        state.set_members(vec![member("usr_1", "Ada", &[])]);
        assert_eq!(state.presence("usr_1"), Presence::Online);
        state.set_members(vec![]);
        assert_eq!(state.presence("usr_1"), Presence::Offline);
    }

    #[test]
    fn typing_expires_and_ignores_stale_or_older_events() {
        let mut state = MembersState::new();
        state.set_members(vec![
            member("usr_1", "Ada", &[]),
            member("usr_2", "Grace", &[]),
        ]);
        let expiry = "2026-12-09T12:00:10.000Z";

        assert!(state.apply_typing("chn_1", "usr_1", expiry, now()));
        assert_eq!(
            state.typing_label("chn_1", now()).as_deref(),
            Some("Ada is typing…")
        );

        assert!(state.apply_typing("chn_1", "usr_2", expiry, now()));
        assert_eq!(
            state.typing_label("chn_1", now()).as_deref(),
            Some("Ada and Grace are typing…")
        );

        assert!(!state.apply_typing("chn_1", "usr_1", "2026-12-09T11:59:59.000Z", now()));
        assert!(!state.apply_typing("chn_1", "usr_1", "2026-12-09T12:00:05.000Z", now()));
        assert!(state.apply_typing("chn_1", "usr_1", "2026-12-09T12:00:20.000Z", now()));

        assert!(state
            .typing_users("chn_1", now())
            .contains(&"usr_1".to_owned()));
        assert!(state.expire_typing(now() + Duration::seconds(15)));
        assert_eq!(
            state
                .typing_label("chn_1", now() + Duration::seconds(15))
                .as_deref(),
            Some("Ada is typing…")
        );
        assert!(state.expire_typing(now() + Duration::seconds(25)));
        assert!(state
            .typing_label("chn_1", now() + Duration::seconds(25))
            .is_none());
    }

    #[test]
    fn typing_label_summarizes_three_or_more_users() {
        let mut state = MembersState::new();
        state.set_members(vec![
            member("usr_1", "Ada", &[]),
            member("usr_2", "Grace", &[]),
            member("usr_3", "Linus", &[]),
        ]);
        let expiry = "2026-12-09T12:00:10.000Z";
        for user in ["usr_1", "usr_2", "usr_3"] {
            state.apply_typing("chn_1", user, expiry, now());
        }
        assert_eq!(
            state.typing_label("chn_1", now()).as_deref(),
            Some("Several people are typing…")
        );
        state.clear_typing();
        assert!(state.typing_label("chn_1", now()).is_none());
    }

    #[test]
    fn unknown_typing_users_use_a_safe_label() {
        let mut state = MembersState::new();
        state.apply_typing("chn_1", "usr_unknown", "2026-12-09T12:00:10.000Z", now());
        assert_eq!(
            state.typing_label("chn_1", now()).as_deref(),
            Some("Someone is typing…")
        );
    }
}
