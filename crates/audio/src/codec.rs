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

//! Opus encode/decode and PCM frame types.
//!
//! Frames are 48 kHz f32. Capture and playback frames are mono; encoded Opus
//! may be mono or stereo according to the negotiated media policy.

use opus::{Application, Bitrate, Channels, Decoder, Encoder};

use crate::AudioError;

/// The mandatory Opus sample rate.
pub const OPUS_SAMPLE_RATE: u32 = 48_000;

/// One 20 ms mono capture frame at 48 kHz.
pub const CAPTURE_FRAME_SAMPLES: usize = 960;

/// Raw PCM captured from the microphone.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioFrame {
    /// Mono f32 samples at 48 kHz.
    pub samples: Vec<f32>,
}

impl AudioFrame {
    /// Builds a frame from mono samples.
    pub fn new(samples: Vec<f32>) -> Self {
        Self { samples }
    }

    /// Number of samples.
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Whether the frame has no samples.
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

/// One decoded remote frame tagged with its author for per-user volume.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackFrame {
    /// Author user ID.
    pub user_id: String,
    /// Mono f32 samples at 48 kHz.
    pub samples: Vec<f32>,
}

/// One Opus encoder.
pub struct OpusEncoder {
    inner: Encoder,
}

impl OpusEncoder {
    /// Builds a 48 kHz Opus encoder with the session's media policy.
    pub fn new(
        channels: u8,
        max_bitrate_bps: u32,
        fec: bool,
        dtx: bool,
    ) -> Result<Self, AudioError> {
        let channels = channels_from_u8(channels)?;
        let mut inner = Encoder::new(OPUS_SAMPLE_RATE, channels, Application::Voip)
            .map_err(|error| AudioError::Opus(error.to_string()))?;
        inner
            .set_bitrate(Bitrate::Bits(max_bitrate_bps as i32))
            .map_err(|error| AudioError::Opus(error.to_string()))?;
        inner
            .set_inband_fec(fec)
            .map_err(|error| AudioError::Opus(error.to_string()))?;
        inner
            .set_dtx(dtx)
            .map_err(|error| AudioError::Opus(error.to_string()))?;
        Ok(Self { inner })
    }

    /// Encodes interleaved f32 samples.
    pub fn encode(&mut self, samples: &[f32]) -> Result<Vec<u8>, AudioError> {
        if samples.is_empty() {
            return Err(AudioError::InvalidFrame);
        }
        self.inner
            .encode_vec_float(samples, 4_000)
            .map_err(|error| AudioError::Opus(error.to_string()))
    }
}

/// One Opus decoder.
pub struct OpusDecoder {
    inner: Decoder,
    channels: u8,
}

impl OpusDecoder {
    /// Builds a decoder for the negotiated channel count.
    pub fn new(channels: u8) -> Result<Self, AudioError> {
        let channels = channels_from_u8(channels)?;
        let inner = Decoder::new(OPUS_SAMPLE_RATE, channels)
            .map_err(|error| AudioError::Opus(error.to_string()))?;
        Ok(Self {
            inner,
            channels: channels as u8,
        })
    }

    /// Decodes one packet into interleaved f32 samples.
    pub fn decode(
        &mut self,
        packet: &[u8],
        max_frame_samples: usize,
    ) -> Result<Vec<f32>, AudioError> {
        if packet.is_empty() || max_frame_samples == 0 {
            return Err(AudioError::InvalidFrame);
        }
        let mut output = vec![0.0f32; max_frame_samples * self.channels as usize];
        let samples = self
            .inner
            .decode_float(packet, &mut output, false)
            .map_err(|error| AudioError::Opus(error.to_string()))?;
        output.truncate(samples * self.channels as usize);
        Ok(output)
    }

    /// Runs Opus packet-loss concealment for one missing frame.
    pub fn conceal(&mut self, max_frame_samples: usize) -> Result<Vec<f32>, AudioError> {
        if max_frame_samples == 0 {
            return Err(AudioError::InvalidFrame);
        }
        let mut output = vec![0.0f32; max_frame_samples * self.channels as usize];
        let samples = self
            .inner
            .decode_float(&[], &mut output, false)
            .map_err(|error| AudioError::Opus(error.to_string()))?;
        output.truncate(samples * self.channels as usize);
        Ok(output)
    }

    /// The decoder's channel count.
    pub fn channels(&self) -> u8 {
        self.channels
    }
}

fn channels_from_u8(channels: u8) -> Result<Channels, AudioError> {
    match channels {
        1 => Ok(Channels::Mono),
        2 => Ok(Channels::Stereo),
        _ => Err(AudioError::InvalidFrame),
    }
}

/// Downmixes interleaved samples to mono by averaging channels.
pub fn downmix(samples: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    samples
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(frames: usize, channels: usize) -> Vec<f32> {
        let mut output = Vec::with_capacity(frames * channels);
        for index in 0..frames {
            let value = (index as f32 * 440.0 * std::f32::consts::TAU / OPUS_SAMPLE_RATE as f32)
                .sin()
                * 0.2;
            for _ in 0..channels {
                output.push(value);
            }
        }
        output
    }

    #[test]
    fn opus_round_trip_preserves_duration_and_signal() {
        let mut encoder = OpusEncoder::new(1, 64_000, true, true).expect("encoder");
        let mut decoder = OpusDecoder::new(1).expect("decoder");
        let input = sine(CAPTURE_FRAME_SAMPLES, 1);
        let packet = encoder.encode(&input).expect("encode");
        assert!(!packet.is_empty());
        let decoded = decoder
            .decode(&packet, CAPTURE_FRAME_SAMPLES)
            .expect("decode");
        assert_eq!(decoded.len(), CAPTURE_FRAME_SAMPLES);
        let energy: f32 = decoded.iter().map(|sample| sample * sample).sum();
        assert!(energy > 0.01, "decoded signal is silent");
    }

    #[test]
    fn stereo_round_trip_keeps_interleaving() {
        let mut encoder = OpusEncoder::new(2, 64_000, false, false).expect("encoder");
        let mut decoder = OpusDecoder::new(2).expect("decoder");
        let input = sine(CAPTURE_FRAME_SAMPLES, 2);
        let packet = encoder.encode(&input).expect("encode");
        let decoded = decoder
            .decode(&packet, CAPTURE_FRAME_SAMPLES)
            .expect("decode");
        assert_eq!(decoded.len(), CAPTURE_FRAME_SAMPLES * 2);
    }

    #[test]
    fn invalid_channels_and_empty_packets_are_rejected() {
        assert!(OpusEncoder::new(3, 64_000, true, true).is_err());
        assert!(OpusDecoder::new(0).is_err());
        let mut decoder = OpusDecoder::new(1).expect("decoder");
        assert!(decoder.decode(&[], CAPTURE_FRAME_SAMPLES).is_err());
    }

    #[test]
    fn conceal_produces_one_frame() {
        let mut decoder = OpusDecoder::new(1).expect("decoder");
        let samples = decoder.conceal(CAPTURE_FRAME_SAMPLES).expect("conceal");
        assert_eq!(samples.len(), CAPTURE_FRAME_SAMPLES);
    }

    #[test]
    fn downmix_averages_channels() {
        assert_eq!(downmix(&[1.0, 3.0, 2.0, 4.0], 2), vec![2.0, 3.0]);
        assert_eq!(downmix(&[0.5, -0.5], 1), vec![0.5, -0.5]);
    }
}
