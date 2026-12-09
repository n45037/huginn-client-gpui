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

//! WebRTC peer connection and voice/video signaling.
//!
//! One `RtcHandle` owns one PeerConnection per voice session. The app bridges
//! `VOICE_SIGNAL` frames to it and forwards captured audio from `huginn-audio`.

mod session;

pub use session::{
    start, validate_sdp_profile, RemoteVideoFrame, RtcCandidate, RtcConfig, RtcEvent, RtcHandle,
    RtcIceServer, RtcVideoConfig,
};

use thiserror::Error;

/// A peer connection failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RtcError {
    /// The WebRTC runtime is unavailable.
    #[error("the WebRTC runtime is unavailable")]
    Runtime,
    /// The peer connection could not be built.
    #[error("the peer connection could not be built: {0}")]
    Build(String),
    /// SDP was invalid or could not be applied.
    #[error("the SDP is invalid: {0}")]
    Sdp(String),
    /// The configuration was invalid.
    #[error("the voice peer configuration is invalid: {0}")]
    InvalidConfig(&'static str),
    /// A video track could not be configured.
    #[error("the video track is invalid: {0}")]
    Video(String),
}
