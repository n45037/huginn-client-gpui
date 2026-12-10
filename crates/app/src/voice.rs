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

//! Voice session orchestration.
//!
//! One worker owns the REST session, the audio engine, and the WebRTC peer.
//! Gateway `VOICE_SIGNAL` frames are routed here by the app; media work stays
//! on Tokio and the audio thread, never on the GPUI foreground thread.

use std::sync::Arc;

use huginn_api::{
    GatewayToken, NestClient, VoiceCandidate, VoiceJoinRequest, VoiceSignal, VoiceState,
    VoiceUpdateRequest,
};
use huginn_audio::{AudioConfig, AudioEvent, AudioHandle, AudioInput};
use huginn_gateway::GatewayHandle;
use huginn_media::{CaptureConfig, CaptureEvent, CaptureSource, EncodedVideoFrame, VideoCapture};
use huginn_rtc::{
    RemoteVideoFrame, RtcCandidate, RtcConfig, RtcEvent, RtcHandle, RtcIceServer, RtcVideoConfig,
};
use huginn_ui::{render_image, CameraChoice, ScreenChoice, VoiceParticipant};
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::config::{VideoConfig, VoiceConfig};

/// Session facts needed by the voice worker.
#[derive(Clone)]
pub struct VoiceBootstrap {
    /// REST client bound to the nest.
    pub client: Arc<NestClient>,
    /// Access token for voice routes.
    pub access_token: GatewayToken,
    /// Authenticated user ID.
    pub own_user_id: String,
    /// Whether the nest advertises the effective voice flag.
    pub enabled: bool,
    /// Whether the nest advertises the effective video flag.
    pub video_enabled: bool,
    /// Audio device and default flag configuration.
    pub config: VoiceConfig,
    /// Camera and screen capture configuration.
    pub video_config: VideoConfig,
}

/// Commands sent to the voice worker.
#[derive(Debug)]
pub enum VoiceCommand {
    /// Join or move to a voice channel.
    Join {
        /// Target channel.
        channel_id: String,
    },
    /// Leave the active voice channel.
    Leave {
        /// Channel to leave.
        channel_id: String,
    },
    /// Change self mute/deafen.
    UpdateSelf {
        /// Active channel.
        channel_id: String,
        /// New mute flag.
        self_mute: Option<bool>,
        /// New deafen flag.
        self_deaf: Option<bool>,
    },
    /// Change one participant's playback volume.
    SetVolume {
        /// Participant user ID.
        user_id: String,
        /// Volume in percent, 0–200.
        volume_percent: u8,
    },
    /// Turn the local camera or screen share on or off.
    UpdateVideo {
        /// Whether the camera should publish.
        self_video: Option<bool>,
        /// Whether the screen should publish.
        self_stream: Option<bool>,
        /// Selected camera device ID.
        camera_device: Option<String>,
        /// Selected screen source ID.
        screen_source: Option<u32>,
    },
    /// Replace the audio/video defaults used by the next join.
    Configure {
        /// Audio device and self-flag defaults.
        voice: VoiceConfig,
        /// Camera and screen defaults.
        video: VideoConfig,
    },
    /// One server `VOICE_SIGNAL` frame.
    Signal(Box<VoiceSignal>),
    /// The gateway is no longer online; voice sessions do not resume.
    GatewayOffline,
    /// The gateway reached READY. No automatic rejoin is performed.
    GatewayReady,
    /// Stop the worker.
    Stop,
}

/// Updates applied to the shell.
#[derive(Clone, Debug)]
pub enum VoiceUpdate {
    /// Discovery says whether the voice surface is available.
    Supported(bool),
    /// A successful join.
    Session(VoiceSessionView),
    /// One roster record, or a leave when `channel_id` is `None`.
    State {
        /// Owning channel, or `None` after leaving.
        channel_id: Option<String>,
        /// Participant record.
        participant: VoiceParticipant,
    },
    /// Advisory speaking transition.
    Speaking {
        /// Participant user ID.
        user_id: String,
        /// Whether speaking started.
        speaking: bool,
    },
    /// The local session ended cleanly.
    Ended,
    /// The local session ended with a safe error.
    Failed(String),
    /// Discovery and the joined session say whether video is available.
    VideoSupported(bool),
    /// Selectable cameras and screens.
    VideoDevices {
        /// Available cameras.
        cameras: Vec<CameraChoice>,
        /// Available screens.
        screens: Vec<ScreenChoice>,
    },
    /// Authoritative local video flags.
    VideoSelfFlags {
        /// Camera publishing state.
        camera: bool,
        /// Screen publishing state.
        screen: bool,
    },
    /// A downscaled local preview frame.
    VideoPreview(std::sync::Arc<gpui::RenderImage>),
    /// One decoded remote video frame.
    VideoFrame {
        /// Publisher user ID.
        user_id: String,
        /// SFU track ID.
        track_id: String,
        /// Frame width.
        width: u32,
        /// Frame height.
        height: u32,
        /// Render image.
        frame: std::sync::Arc<gpui::RenderImage>,
    },
    /// A remote video track ended.
    VideoTrackEnded {
        /// SFU track ID.
        track_id: String,
    },
    /// A local video source failed.
    VideoFailed {
        /// User-presentable error text.
        message: String,
        /// Whether the camera failed.
        camera: bool,
        /// Whether the screen share failed.
        screen: bool,
    },
}

/// The shell-facing shape of a joined session.
#[derive(Clone, Debug)]
pub struct VoiceSessionView {
    /// Joined channel.
    pub channel_id: String,
    /// Opaque session ID.
    pub session_id: String,
    /// Authenticated user ID.
    pub own_user_id: String,
    /// Local mute flag.
    pub self_mute: bool,
    /// Local deafen flag.
    pub self_deaf: bool,
    /// Local camera flag.
    pub self_video: bool,
    /// Local screen-share flag.
    pub self_stream: bool,
    /// Roster after the join.
    pub participants: Vec<VoiceParticipant>,
}

/// Starts the voice worker and returns its command sender.
pub fn spawn(
    runtime: &tokio::runtime::Handle,
    bootstrap: VoiceBootstrap,
    gateway: GatewayHandle,
    commands: mpsc::UnboundedReceiver<VoiceCommand>,
    updates: mpsc::UnboundedSender<VoiceUpdate>,
) {
    runtime.spawn(run(bootstrap, gateway, commands, updates));
}

struct Worker {
    bootstrap: VoiceBootstrap,
    gateway: GatewayHandle,
    commands: mpsc::UnboundedReceiver<VoiceCommand>,
    updates: mpsc::UnboundedSender<VoiceUpdate>,
    media: Option<ActiveMedia>,
    media_events: Option<mpsc::UnboundedReceiver<MediaEvent>>,
    channel_id: Option<String>,
    session_id: Option<String>,
    video_supported: bool,
    video_camera: bool,
    video_screen: bool,
    camera_device: Option<String>,
    screen_source: Option<u32>,
    camera_capture: Option<VideoCapture>,
    screen_capture: Option<VideoCapture>,
    camera_capture_device: Option<String>,
    screen_capture_source: Option<u32>,
    video_events: mpsc::UnboundedReceiver<VideoCaptureEvent>,
    video_events_tx: mpsc::UnboundedSender<VideoCaptureEvent>,
}

/// Capture events tagged by local source.
#[derive(Debug)]
enum VideoCaptureEvent {
    Camera(CaptureEvent),
    Screen(CaptureEvent),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoKind {
    Camera,
    Screen,
}

fn spawn_capture(
    kind: VideoKind,
    config: CaptureConfig,
    events: mpsc::UnboundedSender<VideoCaptureEvent>,
) -> Result<VideoCapture, huginn_media::MediaError> {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let capture = huginn_media::start_capture(config, sender)?;
    tokio::spawn(async move {
        while let Some(event) = receiver.recv().await {
            let event = match kind {
                VideoKind::Camera => VideoCaptureEvent::Camera(event),
                VideoKind::Screen => VideoCaptureEvent::Screen(event),
            };
            let _ = events.send(event);
        }
    });
    Ok(capture)
}

struct ActiveMedia {
    handle: MediaHandle,
}

async fn run(
    bootstrap: VoiceBootstrap,
    gateway: GatewayHandle,
    commands: mpsc::UnboundedReceiver<VoiceCommand>,
    updates: mpsc::UnboundedSender<VoiceUpdate>,
) {
    let enabled = bootstrap.enabled;
    let (video_events_tx, video_events) = mpsc::unbounded_channel();
    let mut worker = Worker {
        bootstrap,
        gateway,
        commands,
        updates,
        media: None,
        media_events: None,
        channel_id: None,
        session_id: None,
        video_supported: false,
        video_camera: false,
        video_screen: false,
        camera_device: None,
        screen_source: None,
        camera_capture: None,
        screen_capture: None,
        camera_capture_device: None,
        screen_capture_source: None,
        video_events,
        video_events_tx,
    };
    worker.send(VoiceUpdate::Supported(enabled));
    loop {
        tokio::select! {
            command = worker.commands.recv() => {
                let Some(command) = command else { break };
                match command {
                    VoiceCommand::Join { channel_id } => worker.join(channel_id).await,
                    VoiceCommand::Leave { channel_id } => worker.leave(&channel_id).await,
                    VoiceCommand::UpdateSelf { channel_id, self_mute, self_deaf } => {
                        worker.update_self(&channel_id, self_mute, self_deaf).await;
                    }
                    VoiceCommand::SetVolume { user_id, volume_percent } => {
                        worker.set_volume(&user_id, volume_percent);
                    }
                    VoiceCommand::UpdateVideo { self_video, self_stream, camera_device, screen_source } => {
                        worker.update_video(self_video, self_stream, camera_device, screen_source).await;
                    }
                    VoiceCommand::Configure { voice, video } => {
                        worker.bootstrap.config = voice;
                        worker.bootstrap.video_config = video;
                    }
                    VoiceCommand::Signal(signal) => worker.signal(*signal).await,
                    VoiceCommand::GatewayOffline => {
                        if worker.channel_id.is_some() {
                            worker.stop_media();
                            worker.send(VoiceUpdate::Ended);
                        }
                    }
                    VoiceCommand::GatewayReady => {}
                    VoiceCommand::Stop => {
                        worker.leave_current().await;
                        break;
                    }
                }
            }
            event = async {
                match worker.media_events.as_mut() {
                    Some(events) => events.recv().await,
                    None => std::future::pending().await,
                }
            } => {
                if let Some(event) = event {
                    worker.handle_media_event(event).await;
                }
            }
            event = worker.video_events.recv() => {
                if let Some(event) = event {
                    worker.handle_video_event(event).await;
                }
            }
        }
    }
}

impl Worker {
    fn send(&self, update: VoiceUpdate) {
        let _ = self.updates.send(update);
    }

    async fn join(&mut self, channel_id: String) {
        if !self.bootstrap.enabled {
            self.send(VoiceUpdate::Failed(
                "Voice is unavailable on this nest.".to_owned(),
            ));
            return;
        }
        if self.channel_id.as_deref() == Some(channel_id.as_str()) && self.media.is_some() {
            return;
        }
        self.leave_current().await;
        self.video_supported = false;
        self.video_camera = false;
        self.video_screen = false;
        self.camera_device = self.bootstrap.video_config.camera_device.clone();
        self.screen_source = self.bootstrap.video_config.screen_source;

        let request = VoiceJoinRequest {
            self_mute: self.bootstrap.config.self_mute,
            self_deaf: self.bootstrap.config.self_deaf,
            self_video: false,
            self_stream: false,
        };
        let session = match self
            .bootstrap
            .client
            .join_voice(self.bootstrap.access_token.as_str(), &channel_id, &request)
            .await
        {
            Ok(session) => session,
            Err(error) => {
                self.send(VoiceUpdate::Failed(error.user_message().to_owned()));
                return;
            }
        };

        let video_codec = session
            .media
            .video_codecs
            .iter()
            .any(|codec| codec.eq_ignore_ascii_case("vp8"));
        self.video_supported = self.bootstrap.video_enabled && video_codec;

        let audio_config = AudioConfig {
            input_device: self.bootstrap.config.input_device.clone(),
            output_device: self.bootstrap.config.output_device.clone(),
        };
        let audio =
            match tokio::task::spawn_blocking(move || huginn_audio::start(audio_config)).await {
                Ok(Ok(audio)) => audio,
                Ok(Err(error)) => {
                    let _ = self
                        .bootstrap
                        .client
                        .leave_voice(self.bootstrap.access_token.as_str(), &channel_id)
                        .await;
                    self.send(VoiceUpdate::Failed(error.to_string()));
                    return;
                }
                Err(_) => {
                    self.send(VoiceUpdate::Failed(
                        "The audio engine could not start.".to_owned(),
                    ));
                    return;
                }
            };
        if request.self_mute {
            audio.set_muted(true);
        }
        if request.self_deaf {
            audio.set_deafened(true);
        }

        let (video_frames_tx, video_frames_rx) = mpsc::unbounded_channel();
        let candidate = RtcVideoConfig {
            width: self.bootstrap.video_config.width,
            height: self.bootstrap.video_config.height,
            fps: self.bootstrap.video_config.fps,
            camera_bitrate_bps: self.bootstrap.video_config.camera_bitrate_bps,
            screen_bitrate_bps: self.bootstrap.video_config.screen_bitrate_bps,
            camera: false,
            screen: false,
        };
        let video = if self.video_supported && candidate.validate().is_ok() {
            Some(candidate)
        } else {
            if self.video_supported {
                warn!("invalid video configuration; joining audio only");
                self.video_supported = false;
            }
            None
        };
        let rtc_config = RtcConfig {
            ice_servers: session
                .ice_servers
                .iter()
                .map(|server| RtcIceServer {
                    urls: server.urls.clone(),
                    username: server.username.clone(),
                    credential: server.credential.clone(),
                })
                .collect(),
            channels: session.media.opus.channels,
            max_bitrate_bps: session.media.opus.max_bitrate_bps,
            fec: session.media.opus.fec,
            dtx: session.media.opus.dtx,
            polite: session.polite,
            playback: audio.playback_sender(),
            video,
            video_frames: video_frames_tx,
        };
        let rtc = match huginn_rtc::start(rtc_config).await {
            Ok(rtc) => rtc,
            Err(error) => {
                debug!(%error, "voice peer could not start");
                audio.stop();
                let _ = self
                    .bootstrap
                    .client
                    .leave_voice(self.bootstrap.access_token.as_str(), &channel_id)
                    .await;
                self.send(VoiceUpdate::Failed(
                    "The voice connection could not be established.".to_owned(),
                ));
                return;
            }
        };

        let (media_events_tx, media_events_rx) = mpsc::unbounded_channel();
        let media = spawn_media(
            self.gateway.clone(),
            session.voice_session_id.clone(),
            rtc,
            audio,
            video_frames_rx,
            media_events_tx,
        );
        if request.self_mute {
            media.set_muted(true);
        }
        if request.self_deaf {
            media.set_deafened(true);
        }
        self.media = Some(ActiveMedia { handle: media });
        self.media_events = Some(media_events_rx);
        self.channel_id = Some(channel_id.clone());
        self.session_id = Some(session.voice_session_id.clone());
        self.send(VoiceUpdate::VideoSupported(self.video_supported));
        self.send(VoiceUpdate::Session(VoiceSessionView {
            channel_id,
            session_id: session.voice_session_id,
            own_user_id: self.bootstrap.own_user_id.clone(),
            self_mute: session.self_mute,
            self_deaf: session.self_deaf,
            self_video: session.self_video,
            self_stream: session.self_stream,
            participants: session.participants.iter().map(voice_participant).collect(),
        }));
        if self.video_supported {
            self.spawn_device_enumeration();
        }
        if let Some(media) = &self.media {
            media.handle.create_offer();
        }
        let start_camera = self.bootstrap.video_config.start_camera;
        let start_screen = self.bootstrap.video_config.start_screen;
        if self.video_supported && (start_camera || start_screen) {
            self.update_video(Some(start_camera), Some(start_screen), None, None)
                .await;
        }
    }

    fn spawn_device_enumeration(&self) {
        let updates = self.updates.clone();
        tokio::spawn(async move {
            let result = tokio::task::spawn_blocking(|| {
                (
                    huginn_media::enumerate_cameras(),
                    huginn_media::enumerate_screens(),
                )
            })
            .await;
            let Ok((cameras, screens)) = result else {
                return;
            };
            let cameras = cameras
                .unwrap_or_default()
                .into_iter()
                .map(|camera| CameraChoice {
                    id: camera.id,
                    name: camera.name,
                })
                .collect();
            let screens = screens
                .unwrap_or_default()
                .into_iter()
                .map(|screen| ScreenChoice {
                    id: screen.id,
                    name: screen.name,
                    width: screen.width,
                    height: screen.height,
                    primary: screen.primary,
                })
                .collect();
            let _ = updates.send(VoiceUpdate::VideoDevices { cameras, screens });
        });
    }

    async fn leave(&mut self, channel_id: &str) {
        if self.channel_id.as_deref() != Some(channel_id) {
            return;
        }
        self.leave_current().await;
        self.send(VoiceUpdate::Ended);
    }

    async fn leave_current(&mut self) {
        let channel_id = self.channel_id.take();
        self.session_id = None;
        self.stop_media();
        self.video_supported = false;
        self.camera_device = None;
        self.screen_source = None;
        if let Some(channel_id) = channel_id {
            let _ = self
                .bootstrap
                .client
                .leave_voice(self.bootstrap.access_token.as_str(), &channel_id)
                .await;
        }
    }

    fn stop_media(&mut self) {
        self.stop_video();
        if let Some(media) = &self.media {
            media.handle.stop();
        }
        self.media = None;
        self.media_events = None;
    }

    fn stop_video(&mut self) {
        if let Some(mut capture) = self.camera_capture.take() {
            capture.stop();
        }
        if let Some(mut capture) = self.screen_capture.take() {
            capture.stop();
        }
        self.camera_capture_device = None;
        self.screen_capture_source = None;
        self.video_camera = false;
        self.video_screen = false;
        if let Some(media) = &self.media {
            media.handle.set_video_tracks(false, false);
        }
    }

    async fn update_self(
        &mut self,
        channel_id: &str,
        self_mute: Option<bool>,
        self_deaf: Option<bool>,
    ) {
        if self.channel_id.as_deref() != Some(channel_id) {
            return;
        }
        let request = VoiceUpdateRequest {
            self_mute,
            self_deaf,
            self_video: None,
            self_stream: None,
        };
        match self
            .bootstrap
            .client
            .update_voice(self.bootstrap.access_token.as_str(), channel_id, &request)
            .await
        {
            Ok(session) => {
                if let Some(media) = &self.media {
                    if let Some(muted) = self_mute {
                        media.handle.set_muted(muted);
                    }
                    if let Some(deafened) = self_deaf {
                        media.handle.set_deafened(deafened);
                    }
                }
                self.send(VoiceUpdate::Session(VoiceSessionView {
                    channel_id: channel_id.to_owned(),
                    session_id: session.voice_session_id,
                    own_user_id: self.bootstrap.own_user_id.clone(),
                    self_mute: session.self_mute,
                    self_deaf: session.self_deaf,
                    self_video: session.self_video,
                    self_stream: session.self_stream,
                    participants: session.participants.iter().map(voice_participant).collect(),
                }));
            }
            Err(error) => warn!(%error, "voice self update failed"),
        }
    }

    async fn update_video(
        &mut self,
        self_video: Option<bool>,
        self_stream: Option<bool>,
        camera_device: Option<String>,
        screen_source: Option<u32>,
    ) {
        let Some(channel_id) = self.channel_id.clone() else {
            return;
        };
        if !self.video_supported {
            self.send(VoiceUpdate::VideoFailed {
                message: "Video is unavailable on this nest.".to_owned(),
                camera: true,
                screen: true,
            });
            return;
        }
        if let Some(device) = camera_device {
            self.camera_device = Some(device);
        }
        if let Some(source) = screen_source {
            self.screen_source = Some(source);
        }
        let camera = self_video.unwrap_or(self.video_camera);
        let screen = self_stream.unwrap_or(self.video_screen);
        let request = VoiceUpdateRequest {
            self_mute: None,
            self_deaf: None,
            self_video: Some(camera),
            self_stream: Some(screen),
        };
        match self
            .bootstrap
            .client
            .update_voice(self.bootstrap.access_token.as_str(), &channel_id, &request)
            .await
        {
            Ok(session) => {
                self.video_camera = session.self_video;
                self.video_screen = session.self_stream;
            }
            Err(error) => {
                self.send(VoiceUpdate::VideoFailed {
                    message: error.user_message().to_owned(),
                    camera: true,
                    screen: true,
                });
                return;
            }
        }

        let mut failed = false;
        if let Err(error) = self.sync_camera_capture() {
            failed = true;
            self.video_camera = false;
            self.send(VoiceUpdate::VideoFailed {
                message: error.user_message().to_owned(),
                camera: true,
                screen: false,
            });
        }
        if let Err(error) = self.sync_screen_capture() {
            failed = true;
            self.video_screen = false;
            self.send(VoiceUpdate::VideoFailed {
                message: error.user_message().to_owned(),
                camera: false,
                screen: true,
            });
        }
        if let Some(media) = &self.media {
            media
                .handle
                .set_video_tracks(self.video_camera, self.video_screen);
        }
        if !self.video_camera && !self.video_screen {
            let request = VoiceUpdateRequest {
                self_mute: None,
                self_deaf: None,
                self_video: Some(false),
                self_stream: Some(false),
            };
            let _ = self
                .bootstrap
                .client
                .update_voice(self.bootstrap.access_token.as_str(), &channel_id, &request)
                .await;
        }
        if !failed {
            self.send(VoiceUpdate::VideoSelfFlags {
                camera: self.video_camera,
                screen: self.video_screen,
            });
        }
    }

    fn sync_camera_capture(&mut self) -> Result<(), huginn_media::MediaError> {
        if !self.video_camera {
            if let Some(mut capture) = self.camera_capture.take() {
                capture.stop();
            }
            self.camera_capture_device = None;
            return Ok(());
        }
        if self.camera_capture.is_some() && self.camera_capture_device == self.camera_device {
            return Ok(());
        }
        if let Some(mut capture) = self.camera_capture.take() {
            capture.stop();
        }
        let config = CaptureConfig {
            source: CaptureSource::Camera {
                device_id: self.camera_device.clone(),
            },
            width: self.bootstrap.video_config.width,
            height: self.bootstrap.video_config.height,
            fps: self.bootstrap.video_config.fps,
            bitrate_bps: self.bootstrap.video_config.camera_bitrate_bps,
        };
        self.camera_capture = Some(spawn_capture(
            VideoKind::Camera,
            config,
            self.video_events_tx.clone(),
        )?);
        self.camera_capture_device = self.camera_device.clone();
        Ok(())
    }

    fn sync_screen_capture(&mut self) -> Result<(), huginn_media::MediaError> {
        if !self.video_screen {
            if let Some(mut capture) = self.screen_capture.take() {
                capture.stop();
            }
            self.screen_capture_source = None;
            return Ok(());
        }
        if self.screen_capture.is_some() && self.screen_capture_source == self.screen_source {
            return Ok(());
        }
        if let Some(mut capture) = self.screen_capture.take() {
            capture.stop();
        }
        let config = CaptureConfig {
            source: CaptureSource::Screen {
                source_id: self.screen_source,
            },
            width: self.bootstrap.video_config.width,
            height: self.bootstrap.video_config.height,
            fps: self.bootstrap.video_config.fps,
            bitrate_bps: self.bootstrap.video_config.screen_bitrate_bps,
        };
        self.screen_capture = Some(spawn_capture(
            VideoKind::Screen,
            config,
            self.video_events_tx.clone(),
        )?);
        self.screen_capture_source = self.screen_source;
        Ok(())
    }

    async fn handle_video_event(&mut self, event: VideoCaptureEvent) {
        match event {
            VideoCaptureEvent::Camera(CaptureEvent::Encoded(frame)) => {
                if self.video_camera {
                    if let Some(media) = &self.media {
                        media.handle.push_camera_frame(frame);
                    }
                }
            }
            VideoCaptureEvent::Screen(CaptureEvent::Encoded(frame)) => {
                if self.video_screen {
                    if let Some(media) = &self.media {
                        media.handle.push_screen_frame(frame);
                    }
                }
            }
            VideoCaptureEvent::Camera(CaptureEvent::Preview(frame)) => {
                if self.video_camera {
                    if let Some(image) = render_image(frame.width(), frame.height(), frame.rgba()) {
                        self.send(VoiceUpdate::VideoPreview(image));
                    }
                }
            }
            VideoCaptureEvent::Screen(CaptureEvent::Preview(frame)) => {
                if self.video_screen {
                    if let Some(image) = render_image(frame.width(), frame.height(), frame.rgba()) {
                        self.send(VoiceUpdate::VideoPreview(image));
                    }
                }
            }
            VideoCaptureEvent::Camera(CaptureEvent::Started)
            | VideoCaptureEvent::Screen(CaptureEvent::Started) => {
                self.send(VoiceUpdate::VideoSelfFlags {
                    camera: self.video_camera,
                    screen: self.video_screen,
                });
            }
            VideoCaptureEvent::Camera(CaptureEvent::Error(error)) => {
                self.handle_video_failure(true, false, error.user_message().to_owned())
                    .await;
            }
            VideoCaptureEvent::Screen(CaptureEvent::Error(error)) => {
                self.handle_video_failure(false, true, error.user_message().to_owned())
                    .await;
            }
        }
    }

    async fn handle_video_failure(&mut self, camera: bool, screen: bool, message: String) {
        if camera {
            if let Some(mut capture) = self.camera_capture.take() {
                capture.stop();
            }
            self.camera_capture_device = None;
            self.video_camera = false;
        }
        if screen {
            if let Some(mut capture) = self.screen_capture.take() {
                capture.stop();
            }
            self.screen_capture_source = None;
            self.video_screen = false;
        }
        if let Some(media) = &self.media {
            media
                .handle
                .set_video_tracks(self.video_camera, self.video_screen);
        }
        self.send(VoiceUpdate::VideoFailed {
            message,
            camera,
            screen,
        });
        if let Some(channel_id) = self.channel_id.clone() {
            let request = VoiceUpdateRequest {
                self_mute: None,
                self_deaf: None,
                self_video: Some(self.video_camera),
                self_stream: Some(self.video_screen),
            };
            let _ = self
                .bootstrap
                .client
                .update_voice(self.bootstrap.access_token.as_str(), &channel_id, &request)
                .await;
        }
    }

    fn set_volume(&mut self, user_id: &str, volume_percent: u8) {
        if let Some(media) = &self.media {
            media
                .handle
                .set_volume(user_id, f32::from(volume_percent.min(200)) / 100.0);
        }
    }

    async fn signal(&mut self, signal: VoiceSignal) {
        if let Some(media) = &self.media {
            media.handle.signal(signal);
        }
    }

    async fn handle_media_event(&mut self, event: MediaEvent) {
        match event {
            MediaEvent::Rtc(RtcEvent::Disconnected) => {
                self.stop_media();
                self.send(VoiceUpdate::Failed(
                    "The voice connection was lost.".to_owned(),
                ));
            }
            MediaEvent::Rtc(RtcEvent::Error(message)) => {
                debug!(%message, "voice peer failed");
                self.stop_media();
                self.send(VoiceUpdate::Failed(
                    "The voice connection failed.".to_owned(),
                ));
            }
            MediaEvent::Rtc(RtcEvent::VideoTrackEnded { track_id, .. }) => {
                self.send(VoiceUpdate::VideoTrackEnded { track_id });
            }
            MediaEvent::Rtc(RtcEvent::VideoError(message)) => {
                debug!(%message, "video track negotiation failed");
                let camera = self.video_camera;
                let screen = self.video_screen;
                self.handle_video_failure(
                    camera,
                    screen,
                    "The video connection failed.".to_owned(),
                )
                .await;
            }
            MediaEvent::Rtc(RtcEvent::VideoKeyframeRequested { camera }) => {
                let capture = if camera {
                    self.camera_capture.as_ref()
                } else {
                    self.screen_capture.as_ref()
                };
                if let Some(capture) = capture {
                    capture.request_keyframe();
                }
            }
            MediaEvent::Rtc(RtcEvent::TrackEnded { .. })
            | MediaEvent::Rtc(RtcEvent::Connected)
            | MediaEvent::Rtc(RtcEvent::LocalOffer { .. })
            | MediaEvent::Rtc(RtcEvent::LocalAnswer { .. })
            | MediaEvent::Rtc(RtcEvent::LocalIce { .. }) => {}
            MediaEvent::VideoFrame(frame) => {
                if let Some(image) = render_image(
                    frame.frame.width(),
                    frame.frame.height(),
                    frame.frame.rgba(),
                ) {
                    self.send(VoiceUpdate::VideoFrame {
                        user_id: frame.user_id,
                        track_id: frame.track_id,
                        width: frame.frame.width(),
                        height: frame.frame.height(),
                        frame: image,
                    });
                }
            }
            MediaEvent::AudioError(message) => {
                self.stop_media();
                self.send(VoiceUpdate::Failed(message));
            }
        }
    }
}

pub(crate) fn voice_participant(state: &VoiceState) -> VoiceParticipant {
    let mut participant = VoiceParticipant::new(state.user_id.clone(), String::new());
    participant.self_mute = state.self_mute;
    participant.self_deaf = state.self_deaf;
    participant.server_mute = state.server_mute;
    participant.server_deaf = state.server_deaf;
    participant.self_video = state.self_video;
    participant.self_stream = state.self_stream;
    participant
}

enum MediaEvent {
    Rtc(RtcEvent),
    VideoFrame(RemoteVideoFrame),
    AudioError(String),
}

enum MediaCommand {
    CreateOffer,
    Signal(Box<VoiceSignal>),
    Mute(bool),
    Deafened(bool),
    Volume { user_id: String, volume: f32 },
    SetVideoTracks { camera: bool, screen: bool },
    CameraFrame(EncodedVideoFrame),
    ScreenFrame(EncodedVideoFrame),
    Stop,
}

struct MediaHandle {
    commands: mpsc::UnboundedSender<MediaCommand>,
}

impl MediaHandle {
    fn create_offer(&self) {
        let _ = self.commands.send(MediaCommand::CreateOffer);
    }

    fn signal(&self, signal: VoiceSignal) {
        let _ = self.commands.send(MediaCommand::Signal(Box::new(signal)));
    }

    fn set_muted(&self, muted: bool) {
        let _ = self.commands.send(MediaCommand::Mute(muted));
    }

    fn set_deafened(&self, deafened: bool) {
        let _ = self.commands.send(MediaCommand::Deafened(deafened));
    }

    fn set_volume(&self, user_id: &str, volume: f32) {
        let _ = self.commands.send(MediaCommand::Volume {
            user_id: user_id.to_owned(),
            volume,
        });
    }

    fn set_video_tracks(&self, camera: bool, screen: bool) {
        let _ = self
            .commands
            .send(MediaCommand::SetVideoTracks { camera, screen });
    }

    fn push_camera_frame(&self, frame: EncodedVideoFrame) {
        let _ = self.commands.send(MediaCommand::CameraFrame(frame));
    }

    fn push_screen_frame(&self, frame: EncodedVideoFrame) {
        let _ = self.commands.send(MediaCommand::ScreenFrame(frame));
    }

    fn stop(&self) {
        let _ = self.commands.send(MediaCommand::Stop);
    }
}

fn spawn_media(
    gateway: GatewayHandle,
    session_id: String,
    mut rtc: RtcHandle,
    mut audio: AudioHandle,
    mut video_frames: mpsc::UnboundedReceiver<RemoteVideoFrame>,
    events: mpsc::UnboundedSender<MediaEvent>,
) -> MediaHandle {
    let (commands, mut command_rx) = mpsc::unbounded_channel();
    let handle = MediaHandle {
        commands: commands.clone(),
    };
    tokio::spawn(async move {
        loop {
            tokio::select! {
                command = command_rx.recv() => {
                    let Some(command) = command else { break };
                    match command {
                        MediaCommand::CreateOffer => rtc.create_offer(),
                        MediaCommand::Signal(signal) if signal.kind == "error" => {
                            if signal.fatal == Some(true) {
                                let _ = events.send(MediaEvent::Rtc(RtcEvent::Error(
                                    "The voice session ended after a signaling error.".to_owned(),
                                )));
                                break;
                            }
                            if signal.code.as_deref() == Some("negotiation_conflict") {
                                rtc.create_offer();
                            }
                        }
                        MediaCommand::Signal(signal) => apply_signal(&rtc, *signal),
                        MediaCommand::Mute(muted) => {
                            rtc.set_muted(muted);
                            audio.set_muted(muted);
                        }
                        MediaCommand::Deafened(deafened) => audio.set_deafened(deafened),
                        MediaCommand::Volume { user_id, volume } => {
                            audio.set_volume(user_id, volume);
                        }
                        MediaCommand::SetVideoTracks { camera, screen } => {
                            rtc.set_video_tracks(camera, screen);
                        }
                        MediaCommand::CameraFrame(frame) => rtc.push_camera_frame(frame),
                        MediaCommand::ScreenFrame(frame) => rtc.push_screen_frame(frame),
                        MediaCommand::Stop => break,
                    }
                }
                Some(input) = audio.recv_input() => {
                    match input {
                        AudioInput::Capture(frame) => rtc.push_audio(frame),
                        AudioInput::Event(AudioEvent::Error(message)) => {
                            let _ = events.send(MediaEvent::AudioError(message));
                            break;
                        }
                    }
                }
                Some(frame) = video_frames.recv() => {
                    let _ = events.send(MediaEvent::VideoFrame(frame));
                }
                Some(event) = rtc.recv() => {
                    match event {
                        RtcEvent::LocalOffer { negotiation_id, sdp } => {                            send_signal(
                                &gateway,
                                VoiceSignal::offer(session_id.clone(), negotiation_id, sdp),
                                &events,
                            );
                        }
                        RtcEvent::LocalAnswer { negotiation_id, sdp } => {
                            send_signal(
                                &gateway,
                                VoiceSignal::answer(session_id.clone(), negotiation_id, sdp),
                                &events,
                            );
                        }
                        RtcEvent::LocalIce { negotiation_id, candidate } => {
                            send_signal(
                                &gateway,
                                VoiceSignal::ice(
                                    session_id.clone(),
                                    negotiation_id,
                                    candidate.map(|candidate| VoiceCandidate {
                                        candidate: candidate.candidate,
                                        sdp_mid: candidate.sdp_mid,
                                        sdp_mline_index: candidate.sdp_mline_index,
                                        username_fragment: candidate.username_fragment,
                                    }),
                                ),
                                &events,
                            );
                        }
                        RtcEvent::Connected => {
                            let _ = events.send(MediaEvent::Rtc(RtcEvent::Connected));
                        }
                        RtcEvent::VideoError(message) => {
                            let _ =
                                events.send(MediaEvent::Rtc(RtcEvent::VideoError(message)));
                        }
                        RtcEvent::VideoKeyframeRequested { camera } => {
                            let _ = events.send(MediaEvent::Rtc(
                                RtcEvent::VideoKeyframeRequested { camera },
                            ));
                        }
                        other @ (RtcEvent::Disconnected | RtcEvent::Error(_)) => {
                            let _ = events.send(MediaEvent::Rtc(other));
                            break;
                        }
                        RtcEvent::TrackEnded { user_id } => {
                            let _ = events.send(MediaEvent::Rtc(RtcEvent::TrackEnded { user_id }));
                        }
                        RtcEvent::VideoTrackEnded { user_id, track_id } => {
                            let _ = events.send(MediaEvent::Rtc(RtcEvent::VideoTrackEnded {
                                user_id,
                                track_id,
                            }));
                        }
                    }
                }
            }
        }
        rtc.close();
        audio.stop();
    });
    handle
}

fn send_signal(
    gateway: &GatewayHandle,
    signal: VoiceSignal,
    events: &mpsc::UnboundedSender<MediaEvent>,
) {
    if let Err(error) = gateway.send_voice_signal(signal) {
        let _ = events.send(MediaEvent::Rtc(RtcEvent::Error(
            error.user_message().to_owned(),
        )));
    }
}

fn apply_signal(rtc: &RtcHandle, signal: VoiceSignal) {
    match signal.kind.as_str() {
        "offer" => {
            if let (Some(negotiation_id), Some(sdp)) = (signal.negotiation_id, signal.sdp) {
                rtc.apply_offer(negotiation_id, sdp);
            }
        }
        "answer" => {
            if let (Some(negotiation_id), Some(sdp)) = (signal.negotiation_id, signal.sdp) {
                rtc.apply_answer(negotiation_id, sdp);
            }
        }
        "ice" => {
            if let Some(negotiation_id) = signal.negotiation_id {
                let candidate = signal.candidate.flatten().map(|candidate| RtcCandidate {
                    candidate: candidate.candidate,
                    sdp_mid: candidate.sdp_mid,
                    sdp_mline_index: candidate.sdp_mline_index,
                    username_fragment: candidate.username_fragment,
                });
                rtc.add_ice(negotiation_id, candidate);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use huginn_api::VoiceMediaPolicy;
    use huginn_ui::VoiceStatus;

    #[test]
    fn voice_participant_maps_flags() {
        let state = VoiceState {
            channel_id: Some("chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned()),
            user_id: "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            self_mute: true,
            self_deaf: false,
            server_mute: false,
            server_deaf: true,
            voice_session_id: Some("test-only-voice-session-0001".to_owned()),
            self_video: false,
            self_stream: false,
        };
        let participant = voice_participant(&state);
        assert!(participant.self_mute);
        assert!(participant.self_deaf || participant.server_deaf);
        assert!(participant.display_name.is_empty());
    }

    #[test]
    fn voice_media_policy_is_available_to_the_worker() {
        let policy = VoiceMediaPolicy {
            audio_codecs: vec!["opus".to_owned()],
            video_codecs: Vec::new(),
            opus: huginn_api::OpusPolicy {
                sample_rate_hz: 48_000,
                channels: 2,
                frame_duration_ms: 20,
                max_bitrate_bps: 64_000,
                dtx: true,
                fec: true,
            },
            max_participants: 50,
        };
        assert!(policy.validate().is_ok());
        assert_eq!(policy.opus.channels, 2);
        assert!(matches!(VoiceStatus::Connected, VoiceStatus::Connected));
    }

    #[test]
    fn signal_mapping_accepts_null_candidates() {
        let signal = VoiceSignal::ice("test-only-voice-session-0001", "negotiation-0001", None);
        assert!(signal.is_client_signal());
    }
}
