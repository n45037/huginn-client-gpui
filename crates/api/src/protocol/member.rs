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

//! Member, role, presence, and typing wire types.

use serde::{Deserialize, Serialize};

use super::{chat::PageInfo, common::Timestamp, user::UserSummary};
use crate::{
    error::ApiError,
    validation::{is_channel_id, is_permission_text, is_role_color, is_role_id, is_user_id},
};

/// A user's membership in one nest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// Public user summary.
    pub user: UserSummary,
    /// Per-nest nickname, or null when unset.
    pub nickname: Option<String>,
    /// Join timestamp.
    pub joined_at: Timestamp,
    /// Assigned role IDs.
    pub roles: Vec<String>,
    /// End of an active moderation timeout, or null.
    pub timeout_until: Option<Timestamp>,
    /// Whether this member owns the nest.
    pub is_owner: bool,
}

impl Member {
    /// Rejects malformed member objects before they reach the cache or UI.
    pub fn validate(&self) -> Result<(), ApiError> {
        self.user.validate()?;
        if let Some(nickname) = &self.nickname {
            let count = nickname.chars().count();
            if !(1..=64).contains(&count) {
                return Err(ApiError::Decode("member.nickname is invalid".to_owned()));
            }
        }
        self.joined_at
            .parse()
            .map_err(|_| ApiError::Decode("member.joined_at is invalid".to_owned()))?;
        if let Some(timeout) = &self.timeout_until {
            timeout
                .parse()
                .map_err(|_| ApiError::Decode("member.timeout_until is invalid".to_owned()))?;
        }
        let mut seen = Vec::with_capacity(self.roles.len());
        for role in &self.roles {
            if !is_role_id(role) {
                return Err(ApiError::Decode(
                    "member.roles contains an invalid ID".to_owned(),
                ));
            }
            if seen.contains(&role) {
                return Err(ApiError::Decode(
                    "member.roles contains a duplicate".to_owned(),
                ));
            }
            seen.push(role);
        }
        Ok(())
    }

    /// The name rendered for this member: nickname first, then display name.
    pub fn display_label(&self) -> &str {
        self.nickname
            .as_deref()
            .unwrap_or(self.user.display_name.as_str())
    }
}

/// A nest role. Assignment is read-only in v1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    /// Role ID with the `role_` prefix.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Display color as `#RRGGBB`, or null.
    pub color: Option<String>,
    /// Opaque unsigned 64-bit permission bitfield.
    pub permissions: String,
    /// Ordering position; higher roles display first.
    pub position: u32,
    /// Whether members with this role are grouped separately.
    pub hoist: bool,
    /// Whether members may mention this role.
    pub mentionable: bool,
    /// True only for the default `@everyone` role.
    pub is_default: bool,
    /// Creation timestamp.
    pub created_at: Timestamp,
}

impl Role {
    /// Rejects malformed role objects before they reach the cache or UI.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_role_id(&self.id) {
            return Err(ApiError::Decode("role.id is invalid".to_owned()));
        }
        if !(1..=100).contains(&self.name.chars().count()) {
            return Err(ApiError::Decode("role.name is invalid".to_owned()));
        }
        if self
            .color
            .as_ref()
            .is_some_and(|color| !is_role_color(color))
        {
            return Err(ApiError::Decode("role.color is invalid".to_owned()));
        }
        if !is_permission_text(&self.permissions) {
            return Err(ApiError::Decode("role.permissions is invalid".to_owned()));
        }
        if self.position > 1000 {
            return Err(ApiError::Decode("role.position is invalid".to_owned()));
        }
        self.created_at
            .parse()
            .map_err(|_| ApiError::Decode("role.created_at is invalid".to_owned()))?;
        Ok(())
    }
}

/// `GET /api/v1/nest/members` response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberListResponse {
    /// Members ordered by join time.
    pub items: Vec<Member>,
    /// Cursor metadata.
    pub page: PageInfo,
}

impl MemberListResponse {
    /// Validates every member and the cursor envelope.
    pub fn validate(&self) -> Result<(), ApiError> {
        self.page.validate()?;
        for member in &self.items {
            member.validate()?;
        }
        Ok(())
    }
}

/// `GET /api/v1/nest/roles` response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleListResponse {
    /// Roles ordered by descending position.
    pub items: Vec<Role>,
    /// Cursor metadata.
    pub page: PageInfo,
}

impl RoleListResponse {
    /// Validates every role and the cursor envelope.
    pub fn validate(&self) -> Result<(), ApiError> {
        self.page.validate()?;
        for role in &self.items {
            role.validate()?;
        }
        Ok(())
    }
}

/// `member.remove` payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberRemoveEvent {
    /// Removed user ID.
    pub user_id: String,
}

impl MemberRemoveEvent {
    /// Rejects a malformed user ID.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_user_id(&self.user_id) {
            return Err(ApiError::Decode(
                "member.remove user_id is invalid".to_owned(),
            ));
        }
        Ok(())
    }
}

/// `role.delete` payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleDeleteEvent {
    /// Deleted role ID.
    pub role_id: String,
}

impl RoleDeleteEvent {
    /// Rejects a malformed role ID.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_role_id(&self.role_id) {
            return Err(ApiError::Decode(
                "role.delete role_id is invalid".to_owned(),
            ));
        }
        Ok(())
    }
}

/// `presence.update` payload. The status value is intentionally open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceUpdateEvent {
    /// User whose presence changed.
    pub user_id: String,
    /// Presence status such as `online`, `idle`, `dnd`, or `offline`.
    pub status: String,
}

impl PresenceUpdateEvent {
    /// Rejects malformed IDs and statuses.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_user_id(&self.user_id) {
            return Err(ApiError::Decode(
                "presence.update user_id is invalid".to_owned(),
            ));
        }
        if !crate::validation::is_presence_status(&self.status) {
            return Err(ApiError::Decode(
                "presence.update status is invalid".to_owned(),
            ));
        }
        Ok(())
    }
}

/// `typing.start` payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypingStartEvent {
    /// Channel where the member is typing.
    pub channel_id: String,
    /// Typing member.
    pub user_id: String,
    /// Server time after which the indicator must be removed.
    pub expires_at: Timestamp,
}

impl TypingStartEvent {
    /// Rejects malformed IDs and timestamps. Expiry is checked by the caller
    /// against its own clock.
    pub fn validate(&self) -> Result<(), ApiError> {
        if !is_channel_id(&self.channel_id) {
            return Err(ApiError::Decode(
                "typing.start channel_id is invalid".to_owned(),
            ));
        }
        if !is_user_id(&self.user_id) {
            return Err(ApiError::Decode(
                "typing.start user_id is invalid".to_owned(),
            ));
        }
        self.expires_at
            .parse()
            .map_err(|_| ApiError::Decode("typing.start expires_at is invalid".to_owned()))?;
        Ok(())
    }

    /// Whether this indicator has already expired at `now`.
    pub fn is_expired(&self, now: time::OffsetDateTime) -> bool {
        self.expires_at.is_past(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use time::{format_description::well_known::Rfc3339, OffsetDateTime};

    fn member_json() -> Value {
        json!({
            "user": {
                "id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "display_name": "Ada Example",
                "avatar_url": null,
                "created_at": "2026-12-08T12:00:00.000Z"
            },
            "nickname": "Ada",
            "joined_at": "2026-12-08T12:00:00.000Z",
            "roles": ["role_01ARZ3NDEKTSV4RRFFQ69G5FAV"],
            "timeout_until": null,
            "is_owner": false
        })
    }

    fn role_json() -> Value {
        json!({
            "id": "role_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "name": "Moderator",
            "color": "#3BA55D",
            "permissions": "1106",
            "position": 10,
            "hoist": true,
            "mentionable": true,
            "is_default": false,
            "created_at": "2026-12-08T12:00:00.000Z"
        })
    }

    #[test]
    fn valid_member_and_role_parse_and_validate() {
        let member: Member = serde_json::from_value(member_json()).expect("member");
        member.validate().expect("valid member");
        assert_eq!(member.display_label(), "Ada");

        let role: Role = serde_json::from_value(role_json()).expect("role");
        role.validate().expect("valid role");
        assert_eq!(role.color.as_deref(), Some("#3BA55D"));
    }

    #[test]
    fn member_rejects_duplicate_roles_and_bad_nicknames() {
        let mut value = member_json();
        value["roles"] = json!([
            "role_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "role_01ARZ3NDEKTSV4RRFFQ69G5FAV"
        ]);
        let member: Member = serde_json::from_value(value).expect("member");
        assert!(member.validate().is_err());

        let mut value = member_json();
        value["nickname"] = json!("");
        let member: Member = serde_json::from_value(value).expect("member");
        assert!(member.validate().is_err());

        let mut value = member_json();
        value["joined_at"] = json!("tomorrow");
        let member: Member = serde_json::from_value(value).expect("member");
        assert!(member.validate().is_err());
    }

    #[test]
    fn role_rejects_bad_colors_and_permissions() {
        for (field, bad) in [
            ("color", json!("#12345")),
            ("color", json!("blue")),
            ("permissions", json!("01")),
            ("permissions", json!("18446744073709551616")),
            ("position", json!(1001)),
            ("name", json!("")),
            ("created_at", json!("tomorrow")),
        ] {
            let mut value = role_json();
            value[field] = bad;
            let role: Role = serde_json::from_value(value).expect("role");
            assert!(role.validate().is_err(), "{field} should be rejected");
        }
    }

    #[test]
    fn list_responses_validate_every_item() {
        let response: MemberListResponse = serde_json::from_value(json!({
            "items": [member_json()],
            "page": {"next": null, "prev": null, "has_more": false}
        }))
        .expect("members");
        response.validate().expect("valid members");

        let response: RoleListResponse = serde_json::from_value(json!({
            "items": [role_json()],
            "page": {"next": null, "prev": null, "has_more": false}
        }))
        .expect("roles");
        response.validate().expect("valid roles");
    }

    #[test]
    fn member_display_label_prefers_the_nickname() {
        let mut value = member_json();
        value["nickname"] = json!(null);
        let member: Member = serde_json::from_value(value).expect("member");
        assert_eq!(member.display_label(), "Ada Example");

        let value = member_json();
        let member: Member = serde_json::from_value(value).expect("member");
        assert_eq!(member.display_label(), "Ada");
    }

    #[test]
    fn presence_accepts_unknown_statuses_but_rejects_bad_user_ids() {
        let event: PresenceUpdateEvent = serde_json::from_value(json!({
            "user_id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "status": "in_voice"
        }))
        .expect("presence");
        event.validate().expect("unknown status is allowed");

        let event: PresenceUpdateEvent = serde_json::from_value(json!({
            "user_id": "role_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "status": "online"
        }))
        .expect("presence");
        assert!(event.validate().is_err());
    }

    #[test]
    fn typing_events_expire_against_the_local_clock() {
        let event: TypingStartEvent = serde_json::from_value(json!({
            "channel_id": "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "user_id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "expires_at": "2026-12-09T12:00:10.000Z"
        }))
        .expect("typing");
        event.validate().expect("valid typing");
        let now = OffsetDateTime::parse("2026-12-09T12:00:00.000Z", &Rfc3339).expect("time");
        assert!(!event.is_expired(now));
        assert!(event.is_expired(now + time::Duration::seconds(10)));

        let event: TypingStartEvent = serde_json::from_value(json!({
            "channel_id": "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "user_id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "expires_at": "tomorrow"
        }))
        .expect("typing");
        assert!(event.validate().is_err());
    }

    #[test]
    fn member_remove_validates_the_user_id() {
        let event: MemberRemoveEvent = serde_json::from_value(json!({
            "user_id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV"
        }))
        .expect("remove");
        event.validate().expect("valid remove");

        let event: MemberRemoveEvent = serde_json::from_value(json!({
            "user_id": "not-a-user"
        }))
        .expect("remove");
        assert!(event.validate().is_err());
    }

    #[test]
    fn role_delete_validates_the_role_id() {
        let event: RoleDeleteEvent = serde_json::from_value(json!({
            "role_id": "role_01ARZ3NDEKTSV4RRFFQ69G5FAV"
        }))
        .expect("delete");
        event.validate().expect("valid delete");

        let event: RoleDeleteEvent = serde_json::from_value(json!({
            "role_id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV"
        }))
        .expect("delete");
        assert!(event.validate().is_err());
    }
}
