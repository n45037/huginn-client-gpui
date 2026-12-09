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

//! Tokio-backed WebRTC peer session for one voice channel.
//!
//! The app exchanges SDP/ICE through the gateway; this module owns the
//! PeerConnection, the Opus local track, and remote track decoding. It never
//! logs SDP, candidates, or TURN credentials.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::RtcError;
use async_trait::async_trait;
use huginn_audio::{AudioFrame, OpusDecoder, OpusEncoder, PlaybackFrame};
use rtc::{
    media::Sample,
    media_stream::MediaStreamTrack,
    peer_connection::{
        configuration::{
            interceptor_registry::register_default_interceptors,
            media_engine::{MediaEngine, MIME_TYPE_OPUS},
            RTCConfigurationBuilder,
        },
        sdp::RTCSessionDescription,
        transport::{RTCIceCandidateInit, RTCIceServer},
    },
    rtp_transceiver::{
        rtp_sender::{RTCRtpCodec, RTCRtpCodingParameters, RTCRtpEncodingParameters, RtpCodecKind},
        PayloadType, SSRC,
    },
};
use tokio::sync::mpsc;
use tracing::{debug, warn};
use webrtc::{
    media_stream::{
        track_local::{static_sample::TrackLocalStaticSample, TrackLocal},
        track_remote::{TrackRemote, TrackRemoteEvent},
        Track,
    },
    peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCIceGatheringState,
        RTCPeerConnectionIceEvent, RTCPeerConnectionState,
    },
    runtime::{default_runtime, Runtime},
};

/// One STUN/TURN server for the peer connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtcIceServer {
    /// STUN or TURN URLs.
    pub urls: Vec<String>,
    /// TURN username.
    pub username: Option<String>,
    /// TURN credential.
    pub credential: Option<String>,
}

/// Peer configuration from a `VoiceSession`.
#[derive(Clone, Debug)]
pub struct RtcConfig {
    /// ICE servers.
    pub ice_servers: Vec<RtcIceServer>,
    /// Opus channel count, 1 or 2.
    pub channels: u8,
    /// Opus bitrate ceiling.
    pub max_bitrate_bps: u32,
    /// In-band FEC.
    pub fec: bool,
    /// DTX.
    pub dtx: bool,
    /// Whether the client is the polite peer.
    pub polite: bool,
    /// Decoded remote audio destination.
    pub playback: mpsc::UnboundedSender<PlaybackFrame>,
}

/// One local ICE candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtcCandidate {
    /// Candidate attribute string.
    pub candidate: String,
    /// SDP media ID.
    pub sdp_mid: Option<String>,
    /// SDP media line index.
    pub sdp_mline_index: Option<u8>,
    /// ICE username fragment.
    pub username_fragment: Option<String>,
}

/// Events emitted by the peer session.
#[derive(Debug)]
pub enum RtcEvent {
    /// A local offer is ready to send.
    LocalOffer {
        /// Negotiation identifier.
        negotiation_id: String,
        /// SDP offer.
        sdp: String,
    },
    /// A local answer is ready to send.
    LocalAnswer {
        /// Negotiation identifier.
        negotiation_id: String,
        /// SDP answer.
        sdp: String,
    },
    /// A local ICE candidate, or end-of-candidates when `candidate` is `None`.
    LocalIce {
        /// Negotiation identifier.
        negotiation_id: String,
        /// Candidate.
        candidate: Option<RtcCandidate>,
    },
    /// The peer connection is usable.
    Connected,
    /// The peer connection was lost.
    Disconnected,
    /// A remote track ended.
    TrackEnded {
        /// Author user ID parsed from the SFU track ID.
        user_id: String,
    },
    /// A peer operation failed.
    Error(String),
}

/// Commands accepted by the peer task.
enum RtcCommand {
    CreateOffer,
    ApplyRemoteOffer {
        negotiation_id: String,
        sdp: String,
    },
    ApplyRemoteAnswer {
        negotiation_id: String,
        sdp: String,
    },
    AddRemoteIce {
        negotiation_id: String,
        candidate: Option<RtcCandidate>,
    },
    Audio(AudioFrame),
    Mute(bool),
    Close,
}

/// A running peer session.
pub struct RtcHandle {
    commands: mpsc::UnboundedSender<RtcCommand>,
    events: mpsc::UnboundedReceiver<RtcEvent>,
}

impl RtcHandle {
    /// Creates the initial local offer.
    pub fn create_offer(&self) {
        let _ = self.commands.send(RtcCommand::CreateOffer);
    }

    /// Applies a server offer as the polite peer.
    pub fn apply_offer(&self, negotiation_id: impl Into<String>, sdp: impl Into<String>) {
        let _ = self.commands.send(RtcCommand::ApplyRemoteOffer {
            negotiation_id: negotiation_id.into(),
            sdp: sdp.into(),
        });
    }

    /// Applies the server answer to the current local offer.
    pub fn apply_answer(&self, negotiation_id: impl Into<String>, sdp: impl Into<String>) {
        let _ = self.commands.send(RtcCommand::ApplyRemoteAnswer {
            negotiation_id: negotiation_id.into(),
            sdp: sdp.into(),
        });
    }

    /// Adds a server ICE candidate.
    pub fn add_ice(&self, negotiation_id: impl Into<String>, candidate: Option<RtcCandidate>) {
        let _ = self.commands.send(RtcCommand::AddRemoteIce {
            negotiation_id: negotiation_id.into(),
            candidate,
        });
    }

    /// Queues one captured frame for encoding.
    pub fn push_audio(&self, frame: AudioFrame) {
        let _ = self.commands.send(RtcCommand::Audio(frame));
    }

    /// Mutes or unmutes the local track.
    pub fn set_muted(&self, muted: bool) {
        let _ = self.commands.send(RtcCommand::Mute(muted));
    }

    /// Closes the peer connection.
    pub fn close(&self) {
        let _ = self.commands.send(RtcCommand::Close);
    }

    /// Waits for the next peer event.
    pub async fn recv(&mut self) -> Option<RtcEvent> {
        self.events.recv().await
    }
}

impl Drop for RtcHandle {
    fn drop(&mut self) {
        self.close();
    }
}

/// Starts a peer session on the current Tokio runtime.
pub async fn start(config: RtcConfig) -> Result<RtcHandle, RtcError> {
    if !matches!(config.channels, 1 | 2) {
        return Err(RtcError::InvalidConfig("Opus channels must be 1 or 2"));
    }
    let runtime = default_runtime().ok_or(RtcError::Runtime)?;
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let (commands_tx, commands_rx) = mpsc::unbounded_channel();
    let negotiation = Arc::new(Mutex::new(None::<String>));

    let mut media_engine = MediaEngine::default();
    media_engine
        .register_default_codecs()
        .map_err(|error| RtcError::Build(error.to_string()))?;
    let registry =
        register_default_interceptors(rtc::interceptor::Registry::new(), &mut media_engine)
            .map_err(|error| RtcError::Build(error.to_string()))?;

    let ice_servers = config
        .ice_servers
        .iter()
        .map(|server| RTCIceServer {
            urls: server.urls.clone(),
            username: server.username.clone().unwrap_or_default(),
            credential: server.credential.clone().unwrap_or_default(),
        })
        .collect();
    let configuration = RTCConfigurationBuilder::new()
        .with_ice_servers(ice_servers)
        .build();

    let handler = Arc::new(PeerHandler {
        events: events_tx.clone(),
        negotiation: negotiation.clone(),
        playback: config.playback.clone(),
        channels: config.channels,
    });
    let peer = PeerConnectionBuilder::new()
        .with_configuration(configuration)
        .with_media_engine(media_engine)
        .with_interceptor_registry(registry)
        .with_handler(handler)
        .with_runtime(runtime.clone())
        .with_udp_addrs(vec!["0.0.0.0:0".to_owned()])
        .build()
        .await
        .map_err(|error| RtcError::Build(error.to_string()))?;

    let ssrc = rand::random::<u32>();
    let track = Arc::new(
        TrackLocalStaticSample::new(
            Instant::now(),
            MediaStreamTrack::new(
                "voice".to_owned(),
                "audio-local".to_owned(),
                "Microphone".to_owned(),
                RtpCodecKind::Audio,
                vec![RTCRtpEncodingParameters {
                    rtp_coding_parameters: RTCRtpCodingParameters {
                        ssrc: Some(ssrc),
                        ..Default::default()
                    },
                    codec: RTCRtpCodec {
                        mime_type: MIME_TYPE_OPUS.to_owned(),
                        clock_rate: 48_000,
                        channels: u16::from(config.channels),
                        sdp_fmtp_line: "minptime=10;useinbandfec=1".to_owned(),
                        rtcp_feedback: Vec::new(),
                    },
                    ..Default::default()
                }],
            ),
        )
        .map_err(|error| RtcError::Build(error.to_string()))?,
    );
    peer.add_track(track.clone() as Arc<dyn TrackLocal>)
        .await
        .map_err(|error| RtcError::Build(error.to_string()))?;

    tokio::spawn(run(
        peer,
        track,
        ssrc,
        config,
        commands_rx,
        events_tx,
        negotiation,
        runtime,
    ));

    Ok(RtcHandle {
        commands: commands_tx,
        events: events_rx,
    })
}

#[allow(clippy::too_many_arguments)]
async fn run(
    peer: impl PeerConnection,
    track: Arc<TrackLocalStaticSample>,
    ssrc: u32,
    config: RtcConfig,
    mut commands: mpsc::UnboundedReceiver<RtcCommand>,
    events: mpsc::UnboundedSender<RtcEvent>,
    negotiation: Arc<Mutex<Option<String>>>,
    _runtime: Arc<dyn Runtime>,
) {
    let mut encoder = match OpusEncoder::new(
        config.channels,
        config.max_bitrate_bps,
        config.fec,
        config.dtx,
    ) {
        Ok(encoder) => encoder,
        Err(error) => {
            let _ = events.send(RtcEvent::Error(error.to_string()));
            return;
        }
    };
    let mut muted = false;
    let mut local_offer = false;
    let mut reoffer = false;

    while let Some(command) = commands.recv().await {
        match command {
            RtcCommand::CreateOffer => {
                if let Err(error) =
                    create_offer(&peer, &events, &negotiation, &mut local_offer).await
                {
                    let _ = events.send(RtcEvent::Error(error.to_string()));
                }
            }
            RtcCommand::ApplyRemoteAnswer {
                negotiation_id,
                sdp,
            } => {
                if !current_negotiation(&negotiation, &negotiation_id) {
                    continue;
                }
                if let Err(error) = apply_answer(&peer, &sdp).await {
                    let _ = events.send(RtcEvent::Error(error.to_string()));
                    continue;
                }
                local_offer = false;
            }
            RtcCommand::ApplyRemoteOffer {
                negotiation_id,
                sdp,
            } => {
                if local_offer {
                    if !config.polite {
                        let _ = events.send(RtcEvent::Error(
                            "the server offered while a local offer was outstanding".to_owned(),
                        ));
                        continue;
                    }
                    let rollback = match RTCSessionDescription::rollback(None) {
                        Ok(rollback) => rollback,
                        Err(error) => {
                            let _ = events.send(RtcEvent::Error(error.to_string()));
                            continue;
                        }
                    };
                    if let Err(error) = peer.set_local_description(rollback).await {
                        let _ = events.send(RtcEvent::Error(error.to_string()));
                        continue;
                    }
                    local_offer = false;
                    reoffer = true;
                }
                set_negotiation(&negotiation, &negotiation_id);
                let offer = match validate_and_parse_offer(&sdp) {
                    Ok(offer) => offer,
                    Err(error) => {
                        let _ = events.send(RtcEvent::Error(error.to_string()));
                        continue;
                    }
                };
                if let Err(error) = peer.set_remote_description(offer).await {
                    let _ = events.send(RtcEvent::Error(error.to_string()));
                    continue;
                }
                let answer = match peer.create_answer(None).await {
                    Ok(answer) => answer,
                    Err(error) => {
                        let _ = events.send(RtcEvent::Error(error.to_string()));
                        continue;
                    }
                };
                if let Err(error) = peer.set_local_description(answer).await {
                    let _ = events.send(RtcEvent::Error(error.to_string()));
                    continue;
                }
                if let Some(description) = peer.local_description().await {
                    let _ = events.send(RtcEvent::LocalAnswer {
                        negotiation_id: negotiation_id.clone(),
                        sdp: description.sdp,
                    });
                }
                if reoffer {
                    reoffer = false;
                    if let Err(error) =
                        create_offer(&peer, &events, &negotiation, &mut local_offer).await
                    {
                        let _ = events.send(RtcEvent::Error(error.to_string()));
                    }
                }
            }
            RtcCommand::AddRemoteIce {
                negotiation_id,
                candidate,
            } => {
                if !current_negotiation(&negotiation, &negotiation_id) {
                    continue;
                }
                let Some(candidate) = candidate else {
                    continue;
                };
                let init = RTCIceCandidateInit {
                    candidate: candidate.candidate,
                    sdp_mid: candidate.sdp_mid,
                    sdp_mline_index: candidate.sdp_mline_index.map(u16::from),
                    username_fragment: candidate.username_fragment,
                    url: None,
                };
                if let Err(error) = peer.add_ice_candidate(init).await {
                    debug!(%error, "remote ICE candidate was rejected");
                }
            }
            RtcCommand::Audio(frame) => {
                if muted || frame.is_empty() {
                    continue;
                }
                let samples = if config.channels == 1 {
                    frame.samples.clone()
                } else {
                    let mut stereo = Vec::with_capacity(frame.samples.len() * 2);
                    for sample in &frame.samples {
                        stereo.push(*sample);
                        stereo.push(*sample);
                    }
                    stereo
                };
                let encoded = match encoder.encode(&samples) {
                    Ok(encoded) => encoded,
                    Err(error) => {
                        warn!(%error, "voice frame could not be encoded");
                        continue;
                    }
                };
                let sample = Sample {
                    data: encoded.into(),
                    timestamp: Instant::now(),
                    duration: Duration::from_millis(20),
                    packet_timestamp: 0,
                    prev_dropped_packets: 0,
                    prev_padding_packets: 0,
                };
                if let Err(error) = track
                    .write_sample(ssrc as SSRC, 111 as PayloadType, &sample, &[])
                    .await
                {
                    debug!(%error, "voice sample could not be written");
                }
            }
            RtcCommand::Mute(value) => {
                muted = value;
                track.set_muted(value).await;
            }
            RtcCommand::Close => break,
        }
    }
    let _ = peer.close().await;
    let _ = events.send(RtcEvent::Disconnected);
}

async fn create_offer(
    peer: &(impl PeerConnection + ?Sized),
    events: &mpsc::UnboundedSender<RtcEvent>,
    negotiation: &Arc<Mutex<Option<String>>>,
    local_offer: &mut bool,
) -> Result<(), RtcError> {
    let negotiation_id = new_negotiation_id();
    set_negotiation(negotiation, &negotiation_id);
    let offer = peer
        .create_offer(None)
        .await
        .map_err(|error| RtcError::Sdp(error.to_string()))?;
    peer.set_local_description(offer)
        .await
        .map_err(|error| RtcError::Sdp(error.to_string()))?;
    let sdp = peer
        .local_description()
        .await
        .ok_or(RtcError::Sdp("the local offer was not stored".to_owned()))?
        .sdp;
    validate_sdp_profile(&sdp)?;
    *local_offer = true;
    let _ = events.send(RtcEvent::LocalOffer {
        negotiation_id,
        sdp,
    });
    Ok(())
}

async fn apply_answer(peer: &(impl PeerConnection + ?Sized), sdp: &str) -> Result<(), RtcError> {
    validate_sdp_profile(sdp)?;
    let answer = RTCSessionDescription::answer(sdp.to_owned())
        .map_err(|error| RtcError::Sdp(error.to_string()))?;
    peer.set_remote_description(answer)
        .await
        .map_err(|error| RtcError::Sdp(error.to_string()))
}

fn validate_and_parse_offer(sdp: &str) -> Result<RTCSessionDescription, RtcError> {
    validate_sdp_profile(sdp)?;
    RTCSessionDescription::offer(sdp.to_owned()).map_err(|error| RtcError::Sdp(error.to_string()))
}

/// Rejects SDP that lacks the pinned v1 profile elements.
pub fn validate_sdp_profile(sdp: &str) -> Result<(), RtcError> {
    if sdp.is_empty() || sdp.len() > 262_144 {
        return Err(RtcError::Sdp("SDP size is invalid".to_owned()));
    }
    let lower = sdp.to_ascii_lowercase();
    for required in [
        "v=0",
        "m=audio",
        "udp/tls/rtp/savpf",
        "a=rtcp-mux",
        "a=group:bundle",
        "a=fingerprint:",
        "a=setup:",
    ] {
        if !lower.contains(required) {
            return Err(RtcError::Sdp(format!(
                "SDP is missing required profile element {required}"
            )));
        }
    }
    Ok(())
}

fn new_negotiation_id() -> String {
    format!("negotiation-{:016x}", rand::random::<u64>())
}

fn set_negotiation(shared: &Arc<Mutex<Option<String>>>, value: &str) {
    if let Ok(mut guard) = shared.lock() {
        *guard = Some(value.to_owned());
    }
}

fn current_negotiation(shared: &Arc<Mutex<Option<String>>>, value: &str) -> bool {
    shared
        .lock()
        .map(|guard| guard.as_deref() == Some(value))
        .unwrap_or(false)
}

struct PeerHandler {
    events: mpsc::UnboundedSender<RtcEvent>,
    negotiation: Arc<Mutex<Option<String>>>,
    playback: mpsc::UnboundedSender<PlaybackFrame>,
    channels: u8,
}

#[async_trait]
impl PeerConnectionEventHandler for PeerHandler {
    async fn on_ice_candidate(&self, event: RTCPeerConnectionIceEvent) {
        let Some(negotiation_id) = self.negotiation.lock().ok().and_then(|guard| guard.clone())
        else {
            return;
        };
        let Ok(init) = event.candidate.to_json() else {
            return;
        };
        let candidate = RtcCandidate {
            candidate: init.candidate,
            sdp_mid: init.sdp_mid.filter(|value| !value.is_empty()),
            sdp_mline_index: init
                .sdp_mline_index
                .and_then(|value| u8::try_from(value).ok()),
            username_fragment: init.username_fragment,
        };
        let _ = self.events.send(RtcEvent::LocalIce {
            negotiation_id,
            candidate: Some(candidate),
        });
    }

    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state != RTCIceGatheringState::Complete {
            return;
        }
        if let Ok(guard) = self.negotiation.lock() {
            if let Some(negotiation_id) = guard.clone() {
                let _ = self.events.send(RtcEvent::LocalIce {
                    negotiation_id,
                    candidate: None,
                });
            }
        }
    }

    async fn on_connection_state_change(&self, state: RTCPeerConnectionState) {
        let event = match state {
            RTCPeerConnectionState::Connected => RtcEvent::Connected,
            RTCPeerConnectionState::Disconnected
            | RTCPeerConnectionState::Failed
            | RTCPeerConnectionState::Closed => RtcEvent::Disconnected,
            _ => return,
        };
        let _ = self.events.send(event);
    }

    async fn on_track(&self, track: Arc<dyn TrackRemote>) {
        let track_id = track.track_id().await;
        let user_id = track_id
            .strip_prefix("audio-")
            .unwrap_or(&track_id)
            .to_owned();
        let playback = self.playback.clone();
        let events = self.events.clone();
        let mut decoder = match OpusDecoder::new(self.channels) {
            Ok(decoder) => decoder,
            Err(error) => {
                let _ = events.send(RtcEvent::Error(error.to_string()));
                return;
            }
        };
        tokio::spawn(async move {
            while let Some(event) = track.poll().await {
                match event {
                    TrackRemoteEvent::OnRtpPacket(packet) => {
                        match decoder.decode(&packet.payload, 960) {
                            Ok(samples) => {
                                let channels = usize::from(decoder.channels());
                                let mono = if channels == 1 {
                                    samples
                                } else {
                                    huginn_audio::downmix(&samples, channels)
                                };
                                let _ = playback.send(PlaybackFrame {
                                    user_id: user_id.clone(),
                                    samples: mono,
                                });
                            }
                            Err(error) => debug!(%error, "remote voice frame could not be decoded"),
                        }
                    }
                    TrackRemoteEvent::OnEnded => break,
                    _ => {}
                }
            }
            let _ = events.send(RtcEvent::TrackEnded { user_id });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SDP: &str = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\na=ice-options:trickle\r\na=fingerprint:sha-256 AA\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=rtcp-mux\r\na=setup:actpass\r\n";

    #[test]
    fn sdp_profile_validation_accepts_the_pinned_elements() {
        assert!(validate_sdp_profile(SDP).is_ok());
    }

    #[test]
    fn sdp_profile_validation_rejects_missing_elements() {
        for broken in [
            "",
            "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n",
            &SDP.replace("a=rtcp-mux\r\n", ""),
            &SDP.replace("a=group:BUNDLE 0\r\n", ""),
            &SDP.replace("a=fingerprint:sha-256 AA\r\n", ""),
            &SDP.replace("a=setup:actpass\r\n", ""),
        ] {
            assert!(validate_sdp_profile(broken).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn negotiation_ids_are_url_safe() {
        let id = new_negotiation_id();
        assert!((8..=64).contains(&id.len()));
        assert!(id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'-')));
    }

    #[tokio::test]
    async fn peer_creates_a_profile_offer() {
        let (playback, _playback_rx) = mpsc::unbounded_channel();
        let config = RtcConfig {
            ice_servers: Vec::new(),
            channels: 1,
            max_bitrate_bps: 64_000,
            fec: true,
            dtx: true,
            polite: true,
            playback,
        };
        let mut handle = start(config).await.expect("peer");
        handle.create_offer();
        let event = tokio::time::timeout(Duration::from_secs(10), handle.recv())
            .await
            .expect("offer timeout")
            .expect("event");
        match event {
            RtcEvent::LocalOffer {
                negotiation_id,
                sdp,
            } => {
                assert!(negotiation_id.starts_with("negotiation-"));
                assert!(validate_sdp_profile(&sdp).is_ok());
                assert!(sdp.to_ascii_lowercase().contains("a=setup:"));
            }
            other => panic!("expected local offer, got {other:?}"),
        }
        handle.close();
    }
}
