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

//! Client-side GIF provider abstraction and adapters.
//!
//! Klipy is the default provider and Giphy is the fallback. Provider calls are
//! made directly from the client: the nest never proxies media, and provider
//! media is never cached, re-hosted, or persisted. Results carry only the
//! metadata needed to build a protocol `gif` embed.

mod client;
mod error;
mod giphy;
mod klipy;
mod model;

pub use client::GifClient;
pub use error::GifError;
pub use model::{GifItem, GifKind, GifPage, GifProvider, GifRequest};
