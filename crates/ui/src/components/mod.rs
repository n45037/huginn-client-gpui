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

//! Reusable presentational components.
//!
//! Components read only [`crate::theme::Theme`] and GPUI state. They never
//! perform network or database I/O.

pub mod avatar;
pub mod badge;
pub mod button;
pub mod channel_item;
pub mod connection_banner;
pub mod icon_button;
pub mod input;
pub mod text_input;
pub mod tooltip;
