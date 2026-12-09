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

//! WebSocket connection lifecycle, heartbeat acknowledgement, and reconnect.
//!
//! One controller task owns the socket. It emits [`GatewayEvent`] values to the
//! app and accepts acknowledgement and shutdown commands through
//! [`GatewayHandle`]. No network work runs on the GPUI foreground thread.

use std::time::{Duration, Instant};

use futures_util::{SinkExt as _, StreamExt as _};
use huginn_api::{
    validation::is_secure_websocket_or_loopback, GatewayClientMessage, GatewayMessage,
    GatewayToken, IdentifyPayload, ReadyPayload, VoiceSignal, MEDIA_CAPABILITY,
    SUPPORTED_GATEWAY_VERSIONS,
};
use serde_json::Value;
use tokio::{
    sync::mpsc,
    time::{sleep_until, timeout, timeout_at, Instant as TokioInstant},
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{
        protocol::{frame::coding::CloseCode, CloseFrame},
        Message,
    },
};
use url::Url;

use crate::{
    backoff::{Backoff, ReconnectPolicy},
    close::classify_close,
    error::GatewayError,
    heartbeat::HeartbeatWatchdog,
    sequence::{SequenceGate, SequenceVerdict},
    session::{GatewaySessionStore, SessionSnapshot},
};

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const READY_TIMEOUT: Duration = Duration::from_secs(10);

/// Observable shell-level connection state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GatewayStatus {
    /// The first connection attempt is running.
    Connecting,
    /// A valid `READY` was received.
    Online,
    /// A retry is running after a lost connection.
    Reconnecting,
    /// No connection is open.
    Offline,
    /// The client and gateway share no supported version.
    Incompatible,
}

/// A sequenced event delivered by the gateway.
#[derive(Clone, Debug, PartialEq)]
pub struct GatewayDispatch {
    /// Monotonic sequence for this user's stream.
    pub seq: u64,
    /// Namespaced event type.
    pub event: String,
    /// Event payload.
    pub data: Value,
}

/// Events emitted by the gateway controller.
#[derive(Debug)]
pub enum GatewayEvent {
    /// Connection state changed.
    Status(GatewayStatus),
    /// The gateway accepted the session.
    Ready(SessionSnapshot),
    /// The gateway sent a heartbeat.
    Heartbeat {
        /// Latest sequence known to the gateway.
        seq: Option<u64>,
    },
    /// A dispatch was applied in order.
    Dispatch(GatewayDispatch),
    /// Unsequenced voice signaling from the server.
    VoiceSignal(VoiceSignal),
    /// A dispatch gap was detected; the client will resume or resync.
    SequenceGap {
        /// Expected next sequence.
        expected: u64,
        /// Sequence that arrived.
        received: u64,
    },
    /// The controller scheduled a reconnect.
    ReconnectScheduled {
        /// Attempt number starting at one for the first retry.
        attempt: u32,
        /// Delay before the next attempt.
        delay: Duration,
    },
    /// The connection closed. `retryable` is false for terminal closes.
    Closed {
        /// WebSocket close code, when known.
        code: Option<u16>,
        /// Diagnostic close reason. Never shown verbatim to users.
        reason: String,
        /// Whether the controller will retry.
        retryable: bool,
    },
    /// The controller stopped permanently.
    Fatal(GatewayError),
}

/// Configuration for one gateway stream.
#[derive(Clone, Debug)]
pub struct GatewayConfig {
    /// Validated WSS URL, or a loopback WS URL in development.
    pub url: Url,
    /// REST access token. Never logged.
    pub access_token: GatewayToken,
    /// Exact gateway version selected during discovery.
    pub gateway_version: String,
    /// Advisory capability identifiers.
    pub capabilities: Vec<String>,
    /// Reconnect timing.
    pub reconnect: ReconnectPolicy,
}

impl GatewayConfig {
    /// Builds a configuration and validates the URL, token, and version.
    pub fn new(
        url: Url,
        access_token: impl Into<String>,
        gateway_version: impl Into<String>,
    ) -> Result<Self, GatewayError> {
        let config = Self {
            url,
            access_token: GatewayToken::new(access_token),
            gateway_version: gateway_version.into(),
            capabilities: vec![MEDIA_CAPABILITY.to_owned()],
            reconnect: ReconnectPolicy::default(),
        };
        config.validate()?;
        Ok(config)
    }

    /// Adds advisory capability identifiers.
    pub fn with_capabilities(mut self, capabilities: Vec<String>) -> Self {
        self.capabilities = capabilities;
        self
    }

    /// Replaces the reconnect policy.
    pub fn with_reconnect(mut self, reconnect: ReconnectPolicy) -> Self {
        self.reconnect = reconnect;
        self
    }

    /// Validates all fields before starting a task.
    pub fn validate(&self) -> Result<(), GatewayError> {
        if !is_secure_websocket_or_loopback(&self.url) {
            return Err(GatewayError::InvalidConfig {
                reason: "gateway URL must be WSS or loopback WS".to_owned(),
            });
        }
        if !self.url.username().is_empty()
            || self.url.password().is_some()
            || self.url.query().is_some()
            || self.url.fragment().is_some()
        {
            return Err(GatewayError::InvalidConfig {
                reason: "gateway URL must not contain credentials, a query, or a fragment"
                    .to_owned(),
            });
        }
        let identify =
            IdentifyPayload::new(self.access_token.as_str(), self.gateway_version.clone())
                .with_capabilities(self.capabilities.clone());
        identify
            .validate()
            .map_err(|error| GatewayError::InvalidConfig {
                reason: error.to_string(),
            })?;
        let major =
            self.gateway_version
                .parse::<u32>()
                .map_err(|_| GatewayError::InvalidConfig {
                    reason: "gateway version is not numeric".to_owned(),
                })?;
        if !SUPPORTED_GATEWAY_VERSIONS.contains(&major) {
            return Err(GatewayError::InvalidConfig {
                reason: "gateway version is not supported by this client".to_owned(),
            });
        }
        Ok(())
    }
}

/// Commands accepted by the controller task.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Command {
    Acknowledge(u64),
    VoiceSignal(Box<VoiceSignal>),
    Stop,
}

/// A cloneable handle to the running controller.
#[derive(Clone, Debug)]
pub struct GatewayHandle {
    commands: mpsc::UnboundedSender<Command>,
}

impl GatewayHandle {
    /// Records the highest processed dispatch sequence.
    pub fn acknowledge(&self, seq: u64) {
        let _ = self.commands.send(Command::Acknowledge(seq));
    }

    /// Sends one client-direction voice signal.
    ///
    /// The controller only writes the frame while a connection is active.
    /// Signaling is unsequenced and is never retried after a reconnect.
    pub fn send_voice_signal(&self, signal: VoiceSignal) -> Result<(), GatewayError> {
        if !signal.is_client_signal() {
            return Err(GatewayError::InvalidConfig {
                reason: "clients may send only offer, answer, and ice signals".to_owned(),
            });
        }
        signal
            .validate()
            .map_err(|error| GatewayError::InvalidConfig {
                reason: error.to_string(),
            })?;
        self.commands
            .send(Command::VoiceSignal(Box::new(signal)))
            .map_err(|_| GatewayError::Transport("voice signaling channel is closed".to_owned()))
    }

    /// Stops the controller and closes the socket normally.
    pub fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }
}

/// The event receiver owned by the app.
#[derive(Debug)]
pub struct GatewayEvents {
    receiver: mpsc::UnboundedReceiver<GatewayEvent>,
}

impl GatewayEvents {
    /// Waits for the next event. Returns `None` when the controller stops.
    pub async fn recv(&mut self) -> Option<GatewayEvent> {
        self.receiver.recv().await
    }

    /// Takes one queued event without waiting.
    pub fn try_recv(&mut self) -> Option<GatewayEvent> {
        self.receiver.try_recv().ok()
    }
}

/// Starts a gateway controller on a Tokio runtime.
///
/// The caller must keep polling [`GatewayEvents`]. Dropping it stops the
/// controller at its next send. The returned handle records acknowledgements
/// and can request a clean stop.
pub fn start(
    config: GatewayConfig,
    runtime: &tokio::runtime::Handle,
) -> Result<(GatewayHandle, GatewayEvents), GatewayError> {
    start_with_session(config, runtime, GatewaySessionStore::new())
}

/// Starts a controller with an existing session store, for resume across
/// reconnect loops or a future persisted cache.
pub fn start_with_session(
    config: GatewayConfig,
    runtime: &tokio::runtime::Handle,
    session: GatewaySessionStore,
) -> Result<(GatewayHandle, GatewayEvents), GatewayError> {
    config.validate()?;
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let (commands_tx, commands_rx) = mpsc::unbounded_channel();
    runtime.spawn(run(config, events_tx, commands_rx, session));
    Ok((
        GatewayHandle {
            commands: commands_tx,
        },
        GatewayEvents {
            receiver: events_rx,
        },
    ))
}

enum AttemptOutcome {
    Stopped,
    Retry {
        error: GatewayError,
        disposition: crate::close::CloseDisposition,
    },
    Fatal {
        error: GatewayError,
        status: GatewayStatus,
    },
}

async fn run(
    config: GatewayConfig,
    events: mpsc::UnboundedSender<GatewayEvent>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    session: GatewaySessionStore,
) {
    let mut backoff = Backoff::new(config.reconnect);
    let mut first_attempt = true;

    loop {
        let status = if first_attempt {
            GatewayStatus::Connecting
        } else {
            GatewayStatus::Reconnecting
        };
        first_attempt = false;
        if events.send(GatewayEvent::Status(status)).is_err() {
            return;
        }

        match attempt(&config, &events, &mut commands, &session, &mut backoff).await {
            AttemptOutcome::Stopped => {
                let _ = events.send(GatewayEvent::Status(GatewayStatus::Offline));
                return;
            }
            AttemptOutcome::Fatal { error, status } => {
                let _ = events.send(GatewayEvent::Status(status));
                let _ = events.send(GatewayEvent::Fatal(error));
                return;
            }
            AttemptOutcome::Retry { error, disposition } => {
                let code = error.close_code();
                let reason = safe_reason(&error);
                if events
                    .send(GatewayEvent::Closed {
                        code,
                        reason,
                        retryable: true,
                    })
                    .is_err()
                {
                    return;
                }

                let mut delay = backoff.next_delay();
                if let Some(minimum) = disposition.min_backoff {
                    delay = delay.max(minimum);
                }
                if events
                    .send(GatewayEvent::ReconnectScheduled {
                        attempt: backoff.attempt(),
                        delay,
                    })
                    .is_err()
                {
                    return;
                }

                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    command = commands.recv() => {
                        match command {
                            Some(Command::Stop) | None => {
                                let _ = events.send(GatewayEvent::Status(GatewayStatus::Offline));
                                return;
                            }
                            Some(Command::Acknowledge(_)) | Some(Command::VoiceSignal(_)) => {}
                        }
                    }
                }
            }
        }
    }
}

async fn attempt(
    config: &GatewayConfig,
    events: &mpsc::UnboundedSender<GatewayEvent>,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    session: &GatewaySessionStore,
    backoff: &mut Backoff,
) -> AttemptOutcome {
    let socket = match connect_async(&config.url).await {
        Ok((socket, _response)) => socket,
        Err(error) => {
            return retryable(GatewayError::Transport(error.to_string()));
        }
    };
    let (mut sink, mut stream) = socket.split();

    let hello = match next_frame(&mut stream, HELLO_TIMEOUT, "hello").await {
        Ok(Some(Message::Text(text))) => {
            match serde_json::from_str::<GatewayMessage>(text.as_str()) {
                Ok(GatewayMessage::Hello { d }) => d,
                Ok(_) => {
                    return fatal(GatewayError::Protocol(
                        "expected HELLO before any other message".to_owned(),
                    ));
                }
                Err(error) => {
                    return fatal(GatewayError::Decode(error.to_string()));
                }
            }
        }
        Ok(Some(Message::Close(frame))) => return close_outcome(frame),
        Ok(Some(other)) => {
            return fatal(GatewayError::Protocol(format!(
                "expected HELLO, received {}",
                frame_kind(&other)
            )));
        }
        Ok(None) => return retryable(GatewayError::Transport("socket ended".to_owned())),
        Err(error) => return outcome_for_error(error),
    };

    if let Err(error) = hello.validate() {
        return fatal(GatewayError::Decode(error.to_string()));
    }
    let advertised = hello.gateway_version.parse::<u32>().ok();
    if !advertised.is_some_and(|version| SUPPORTED_GATEWAY_VERSIONS.contains(&version)) {
        let _ = close_socket(&mut sink, 1000, "unsupported gateway version").await;
        return AttemptOutcome::Fatal {
            error: GatewayError::UnsupportedVersion {
                advertised: hello.gateway_version,
            },
            status: GatewayStatus::Incompatible,
        };
    }
    let max_payload = hello.max_payload_bytes;

    let mut identify =
        IdentifyPayload::new(config.access_token.as_str(), config.gateway_version.clone())
            .with_capabilities(config.capabilities.clone());
    if let Some(token) = session.resume_token() {
        identify = identify.with_resume_token(token.as_str());
    }
    let frame = match GatewayClientMessage::identify(identify).to_json() {
        Ok(frame) => frame,
        Err(error) => return fatal(GatewayError::Decode(error.to_string())),
    };
    if let Err(error) = send_json(&mut sink, frame).await {
        return retryable(error);
    }

    let ready = match wait_for_ready(&mut stream, READY_TIMEOUT).await {
        Ok(ready) => ready,
        Err(outcome) => return outcome,
    };
    if ready.gateway_version != config.gateway_version {
        let _ = close_socket(&mut sink, 1000, "gateway version mismatch").await;
        return fatal(GatewayError::Protocol(
            "READY gateway_version did not match IDENTIFY".to_owned(),
        ));
    }
    let snapshot = match session.apply_ready(&ready) {
        Ok(snapshot) => snapshot,
        Err(error) => return fatal(error),
    };
    let mut gate =
        SequenceGate::after_ready(ready.last_seq, ready.resumed, session.last_acknowledged());
    let mut watchdog = HeartbeatWatchdog::new(
        Duration::from_millis(ready.heartbeat_interval_ms),
        Duration::from_millis(ready.heartbeat_timeout_ms),
        Instant::now(),
    );
    let mut last_ack_sent: Option<Instant> = None;
    backoff.reset();
    if events.send(GatewayEvent::Ready(snapshot)).is_err()
        || events
            .send(GatewayEvent::Status(GatewayStatus::Online))
            .is_err()
    {
        let _ = close_socket(&mut sink, 1000, "client stopped").await;
        return AttemptOutcome::Stopped;
    }

    loop {
        let deadline = TokioInstant::from_std(watchdog.deadline());
        tokio::select! {
            biased;
            command = commands.recv() => {
                match command {
                    Some(Command::Acknowledge(seq)) => {
                        if let Err(error) = session.acknowledge(seq) {
                            let _ = close_socket(&mut sink, 1000, "internal error").await;
                            return fatal(error);
                        }
                        if last_ack_sent.is_none_or(|sent| sent.elapsed() >= Duration::from_secs(1)) {
                            let ack = GatewayClientMessage::heartbeat_ack(session.last_acknowledged());
                            let frame = match ack.to_json() {
                                Ok(frame) => frame,
                                Err(error) => {
                                    let _ = close_socket(&mut sink, 1000, "internal error").await;
                                    return fatal(GatewayError::Decode(error.to_string()));
                                }
                            };
                            if let Err(error) = send_json(&mut sink, frame).await {
                                return retryable(error);
                            }
                            last_ack_sent = Some(Instant::now());
                        }
                    }
                    Some(Command::VoiceSignal(signal)) => {
                        let frame = match GatewayClientMessage::voice_signal(*signal).to_json() {
                            Ok(frame) => frame,
                            Err(error) => {
                                let _ = close_socket(&mut sink, 1000, "internal error").await;
                                return fatal(GatewayError::Decode(error.to_string()));
                            }
                        };
                        if let Err(error) = send_json(&mut sink, frame).await {
                            return retryable(error);
                        }
                    }
                    Some(Command::Stop) | None => {
                        let _ = close_socket(&mut sink, 1000, "client stopped").await;
                        return AttemptOutcome::Stopped;
                    }
                }
            }
            next = stream.next() => {
                let Some(message) = next else {
                    return retryable(GatewayError::Transport("socket ended".to_owned()));
                };
                let message = match message {
                    Ok(message) => message,
                    Err(error) => return retryable(GatewayError::Transport(error.to_string())),
                };
                match handle_message(
                    message,
                    &mut sink,
                    events,
                    session,
                    &mut gate,
                    &mut watchdog,
                    &mut last_ack_sent,
                    max_payload,
                ).await {
                    Ok(MessageAction::Continue) => {}
                    Ok(MessageAction::Stop) => {
                        let _ = close_socket(&mut sink, 1000, "client stopped").await;
                        return AttemptOutcome::Stopped;
                    }
                    Err(outcome) => return outcome,
                }
            }
            _ = sleep_until(deadline) => {
                let _ = close_socket(&mut sink, 1000, "heartbeat timeout").await;
                return retryable(GatewayError::Timeout { stage: "heartbeat" });
            }
        }
    }
}

enum MessageAction {
    Continue,
    Stop,
}

#[allow(clippy::too_many_arguments)]
async fn handle_message<S>(
    message: Message,
    sink: &mut S,
    events: &mpsc::UnboundedSender<GatewayEvent>,
    session: &GatewaySessionStore,
    gate: &mut SequenceGate,
    watchdog: &mut HeartbeatWatchdog,
    last_ack_sent: &mut Option<Instant>,
    max_payload: usize,
) -> Result<MessageAction, AttemptOutcome>
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    match message {
        Message::Text(text) => {
            if text.len() > max_payload {
                return Err(fatal(GatewayError::Protocol(
                    "gateway frame exceeded max_payload_bytes".to_owned(),
                )));
            }
            let parsed = serde_json::from_str::<GatewayMessage>(text.as_str())
                .map_err(|error| fatal(GatewayError::Decode(error.to_string())))?;
            watchdog.refresh(Instant::now());
            match parsed {
                GatewayMessage::Heartbeat { d } => {
                    if let Err(error) = d.validate() {
                        return Err(fatal(GatewayError::Decode(error.to_string())));
                    }
                    if events.send(GatewayEvent::Heartbeat { seq: d.seq }).is_err() {
                        return Ok(MessageAction::Stop);
                    }
                    let ack = GatewayClientMessage::heartbeat_ack(session.last_acknowledged());
                    let frame = ack
                        .to_json()
                        .map_err(|error| fatal(GatewayError::Decode(error.to_string())))?;
                    send_json(sink, frame).await.map_err(retryable)?;
                    *last_ack_sent = Some(Instant::now());
                    Ok(MessageAction::Continue)
                }
                GatewayMessage::Dispatch { seq, d } => {
                    if seq == 0 {
                        return Err(fatal(GatewayError::Protocol(
                            "DISPATCH seq must be positive".to_owned(),
                        )));
                    }
                    if let Err(error) = d.validate() {
                        return Err(fatal(GatewayError::Decode(error.to_string())));
                    }
                    match gate.observe(seq) {
                        SequenceVerdict::Apply => {
                            if events
                                .send(GatewayEvent::Dispatch(GatewayDispatch {
                                    seq,
                                    event: d.event,
                                    data: d.data,
                                }))
                                .is_err()
                            {
                                return Ok(MessageAction::Stop);
                            }
                            Ok(MessageAction::Continue)
                        }
                        SequenceVerdict::Duplicate => Ok(MessageAction::Continue),
                        SequenceVerdict::Gap { expected } => {
                            let _ = events.send(GatewayEvent::SequenceGap {
                                expected,
                                received: seq,
                            });
                            let _ = close_socket(sink, 1000, "sequence gap").await;
                            Err(retryable(GatewayError::Protocol(
                                "dispatch sequence gap".to_owned(),
                            )))
                        }
                    }
                }
                GatewayMessage::VoiceSignal { d } => {
                    if let Err(error) = d.validate() {
                        return Err(fatal(GatewayError::Decode(error.to_string())));
                    }
                    if events.send(GatewayEvent::VoiceSignal(d)).is_err() {
                        return Ok(MessageAction::Stop);
                    }
                    Ok(MessageAction::Continue)
                }
                GatewayMessage::Unknown => Ok(MessageAction::Continue),
                GatewayMessage::Hello { .. } | GatewayMessage::Ready { .. } => Err(fatal(
                    GatewayError::Protocol("unexpected handshake message".to_owned()),
                )),
            }
        }
        Message::Ping(payload) => {
            watchdog.refresh(Instant::now());
            sink.send(Message::Pong(payload))
                .await
                .map_err(|error| retryable(GatewayError::Transport(error.to_string())))?;
            Ok(MessageAction::Continue)
        }
        Message::Pong(_) => {
            watchdog.refresh(Instant::now());
            Ok(MessageAction::Continue)
        }
        Message::Close(frame) => Err(close_outcome(frame)),
        Message::Binary(_) => Err(fatal(GatewayError::Protocol(
            "binary frames are not used in gateway v1".to_owned(),
        ))),
        Message::Frame(_) => Ok(MessageAction::Continue),
    }
}

async fn wait_for_ready<S>(stream: &mut S, limit: Duration) -> Result<ReadyPayload, AttemptOutcome>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    let deadline = TokioInstant::now() + limit;
    loop {
        let message = match timeout_at(deadline, stream.next()).await {
            Ok(Some(Ok(message))) => message,
            Ok(Some(Err(error))) => {
                return Err(retryable(GatewayError::Transport(error.to_string())));
            }
            Ok(None) => {
                return Err(retryable(GatewayError::Transport(
                    "socket ended before READY".to_owned(),
                )));
            }
            Err(_) => return Err(retryable(GatewayError::Timeout { stage: "ready" })),
        };
        match message {
            Message::Text(text) => match serde_json::from_str::<GatewayMessage>(text.as_str()) {
                Ok(GatewayMessage::Ready { d }) => return Ok(d),
                Ok(GatewayMessage::Heartbeat { .. } | GatewayMessage::Unknown) => {}
                Ok(
                    GatewayMessage::Hello { .. }
                    | GatewayMessage::Dispatch { .. }
                    | GatewayMessage::VoiceSignal { .. },
                ) => {
                    return Err(fatal(GatewayError::Protocol(
                        "expected READY after IDENTIFY".to_owned(),
                    )));
                }
                Err(error) => {
                    return Err(fatal(GatewayError::Decode(error.to_string())));
                }
            },
            Message::Close(frame) => return Err(close_outcome(frame)),
            Message::Ping(_) | Message::Pong(_) => {}
            Message::Binary(_) => {
                return Err(fatal(GatewayError::Protocol(
                    "binary frames are not used in gateway v1".to_owned(),
                )));
            }
            Message::Frame(_) => {}
        }
    }
}

async fn next_frame<S>(
    stream: &mut S,
    limit: Duration,
    stage: &'static str,
) -> Result<Option<Message>, GatewayError>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    match timeout(limit, stream.next()).await {
        Ok(Some(Ok(message))) => Ok(Some(message)),
        Ok(Some(Err(error))) => Err(GatewayError::Transport(error.to_string())),
        Ok(None) => Ok(None),
        Err(_) => Err(GatewayError::Timeout { stage }),
    }
}

async fn send_json<S>(sink: &mut S, frame: String) -> Result<(), GatewayError>
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    sink.send(Message::text(frame))
        .await
        .map_err(|error| GatewayError::Transport(error.to_string()))
}

async fn close_socket<S>(sink: &mut S, code: u16, reason: &str)
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    let _ = sink
        .send(Message::Close(Some(CloseFrame {
            code: CloseCode::from(code),
            reason: reason.into(),
        })))
        .await;
}

fn close_outcome(frame: Option<CloseFrame>) -> AttemptOutcome {
    let code = frame.as_ref().map(|frame| u16::from(frame.code));
    let reason = frame
        .as_ref()
        .map(|frame| frame.reason.as_str().to_owned())
        .unwrap_or_default();
    let disposition = classify_close(code);
    let error = GatewayError::Closed { code, reason };
    if disposition.retry {
        AttemptOutcome::Retry { error, disposition }
    } else {
        AttemptOutcome::Fatal {
            error,
            status: if disposition.incompatible {
                GatewayStatus::Incompatible
            } else {
                GatewayStatus::Offline
            },
        }
    }
}

fn retryable(error: GatewayError) -> AttemptOutcome {
    AttemptOutcome::Retry {
        error,
        disposition: classify_close(None),
    }
}

fn fatal(error: GatewayError) -> AttemptOutcome {
    AttemptOutcome::Fatal {
        error,
        status: GatewayStatus::Offline,
    }
}

fn outcome_for_error(error: GatewayError) -> AttemptOutcome {
    match error {
        GatewayError::Timeout { .. } | GatewayError::Transport(_) => retryable(error),
        _ => fatal(error),
    }
}

fn safe_reason(error: &GatewayError) -> String {
    match error {
        GatewayError::InvalidConfig { reason } => reason.clone(),
        GatewayError::Transport(reason) => reason.clone(),
        GatewayError::Protocol(reason) => reason.clone(),
        GatewayError::Decode(reason) => reason.clone(),
        GatewayError::Timeout { stage } => format!("{stage} timeout"),
        GatewayError::UnsupportedVersion { advertised } => {
            format!("unsupported gateway version {advertised}")
        }
        GatewayError::Closed { reason, .. } => reason.clone(),
        GatewayError::Internal(reason) => reason.clone(),
    }
}

fn frame_kind(message: &Message) -> &'static str {
    match message {
        Message::Text(_) => "text",
        Message::Binary(_) => "binary",
        Message::Ping(_) => "ping",
        Message::Pong(_) => "pong",
        Message::Close(_) => "close",
        Message::Frame(_) => "raw frame",
    }
}
