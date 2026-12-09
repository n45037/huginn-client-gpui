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

//! Loopback WebSocket tests for the gateway lifecycle.

use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use huginn_api::VoiceSignal;
use huginn_gateway::{
    start, GatewayConfig, GatewayEvent, GatewayEvents, GatewayStatus, ReconnectPolicy,
};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{
    accept_async,
    tungstenite::{protocol::frame::coding::CloseCode, Message},
    WebSocketStream,
};
use url::Url;

const TOKEN: &str = "access-token-0123456789";
const RESUME_TOKEN: &str = "resume-token-0123456789";
const SESSION_ID: &str = "session_01ARZ3NDEKTSV4RRFFQ69G5FAV";

fn user() -> Value {
    json!({
        "id": "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV",
        "display_name": "Ada",
        "avatar_url": null,
        "created_at": "2026-12-09T12:00:00.000Z"
    })
}

fn hello(version: &str) -> Value {
    json!({
        "op": "HELLO",
        "d": {
            "gateway_version": version,
            "heartbeat_interval_ms": 1000,
            "heartbeat_timeout_ms": 1000,
            "max_payload_bytes": 1048576,
            "resume_window_ms": 300000,
            "server_time": "2026-12-09T12:00:00.000Z"
        }
    })
}

fn ready(resumed: bool, last_seq: u64) -> Value {
    json!({
        "op": "READY",
        "d": {
            "gateway_version": "1",
            "session_id": SESSION_ID,
            "resumed": resumed,
            "resume_token": RESUME_TOKEN,
            "resume_expires_at": "2026-12-09T12:05:00.000Z",
            "heartbeat_interval_ms": 1000,
            "heartbeat_timeout_ms": 1000,
            "last_seq": last_seq,
            "user": user()
        }
    })
}

fn heartbeat(seq: u64) -> Value {
    json!({"op": "HEARTBEAT", "d": {"seq": seq}})
}

fn dispatch(seq: u64, event: &str) -> Value {
    json!({"op": "DISPATCH", "seq": seq, "d": {"event": event, "data": {}}})
}

async fn send(ws: &mut WebSocketStream<TcpStream>, value: Value) {
    ws.send(Message::text(value.to_string()))
        .await
        .expect("send frame");
}

async fn receive(ws: &mut WebSocketStream<TcpStream>) -> Value {
    loop {
        let message = ws
            .next()
            .await
            .expect("server socket ended")
            .expect("server read");
        match message {
            Message::Text(text) => {
                return serde_json::from_str(text.as_str()).expect("server JSON");
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("unexpected server message: {other:?}"),
        }
    }
}

async fn close(ws: &mut WebSocketStream<TcpStream>, code: u16) {
    ws.send(Message::Close(Some(
        tokio_tungstenite::tungstenite::protocol::CloseFrame {
            code: CloseCode::from(code),
            reason: "test close".into(),
        },
    )))
    .await
    .expect("close");
}

async fn next_event(events: &mut GatewayEvents) -> GatewayEvent {
    tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("gateway event timeout")
        .expect("gateway event stream ended")
}

async fn wait_for_online(events: &mut GatewayEvents) {
    loop {
        match next_event(events).await {
            GatewayEvent::Status(GatewayStatus::Online) => return,
            GatewayEvent::Fatal(error) => panic!("unexpected fatal: {error:?}"),
            _ => {}
        }
    }
}

async fn wait_for_dispatch(events: &mut GatewayEvents) -> huginn_gateway::GatewayDispatch {
    loop {
        match next_event(events).await {
            GatewayEvent::Dispatch(dispatch) => return dispatch,
            GatewayEvent::Fatal(error) => panic!("unexpected fatal: {error:?}"),
            _ => {}
        }
    }
}

fn config(addr: std::net::SocketAddr) -> GatewayConfig {
    GatewayConfig::new(
        Url::parse(&format!("ws://{addr}/gateway/v1")).expect("url"),
        TOKEN,
        "1",
    )
    .expect("config")
    .with_reconnect(
        ReconnectPolicy::new(Duration::from_millis(10), Duration::from_millis(20)).expect("policy"),
    )
}

#[tokio::test]
async fn handshake_heartbeat_and_dispatch_flow() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = accept_async(stream).await.expect("accept ws");

        send(&mut ws, hello("1")).await;
        let identify = receive(&mut ws).await;
        assert_eq!(identify["op"], "IDENTIFY");
        assert_eq!(identify["d"]["token"], TOKEN);
        assert_eq!(identify["d"]["gateway_version"], "1");
        assert!(identify["d"]["capabilities"]
            .as_array()
            .expect("capabilities")
            .iter()
            .any(|value| value == "media.v1"));
        assert!(identify["d"].get("resume_token").is_none());

        send(&mut ws, ready(false, 0)).await;
        send(&mut ws, dispatch(1, "message.create")).await;
        let ack = receive(&mut ws).await;
        assert_eq!(ack["op"], "HEARTBEAT");
        assert_eq!(ack["d"]["ack_seq"], 1);

        send(&mut ws, heartbeat(3)).await;
        let ack = receive(&mut ws).await;
        assert_eq!(ack["op"], "HEARTBEAT");
        assert_eq!(ack["d"]["ack_seq"], 1);
        while ws.next().await.is_some() {}
    });

    let (handle, mut events) =
        start(config(addr), &tokio::runtime::Handle::current()).expect("start");
    wait_for_online(&mut events).await;

    let dispatch = wait_for_dispatch(&mut events).await;
    assert_eq!(dispatch.seq, 1);
    assert_eq!(dispatch.event, "message.create");
    assert_eq!(dispatch.data, json!({}));
    handle.acknowledge(dispatch.seq);

    let heartbeat = next_event(&mut events).await;
    assert!(matches!(
        heartbeat,
        GatewayEvent::Heartbeat { seq: Some(3) }
    ));

    handle.stop();
    let stopped = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match events.recv().await {
                Some(GatewayEvent::Status(GatewayStatus::Offline)) | None => break,
                Some(_) => {}
            }
        }
    })
    .await;
    assert!(stopped.is_ok(), "controller did not stop");
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .expect("server timeout")
        .expect("server join");
}

#[tokio::test]
async fn reconnect_resumes_with_the_latest_token_and_replays_duplicates() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("first accept");
        let mut ws = accept_async(stream).await.expect("first ws");
        send(&mut ws, hello("1")).await;
        let identify = receive(&mut ws).await;
        assert!(identify["d"].get("resume_token").is_none());
        send(&mut ws, ready(false, 0)).await;
        send(&mut ws, dispatch(1, "message.create")).await;
        let ack = receive(&mut ws).await;
        assert_eq!(ack["op"], "HEARTBEAT");
        assert_eq!(ack["d"]["ack_seq"], 1);
        close(&mut ws, 4008).await;

        let (stream, _) = listener.accept().await.expect("second accept");
        let mut ws = accept_async(stream).await.expect("second ws");
        send(&mut ws, hello("1")).await;
        let identify = receive(&mut ws).await;
        assert_eq!(identify["d"]["resume_token"], RESUME_TOKEN);
        send(&mut ws, ready(true, 1)).await;
        send(&mut ws, dispatch(1, "message.create")).await;
        send(&mut ws, dispatch(2, "message.update")).await;

        let _ = ws.next().await;
    });

    let (handle, mut events) =
        start(config(addr), &tokio::runtime::Handle::current()).expect("start");
    wait_for_online(&mut events).await;
    let first = wait_for_dispatch(&mut events).await;
    assert_eq!(first.seq, 1);
    handle.acknowledge(first.seq);

    let mut resumed = false;
    let mut replayed_duplicate = false;
    let second = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match events.recv().await {
                Some(GatewayEvent::Ready(snapshot)) => {
                    assert!(snapshot.resumed);
                    resumed = true;
                }
                Some(GatewayEvent::Dispatch(dispatch)) => {
                    if dispatch.seq == 1 {
                        replayed_duplicate = true;
                    }
                    if dispatch.seq == 2 {
                        break dispatch;
                    }
                }
                Some(GatewayEvent::Fatal(error)) => panic!("unexpected fatal: {error:?}"),
                Some(_) => {}
                None => panic!("controller stopped during resume"),
            }
        }
    })
    .await
    .expect("resume timeout");
    assert!(resumed);
    assert!(!replayed_duplicate, "duplicate seq 1 was re-emitted");
    assert_eq!(second.event, "message.update");

    handle.stop();
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .expect("server timeout")
        .expect("server join");
}

#[tokio::test]
async fn invalid_token_close_is_terminal() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = accept_async(stream).await.expect("accept ws");
        send(&mut ws, hello("1")).await;
        let identify = receive(&mut ws).await;
        assert_eq!(identify["op"], "IDENTIFY");
        close(&mut ws, 4002).await;
    });

    let (_handle, mut events) =
        start(config(addr), &tokio::runtime::Handle::current()).expect("start");
    let mut saw_fatal = false;
    let mut saw_offline = false;
    loop {
        match tokio::time::timeout(Duration::from_secs(3), events.recv()).await {
            Ok(Some(GatewayEvent::Fatal(error))) => {
                assert_eq!(error.close_code(), Some(4002));
                saw_fatal = true;
            }
            Ok(Some(GatewayEvent::Status(GatewayStatus::Offline))) => {
                saw_offline = true;
            }
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(_) => panic!("controller did not stop after a terminal close"),
        }
    }
    assert!(saw_fatal);
    assert!(saw_offline);
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .expect("server timeout")
        .expect("server join");
}

#[tokio::test]
async fn missing_server_frames_trigger_heartbeat_timeout() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = accept_async(stream).await.expect("accept ws");
        send(&mut ws, hello("1")).await;
        let _identify = receive(&mut ws).await;
        send(&mut ws, ready(false, 0)).await;
        while ws.next().await.is_some() {}
    });

    let (handle, mut events) =
        start(config(addr), &tokio::runtime::Handle::current()).expect("start");
    wait_for_online(&mut events).await;
    let timed_out = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match events.recv().await {
                Some(GatewayEvent::Closed {
                    reason, retryable, ..
                }) if retryable && reason == "heartbeat timeout" => break,
                Some(_) => {}
                None => panic!("controller stopped before the liveness timeout"),
            }
        }
    })
    .await;
    assert!(timed_out.is_ok(), "heartbeat timeout was not observed");
    handle.stop();
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .expect("server timeout")
        .expect("server join");
}

#[tokio::test]
async fn unsupported_hello_version_is_incompatible() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = accept_async(stream).await.expect("accept ws");
        send(&mut ws, hello("9")).await;
        let _ = ws.next().await;
    });

    let (_handle, mut events) =
        start(config(addr), &tokio::runtime::Handle::current()).expect("start");
    let mut incompatible = false;
    let mut fatal = false;
    loop {
        match tokio::time::timeout(Duration::from_secs(3), events.recv()).await {
            Ok(Some(GatewayEvent::Status(GatewayStatus::Incompatible))) => {
                incompatible = true;
            }
            Ok(Some(GatewayEvent::Fatal(error))) => {
                assert!(matches!(
                    error,
                    huginn_gateway::GatewayError::UnsupportedVersion { .. }
                ));
                fatal = true;
            }
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(_) => panic!("controller did not stop for an incompatible version"),
        }
    }
    assert!(incompatible);
    assert!(fatal);
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .expect("server timeout")
        .expect("server join");
}

#[tokio::test]
async fn voice_signals_round_trip_without_consuming_a_sequence() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = accept_async(stream).await.expect("accept ws");
        send(&mut ws, hello("1")).await;
        let identify = receive(&mut ws).await;
        assert_eq!(identify["op"], "IDENTIFY");
        send(&mut ws, ready(false, 0)).await;

        let offer = receive(&mut ws).await;
        assert_eq!(offer["op"], "VOICE_SIGNAL");
        assert_eq!(offer["d"]["type"], "offer");
        assert_eq!(offer["d"]["negotiation_id"], "negotiation-0001");
        assert_eq!(offer["d"]["sdp"], "v=0\r\n");
        send(
            &mut ws,
            json!({
                "op": "VOICE_SIGNAL",
                "d": {
                    "voice_session_id": "test-only-voice-session-0001",
                    "type": "answer",
                    "negotiation_id": "negotiation-0001",
                    "sdp": "v=0\r\n"
                }
            }),
        )
        .await;

        send(&mut ws, dispatch(1, "voice.state")).await;
        let ack = receive(&mut ws).await;
        assert_eq!(ack["op"], "HEARTBEAT");
        assert_eq!(ack["d"]["ack_seq"], 1);

        send(&mut ws, dispatch(2, "voice.speaking")).await;
        while ws.next().await.is_some() {}
    });

    let (handle, mut events) =
        start(config(addr), &tokio::runtime::Handle::current()).expect("start");
    wait_for_online(&mut events).await;
    handle
        .send_voice_signal(VoiceSignal::offer(
            "test-only-voice-session-0001",
            "negotiation-0001",
            "v=0\r\n",
        ))
        .expect("send offer");

    match next_event(&mut events).await {
        GatewayEvent::VoiceSignal(signal) => {
            assert_eq!(signal.kind, "answer");
            assert_eq!(signal.negotiation_id.as_deref(), Some("negotiation-0001"));
        }
        other => panic!("expected voice answer, got {other:?}"),
    }

    let first = wait_for_dispatch(&mut events).await;
    assert_eq!(first.seq, 1);
    handle.acknowledge(first.seq);
    let second = wait_for_dispatch(&mut events).await;
    assert_eq!(second.seq, 2);
    handle.acknowledge(second.seq);

    let mut invalid = VoiceSignal::offer(
        "test-only-voice-session-0001",
        "negotiation-0002",
        "v=0\r\n",
    );
    invalid.kind = "error".to_owned();
    assert!(handle.send_voice_signal(invalid).is_err());

    handle.stop();
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .expect("server timeout")
        .expect("server join");
}
