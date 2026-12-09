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

//! Gateway client for the Huginn realtime protocol.
//!
//! The crate owns the WebSocket lifecycle, heartbeat/acknowledgement tracking,
//! dispatch ordering, reconnect with resume, and the event channel consumed by
//! the app. Protocol frame types live in `huginn-api`.

pub mod backoff;
pub mod client;
pub mod close;
pub mod error;
pub mod heartbeat;
pub mod sequence;
pub mod session;

pub use backoff::{Backoff, ReconnectPolicy};
pub use client::{
    start, start_with_session, GatewayConfig, GatewayDispatch, GatewayEvent, GatewayEvents,
    GatewayHandle, GatewayStatus,
};
pub use close::{classify_close, CloseDisposition};
pub use error::GatewayError;
pub use heartbeat::HeartbeatWatchdog;
pub use sequence::{SequenceGate, SequenceVerdict};
pub use session::{GatewaySessionStore, SessionSnapshot};
