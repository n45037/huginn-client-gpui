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

//! VP8 encode and decode.
//!
//! The pure-Rust codecs keep the media pipeline portable and avoid a bundled
//! native codec. Frames are encoded and decoded one at a time; a decoder that
//! lost a reference frame reports [`MediaError::NeedKeyframe`] so the peer can
//! request a PLI.

use std::time::{Duration, Instant};

use vp8_decoder::{DecodeError, Decoder, Picture as DecodedPicture};
use vp8_encoder::{Encoder, EncoderConfig, Picture};

use crate::{frame::VideoFrame, MediaError, MAX_PIXELS};

/// The smallest accepted target bitrate.
pub const MIN_BITRATE_BPS: u32 = 32_000;

/// The largest accepted target bitrate.
pub const MAX_BITRATE_BPS: u32 = 20_000_000;

/// The largest number of pixels accepted by the remote VP8 decoder.
pub const MAX_DECODE_PIXELS: u64 = 3840 * 2160;

/// One encoded VP8 frame, starting at the frame tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedVideoFrame {
    /// One raw VP8 frame.
    pub data: Vec<u8>,
    /// Coded width in pixels.
    pub width: u32,
    /// Coded height in pixels.
    pub height: u32,
    /// Whether this is a keyframe.
    pub keyframe: bool,
    /// Capture instant used as the RTP timestamp origin.
    pub timestamp: Instant,
    /// Nominal frame duration.
    pub duration: Duration,
}

/// A real-time VP8 encoder for one video source.
pub struct Vp8Encoder {
    width: u32,
    height: u32,
    fps: u32,
    bitrate_bps: u32,
    duration: Duration,
    inner: Encoder,
}

impl Vp8Encoder {
    /// Creates an encoder for exactly `width` x `height` frames.
    pub fn new(width: u32, height: u32, fps: u32, bitrate_bps: u32) -> Result<Self, MediaError> {
        if width == 0
            || height == 0
            || width > crate::MAX_DIMENSION
            || height > crate::MAX_DIMENSION
            || u64::from(width) * u64::from(height) > MAX_PIXELS
            || fps == 0
            || fps > 60
            || !(MIN_BITRATE_BPS..=MAX_BITRATE_BPS).contains(&bitrate_bps)
        {
            return Err(MediaError::InvalidConfig(
                "video dimensions, frame rate, or bitrate are invalid",
            ));
        }
        let config = EncoderConfig::new(width, height, fps, bitrate_bps);
        let inner = Encoder::new(config)
            .map_err(|error| MediaError::Encode(format!("VP8 encoder: {error}")))?;
        Ok(Self {
            width,
            height,
            fps,
            bitrate_bps,
            duration: Duration::from_secs_f64(1.0 / f64::from(fps)),
            inner,
        })
    }

    /// Coded width.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Coded height.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Whether the next frame is a keyframe.
    pub fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }

    /// Changes the target bitrate without forcing a keyframe.
    pub fn set_bitrate(&mut self, bitrate_bps: u32) -> Result<(), MediaError> {
        if !(MIN_BITRATE_BPS..=MAX_BITRATE_BPS).contains(&bitrate_bps) {
            return Err(MediaError::InvalidConfig("video bitrate is invalid"));
        }
        self.bitrate_bps = bitrate_bps;
        self.inner.set_rates(bitrate_bps, self.fps);
        Ok(())
    }

    /// Encodes one frame. The frame must already have the configured size.
    ///
    /// Rate control may skip a frame; `Ok(None)` means the caller should not
    /// send anything for this capture tick.
    pub fn encode(&mut self, frame: &VideoFrame) -> Result<Option<EncodedVideoFrame>, MediaError> {
        self.encode_with_keyframe(frame, false)
    }

    /// Encodes one frame, optionally forcing a keyframe.
    pub fn encode_with_keyframe(
        &mut self,
        frame: &VideoFrame,
        force_keyframe: bool,
    ) -> Result<Option<EncodedVideoFrame>, MediaError> {
        if frame.width() != self.width || frame.height() != self.height {
            return Err(MediaError::InvalidConfig(
                "the video frame does not match the encoder size",
            ));
        }
        let i420 = frame.to_i420();
        let picture = Picture::from_i420(i420.data(), self.width, self.height)
            .ok_or(MediaError::InvalidFrame)?;
        let encoded = self
            .inner
            .encode(&picture, force_keyframe)
            .map_err(|error| MediaError::Encode(format!("VP8 encoder: {error}")))?;
        Ok(encoded.map(|frame| EncodedVideoFrame {
            data: frame.data,
            width: self.width,
            height: self.height,
            keyframe: frame.keyframe,
            timestamp: Instant::now(),
            duration: self.duration,
        }))
    }
}

/// A VP8 decoder for one remote video track.
pub struct Vp8Decoder {
    inner: Decoder,
}

impl Vp8Decoder {
    /// Creates a decoder waiting for its first keyframe.
    pub fn new() -> Self {
        let mut inner = Decoder::new();
        inner.set_max_pixels(MAX_DECODE_PIXELS);
        Self { inner }
    }

    /// Decodes one raw VP8 frame.
    ///
    /// `Ok(None)` means a hidden frame updated the references but produced no
    /// picture. [`MediaError::NeedKeyframe`] means the caller should request a
    /// keyframe and drop frames until one arrives.
    pub fn decode(&mut self, frame: &[u8]) -> Result<Option<VideoFrame>, MediaError> {
        match self.inner.decode(frame) {
            Ok(Some(picture)) => decode_picture(&picture).map(Some),
            Ok(None) => Ok(None),
            Err(DecodeError::NeedKeyframe) => Err(MediaError::NeedKeyframe),
            Err(error) => Err(MediaError::Decode(format!("VP8 decoder: {error}"))),
        }
    }
}

impl Default for Vp8Decoder {
    fn default() -> Self {
        Self::new()
    }
}

fn decode_picture(picture: &DecodedPicture<'_>) -> Result<VideoFrame, MediaError> {
    let i420 = crate::I420Frame::new(picture.width, picture.height, picture.to_i420())
        .ok_or(MediaError::InvalidFrame)?;
    i420.to_rgba()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(width: u32, height: u32) -> VideoFrame {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                rgba.push((x * 255 / width.max(1)) as u8);
                rgba.push((y * 255 / height.max(1)) as u8);
                rgba.push(((x + y) * 255 / (width + height).max(1)) as u8);
                rgba.push(255);
            }
        }
        VideoFrame::new(width, height, rgba).expect("frame")
    }

    #[test]
    fn encoder_validates_configuration() {
        assert!(Vp8Encoder::new(0, 10, 30, 500_000).is_err());
        assert!(Vp8Encoder::new(10, 10, 0, 500_000).is_err());
        assert!(Vp8Encoder::new(10, 10, 30, 1).is_err());
        assert!(Vp8Encoder::new(10, 10, 30, 500_000).is_ok());
    }

    #[test]
    fn encoder_requires_matching_frame_size() {
        let mut encoder = Vp8Encoder::new(16, 16, 30, 500_000).expect("encoder");
        assert!(encoder.encode(&gradient(8, 8)).is_err());
    }

    #[test]
    fn vp8_round_trip_decodes_the_first_keyframe() {
        let mut encoder = Vp8Encoder::new(64, 64, 30, 1_000_000).expect("encoder");
        let frame = gradient(64, 64);
        let encoded = encoder
            .encode(&frame)
            .expect("encode")
            .expect("a keyframe is not skipped");
        assert!(encoded.keyframe);
        assert!(!encoded.data.is_empty());
        assert_eq!(encoded.width, 64);
        assert_eq!(encoded.height, 64);

        let mut decoder = Vp8Decoder::new();
        let decoded = decoder
            .decode(&encoded.data)
            .expect("decode")
            .expect("visible frame");
        assert_eq!(decoded.width(), 64);
        assert_eq!(decoded.height(), 64);
        assert_eq!(decoded.rgba().len(), 64 * 64 * 4);
    }

    #[test]
    fn decoder_requires_a_keyframe_first() {
        let mut encoder = Vp8Encoder::new(32, 32, 30, 500_000).expect("encoder");
        let _keyframe = encoder
            .encode(&gradient(32, 32))
            .expect("encode")
            .expect("keyframe");
        let interframe = encoder.encode(&gradient(32, 32)).expect("encode");
        let Some(interframe) = interframe else {
            return;
        };
        assert!(!interframe.keyframe);
        let mut decoder = Vp8Decoder::new();
        assert!(matches!(
            decoder.decode(&interframe.data),
            Err(MediaError::NeedKeyframe)
        ));
    }

    #[test]
    fn keyframe_requests_are_coalesced() {
        let mut encoder = Vp8Encoder::new(32, 32, 30, 500_000).expect("encoder");
        encoder.request_keyframe();
        encoder.request_keyframe();
        let encoded = encoder
            .encode(&gradient(32, 32))
            .expect("encode")
            .expect("keyframe");
        assert!(encoded.keyframe);
    }

    #[test]
    fn bitrate_changes_are_validated() {
        let mut encoder = Vp8Encoder::new(32, 32, 30, 500_000).expect("encoder");
        assert!(encoder.set_bitrate(10).is_err());
        assert!(encoder.set_bitrate(800_000).is_ok());
    }
}
