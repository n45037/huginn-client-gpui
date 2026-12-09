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

//! Camera and screen capture, VP8 encode/decode, and RGBA video frames.
//!
//! This crate performs no network or UI work. Capture backends run on a
//! dedicated thread, encode VP8 in pure Rust, and emit frames and safe errors.
//! The app owns device selection and the WebRTC track; the UI only renders the
//! frames it is handed.

pub mod capture;
pub mod codec;
pub mod frame;

pub use capture::{
    enumerate_cameras, enumerate_screens, start_capture, CameraDevice, CaptureConfig, CaptureEvent,
    CaptureSource, ScreenSource, VideoCapture, MAX_HEIGHT, MAX_WIDTH, MIN_DIMENSION,
};
pub use codec::{
    EncodedVideoFrame, Vp8Decoder, Vp8Encoder, MAX_BITRATE_BPS, MAX_DECODE_PIXELS, MIN_BITRATE_BPS,
};
pub use frame::{I420Frame, VideoFrame, MAX_DIMENSION, MAX_PIXELS};

use thiserror::Error;

/// A typed media failure with a safe user-facing message.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum MediaError {
    /// The OS denied camera or screen recording permission.
    #[error("camera or screen permission was denied")]
    PermissionDenied,
    /// The selected camera or screen is not available.
    #[error("the selected video device is unavailable")]
    DeviceUnavailable,
    /// A capture or encoder setting is outside its accepted range.
    #[error("invalid video configuration: {0}")]
    InvalidConfig(&'static str),
    /// A frame buffer had the wrong size or shape.
    #[error("invalid video frame")]
    InvalidFrame,
    /// The decoder needs a keyframe before it can continue.
    #[error("a video keyframe is required")]
    NeedKeyframe,
    /// VP8 encoding failed.
    #[error("video encoding failed: {0}")]
    Encode(String),
    /// VP8 decoding failed.
    #[error("video decoding failed: {0}")]
    Decode(String),
    /// A capture backend failed outside the encode/decode path.
    #[error("video capture failed: {0}")]
    Capture(String),
}

impl MediaError {
    /// A short message that is safe to show in the UI.
    pub fn user_message(&self) -> &'static str {
        match self {
            Self::PermissionDenied => {
                "Camera or screen permission was denied. Allow access in the system settings and try again."
            }
            Self::DeviceUnavailable => "The selected video device is unavailable.",
            Self::InvalidConfig(_) => "The video settings are invalid.",
            Self::InvalidFrame => "The video source returned an invalid frame.",
            Self::NeedKeyframe => "The video stream needs a keyframe.",
            Self::Encode(_) => "The video could not be encoded.",
            Self::Decode(_) => "A remote video frame could not be decoded.",
            Self::Capture(_) => "The video source stopped.",
        }
    }

    /// Whether the failure was caused by a missing OS permission.
    pub fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_messages_are_safe_and_specific() {
        assert!(MediaError::PermissionDenied
            .user_message()
            .contains("permission"));
        assert!(MediaError::DeviceUnavailable
            .user_message()
            .contains("unavailable"));
        assert!(MediaError::Encode("secret detail".to_owned())
            .user_message()
            .contains("encoded"));
        assert!(MediaError::PermissionDenied.is_permission_denied());
        assert!(!MediaError::InvalidFrame.is_permission_denied());
    }
}
