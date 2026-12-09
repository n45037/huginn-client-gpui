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

//! Audio capture, playback, Opus, and the voice audio pipeline.
//!
//! Device streams live on a dedicated audio thread. Network and UI work never
//! block on a device, and no audio buffer is persisted.

mod codec;
mod engine;

pub use codec::{
    downmix, AudioFrame, OpusDecoder, OpusEncoder, PlaybackFrame, CAPTURE_FRAME_SAMPLES,
    OPUS_SAMPLE_RATE,
};
pub use engine::{
    list_devices, start, AudioCommand, AudioConfig, AudioDeviceInfo, AudioDeviceKind, AudioEvent,
    AudioHandle, AudioInput,
};

use thiserror::Error;

/// An audio engine or codec failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum AudioError {
    /// The default audio host could not be queried.
    #[error("audio host error: {0}")]
    Host(String),
    /// No input device is available.
    #[error("no audio input device is available")]
    NoInputDevice,
    /// No output device is available.
    #[error("no audio output device is available")]
    NoOutputDevice,
    /// A configured device ID does not exist.
    #[error("audio device {0:?} was not found")]
    DeviceNotFound(String),
    /// A device configuration could not be queried or built.
    #[error("audio configuration error: {0}")]
    Config(String),
    /// The device does not accept 48 kHz f32 or i16.
    #[error("audio device does not support 48 kHz f32 or i16 streams")]
    UnsupportedSampleRate,
    /// The device uses a sample format this client cannot convert.
    #[error("audio device uses an unsupported sample format")]
    UnsupportedSampleFormat,
    /// A stream could not be built or started.
    #[error("audio stream error: {0}")]
    Stream(String),
    /// The audio thread could not start.
    #[error("audio thread error: {0}")]
    Thread(String),
    /// Opus rejected a frame or parameter.
    #[error("Opus error: {0}")]
    Opus(String),
    /// A PCM frame is empty or has an invalid size.
    #[error("audio frame is invalid")]
    InvalidFrame,
}
