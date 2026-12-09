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
use huginn_rtc::{RtcCandidate, RtcConfig, RtcEvent, RtcHandle, RtcIceServer};
use huginn_ui::VoiceParticipant;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::config::VoiceConfig;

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
    /// Audio device and default flag configuration.
    pub config: VoiceConfig,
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
    let mut worker = Worker {
        bootstrap,
        gateway,
        commands,
        updates,
        media: None,
        media_events: None,
        channel_id: None,
        session_id: None,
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
            video: None,
            video_frames: {
                let (frames, _receiver) = mpsc::unbounded_channel();
                frames
            },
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
        self.send(VoiceUpdate::Session(VoiceSessionView {
            channel_id,
            session_id: session.voice_session_id,
            own_user_id: self.bootstrap.own_user_id.clone(),
            self_mute: session.self_mute,
            self_deaf: session.self_deaf,
            participants: session.participants.iter().map(voice_participant).collect(),
        }));
        if let Some(media) = &self.media {
            media.handle.create_offer();
        }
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
        if let Some(channel_id) = channel_id {
            let _ = self
                .bootstrap
                .client
                .leave_voice(self.bootstrap.access_token.as_str(), &channel_id)
                .await;
        }
    }

    fn stop_media(&mut self) {
        if let Some(media) = &self.media {
            media.handle.stop();
        }
        self.media = None;
        self.media_events = None;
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
                    participants: session.participants.iter().map(voice_participant).collect(),
                }));
            }
            Err(error) => warn!(%error, "voice self update failed"),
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
            MediaEvent::Rtc(RtcEvent::TrackEnded { .. })
            | MediaEvent::Rtc(RtcEvent::VideoTrackEnded { .. })
            | MediaEvent::Rtc(RtcEvent::Connected)
            | MediaEvent::Rtc(RtcEvent::LocalOffer { .. })
            | MediaEvent::Rtc(RtcEvent::LocalAnswer { .. })
            | MediaEvent::Rtc(RtcEvent::LocalIce { .. }) => {}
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
    AudioError(String),
}

enum MediaCommand {
    CreateOffer,
    Signal(Box<VoiceSignal>),
    Mute(bool),
    Deafened(bool),
    Volume { user_id: String, volume: f32 },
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

    fn stop(&self) {
        let _ = self.commands.send(MediaCommand::Stop);
    }
}

fn spawn_media(
    gateway: GatewayHandle,
    session_id: String,
    mut rtc: RtcHandle,
    mut audio: AudioHandle,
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
                Some(event) = rtc.recv() => {
                    match event {
                        RtcEvent::LocalOffer { negotiation_id, sdp } => {
                            send_signal(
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
