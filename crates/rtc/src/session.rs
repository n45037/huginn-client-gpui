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
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::RtcError;
use async_trait::async_trait;
use huginn_audio::{AudioFrame, OpusDecoder, OpusEncoder, PlaybackFrame};
use huginn_media::{
    EncodedVideoFrame, VideoFrame, Vp8Decoder, MAX_BITRATE_BPS, MAX_HEIGHT, MAX_PIXELS, MAX_WIDTH,
    MIN_BITRATE_BPS, MIN_DIMENSION,
};
use rtc::{
    interceptor::{Attribute, Interceptor, Packet, Slot, StreamInfo, TaggedPacket},
    media::Sample,
    media_stream::MediaStreamTrack,
    peer_connection::{
        configuration::{
            interceptor_registry::register_default_interceptors,
            media_engine::{MediaEngine, MIME_TYPE_OPUS, MIME_TYPE_VP8},
            RTCConfigurationBuilder,
        },
        sdp::RTCSessionDescription,
        transport::{RTCIceCandidateInit, RTCIceServer},
    },
    rtcp::payload_feedbacks::{
        full_intra_request::FullIntraRequest, picture_loss_indication::PictureLossIndication,
    },
    rtp::{codec::vp8::Vp8Packet, packetizer::Depacketizer},
    rtp_transceiver::{
        rtp_sender::{RTCRtpCodec, RTCRtpCodingParameters, RTCRtpEncodingParameters, RtpCodecKind},
        PayloadType, SSRC,
    },
    sansio::Protocol,
    shared::error::Error as InterceptorError,
};
use tokio::sync::mpsc;
use tracing::{debug, warn};
use webrtc::{
    media_stream::{
        track_local::{static_sample::TrackLocalStaticSample, TrackLocal, TrackLocalEvent},
        track_remote::{TrackRemote, TrackRemoteEvent},
        Track,
    },
    peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCIceGatheringState,
        RTCPeerConnectionIceEvent, RTCPeerConnectionState,
    },
    rtp_transceiver::RtpSender,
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

/// Local camera and screen publishing settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtcVideoConfig {
    /// Coded width in pixels.
    pub width: u32,
    /// Coded height in pixels.
    pub height: u32,
    /// Target frame rate.
    pub fps: u32,
    /// Camera VP8 bitrate ceiling.
    pub camera_bitrate_bps: u32,
    /// Screen-share VP8 bitrate ceiling.
    pub screen_bitrate_bps: u32,
    /// Publish a camera track at peer start.
    pub camera: bool,
    /// Publish a screen track at peer start.
    pub screen: bool,
}

impl RtcVideoConfig {
    /// Validates video track bounds.
    pub fn validate(&self) -> Result<(), RtcError> {
        if self.width < MIN_DIMENSION
            || self.height < MIN_DIMENSION
            || self.width > MAX_WIDTH
            || self.height > MAX_HEIGHT
            || u64::from(self.width) * u64::from(self.height) > MAX_PIXELS
        {
            return Err(RtcError::InvalidConfig("video dimensions are invalid"));
        }
        if self.fps == 0 || self.fps > 60 {
            return Err(RtcError::InvalidConfig("video frame rate is invalid"));
        }
        for bitrate in [self.camera_bitrate_bps, self.screen_bitrate_bps] {
            if !(MIN_BITRATE_BPS..=MAX_BITRATE_BPS).contains(&bitrate) {
                return Err(RtcError::InvalidConfig("video bitrate is invalid"));
            }
        }
        Ok(())
    }
}

/// One decoded remote video frame.
#[derive(Clone, Debug)]
pub struct RemoteVideoFrame {
    /// Author user ID parsed from the SFU track ID.
    pub user_id: String,
    /// SFU track ID. v1 has no camera/screen source label.
    pub track_id: String,
    /// Decoded RGBA frame, downscaled for the UI.
    pub frame: VideoFrame,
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
    /// Local video publishing settings, or `None` when video is unsupported.
    pub video: Option<RtcVideoConfig>,
    /// Decoded remote video destination.
    pub video_frames: mpsc::UnboundedSender<RemoteVideoFrame>,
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
    /// A remote video track ended.
    VideoTrackEnded {
        /// Author user ID parsed from the SFU track ID.
        user_id: String,
        /// SFU track ID.
        track_id: String,
    },
    /// The remote asked the publisher for a keyframe.
    VideoKeyframeRequested {
        /// Whether the request targets the camera rather than the screen.
        camera: bool,
    },
    /// A local video track could not be configured or renegotiated.
    VideoError(String),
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
    VideoCamera(EncodedVideoFrame),
    VideoScreen(EncodedVideoFrame),
    SetVideoTracks {
        camera: bool,
        screen: bool,
    },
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

    /// Queues one encoded camera frame for packetization.
    pub fn push_camera_frame(&self, frame: EncodedVideoFrame) {
        let _ = self.commands.send(RtcCommand::VideoCamera(frame));
    }

    /// Queues one encoded screen frame for packetization.
    pub fn push_screen_frame(&self, frame: EncodedVideoFrame) {
        let _ = self.commands.send(RtcCommand::VideoScreen(frame));
    }

    /// Adds or removes the camera and screen tracks and renegotiates.
    pub fn set_video_tracks(&self, camera: bool, screen: bool) {
        let _ = self
            .commands
            .send(RtcCommand::SetVideoTracks { camera, screen });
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
    if let Some(video) = &config.video {
        video.validate()?;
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
            .map_err(|error| RtcError::Build(error.to_string()))?
            .with(Slot::from(13_500), KeyframeFeedback::default());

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
        video_frames: config.video_frames.clone(),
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

    let mut camera = None;
    let mut screen = None;
    if let Some(video) = &config.video {
        if video.camera {
            camera = Some(add_video_track(&peer, video, VideoKind::Camera, &events_tx).await?);
        }
        if video.screen {
            screen = Some(add_video_track(&peer, video, VideoKind::Screen, &events_tx).await?);
        }
    }

    tokio::spawn(run(
        peer,
        track,
        ssrc,
        config,
        commands_rx,
        events_tx,
        negotiation,
        runtime,
        camera,
        screen,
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
    mut camera: Option<LocalVideoTrack>,
    mut screen: Option<LocalVideoTrack>,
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
            RtcCommand::VideoCamera(frame) => {
                if let Some(track) = &camera {
                    write_video(track, &frame).await;
                }
            }
            RtcCommand::VideoScreen(frame) => {
                if let Some(track) = &screen {
                    write_video(track, &frame).await;
                }
            }
            RtcCommand::SetVideoTracks {
                camera: want_camera,
                screen: want_screen,
            } => {
                if let Err(error) = set_video_tracks(
                    &peer,
                    config.video.as_ref(),
                    &mut camera,
                    &mut screen,
                    want_camera,
                    want_screen,
                    &events,
                    &negotiation,
                    &mut local_offer,
                )
                .await
                {
                    let _ = events.send(RtcEvent::VideoError(error.to_string()));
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

/// One local video source track.
struct LocalVideoTrack {
    track: Arc<TrackLocalStaticSample>,
    sender: Arc<dyn RtpSender>,
    ssrc: u32,
}

/// Which local video source a track carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoKind {
    Camera,
    Screen,
}

impl VideoKind {
    fn track_id(self) -> &'static str {
        match self {
            Self::Camera => "camera-local",
            Self::Screen => "screen-local",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Camera => "Camera",
            Self::Screen => "Screen",
        }
    }

    fn bitrate(self, config: &RtcVideoConfig) -> u32 {
        match self {
            Self::Camera => config.camera_bitrate_bps,
            Self::Screen => config.screen_bitrate_bps,
        }
    }
}

/// The standard dynamic payload type used for VP8 in this client.
const VIDEO_PAYLOAD_TYPE: PayloadType = 96;

async fn add_video_track(
    peer: &(impl PeerConnection + ?Sized),
    config: &RtcVideoConfig,
    kind: VideoKind,
    events: &mpsc::UnboundedSender<RtcEvent>,
) -> Result<LocalVideoTrack, RtcError> {
    let ssrc = rand::random::<u32>();
    let track = Arc::new(
        TrackLocalStaticSample::new(
            Instant::now(),
            MediaStreamTrack::new(
                "voice".to_owned(),
                kind.track_id().to_owned(),
                kind.label().to_owned(),
                RtpCodecKind::Video,
                vec![RTCRtpEncodingParameters {
                    rtp_coding_parameters: RTCRtpCodingParameters {
                        ssrc: Some(ssrc),
                        ..Default::default()
                    },
                    codec: RTCRtpCodec {
                        mime_type: MIME_TYPE_VP8.to_owned(),
                        clock_rate: 90_000,
                        channels: 0,
                        sdp_fmtp_line: String::new(),
                        rtcp_feedback: Vec::new(),
                    },
                    max_bitrate: kind.bitrate(config),
                    ..Default::default()
                }],
            ),
        )
        .map_err(|error| RtcError::Video(error.to_string()))?,
    );
    let sender = peer
        .add_track(track.clone() as Arc<dyn TrackLocal>)
        .await
        .map_err(|error| RtcError::Video(error.to_string()))?;
    spawn_keyframe_listener(track.clone(), kind, events.clone());
    Ok(LocalVideoTrack {
        track,
        sender,
        ssrc,
    })
}

/// Routes remote PLI/FIR feedback from a local video track to the capture thread.
fn spawn_keyframe_listener(
    track: Arc<TrackLocalStaticSample>,
    kind: VideoKind,
    events: mpsc::UnboundedSender<RtcEvent>,
) {
    tokio::spawn(async move {
        let mut bound = false;
        let retry_until = Instant::now() + Duration::from_secs(30);
        loop {
            match track.poll().await {
                Some(TrackLocalEvent::OnRtcpPacket(packets)) => {
                    bound = true;
                    if is_keyframe_request(&packets) {
                        let _ = events.send(RtcEvent::VideoKeyframeRequested {
                            camera: matches!(kind, VideoKind::Camera),
                        });
                    }
                }
                Some(_) => bound = true,
                None => {
                    // `poll` returns immediately until negotiation binds the
                    // track; after an unbind it is the end of the listener.
                    if bound || Instant::now() >= retry_until {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    });
}

/// Whether a compound RTCP packet carries a PLI or FIR keyframe request.
fn is_keyframe_request(packets: &[Box<dyn rtc::rtcp::Packet>]) -> bool {
    packets.iter().any(|packet| {
        packet
            .as_any()
            .downcast_ref::<PictureLossIndication>()
            .is_some()
            || packet.as_any().downcast_ref::<FullIntraRequest>().is_some()
    })
}

/// Marks inbound keyframe feedback for delivery to the local track.
///
/// The default interceptor chain consumes inbound RTCP before the application
/// sees it. Marking PLI/FIR with `DeliverToApplication` lets the driver route it
/// to the publisher's [`TrackLocalEvent::OnRtcpPacket`] listener.
#[derive(Default)]
struct KeyframeFeedback {
    read_queue: VecDeque<TaggedPacket>,
    write_queue: VecDeque<TaggedPacket>,
}

impl Protocol<TaggedPacket, TaggedPacket, ()> for KeyframeFeedback {
    type Rout = TaggedPacket;
    type Wout = TaggedPacket;
    type Eout = ();
    type Error = InterceptorError;
    type Time = Instant;

    fn handle_read(&mut self, mut msg: TaggedPacket) -> Result<(), Self::Error> {
        if let Packet::Rtcp(packets) = &msg.message.packet {
            if is_keyframe_request(packets) {
                msg.message.add(Attribute::DeliverToApplication);
            }
        }
        self.read_queue.push_back(msg);
        Ok(())
    }

    fn poll_read(&mut self) -> Option<Self::Rout> {
        self.read_queue.pop_front()
    }

    fn handle_write(&mut self, msg: TaggedPacket) -> Result<(), Self::Error> {
        self.write_queue.push_back(msg);
        Ok(())
    }

    fn poll_write(&mut self) -> Option<Self::Wout> {
        self.write_queue.pop_front()
    }
}

impl Interceptor for KeyframeFeedback {
    fn bind_local_stream(&mut self, _info: &StreamInfo) {}
    fn unbind_local_stream(&mut self, _info: &StreamInfo) {}
    fn bind_remote_stream(&mut self, _info: &StreamInfo) {}
    fn unbind_remote_stream(&mut self, _info: &StreamInfo) {}
}

#[allow(clippy::too_many_arguments)]
async fn set_video_tracks(
    peer: &(impl PeerConnection + ?Sized),
    config: Option<&RtcVideoConfig>,
    camera: &mut Option<LocalVideoTrack>,
    screen: &mut Option<LocalVideoTrack>,
    want_camera: bool,
    want_screen: bool,
    events: &mpsc::UnboundedSender<RtcEvent>,
    negotiation: &Arc<Mutex<Option<String>>>,
    local_offer: &mut bool,
) -> Result<(), RtcError> {
    let Some(config) = config else {
        if want_camera || want_screen {
            return Err(RtcError::Video(
                "video is not configured for this session".to_owned(),
            ));
        }
        return Ok(());
    };
    let mut changed = false;
    if want_camera && camera.is_none() {
        *camera = Some(add_video_track(peer, config, VideoKind::Camera, events).await?);
        changed = true;
    } else if !want_camera {
        if let Some(track) = camera.take() {
            if let Err(error) = peer.remove_track(&track.sender).await {
                debug!(%error, "camera track could not be removed");
            }
            changed = true;
        }
    }
    if want_screen && screen.is_none() {
        *screen = Some(add_video_track(peer, config, VideoKind::Screen, events).await?);
        changed = true;
    } else if !want_screen {
        if let Some(track) = screen.take() {
            if let Err(error) = peer.remove_track(&track.sender).await {
                debug!(%error, "screen track could not be removed");
            }
            changed = true;
        }
    }
    if changed {
        create_offer(peer, events, negotiation, local_offer).await?;
    }
    Ok(())
}

async fn write_video(track: &LocalVideoTrack, frame: &EncodedVideoFrame) {
    let sample = Sample {
        data: frame.data.clone().into(),
        timestamp: frame.timestamp,
        duration: frame.duration,
        packet_timestamp: 0,
        prev_dropped_packets: 0,
        prev_padding_packets: 0,
    };
    if let Err(error) = track
        .track
        .write_sample(track.ssrc as SSRC, VIDEO_PAYLOAD_TYPE, &sample, &[])
        .await
    {
        debug!(%error, "video sample could not be written");
    }
}

/// Parses the SFU's `video-<user_id>-<mid>` track ID. The mid is opaque and is
/// not a camera/screen label; v1 has no source metadata on the wire.
fn parse_video_track_id(track_id: &str) -> Option<(String, String)> {
    let rest = track_id.strip_prefix("video-")?;
    if rest.is_empty() {
        return None;
    }
    match rest.rsplit_once('-') {
        Some((user_id, mid)) if !user_id.is_empty() => Some((user_id.to_owned(), mid.to_owned())),
        _ => Some((rest.to_owned(), String::new())),
    }
}

fn spawn_remote_video(
    track: Arc<dyn TrackRemote>,
    track_id: String,
    user_id: String,
    events: mpsc::UnboundedSender<RtcEvent>,
    frames: mpsc::UnboundedSender<RemoteVideoFrame>,
) {
    tokio::spawn(async move {
        let mut depacketizer = Vp8Packet::default();
        let mut buffer = Vec::new();
        let mut decoder = Vp8Decoder::new();
        let mut last_pli: Option<Instant> = None;
        while let Some(event) = track.poll().await {
            match event {
                TrackRemoteEvent::OnRtpPacket(packet) => {
                    let ssrc = packet.header.ssrc;
                    let codec = track.codec(ssrc).await;
                    if !codec
                        .as_ref()
                        .is_some_and(|codec| codec.mime_type.eq_ignore_ascii_case("video/vp8"))
                    {
                        continue;
                    }
                    let payload = match depacketizer.depacketize(&packet.payload) {
                        Ok(payload) => payload,
                        Err(error) => {
                            debug!(%error, "VP8 packet could not be depacketized");
                            request_keyframe(&track, ssrc, &mut last_pli).await;
                            continue;
                        }
                    };
                    if depacketizer.s == 1 && depacketizer.pid == 0 && !buffer.is_empty() {
                        let frame = std::mem::take(&mut buffer);
                        decode_remote_video(
                            &mut decoder,
                            &frame,
                            &user_id,
                            &track_id,
                            &frames,
                            &track,
                            ssrc,
                            &mut last_pli,
                        )
                        .await;
                    }
                    buffer.extend_from_slice(&payload);
                    if packet.header.marker {
                        let frame = std::mem::take(&mut buffer);
                        decode_remote_video(
                            &mut decoder,
                            &frame,
                            &user_id,
                            &track_id,
                            &frames,
                            &track,
                            ssrc,
                            &mut last_pli,
                        )
                        .await;
                    }
                }
                TrackRemoteEvent::OnEnded => break,
                _ => {}
            }
        }
        let _ = events.send(RtcEvent::VideoTrackEnded { user_id, track_id });
    });
}

#[allow(clippy::too_many_arguments)]
async fn decode_remote_video(
    decoder: &mut Vp8Decoder,
    data: &[u8],
    user_id: &str,
    track_id: &str,
    frames: &mpsc::UnboundedSender<RemoteVideoFrame>,
    track: &Arc<dyn TrackRemote>,
    ssrc: SSRC,
    last_pli: &mut Option<Instant>,
) {
    match decoder.decode(data) {
        Ok(Some(frame)) => {
            if let Ok(frame) = frame.fit_within(640, 360) {
                let _ = frames.send(RemoteVideoFrame {
                    user_id: user_id.to_owned(),
                    track_id: track_id.to_owned(),
                    frame,
                });
            }
        }
        Ok(None) => {}
        Err(error) => {
            debug!(%error, "remote video frame could not be decoded");
            request_keyframe(track, ssrc, last_pli).await;
        }
    }
}

async fn request_keyframe(
    track: &Arc<dyn TrackRemote>,
    ssrc: SSRC,
    last_pli: &mut Option<Instant>,
) {
    if last_pli.is_some_and(|instant| instant.elapsed() < Duration::from_secs(1)) {
        return;
    }
    *last_pli = Some(Instant::now());
    let pli = PictureLossIndication {
        sender_ssrc: 0,
        media_ssrc: ssrc,
    };
    if let Err(error) = track.write_rtcp(vec![Box::new(pli)]).await {
        debug!(%error, "video keyframe request failed");
    }
}

#[allow(clippy::too_many_arguments)]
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
    validate_video_sections(sdp)
}

#[derive(Default)]
struct VideoSection {
    rtcp_mux: bool,
    mid: bool,
    vp8: bool,
}

impl VideoSection {
    fn verify(self) -> Result<(), RtcError> {
        if !self.rtcp_mux {
            return Err(RtcError::Sdp(
                "a video section is missing a=rtcp-mux".to_owned(),
            ));
        }
        if !self.mid {
            return Err(RtcError::Sdp("a video section is missing a=mid".to_owned()));
        }
        if !self.vp8 {
            return Err(RtcError::Sdp(
                "a video section offers no VP8 codec".to_owned(),
            ));
        }
        Ok(())
    }
}

fn validate_video_sections(sdp: &str) -> Result<(), RtcError> {
    let mut in_video = false;
    let mut section = VideoSection::default();
    for line in sdp.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(media) = line.strip_prefix("m=") {
            if in_video {
                section.verify()?;
            }
            in_video = media.starts_with("video ");
            section = VideoSection::default();
            if in_video && !line.to_ascii_lowercase().contains("udp/tls/rtp/savpf") {
                return Err(RtcError::Sdp(
                    "a video section does not use UDP/TLS/RTP/SAVPF".to_owned(),
                ));
            }
            continue;
        }
        if !in_video {
            continue;
        }
        if line.eq_ignore_ascii_case("a=rtcp-mux") {
            section.rtcp_mux = true;
        }
        if line.starts_with("a=mid:") {
            section.mid = true;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("a=rtpmap:") && lower.contains("vp8/90000") {
            section.vp8 = true;
        }
    }
    if in_video {
        section.verify()?;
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
    video_frames: mpsc::UnboundedSender<RemoteVideoFrame>,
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
        if track.kind().await == RtpCodecKind::Video {
            if let Some((user_id, _mid)) = parse_video_track_id(&track_id) {
                spawn_remote_video(
                    track.clone(),
                    track_id,
                    user_id,
                    self.events.clone(),
                    self.video_frames.clone(),
                );
            } else {
                debug!(%track_id, "unknown video track ID");
            }
            return;
        }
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

    const VIDEO_SDP: &str = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0 1\r\na=ice-options:trickle\r\na=fingerprint:sha-256 AA\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=rtcp-mux\r\na=setup:actpass\r\nm=video 9 UDP/TLS/RTP/SAVPF 96\r\na=mid:1\r\na=rtcp-mux\r\na=rtpmap:96 VP8/90000\r\n";

    #[test]
    fn sdp_profile_validation_accepts_the_pinned_elements() {
        assert!(validate_sdp_profile(SDP).is_ok());
        assert!(validate_sdp_profile(VIDEO_SDP).is_ok());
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
    fn video_sdp_requires_section_profile_elements() {
        for broken in [
            VIDEO_SDP.replace("a=mid:1\r\n", ""),
            VIDEO_SDP.replace("a=rtcp-mux\r\n", ""),
            VIDEO_SDP.replace("a=rtpmap:96 VP8/90000\r\n", ""),
            VIDEO_SDP.replace("m=video 9 UDP/TLS/RTP/SAVPF 96", "m=video 9 RTP/AVP 96"),
        ] {
            assert!(validate_sdp_profile(&broken).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn video_track_ids_are_parsed() {
        assert_eq!(
            parse_video_track_id("video-usr_01ARZ3NDEKTSV4RRFFQ69G5FAV-2"),
            Some(("usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(), "2".to_owned()))
        );
        assert_eq!(
            parse_video_track_id("video-usr_01ARZ3NDEKTSV4RRFFQ69G5FAV"),
            Some(("usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(), String::new()))
        );
        assert!(parse_video_track_id("audio-usr_01ARZ3NDEKTSV4RRFFQ69G5FAV").is_none());
        assert!(parse_video_track_id("video-").is_none());
    }

    #[test]
    fn keyframe_feedback_is_recognized_and_marked() {
        let pli: Box<dyn rtc::rtcp::Packet> = Box::new(PictureLossIndication {
            sender_ssrc: 7,
            media_ssrc: 9,
        });
        assert!(is_keyframe_request(std::slice::from_ref(&pli)));
        let fir: Box<dyn rtc::rtcp::Packet> = Box::new(FullIntraRequest::default());
        assert!(is_keyframe_request(std::slice::from_ref(&fir)));
        assert!(!is_keyframe_request(&[]));

        let mut feedback = KeyframeFeedback::default();
        let message = rtc::interceptor::AttributedPacket::from(Packet::Rtcp(vec![Box::new(
            PictureLossIndication {
                sender_ssrc: 7,
                media_ssrc: 9,
            },
        )]));
        let tagged = TaggedPacket {
            now: Instant::now(),
            transport: rtc::shared::TransportContext::default(),
            message,
        };
        feedback.handle_read(tagged).expect("interceptor read");
        let forwarded = feedback.poll_read().expect("forwarded packet");
        assert!(forwarded.message.has(&Attribute::DeliverToApplication));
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
        let (video_frames, _video_rx) = mpsc::unbounded_channel();
        let config = RtcConfig {
            ice_servers: Vec::new(),
            channels: 1,
            max_bitrate_bps: 64_000,
            fec: true,
            dtx: true,
            polite: true,
            playback,
            video: None,
            video_frames,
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
                assert!(!sdp.to_ascii_lowercase().contains("m=video"));
            }
            other => panic!("expected local offer, got {other:?}"),
        }
        handle.close();
    }

    #[tokio::test]
    async fn peer_offers_camera_and_screen_video_tracks() {
        let (playback, _playback_rx) = mpsc::unbounded_channel();
        let (video_frames, _video_rx) = mpsc::unbounded_channel();
        let config = RtcConfig {
            ice_servers: Vec::new(),
            channels: 1,
            max_bitrate_bps: 64_000,
            fec: true,
            dtx: true,
            polite: true,
            playback,
            video: Some(RtcVideoConfig {
                width: 640,
                height: 360,
                fps: 30,
                camera_bitrate_bps: 800_000,
                screen_bitrate_bps: 1_200_000,
                camera: true,
                screen: true,
            }),
            video_frames,
        };
        let mut handle = start(config).await.expect("peer");
        handle.create_offer();
        let event = tokio::time::timeout(Duration::from_secs(10), handle.recv())
            .await
            .expect("offer timeout")
            .expect("event");
        match event {
            RtcEvent::LocalOffer { sdp, .. } => {
                assert!(validate_sdp_profile(&sdp).is_ok());
                let lower = sdp.to_ascii_lowercase();
                assert_eq!(lower.matches("m=video").count(), 2);
                assert!(lower.contains("vp8/90000"));
            }
            other => panic!("expected local offer, got {other:?}"),
        }
        handle.close();
    }
}
