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

//! Local SQLite cache, migrations, outbox, and read-state storage.
//!
//! The cache is disposable; the nest is authoritative. Protocol objects are
//! stored as canonical JSON plus indexed columns for ordering, pruning, and
//! outbox processing. Tokens, keys, and provider media are never stored here.

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
};

use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

/// Errors produced by the local cache.
#[derive(Debug, Error)]
pub enum StoreError {
    /// SQLite failed.
    #[error("local cache failed: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// A cached JSON payload could not be encoded or decoded.
    #[error("cached payload is invalid: {0}")]
    Json(String),
    /// The store lock was poisoned.
    #[error("local cache lock is poisoned")]
    Lock,
    /// A prune boundary message is not cached, so the channel must refetch.
    #[error("prune boundary message is not cached")]
    MissingPruneBoundary,
    /// The database schema is newer than this client.
    #[error("local cache schema {version} is newer than this client")]
    Migration {
        /// Schema version found on disk.
        version: i64,
    },
    /// A row did not match the expected shape.
    #[error("cached row is invalid: {0}")]
    InvalidData(String),
}

/// Current local schema version.
pub const SCHEMA_VERSION: i64 = 2;

/// A cached nest summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NestRecord {
    /// Nest ID with the `nst_` prefix.
    pub nest_id: String,
    /// Canonical nest URL.
    pub url: String,
    /// Display name.
    pub name: String,
    /// Negotiated REST major.
    pub api_version: i64,
    /// Negotiated gateway major.
    pub gateway_version: i64,
    /// Last successful contact, RFC 3339.
    pub last_seen: String,
}

/// A cached room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomRecord {
    /// Room ID with the `rm_` prefix.
    pub room_id: String,
    /// Display name.
    pub name: String,
    /// Display position.
    pub position: i64,
    /// Creation timestamp.
    pub created_at: String,
}

/// A cached channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelRecord {
    /// Channel ID with the `chn_` prefix.
    pub channel_id: String,
    /// Owning room ID.
    pub room_id: String,
    /// Open channel type such as `text`, `voice`, or `video`.
    pub kind: String,
    /// Display name.
    pub name: String,
    /// Optional topic.
    pub topic: Option<String>,
    /// Display position within the room.
    pub position: i64,
    /// Age-restricted flag.
    pub nsfw: bool,
    /// Slowmode delay in seconds.
    pub slowmode_seconds: i64,
    /// Creation timestamp.
    pub created_at: String,
}

/// A cached message: canonical API JSON plus indexed fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedMessage {
    /// Message ID with the `msg_` prefix, or a local pending ID.
    pub message_id: String,
    /// Owning channel.
    pub channel_id: String,
    /// Author user ID.
    pub author_id: String,
    /// Plain text for ordering diagnostics and quick display.
    pub content: String,
    /// Server creation timestamp, RFC 3339.
    pub created_at: String,
    /// Canonical serialized `Message`.
    pub payload_json: String,
}

/// A cached read state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadStateRecord {
    /// Last read message ID.
    pub last_read_message_id: Option<String>,
    /// Read fallback timestamp.
    pub last_read_at: Option<String>,
}

/// A cached nest member: canonical API JSON plus the join order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberRecord {
    /// User ID with the `usr_` prefix.
    pub user_id: String,
    /// Join timestamp, RFC 3339.
    pub joined_at: String,
    /// Canonical serialized `Member`.
    pub payload_json: String,
}

/// A cached nest role: canonical API JSON plus display order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleRecord {
    /// Role ID with the `role_` prefix.
    pub role_id: String,
    /// Display position; higher roles first.
    pub position: i64,
    /// Canonical serialized `Role`.
    pub payload_json: String,
}

/// One channel's advisory unread count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadCount {
    /// Channel ID with the `chn_` prefix.
    pub channel_id: String,
    /// Unread messages seen since the last read.
    pub count: u32,
}

/// A queued outgoing message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxEntry {
    /// Idempotency nonce, 16–128 printable ASCII.
    pub nonce: String,
    /// Target channel.
    pub channel_id: String,
    /// Plain text for UI and diagnostics.
    pub content: String,
    /// Canonical create-request JSON.
    pub payload_json: String,
    /// Attempts already made.
    pub attempts: u32,
    /// Earliest next attempt, RFC 3339.
    pub next_retry_at: String,
    /// Original enqueue time.
    pub created_at: String,
}

/// The local cache handle. Safe to share across blocking tasks.
pub struct Store {
    connection: Mutex<Connection>,
}

impl Store {
    /// Opens or creates a cache file and runs migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| StoreError::InvalidData(error.to_string()))?;
            }
        }
        let connection = Connection::open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(path)
                .map_err(|error| StoreError::InvalidData(error.to_string()))?
                .permissions();
            permissions.set_mode(0o600);
            std::fs::set_permissions(path, permissions)
                .map_err(|error| StoreError::InvalidData(error.to_string()))?;
        }
        Self::from_connection(connection)
    }

    /// Opens an in-memory cache for tests and ephemeral use.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(mut connection: Connection) -> Result<Self, StoreError> {
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let _ = connection.pragma_update(None, "journal_mode", "WAL");
        let _ = connection.pragma_update(None, "synchronous", "NORMAL");
        migrate(&mut connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn conn(&self) -> Result<MutexGuard<'_, Connection>, StoreError> {
        self.connection.lock().map_err(|_| StoreError::Lock)
    }

    /// Current schema version.
    pub fn schema_version(&self) -> Result<i64, StoreError> {
        let connection = self.conn()?;
        Ok(connection.query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    /// Inserts or replaces a cached nest summary.
    pub fn upsert_nest(&self, nest: &NestRecord) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "INSERT INTO nests (nest_id, url, name, api_version, gateway_version, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(nest_id) DO UPDATE SET
                 url = excluded.url, name = excluded.name,
                 api_version = excluded.api_version,
                 gateway_version = excluded.gateway_version,
                 last_seen = excluded.last_seen",
            params![
                nest.nest_id,
                nest.url,
                nest.name,
                nest.api_version,
                nest.gateway_version,
                nest.last_seen
            ],
        )?;
        Ok(())
    }

    /// Reads a cached nest summary.
    pub fn nest(&self, nest_id: &str) -> Result<Option<NestRecord>, StoreError> {
        let connection = self.conn()?;
        connection
            .query_row(
                "SELECT nest_id, url, name, api_version, gateway_version, last_seen
                 FROM nests WHERE nest_id = ?1",
                [nest_id],
                |row| {
                    Ok(NestRecord {
                        nest_id: row.get(0)?,
                        url: row.get(1)?,
                        name: row.get(2)?,
                        api_version: row.get(3)?,
                        gateway_version: row.get(4)?,
                        last_seen: row.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::Sqlite)
    }

    /// Replaces all cached rooms and channels for a nest.
    pub fn replace_channels(
        &self,
        nest_id: &str,
        rooms: &[RoomRecord],
        channels: &[ChannelRecord],
    ) -> Result<(), StoreError> {
        let mut connection = self.conn()?;
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM channels WHERE nest_id = ?1", [nest_id])?;
        transaction.execute("DELETE FROM rooms WHERE nest_id = ?1", [nest_id])?;
        {
            let mut insert = transaction.prepare(
                "INSERT INTO rooms (nest_id, room_id, name, position, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for room in rooms {
                insert.execute(params![
                    nest_id,
                    room.room_id,
                    room.name,
                    room.position,
                    room.created_at
                ])?;
            }
        }
        {
            let mut insert = transaction.prepare(
                "INSERT INTO channels
                 (nest_id, channel_id, room_id, type, name, topic, position, nsfw,
                  slowmode_seconds, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?;
            for channel in channels {
                insert.execute(params![
                    nest_id,
                    channel.channel_id,
                    channel.room_id,
                    channel.kind,
                    channel.name,
                    channel.topic,
                    channel.position,
                    channel.nsfw,
                    channel.slowmode_seconds,
                    channel.created_at
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Lists cached rooms ordered by position.
    pub fn rooms(&self, nest_id: &str) -> Result<Vec<RoomRecord>, StoreError> {
        let connection = self.conn()?;
        let mut statement = connection.prepare(
            "SELECT room_id, name, position, created_at FROM rooms
             WHERE nest_id = ?1 ORDER BY position, room_id",
        )?;
        let rows = statement.query_map([nest_id], |row| {
            Ok(RoomRecord {
                room_id: row.get(0)?,
                name: row.get(1)?,
                position: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StoreError::Sqlite)
    }

    /// Lists cached channels ordered by room and position.
    pub fn channels(&self, nest_id: &str) -> Result<Vec<ChannelRecord>, StoreError> {
        let connection = self.conn()?;
        let mut statement = connection.prepare(
            "SELECT channel_id, room_id, type, name, topic, position, nsfw,
                    slowmode_seconds, created_at
             FROM channels WHERE nest_id = ?1 ORDER BY room_id, position, channel_id",
        )?;
        let rows = statement.query_map([nest_id], |row| {
            Ok(ChannelRecord {
                channel_id: row.get(0)?,
                room_id: row.get(1)?,
                kind: row.get(2)?,
                name: row.get(3)?,
                topic: row.get(4)?,
                position: row.get(5)?,
                nsfw: row.get::<_, i64>(6)? != 0,
                slowmode_seconds: row.get(7)?,
                created_at: row.get(8)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StoreError::Sqlite)
    }

    /// Replaces all cached members for a nest in one transaction.
    pub fn replace_members(
        &self,
        nest_id: &str,
        members: &[MemberRecord],
    ) -> Result<(), StoreError> {
        let mut connection = self.conn()?;
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM members WHERE nest_id = ?1", [nest_id])?;
        {
            let mut insert = transaction.prepare(
                "INSERT INTO members (nest_id, user_id, joined_at, payload_json)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;
            for member in members {
                insert.execute(params![
                    nest_id,
                    member.user_id,
                    member.joined_at,
                    member.payload_json
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Inserts or replaces one cached member.
    pub fn upsert_member(&self, nest_id: &str, member: &MemberRecord) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "INSERT INTO members (nest_id, user_id, joined_at, payload_json)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(nest_id, user_id) DO UPDATE SET
                 joined_at = excluded.joined_at,
                 payload_json = excluded.payload_json",
            params![
                nest_id,
                member.user_id,
                member.joined_at,
                member.payload_json
            ],
        )?;
        Ok(())
    }

    /// Removes one cached member.
    pub fn delete_member(&self, nest_id: &str, user_id: &str) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "DELETE FROM members WHERE nest_id = ?1 AND user_id = ?2",
            params![nest_id, user_id],
        )?;
        Ok(())
    }

    /// Lists cached members ordered by join time.
    pub fn members(&self, nest_id: &str) -> Result<Vec<MemberRecord>, StoreError> {
        let connection = self.conn()?;
        let mut statement = connection.prepare(
            "SELECT user_id, joined_at, payload_json FROM members
             WHERE nest_id = ?1 ORDER BY joined_at, user_id",
        )?;
        let rows = statement.query_map([nest_id], |row| {
            Ok(MemberRecord {
                user_id: row.get(0)?,
                joined_at: row.get(1)?,
                payload_json: row.get(2)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StoreError::Sqlite)
    }

    /// Replaces all cached roles for a nest in one transaction.
    pub fn replace_roles(&self, nest_id: &str, roles: &[RoleRecord]) -> Result<(), StoreError> {
        let mut connection = self.conn()?;
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM roles WHERE nest_id = ?1", [nest_id])?;
        {
            let mut insert = transaction.prepare(
                "INSERT INTO roles (nest_id, role_id, position, payload_json)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;
            for role in roles {
                insert.execute(params![
                    nest_id,
                    role.role_id,
                    role.position,
                    role.payload_json
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Inserts or replaces one cached role.
    pub fn upsert_role(&self, nest_id: &str, role: &RoleRecord) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "INSERT INTO roles (nest_id, role_id, position, payload_json)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(nest_id, role_id) DO UPDATE SET
                 position = excluded.position,
                 payload_json = excluded.payload_json",
            params![nest_id, role.role_id, role.position, role.payload_json],
        )?;
        Ok(())
    }

    /// Removes one cached role.
    pub fn delete_role(&self, nest_id: &str, role_id: &str) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "DELETE FROM roles WHERE nest_id = ?1 AND role_id = ?2",
            params![nest_id, role_id],
        )?;
        Ok(())
    }

    /// Lists cached roles ordered by descending position.
    pub fn roles(&self, nest_id: &str) -> Result<Vec<RoleRecord>, StoreError> {
        let connection = self.conn()?;
        let mut statement = connection.prepare(
            "SELECT role_id, position, payload_json FROM roles
             WHERE nest_id = ?1 ORDER BY position DESC, role_id",
        )?;
        let rows = statement.query_map([nest_id], |row| {
            Ok(RoleRecord {
                role_id: row.get(0)?,
                position: row.get(1)?,
                payload_json: row.get(2)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StoreError::Sqlite)
    }

    /// Increases a channel's advisory unread count by one.
    pub fn increment_unread(&self, nest_id: &str, channel_id: &str) -> Result<u32, StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "INSERT INTO unread_counts (nest_id, channel_id, count) VALUES (?1, ?2, 1)
             ON CONFLICT(nest_id, channel_id) DO UPDATE SET count = count + 1",
            params![nest_id, channel_id],
        )?;
        let count: i64 = connection.query_row(
            "SELECT count FROM unread_counts WHERE nest_id = ?1 AND channel_id = ?2",
            params![nest_id, channel_id],
            |row| row.get(0),
        )?;
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    /// Sets or clears a channel's advisory unread count.
    pub fn set_unread(
        &self,
        nest_id: &str,
        channel_id: &str,
        count: u32,
    ) -> Result<(), StoreError> {
        let connection = self.conn()?;
        if count == 0 {
            connection.execute(
                "DELETE FROM unread_counts WHERE nest_id = ?1 AND channel_id = ?2",
                params![nest_id, channel_id],
            )?;
        } else {
            connection.execute(
                "INSERT INTO unread_counts (nest_id, channel_id, count) VALUES (?1, ?2, ?3)
                 ON CONFLICT(nest_id, channel_id) DO UPDATE SET count = excluded.count",
                params![nest_id, channel_id, count],
            )?;
        }
        Ok(())
    }

    /// Lists advisory unread counts for a nest.
    pub fn unread_counts(&self, nest_id: &str) -> Result<Vec<UnreadCount>, StoreError> {
        let connection = self.conn()?;
        let mut statement = connection.prepare(
            "SELECT channel_id, count FROM unread_counts
             WHERE nest_id = ?1 ORDER BY channel_id",
        )?;
        let rows = statement.query_map([nest_id], |row| {
            Ok(UnreadCount {
                channel_id: row.get(0)?,
                count: u32::try_from(row.get::<_, i64>(1)?).unwrap_or(u32::MAX),
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StoreError::Sqlite)
    }

    /// Clears every advisory unread count after a full resync.
    pub fn reset_unread(&self, nest_id: &str) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute("DELETE FROM unread_counts WHERE nest_id = ?1", [nest_id])?;
        Ok(())
    }

    /// Inserts or replaces one cached message.
    pub fn upsert_message(&self, nest_id: &str, message: &CachedMessage) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "INSERT INTO messages
             (nest_id, channel_id, message_id, author_id, content, created_at, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(nest_id, message_id) DO UPDATE SET
                 channel_id = excluded.channel_id,
                 author_id = excluded.author_id,
                 content = excluded.content,
                 created_at = excluded.created_at,
                 payload_json = excluded.payload_json",
            params![
                nest_id,
                message.channel_id,
                message.message_id,
                message.author_id,
                message.content,
                message.created_at,
                message.payload_json
            ],
        )?;
        Ok(())
    }

    /// Inserts or replaces a batch of cached messages in one transaction.
    pub fn upsert_messages(
        &self,
        nest_id: &str,
        messages: &[CachedMessage],
    ) -> Result<(), StoreError> {
        let mut connection = self.conn()?;
        let transaction = connection.transaction()?;
        {
            let mut insert = transaction.prepare(
                "INSERT INTO messages
                 (nest_id, channel_id, message_id, author_id, content, created_at, payload_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(nest_id, message_id) DO UPDATE SET
                     channel_id = excluded.channel_id,
                     author_id = excluded.author_id,
                     content = excluded.content,
                     created_at = excluded.created_at,
                     payload_json = excluded.payload_json",
            )?;
            for message in messages {
                insert.execute(params![
                    nest_id,
                    message.channel_id,
                    message.message_id,
                    message.author_id,
                    message.content,
                    message.created_at,
                    message.payload_json
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Returns the newest `limit` messages for a channel in oldest-first order.
    pub fn recent_messages(
        &self,
        nest_id: &str,
        channel_id: &str,
        limit: usize,
    ) -> Result<Vec<CachedMessage>, StoreError> {
        let connection = self.conn()?;
        let mut statement = connection.prepare(
            "SELECT message_id, channel_id, author_id, content, created_at, payload_json
             FROM messages WHERE nest_id = ?1 AND channel_id = ?2
             ORDER BY created_at DESC, message_id DESC LIMIT ?3",
        )?;
        let rows = statement.query_map(params![nest_id, channel_id, limit as i64], |row| {
            Ok(CachedMessage {
                message_id: row.get(0)?,
                channel_id: row.get(1)?,
                author_id: row.get(2)?,
                content: row.get(3)?,
                created_at: row.get(4)?,
                payload_json: row.get(5)?,
            })
        })?;
        let mut messages = rows
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StoreError::Sqlite)?;
        messages.reverse();
        Ok(messages)
    }

    /// Reads one cached message.
    pub fn message(
        &self,
        nest_id: &str,
        channel_id: &str,
        message_id: &str,
    ) -> Result<Option<CachedMessage>, StoreError> {
        let connection = self.conn()?;
        connection
            .query_row(
                "SELECT message_id, channel_id, author_id, content, created_at, payload_json
                 FROM messages WHERE nest_id = ?1 AND channel_id = ?2 AND message_id = ?3",
                params![nest_id, channel_id, message_id],
                |row| {
                    Ok(CachedMessage {
                        message_id: row.get(0)?,
                        channel_id: row.get(1)?,
                        author_id: row.get(2)?,
                        content: row.get(3)?,
                        created_at: row.get(4)?,
                        payload_json: row.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::Sqlite)
    }

    /// Deletes one cached message.
    pub fn delete_message(
        &self,
        nest_id: &str,
        channel_id: &str,
        message_id: &str,
    ) -> Result<bool, StoreError> {
        let connection = self.conn()?;
        let changed = connection.execute(
            "DELETE FROM messages
             WHERE nest_id = ?1 AND channel_id = ?2 AND message_id = ?3",
            params![nest_id, channel_id, message_id],
        )?;
        Ok(changed > 0)
    }

    /// Deletes every cached message in a channel.
    pub fn clear_channel_messages(
        &self,
        nest_id: &str,
        channel_id: &str,
    ) -> Result<usize, StoreError> {
        let connection = self.conn()?;
        Ok(connection.execute(
            "DELETE FROM messages WHERE nest_id = ?1 AND channel_id = ?2",
            params![nest_id, channel_id],
        )?)
    }

    /// Number of cached messages in a channel.
    pub fn message_count(&self, nest_id: &str, channel_id: &str) -> Result<usize, StoreError> {
        let connection = self.conn()?;
        let count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM messages WHERE nest_id = ?1 AND channel_id = ?2",
            params![nest_id, channel_id],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Applies a `messages.pruned` boundary.
    ///
    /// A `None` boundary clears the channel. A missing boundary message returns
    /// [`StoreError::MissingPruneBoundary`] so the caller can refetch.
    pub fn prune_before(
        &self,
        nest_id: &str,
        channel_id: &str,
        before_message_id: Option<&str>,
    ) -> Result<usize, StoreError> {
        let connection = self.conn()?;
        let Some(boundary) = before_message_id else {
            return Ok(connection.execute(
                "DELETE FROM messages WHERE nest_id = ?1 AND channel_id = ?2",
                params![nest_id, channel_id],
            )?);
        };
        let boundary_row: Option<(String, String)> = connection
            .query_row(
                "SELECT created_at, message_id FROM messages
                 WHERE nest_id = ?1 AND channel_id = ?2 AND message_id = ?3",
                params![nest_id, channel_id, boundary],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((created_at, message_id)) = boundary_row else {
            return Err(StoreError::MissingPruneBoundary);
        };
        Ok(connection.execute(
            "DELETE FROM messages
             WHERE nest_id = ?1 AND channel_id = ?2
               AND (created_at < ?3 OR (created_at = ?3 AND message_id < ?4))",
            params![nest_id, channel_id, created_at, message_id],
        )?)
    }

    /// Reads a cached read state.
    pub fn read_state(
        &self,
        nest_id: &str,
        channel_id: &str,
    ) -> Result<Option<ReadStateRecord>, StoreError> {
        let connection = self.conn()?;
        connection
            .query_row(
                "SELECT last_read_message_id, last_read_at
                 FROM read_states WHERE nest_id = ?1 AND channel_id = ?2",
                params![nest_id, channel_id],
                |row| {
                    Ok(ReadStateRecord {
                        last_read_message_id: row.get(0)?,
                        last_read_at: row.get(1)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::Sqlite)
    }

    /// Stores a read state.
    pub fn set_read_state(
        &self,
        nest_id: &str,
        channel_id: &str,
        state: &ReadStateRecord,
    ) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "INSERT INTO read_states
             (nest_id, channel_id, last_read_message_id, last_read_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(nest_id, channel_id) DO UPDATE SET
                 last_read_message_id = excluded.last_read_message_id,
                 last_read_at = excluded.last_read_at",
            params![
                nest_id,
                channel_id,
                state.last_read_message_id,
                state.last_read_at
            ],
        )?;
        Ok(())
    }

    /// Inserts an outgoing message into the outbox.
    pub fn enqueue_outbox(&self, entry: &OutboxEntry) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "INSERT INTO outbox
             (nonce, channel_id, content, payload_json, attempts, next_retry_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(nonce) DO UPDATE SET
                 channel_id = excluded.channel_id,
                 content = excluded.content,
                 payload_json = excluded.payload_json,
                 next_retry_at = excluded.next_retry_at",
            params![
                entry.nonce,
                entry.channel_id,
                entry.content,
                entry.payload_json,
                entry.attempts,
                entry.next_retry_at,
                entry.created_at
            ],
        )?;
        Ok(())
    }

    /// Reads one outbox entry.
    pub fn outbox_entry(&self, nonce: &str) -> Result<Option<OutboxEntry>, StoreError> {
        let connection = self.conn()?;
        connection
            .query_row(
                "SELECT nonce, channel_id, content, payload_json, attempts,
                        next_retry_at, created_at
                 FROM outbox WHERE nonce = ?1",
                [nonce],
                outbox_from_row,
            )
            .optional()
            .map_err(StoreError::Sqlite)
    }

    /// Lists entries whose retry time is due.
    pub fn due_outbox(&self, now: &str, limit: usize) -> Result<Vec<OutboxEntry>, StoreError> {
        let connection = self.conn()?;
        let mut statement = connection.prepare(
            "SELECT nonce, channel_id, content, payload_json, attempts,
                    next_retry_at, created_at
             FROM outbox WHERE next_retry_at <= ?1
             ORDER BY created_at, nonce LIMIT ?2",
        )?;
        let rows = statement.query_map(params![now, limit as i64], outbox_from_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StoreError::Sqlite)
    }

    /// Records a failed attempt and schedules the next one.
    pub fn mark_outbox_attempt(&self, nonce: &str, next_retry_at: &str) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "UPDATE outbox SET attempts = attempts + 1, next_retry_at = ?2 WHERE nonce = ?1",
            params![nonce, next_retry_at],
        )?;
        Ok(())
    }

    /// Removes a confirmed outbox entry.
    pub fn remove_outbox(&self, nonce: &str) -> Result<bool, StoreError> {
        let connection = self.conn()?;
        Ok(connection.execute("DELETE FROM outbox WHERE nonce = ?1", [nonce])? > 0)
    }

    /// Number of queued outbox entries.
    pub fn outbox_len(&self) -> Result<usize, StoreError> {
        let connection = self.conn()?;
        let count: i64 =
            connection.query_row("SELECT COUNT(*) FROM outbox", [], |row| row.get(0))?;
        Ok(count.max(0) as usize)
    }

    /// Reads a channel draft.
    pub fn draft(&self, nest_id: &str, channel_id: &str) -> Result<Option<String>, StoreError> {
        let connection = self.conn()?;
        connection
            .query_row(
                "SELECT content FROM drafts WHERE nest_id = ?1 AND channel_id = ?2",
                params![nest_id, channel_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(StoreError::Sqlite)
    }

    /// Stores a channel draft. Empty drafts are removed.
    pub fn set_draft(
        &self,
        nest_id: &str,
        channel_id: &str,
        content: &str,
    ) -> Result<(), StoreError> {
        let connection = self.conn()?;
        if content.is_empty() {
            connection.execute(
                "DELETE FROM drafts WHERE nest_id = ?1 AND channel_id = ?2",
                params![nest_id, channel_id],
            )?;
        } else {
            connection.execute(
                "INSERT INTO drafts (nest_id, channel_id, content)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(nest_id, channel_id) DO UPDATE SET content = excluded.content",
                params![nest_id, channel_id, content],
            )?;
        }
        Ok(())
    }

    /// Reads a local setting.
    pub fn setting(&self, key: &str) -> Result<Option<String>, StoreError> {
        let connection = self.conn()?;
        connection
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(StoreError::Sqlite)
    }

    /// Writes a local setting.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), StoreError> {
        let connection = self.conn()?;
        connection.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

fn outbox_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<OutboxEntry> {
    Ok(OutboxEntry {
        nonce: row.get(0)?,
        channel_id: row.get(1)?,
        content: row.get(2)?,
        payload_json: row.get(3)?,
        attempts: row.get(4)?,
        next_retry_at: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn migrate(connection: &mut Connection) -> Result<(), StoreError> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    if version > SCHEMA_VERSION {
        return Err(StoreError::Migration { version });
    }
    let transaction = connection.transaction()?;
    if version < 1 {
        transaction.execute_batch(
            "CREATE TABLE IF NOT EXISTS nests (
             nest_id TEXT PRIMARY KEY,
             url TEXT NOT NULL,
             name TEXT NOT NULL,
             api_version INTEGER NOT NULL,
             gateway_version INTEGER NOT NULL,
             last_seen TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS rooms (
             nest_id TEXT NOT NULL,
             room_id TEXT NOT NULL,
             name TEXT NOT NULL,
             position INTEGER NOT NULL,
             created_at TEXT NOT NULL,
             PRIMARY KEY (nest_id, room_id)
         );
         CREATE TABLE IF NOT EXISTS channels (
             nest_id TEXT NOT NULL,
             channel_id TEXT NOT NULL,
             room_id TEXT NOT NULL,
             type TEXT NOT NULL,
             name TEXT NOT NULL,
             topic TEXT,
             position INTEGER NOT NULL,
             nsfw INTEGER NOT NULL DEFAULT 0,
             slowmode_seconds INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL,
             PRIMARY KEY (nest_id, channel_id)
         );
         CREATE TABLE IF NOT EXISTS messages (
             nest_id TEXT NOT NULL,
             channel_id TEXT NOT NULL,
             message_id TEXT NOT NULL,
             author_id TEXT NOT NULL,
             content TEXT NOT NULL,
             created_at TEXT NOT NULL,
             payload_json TEXT NOT NULL,
             PRIMARY KEY (nest_id, message_id)
         );
         CREATE INDEX IF NOT EXISTS messages_channel_order
             ON messages (nest_id, channel_id, created_at, message_id);
         CREATE TABLE IF NOT EXISTS read_states (
             nest_id TEXT NOT NULL,
             channel_id TEXT NOT NULL,
             last_read_message_id TEXT,
             last_read_at TEXT,
             PRIMARY KEY (nest_id, channel_id)
         );
         CREATE TABLE IF NOT EXISTS outbox (
             nonce TEXT PRIMARY KEY,
             channel_id TEXT NOT NULL,
             content TEXT NOT NULL,
             payload_json TEXT NOT NULL,
             attempts INTEGER NOT NULL DEFAULT 0,
             next_retry_at TEXT NOT NULL,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS drafts (
             nest_id TEXT NOT NULL,
             channel_id TEXT NOT NULL,
             content TEXT NOT NULL,
             PRIMARY KEY (nest_id, channel_id)
         );
         CREATE TABLE IF NOT EXISTS settings (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );",
        )?;
    }
    if version < 2 {
        transaction.execute_batch(
            "CREATE TABLE IF NOT EXISTS members (
             nest_id TEXT NOT NULL,
             user_id TEXT NOT NULL,
             joined_at TEXT NOT NULL,
             payload_json TEXT NOT NULL,
             PRIMARY KEY (nest_id, user_id)
         );
         CREATE INDEX IF NOT EXISTS members_join_order
             ON members (nest_id, joined_at, user_id);
         CREATE TABLE IF NOT EXISTS roles (
             nest_id TEXT NOT NULL,
             role_id TEXT NOT NULL,
             position INTEGER NOT NULL,
             payload_json TEXT NOT NULL,
             PRIMARY KEY (nest_id, role_id)
         );
         CREATE INDEX IF NOT EXISTS roles_position_order
             ON roles (nest_id, position DESC, role_id);
         CREATE TABLE IF NOT EXISTS unread_counts (
             nest_id TEXT NOT NULL,
             channel_id TEXT NOT NULL,
             count INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (nest_id, channel_id)
         );",
        )?;
    }
    transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEST: &str = "nst_01ARZ3NDEKTSV4RRFFQ69G5FAV";

    fn message(id: &str, content: &str, created_at: &str) -> CachedMessage {
        CachedMessage {
            message_id: id.to_owned(),
            channel_id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            author_id: "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            content: content.to_owned(),
            created_at: created_at.to_owned(),
            payload_json: format!("{{\"id\":\"{id}\",\"content\":\"{content}\"}}"),
        }
    }

    fn store() -> Store {
        Store::open_in_memory().expect("store")
    }

    #[test]
    fn migrations_set_the_schema_version() {
        let store = store();
        assert_eq!(store.schema_version().expect("version"), SCHEMA_VERSION);
    }

    #[test]
    fn opening_a_newer_schema_is_rejected() {
        let directory = tempfile::tempdir().expect("temp");
        let path = directory.path().join("cache.sqlite");
        {
            let connection = Connection::open(&path).expect("open");
            connection
                .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
                .expect("version");
        }
        assert!(matches!(
            Store::open(&path),
            Err(StoreError::Migration { version }) if version == SCHEMA_VERSION + 1
        ));
    }

    #[test]
    fn nest_and_channel_state_round_trips() {
        let store = store();
        let nest = NestRecord {
            nest_id: NEST.to_owned(),
            url: "https://nest.example.test".to_owned(),
            name: "Nest".to_owned(),
            api_version: 1,
            gateway_version: 1,
            last_seen: "2026-12-09T12:00:00.000Z".to_owned(),
        };
        store.upsert_nest(&nest).expect("nest");
        assert_eq!(store.nest(NEST).expect("load"), Some(nest));

        let rooms = vec![RoomRecord {
            room_id: "rm_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            name: "General".to_owned(),
            position: 0,
            created_at: "2026-12-09T12:00:00.000Z".to_owned(),
        }];
        let channels = vec![ChannelRecord {
            channel_id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            room_id: rooms[0].room_id.clone(),
            kind: "text".to_owned(),
            name: "general".to_owned(),
            topic: Some("Welcome".to_owned()),
            position: 0,
            nsfw: false,
            slowmode_seconds: 0,
            created_at: "2026-12-09T12:00:00.000Z".to_owned(),
        }];
        store
            .replace_channels(NEST, &rooms, &channels)
            .expect("channels");
        assert_eq!(store.rooms(NEST).expect("rooms"), rooms);
        assert_eq!(store.channels(NEST).expect("channels"), channels);

        store
            .replace_channels(NEST, &[], &[])
            .expect("clear channels");
        assert!(store.rooms(NEST).expect("rooms").is_empty());
    }

    #[test]
    fn v1_cache_migrates_to_v2_and_keeps_messages() {
        let directory = tempfile::tempdir().expect("temp");
        let path = directory.path().join("cache.sqlite");
        {
            let store = Store::open(&path).expect("v2");
            store
                .upsert_message(
                    NEST,
                    &message(
                        "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                        "kept",
                        "2026-12-09T12:00:00.000Z",
                    ),
                )
                .expect("message");
        }
        {
            let connection = Connection::open(&path).expect("open");
            connection
                .execute_batch(
                    "DROP TABLE members;
                     DROP TABLE roles;
                     DROP TABLE unread_counts;
                     PRAGMA user_version = 1;",
                )
                .expect("downgrade");
        }
        let store = Store::open(&path).expect("migrate");
        assert_eq!(store.schema_version().expect("version"), SCHEMA_VERSION);
        assert_eq!(
            store
                .message_count(NEST, "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV")
                .expect("count"),
            1
        );
        assert!(store.members(NEST).expect("members").is_empty());
        assert!(store.roles(NEST).expect("roles").is_empty());
        assert_eq!(
            store
                .increment_unread(NEST, "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV")
                .expect("unread"),
            1
        );
    }

    #[test]
    fn members_and_roles_round_trip_in_display_order() {
        let store = store();
        let member = |user_id: &str, joined_at: &str| MemberRecord {
            user_id: user_id.to_owned(),
            joined_at: joined_at.to_owned(),
            payload_json: format!("{{\"user\":{{\"id\":\"{user_id}\"}}}}"),
        };
        let first = member("usr_01ARZ3NDEKTSV4RRFFQ69G5FAV", "2026-12-09T12:01:00.000Z");
        let second = member("usr_01ARZ3NDEKTSV4RRFFQ69G5FAW", "2026-12-09T12:00:00.000Z");
        store
            .replace_members(NEST, &[first.clone(), second.clone()])
            .expect("members");
        let members = store.members(NEST).expect("load");
        assert_eq!(members[0].user_id, second.user_id);
        assert_eq!(members[1].user_id, first.user_id);

        let mut updated = first.clone();
        updated.payload_json = "{\"nickname\":\"Ada\"}".to_owned();
        store.upsert_member(NEST, &updated).expect("update");
        assert_eq!(
            store
                .members(NEST)
                .expect("load")
                .into_iter()
                .find(|member| member.user_id == first.user_id)
                .expect("member")
                .payload_json,
            "{\"nickname\":\"Ada\"}"
        );
        store.delete_member(NEST, &second.user_id).expect("delete");
        assert_eq!(store.members(NEST).expect("load").len(), 1);

        let role = |role_id: &str, position: i64| RoleRecord {
            role_id: role_id.to_owned(),
            position,
            payload_json: format!("{{\"id\":\"{role_id}\",\"position\":{position}}}"),
        };
        store
            .replace_roles(
                NEST,
                &[
                    role("role_01ARZ3NDEKTSV4RRFFQ69G5FAV", 0),
                    role("role_01ARZ3NDEKTSV4RRFFQ69G5FAW", 10),
                ],
            )
            .expect("roles");
        let roles = store.roles(NEST).expect("load");
        assert_eq!(roles[0].role_id, "role_01ARZ3NDEKTSV4RRFFQ69G5FAW");
        assert_eq!(roles[0].position, 10);

        store
            .delete_role(NEST, "role_01ARZ3NDEKTSV4RRFFQ69G5FAW")
            .expect("delete role");
        assert_eq!(store.roles(NEST).expect("load").len(), 1);
    }

    #[test]
    fn unread_counts_increment_and_reset() {
        let store = store();
        let channel = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV";
        assert_eq!(store.increment_unread(NEST, channel).expect("one"), 1);
        assert_eq!(store.increment_unread(NEST, channel).expect("two"), 2);
        store.set_unread(NEST, channel, 9).expect("set");
        assert_eq!(
            store.unread_counts(NEST).expect("load"),
            vec![UnreadCount {
                channel_id: channel.to_owned(),
                count: 9,
            }]
        );
        store.set_unread(NEST, channel, 0).expect("clear");
        assert!(store.unread_counts(NEST).expect("load").is_empty());
        store.reset_unread(NEST).expect("reset");
    }

    #[test]
    fn messages_reload_in_oldest_first_order() {
        let store = store();
        store
            .upsert_messages(
                NEST,
                &[
                    message(
                        "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                        "first",
                        "2026-12-09T12:00:00.000Z",
                    ),
                    message(
                        "msg_01ARZ3NDEKTSV4RRFFQ69G5FAW",
                        "second",
                        "2026-12-09T12:01:00.000Z",
                    ),
                ],
            )
            .expect("messages");
        let loaded = store
            .recent_messages(NEST, "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV", 10)
            .expect("load");
        assert_eq!(
            loaded
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>(),
            vec!["first", "second"]
        );
        assert_eq!(
            store
                .recent_messages(NEST, "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV", 1)
                .expect("load")
                .len(),
            1
        );
    }

    #[test]
    fn duplicate_message_ids_replace_the_payload() {
        let store = store();
        let mut first = message(
            "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "first",
            "2026-12-09T12:00:00.000Z",
        );
        store.upsert_message(NEST, &first).expect("first");
        first.content = "edited".to_owned();
        first.payload_json = "{\"id\":\"edited\"}".to_owned();
        store.upsert_message(NEST, &first).expect("second");
        let loaded = store
            .message(
                NEST,
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
            )
            .expect("load")
            .expect("message");
        assert_eq!(loaded.content, "edited");
        assert_eq!(loaded.payload_json, "{\"id\":\"edited\"}");
        assert_eq!(
            store
                .message_count(NEST, "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV")
                .expect("count"),
            1
        );
    }

    #[test]
    fn prune_removes_only_older_messages() {
        let store = store();
        let channel = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV";
        store
            .upsert_messages(
                NEST,
                &[
                    message(
                        "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                        "old",
                        "2026-12-09T12:00:00.000Z",
                    ),
                    message(
                        "msg_01ARZ3NDEKTSV4RRFFQ69G5FAW",
                        "boundary",
                        "2026-12-09T12:01:00.000Z",
                    ),
                    message(
                        "msg_01ARZ3NDEKTSV4RRFFQ69G5FAX",
                        "new",
                        "2026-12-09T12:02:00.000Z",
                    ),
                ],
            )
            .expect("messages");
        let removed = store
            .prune_before(NEST, channel, Some("msg_01ARZ3NDEKTSV4RRFFQ69G5FAW"))
            .expect("prune");
        assert_eq!(removed, 1);
        let loaded = store.recent_messages(NEST, channel, 10).expect("load");
        assert_eq!(
            loaded
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>(),
            vec!["boundary", "new"]
        );
    }

    #[test]
    fn prune_with_a_missing_boundary_requires_refetch() {
        let store = store();
        assert!(matches!(
            store.prune_before(
                NEST,
                "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                Some("msg_01ARZ3NDEKTSV4RRFFQ69G5FAV")
            ),
            Err(StoreError::MissingPruneBoundary)
        ));
    }

    #[test]
    fn null_prune_boundary_clears_the_channel() {
        let store = store();
        store
            .upsert_message(
                NEST,
                &message(
                    "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                    "old",
                    "2026-12-09T12:00:00.000Z",
                ),
            )
            .expect("message");
        assert_eq!(
            store
                .prune_before(NEST, "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV", None)
                .expect("prune"),
            1
        );
        assert_eq!(
            store
                .message_count(NEST, "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV")
                .expect("count"),
            0
        );
    }

    #[test]
    fn read_states_and_drafts_round_trip() {
        let store = store();
        let channel = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV";
        assert!(store.read_state(NEST, channel).expect("read").is_none());
        let state = ReadStateRecord {
            last_read_message_id: Some("msg_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned()),
            last_read_at: Some("2026-12-09T12:00:00.000Z".to_owned()),
        };
        store.set_read_state(NEST, channel, &state).expect("state");
        assert_eq!(store.read_state(NEST, channel).expect("read"), Some(state));

        store.set_draft(NEST, channel, "hello").expect("draft");
        assert_eq!(
            store.draft(NEST, channel).expect("draft"),
            Some("hello".to_owned())
        );
        store.set_draft(NEST, channel, "").expect("clear");
        assert!(store.draft(NEST, channel).expect("draft").is_none());
    }

    #[test]
    fn outbox_tracks_attempts_and_due_entries() {
        let store = store();
        let entry = OutboxEntry {
            nonce: "nonce-0123456789".to_owned(),
            channel_id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            content: "hello".to_owned(),
            payload_json: "{\"content\":\"hello\"}".to_owned(),
            attempts: 0,
            next_retry_at: "2026-12-09T12:00:00.000Z".to_owned(),
            created_at: "2026-12-09T12:00:00.000Z".to_owned(),
        };
        store.enqueue_outbox(&entry).expect("enqueue");
        assert_eq!(store.outbox_len().expect("len"), 1);
        assert_eq!(
            store
                .due_outbox("2026-12-09T12:00:30.000Z", 10)
                .expect("due"),
            vec![entry.clone()]
        );
        assert!(store
            .due_outbox("2026-12-09T11:59:00.000Z", 10)
            .expect("due")
            .is_empty());

        store
            .mark_outbox_attempt(&entry.nonce, "2026-12-09T12:01:00.000Z")
            .expect("attempt");
        let attempted = store
            .outbox_entry(&entry.nonce)
            .expect("entry")
            .expect("present");
        assert_eq!(attempted.attempts, 1);
        assert_eq!(attempted.next_retry_at, "2026-12-09T12:01:00.000Z");

        assert!(store.remove_outbox(&entry.nonce).expect("remove"));
        assert_eq!(store.outbox_len().expect("len"), 0);
    }

    #[test]
    fn settings_round_trip() {
        let store = store();
        assert!(store.setting("theme").expect("setting").is_none());
        store.set_setting("theme", "dark").expect("set");
        assert_eq!(
            store.setting("theme").expect("setting"),
            Some("dark".to_owned())
        );
    }

    #[cfg(unix)]
    #[test]
    fn cache_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().expect("temp");
        let path = directory.path().join("cache.sqlite");
        let _store = Store::open(&path).expect("store");
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
