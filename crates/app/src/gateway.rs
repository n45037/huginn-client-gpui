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

//! App-level gateway bootstrap, chat worker wiring, and shell updates.
//!
//! The GPUI task only orchestrates. Session loading, token refresh, discovery,
//! the WebSocket, SQLite, and REST chat requests run on Tokio; results are
//! applied back to the shell through a weak entity.

use std::{sync::Arc, time::Instant};

use gpui::{App, Entity, Timer};
use huginn_api::{NegotiatedVersions, NestClient, Timestamp};
use huginn_audio::AudioDeviceKind;
use huginn_gateway::{GatewayConfig, GatewayEvent, GatewayStatus};
use huginn_gif::{GifClient, GifProvider, GifRequest};
use huginn_identity::StoredSession;
use huginn_ui::{
    AboutInfo, ChatStatus, ConnectionState, DeviceChoice, FlockHealth, GifTab, SessionProfile,
    ShellIntent, ShellStatus, ShellView, VoiceSessionView,
};
use time::{Duration, OffsetDateTime};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use crate::{
    chat::{self, ChatBootstrap, ChatCommand, ChatUpdate},
    notifications::NotificationMessage,
    onboarding,
    services::AppServices,
    settings,
    voice::{self, VoiceBootstrap, VoiceCommand, VoiceUpdate},
};

struct GatewayBootstrap {
    config: GatewayConfig,
    chat: ChatBootstrap,
    voice_enabled: bool,
    video_enabled: bool,
}

/// Starts the gateway and chat worker after the shell opens.
pub fn start(services: Arc<AppServices>, shell: Entity<ShellView>, cx: &mut App) {
    let generation = services.begin_gateway_start();
    let gif_config = services.gif_config();
    let gif_provider = GifProvider::parse(&gif_config.provider);
    let known_nests = services.known_nests();
    let active_nest = services.active_nest_url();
    let flocks = services.discovery_flocks();
    shell.update(cx, |view, cx| {
        view.set_connection(ConnectionState::Connecting, cx);
        view.set_known_nests(known_nests, active_nest, cx);
        view.set_discovery_flocks(flocks, cx);
        view.set_gif_autoplay(gif_config.autoplay);
        if let Some(provider) = gif_provider {
            view.set_gif_search_placeholder(provider.search_placeholder(), cx);
        }
    });

    let (chat_tx, chat_rx) = mpsc::unbounded_channel();
    let (updates_tx, mut updates_rx) = mpsc::unbounded_channel();
    let (voice_tx, voice_rx) = mpsc::unbounded_channel();
    let (voice_updates_tx, mut voice_updates_rx) = mpsc::unbounded_channel();

    let weak = shell.downgrade();
    let gif_weak = weak.clone();
    let nest_weak = weak.clone();
    let gif_services = services.clone();
    let settings_services = services.clone();
    let intent_tx = chat_tx.clone();
    let intent_voice = voice_tx.clone();
    let settings_voice = intent_voice.clone();
    shell.update(cx, |view, _| {
        view.set_intent_handler(move |intent, window, cx| match intent {
            ShellIntent::GifSearch { tab, query, cursor } => {
                start_gif_search(
                    gif_services.clone(),
                    gif_weak.clone(),
                    tab,
                    query,
                    cursor,
                    cx,
                );
            }
            ShellIntent::JoinVoice { channel_id } => {
                let _ = intent_voice.send(VoiceCommand::Join { channel_id });
            }
            ShellIntent::LeaveVoice { channel_id } => {
                let _ = intent_voice.send(VoiceCommand::Leave { channel_id });
            }
            ShellIntent::UpdateVoice {
                channel_id,
                self_mute,
                self_deaf,
            } => {
                let _ = intent_voice.send(VoiceCommand::UpdateSelf {
                    channel_id,
                    self_mute,
                    self_deaf,
                });
            }
            ShellIntent::SetVoiceVolume {
                user_id,
                volume_percent,
            } => {
                let _ = intent_voice.send(VoiceCommand::SetVolume {
                    user_id,
                    volume_percent,
                });
            }
            ShellIntent::UpdateVideo {
                self_video,
                self_stream,
                camera_device,
                screen_source,
            } => {
                let _ = intent_voice.send(VoiceCommand::UpdateVideo {
                    self_video,
                    self_stream,
                    camera_device,
                    screen_source,
                });
            }
            ShellIntent::SearchFlocks { query, sort } => {
                let services = settings_services.clone();
                let weak = nest_weak.clone();
                cx.spawn(async move |_this, cx| {
                    let worker = services.clone();
                    let result = services
                        .runtime()
                        .spawn(async move {
                            onboarding::search_flocks(worker, query, Vec::new(), Vec::new(), sort)
                                .await
                        })
                        .await;
                    match flatten(result) {
                        Ok(outcome) => {
                            let all_failed = !outcome.flocks.is_empty()
                                && outcome.flocks.iter().all(|flock| flock.health.is_failed());
                            let _ = weak.update(cx, |view, cx| {
                                for flock in outcome.flocks {
                                    view.set_discovery_flock(
                                        &flock.url,
                                        flock.name.as_deref(),
                                        flock.health,
                                        cx,
                                    );
                                }
                                if all_failed {
                                    view.fail_nest_discovery(
                                        "Every configured flock failed. Check the URLs, \
                                         or connect directly to a nest.",
                                        cx,
                                    );
                                } else {
                                    view.set_discovery_results(outcome.results, cx);
                                }
                            });
                        }
                        Err(message) => {
                            let _ =
                                weak.update(cx, |view, cx| view.fail_nest_discovery(message, cx));
                        }
                    }
                })
                .detach();
            }
            ShellIntent::AddFlock { url } => {
                let services = settings_services.clone();
                let weak = nest_weak.clone();
                cx.spawn(async move |_this, cx| {
                    let worker = services.clone();
                    let result = services
                        .runtime()
                        .spawn(async move { onboarding::add_flock(worker, url).await })
                        .await;
                    match flatten(result) {
                        Ok((url, name)) => {
                            let flocks = services.discovery_flocks();
                            let _ = weak.update(cx, |view, cx| {
                                view.set_discovery_flocks(flocks, cx);
                                view.set_discovery_flock(&url, Some(&name), FlockHealth::Ready, cx);
                            });
                        }
                        Err(message) => {
                            let _ =
                                weak.update(cx, |view, cx| view.fail_nest_discovery(message, cx));
                        }
                    }
                })
                .detach();
            }
            ShellIntent::RemoveFlock { url } => {
                let services = settings_services.clone();
                let weak = nest_weak.clone();
                cx.spawn(async move |_this, cx| {
                    let worker = services.clone();
                    let result = services
                        .runtime()
                        .spawn_blocking(move || worker.remove_discovery_flock(&url))
                        .await;
                    match flatten(result) {
                        Ok(_) => {
                            let flocks = services.discovery_flocks();
                            let _ = weak.update(cx, |view, cx| {
                                view.set_discovery_flocks(flocks, cx);
                            });
                        }
                        Err(message) => {
                            let flocks = services.discovery_flocks();
                            let _ = weak.update(cx, |view, cx| {
                                view.set_discovery_flocks(flocks, cx);
                                view.fail_nest_discovery(message, cx);
                            });
                        }
                    }
                })
                .detach();
            }
            ShellIntent::JoinNest { url, invite_code } => {
                let services = settings_services.clone();
                let weak = nest_weak.clone();
                let handle = window.window_handle();
                cx.spawn(async move |_this, cx| {
                    let worker = services.clone();
                    let result = services
                        .runtime()
                        .spawn(
                            async move { onboarding::connect_nest(worker, url, invite_code).await },
                        )
                        .await;
                    apply_nest_auth(cx, handle, weak, services, result);
                })
                .detach();
            }
            ShellIntent::SwitchNest { url, .. } => {
                let services = settings_services.clone();
                let weak = nest_weak.clone();
                let handle = window.window_handle();
                cx.spawn(async move |_this, cx| {
                    let worker = services.clone();
                    let result =
                        services
                            .runtime()
                            .spawn(async move {
                                onboarding::connect_nest(worker, url, String::new()).await
                            })
                            .await;
                    apply_nest_auth(cx, handle, weak, services, result);
                })
                .detach();
            }
            ShellIntent::RegisterNest {
                username,
                display_name,
                invite_code,
            } => {
                let services = settings_services.clone();
                let weak = nest_weak.clone();
                let handle = window.window_handle();
                cx.spawn(async move |_this, cx| {
                    let worker = services.clone();
                    let result = services
                        .runtime()
                        .spawn(async move {
                            onboarding::register(worker, username, display_name, invite_code).await
                        })
                        .await;
                    apply_nest_auth(cx, handle, weak, services, result);
                })
                .detach();
            }
            ShellIntent::SaveSettings(values) => {
                let services = settings_services.clone();
                let voice = settings_voice.clone();
                cx.spawn(async move |weak, cx| {
                    let values = *values;
                    let task_services = services.clone();
                    let task_values = values.clone();
                    let task_voice = voice.clone();
                    let result = services
                        .runtime()
                        .spawn(async move {
                            let store = task_services.cache().clone();
                            let saved = tokio::task::spawn_blocking(move || {
                                settings::save(&store, &task_values)
                            })
                            .await
                            .map_err(|error| format!("Settings task failed: {error}"))?
                            .map_err(|error| error.to_string())?;
                            task_services.configure_settings(saved.clone());
                            task_services.configure_gif(settings::gif_config(&saved));
                            task_services.configure_voice(settings::voice_config(&saved));
                            task_services.configure_video(settings::video_config(&saved));
                            task_services.configure_notifications(
                                crate::config::NotificationsConfig {
                                    desktop: saved.desktop_notifications,
                                },
                            );
                            let _ = task_voice.send(VoiceCommand::Configure {
                                voice: settings::voice_config(&saved),
                                video: settings::video_config(&saved),
                            });
                            Ok::<_, String>(saved)
                        })
                        .await;
                    let result = match result {
                        Ok(result) => result,
                        Err(error) => Err(format!("Settings task failed: {error}")),
                    };
                    let _ = weak.update(cx, |view, cx| match result {
                        Ok(values) => {
                            cx.set_global(huginn_ui::Theme::for_mode(values.theme));
                            let placeholder = GifProvider::parse(&values.gif_provider)
                                .map(|provider| provider.search_placeholder().to_owned());
                            view.apply_settings_saved(values, placeholder, cx);
                        }
                        Err(message) => view.apply_settings_failed(message, cx),
                    });
                })
                .detach();
            }
            ShellIntent::LoadSettingsDevices => {
                let services = settings_services.clone();
                cx.spawn(async move |weak, cx| {
                    let audio = services
                        .runtime()
                        .spawn_blocking(huginn_audio::list_devices)
                        .await;
                    let video = services
                        .runtime()
                        .spawn_blocking(|| {
                            (
                                huginn_media::enumerate_cameras(),
                                huginn_media::enumerate_screens(),
                            )
                        })
                        .await;
                    let _ = weak.update(cx, |view, cx| {
                        if let Ok(Ok(devices)) = audio {
                            let mut inputs = Vec::new();
                            let mut outputs = Vec::new();
                            for device in devices {
                                let choice = DeviceChoice {
                                    id: device.id,
                                    name: device.name,
                                };
                                match device.kind {
                                    AudioDeviceKind::Input => inputs.push(choice),
                                    AudioDeviceKind::Output => outputs.push(choice),
                                }
                            }
                            view.set_settings_audio_devices(inputs, outputs, cx);
                        }
                        if let Ok((Ok(cameras), Ok(screens))) = video {
                            let cameras = cameras
                                .into_iter()
                                .map(|camera| huginn_ui::CameraChoice {
                                    id: camera.id,
                                    name: camera.name,
                                })
                                .collect();
                            let screens = screens
                                .into_iter()
                                .map(|screen| huginn_ui::ScreenChoice {
                                    id: screen.id,
                                    name: screen.name,
                                    width: screen.width,
                                    height: screen.height,
                                    primary: screen.primary,
                                })
                                .collect();
                            view.set_settings_video_devices(cameras, screens, cx);
                        }
                    });
                })
                .detach();
            }
            other => {
                if let Some(command) = chat_command(other) {
                    let _ = intent_tx.send(command);
                }
            }
        });
    });

    let update_weak = weak.clone();
    let notifier = services.notifier().clone();
    cx.spawn(async move |cx| {
        while let Some(update) = updates_rx.recv().await {
            if let ChatUpdate::Incoming { message } = &update {
                let _ = notifier.notify(NotificationMessage {
                    channel_id: message.channel_id.clone(),
                    author_id: message.author_id.clone(),
                    author_name: message.author_name.clone(),
                    content: message.content.clone(),
                });
            }
            let alive = update_weak
                .update(cx, |view, cx| apply_chat_update(view, update, cx))
                .is_ok();
            if !alive {
                break;
            }
        }
    })
    .detach();

    let voice_update_weak = weak.clone();
    cx.spawn(async move |cx| {
        while let Some(update) = voice_updates_rx.recv().await {
            let alive = voice_update_weak
                .update(cx, |view, cx| apply_voice_update(view, update, cx))
                .is_ok();
            if !alive {
                break;
            }
        }
    })
    .detach();

    let speaking_weak = weak.clone();
    cx.spawn(async move |cx| loop {
        Timer::after(std::time::Duration::from_millis(500)).await;
        if speaking_weak
            .update(cx, |view, cx| {
                view.expire_voice_speaking(Instant::now(), cx)
            })
            .is_err()
        {
            break;
        }
    })
    .detach();

    cx.spawn(async move |cx| {
        let worker = services.clone();
        let bootstrap = services
            .runtime()
            .spawn(async move { bootstrap_gateway(worker).await })
            .await;

        let bootstrap = match flatten(bootstrap) {
            Ok(bootstrap) => bootstrap,
            Err(message) => {
                if services.is_gateway_current(generation) {
                    let _ = weak.update(cx, |view, cx| {
                        view.set_connection(ConnectionState::Offline, cx);
                        view.set_status(ShellStatus::error(message), cx);
                    });
                }
                return;
            }
        };
        if !services.is_gateway_current(generation) {
            return;
        }

        let voice_enabled = bootstrap.voice_enabled;
        let video_enabled = bootstrap.video_enabled;
        let voice_bootstrap = VoiceBootstrap {
            client: bootstrap.chat.client.clone(),
            access_token: bootstrap.chat.access_token.clone(),
            own_user_id: bootstrap.chat.user_id.clone(),
            enabled: voice_enabled,
            video_enabled,
            config: services.voice_config(),
            video_config: services.video_config(),
        };
        let _ = weak.update(cx, |view, cx| {
            view.set_voice_supported(voice_enabled, cx);
        });
        let about = AboutInfo {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            spec_version: huginn_api::spec_version().to_owned(),
            data_dir: services.data_dir().display().to_string(),
            crash_log: services.data_dir().join("crash.log").display().to_string(),
        };
        let settings_values = services.settings_values();
        let user_id = bootstrap.chat.user_id.clone();
        let _ = weak.update(cx, |view, cx| {
            view.configure_settings(settings_values, user_id, about, cx);
        });

        let (handle, mut events) =
            match huginn_gateway::start(bootstrap.config, services.runtime().handle()) {
                Ok(pair) => pair,
                Err(error) => {
                    if services.is_gateway_current(generation) {
                        let _ = weak.update(cx, |view, cx| {
                            view.set_connection(ConnectionState::Offline, cx);
                            view.set_status(ShellStatus::error(error.user_message()), cx);
                        });
                    }
                    return;
                }
            };
        if !services.is_gateway_current(generation) {
            handle.stop();
            return;
        }
        services.set_gateway_handle(generation, handle.clone());

        voice::spawn(
            services.runtime().handle(),
            voice_bootstrap,
            handle.clone(),
            voice_rx,
            voice_updates_tx,
        );
        chat::spawn(
            services.runtime().handle(),
            services.cache().clone(),
            bootstrap.chat,
            handle.clone(),
            chat_rx,
            updates_tx,
        );

        while let Some(event) = events.recv().await {
            if !services.is_gateway_current(generation) {
                handle.stop();
                break;
            }
            let alive = weak
                .update(cx, |view, cx| {
                    apply_event(view, &event, &chat_tx, &voice_tx, cx)
                })
                .is_ok();
            if !alive {
                handle.stop();
                break;
            }
        }
    })
    .detach();
}

fn apply_nest_auth(
    cx: &mut gpui::AsyncApp,
    window: gpui::AnyWindowHandle,
    weak: gpui::WeakEntity<ShellView>,
    services: Arc<AppServices>,
    result: Result<Result<onboarding::ConnectOutcome, String>, tokio::task::JoinError>,
) {
    match flatten(result) {
        Ok(onboarding::ConnectOutcome::Authenticated {
            display,
            nest,
            versions,
        }) => open_shell_for_nest(cx, window, services, display, nest, versions),
        Ok(onboarding::ConnectOutcome::RegistrationRequired { nest, versions }) => {
            let versions = onboarding::versions_text(versions);
            let _ = weak.update(cx, |view, cx| {
                view.show_nest_registration(nest, versions, cx);
            });
        }
        Err(message) => {
            let _ = weak.update(cx, |view, cx| view.fail_nest_join(message, cx));
        }
    }
}

fn open_shell_for_nest(
    cx: &mut gpui::AsyncApp,
    window: gpui::AnyWindowHandle,
    services: Arc<AppServices>,
    display: String,
    nest: String,
    versions: NegotiatedVersions,
) {
    let profile = SessionProfile::new(display, nest, onboarding::versions_text(versions));
    let known_nests = services.known_nests();
    let active_nest = services.active_nest_url();
    let gateway_services = services.clone();
    let result = window.update(cx, move |_, window, cx| {
        let shell = window.replace_root(cx, move |_, cx| {
            let mut view = ShellView::from_profile(profile, ConnectionState::Offline, cx);
            view.set_known_nests(known_nests, active_nest, cx);
            view
        });
        let focus = shell.read(cx).focus_handle().clone();
        window.focus(&focus);
        start(gateway_services, shell, cx);
    });
    if let Err(error) = result {
        warn!(%error, "could not open the switched nest");
    }
}

fn apply_event(
    view: &mut ShellView,
    event: &GatewayEvent,
    chat: &mpsc::UnboundedSender<ChatCommand>,
    voice: &mpsc::UnboundedSender<VoiceCommand>,
    cx: &mut gpui::Context<ShellView>,
) {
    match event {
        GatewayEvent::Status(status) => {
            view.set_connection(connection_state(*status), cx);
            if matches!(
                status,
                GatewayStatus::Reconnecting | GatewayStatus::Offline | GatewayStatus::Incompatible
            ) {
                let _ = chat.send(ChatCommand::GatewayOffline);
                let _ = voice.send(VoiceCommand::GatewayOffline);
            }
        }
        GatewayEvent::Ready(snapshot) => {
            info!(
                session_id = %snapshot.session_id,
                resumed = snapshot.resumed,
                gateway_version = %snapshot.gateway_version,
                "gateway ready"
            );
            view.set_chat_identity(snapshot.user.id.clone(), cx);
            view.set_connection(ConnectionState::Online, cx);
            view.set_status(ShellStatus::Ready, cx);
            let _ = chat.send(ChatCommand::GatewayReady {
                resumed: snapshot.resumed,
            });
            let _ = voice.send(VoiceCommand::GatewayReady);
        }
        GatewayEvent::Heartbeat { .. } => {}
        GatewayEvent::Dispatch(dispatch) => {
            debug!(
                seq = dispatch.seq,
                event = %dispatch.event,
                "gateway dispatch handed to the cache worker"
            );
            let _ = chat.send(ChatCommand::Dispatch {
                seq: dispatch.seq,
                event: dispatch.event.clone(),
                data: dispatch.data.clone(),
            });
        }
        GatewayEvent::VoiceSignal(signal) => {
            let _ = voice.send(VoiceCommand::Signal(Box::new(signal.clone())));
        }
        GatewayEvent::SequenceGap { expected, received } => {
            warn!(expected, received, "gateway dispatch sequence gap");
        }
        GatewayEvent::ReconnectScheduled { attempt, delay } => {
            debug!(attempt, ?delay, "gateway reconnect scheduled");
            view.set_connection(ConnectionState::Reconnecting, cx);
            let _ = chat.send(ChatCommand::GatewayOffline);
            let _ = voice.send(VoiceCommand::GatewayOffline);
        }
        GatewayEvent::Closed { retryable, .. } => {
            if *retryable {
                view.set_connection(ConnectionState::Reconnecting, cx);
            } else {
                view.set_connection(ConnectionState::Offline, cx);
            }
            let _ = chat.send(ChatCommand::GatewayOffline);
            let _ = voice.send(VoiceCommand::GatewayOffline);
        }
        GatewayEvent::Fatal(error) => {
            if view.state().connection() != ConnectionState::Incompatible {
                view.set_connection(ConnectionState::Offline, cx);
            }
            view.set_status(ShellStatus::error(fatal_message(error)), cx);
            let _ = chat.send(ChatCommand::GatewayOffline);
            let _ = voice.send(VoiceCommand::GatewayOffline);
        }
    }
}

fn apply_voice_update(
    view: &mut ShellView,
    update: VoiceUpdate,
    cx: &mut gpui::Context<ShellView>,
) {
    match update {
        VoiceUpdate::Supported(supported) => view.set_voice_supported(supported, cx),
        VoiceUpdate::Session(session) => view.apply_voice_session(
            VoiceSessionView {
                channel_id: session.channel_id,
                session_id: session.session_id,
                own_user_id: session.own_user_id,
                self_mute: session.self_mute,
                self_deaf: session.self_deaf,
                self_video: session.self_video,
                self_stream: session.self_stream,
                participants: session.participants,
            },
            cx,
        ),
        VoiceUpdate::State {
            channel_id,
            participant,
        } => view.apply_voice_state(channel_id, participant, cx),
        VoiceUpdate::Speaking { user_id, speaking } => {
            view.apply_voice_speaking(&user_id, speaking, Instant::now(), cx)
        }
        VoiceUpdate::Ended => view.end_voice_session(cx),
        VoiceUpdate::Failed(message) => view.fail_voice(message, cx),
        VoiceUpdate::VideoSupported(supported) => view.set_video_supported(supported, cx),
        VoiceUpdate::VideoDevices { cameras, screens } => {
            view.set_video_devices(cameras, screens, cx)
        }
        VoiceUpdate::VideoSelfFlags { camera, screen } => {
            view.set_video_self_flags(camera, screen, cx)
        }
        VoiceUpdate::VideoPreview(frame) => view.apply_video_preview(frame, cx),
        VoiceUpdate::VideoFrame {
            user_id,
            track_id,
            width,
            height,
            frame,
        } => view.apply_video_frame(&user_id, &track_id, width, height, frame, cx),
        VoiceUpdate::VideoTrackEnded { track_id } => view.apply_video_track_ended(&track_id, cx),
        VoiceUpdate::VideoFailed {
            message,
            camera,
            screen,
        } => view.fail_video_source(message, camera, screen, cx),
    }
}

fn apply_chat_update(view: &mut ShellView, update: ChatUpdate, cx: &mut gpui::Context<ShellView>) {
    match update {
        ChatUpdate::Channels { nest, open } => {
            view.set_nests(vec![nest], cx);
            if let Some(channel_id) = open {
                view.select_channel_by_id(&channel_id, cx);
                view.begin_chat_channel(channel_id, cx);
            }
        }
        ChatUpdate::Structure { nest, first_text } => {
            let current = view.chat().channel_id().map(str::to_owned);
            let still_exists = current
                .as_deref()
                .is_some_and(|channel_id| nest.channels().any(|channel| channel.id == channel_id));
            view.set_nests(vec![nest], cx);
            if !still_exists {
                if let Some(channel_id) = first_text {
                    view.select_channel_by_id(&channel_id, cx);
                    view.begin_chat_channel(channel_id, cx);
                }
            }
        }
        ChatUpdate::Opened {
            channel_id,
            messages,
            has_more,
            older_cursor,
            unread,
        } => {
            if view.chat().channel_id() != Some(channel_id.as_str()) {
                view.begin_chat_channel(channel_id, cx);
            }
            view.set_chat_history(messages, has_more, older_cursor, cx);
            view.set_unread_boundary(unread, cx);
        }
        ChatUpdate::Older {
            channel_id,
            messages,
            has_more,
            older_cursor,
        } => {
            if view.chat().channel_id() == Some(channel_id.as_str()) {
                view.prepend_chat_history(messages, has_more, older_cursor, cx);
            }
        }
        ChatUpdate::Confirmed { nonce, message } => {
            if view.chat().channel_id() == Some(message.channel_id.as_str()) {
                view.confirm_chat_message(&nonce, message, cx);
            }
        }
        ChatUpdate::Failed { nonce, message } => {
            debug!(%message, "chat send failed and is queued for retry");
            view.fail_chat_message(&nonce, cx);
        }
        ChatUpdate::Rejected { nonce, message } => {
            debug!(%message, "chat send was permanently rejected");
            view.reject_chat_message(&nonce, message, cx);
        }
        ChatUpdate::Upserted { message } => {
            if view.chat().channel_id() == Some(message.channel_id.as_str()) {
                view.upsert_chat_message(message, cx);
            }
        }
        ChatUpdate::Incoming { .. } => {}
        ChatUpdate::Removed {
            channel_id,
            message_id,
        } => {
            if view.chat().channel_id() == Some(channel_id.as_str()) {
                view.remove_chat_message(&message_id, cx);
            }
        }
        ChatUpdate::Pruned {
            channel_id,
            boundary,
            cleared,
        } => {
            if view.chat().channel_id() == Some(channel_id.as_str()) {
                if cleared {
                    view.prune_chat(None, cx);
                } else if !view.prune_chat(boundary.as_deref(), cx) {
                    view.set_chat_history(Vec::new(), false, None, cx);
                }
            }
        }
        ChatUpdate::Reloaded {
            channel_id,
            messages,
        } => {
            if view.chat().channel_id() == Some(channel_id.as_str()) {
                view.set_chat_history(messages, false, None, cx);
            }
        }
        ChatUpdate::Error {
            channel_id,
            message,
        } => {
            if channel_id.as_deref() == view.chat().channel_id() {
                view.set_chat_status(ChatStatus::error(message), cx);
            } else if channel_id.is_none() {
                view.set_status(ShellStatus::error(message), cx);
            }
        }
        ChatUpdate::MembersLoaded { members, roles } => {
            view.set_roles(roles, cx);
            view.set_members(members, cx);
        }
        ChatUpdate::MemberUpserted { member } => view.upsert_member(member, cx),
        ChatUpdate::MemberRemoved { user_id } => view.remove_member(&user_id, cx),
        ChatUpdate::RoleUpserted { role } => view.upsert_role(role, cx),
        ChatUpdate::RoleRemoved { role_id } => view.remove_role(&role_id, cx),
        ChatUpdate::PresenceChanged { user_id, status } => view.set_presence(user_id, status, cx),
        ChatUpdate::PresenceReset => view.clear_presence(cx),
        ChatUpdate::Typing {
            channel_id,
            user_ids,
        } => view.set_typing(channel_id, user_ids, cx),
        ChatUpdate::Unread { channel_id, count } => view.set_channel_unread(&channel_id, count, cx),
        ChatUpdate::UploadStarted {
            upload_id,
            filename,
            content_type,
            size_bytes,
        } => view.set_upload_metadata(&upload_id, filename, content_type, size_bytes, cx),
        ChatUpdate::UploadProgress {
            upload_id,
            progress,
        } => view.set_upload_progress(&upload_id, progress, cx),
        ChatUpdate::UploadComplete {
            upload_id,
            attachment_id,
        } => view.complete_upload(&upload_id, attachment_id, cx),
        ChatUpdate::UploadFailed { upload_id, message } => {
            view.fail_upload(&upload_id, message, cx)
        }
        ChatUpdate::AttachmentPreview {
            attachment_id,
            path,
        } => view.set_attachment_preview(&attachment_id, path, cx),
        ChatUpdate::DownloadReady { path, .. } => {
            view.set_attachment_note(Some(format!("Saved to {path}")), cx)
        }
        ChatUpdate::VoiceState {
            channel_id,
            participant,
        } => view.apply_voice_state(channel_id, participant, cx),
        ChatUpdate::VoiceSpeaking { user_id, speaking } => {
            view.apply_voice_speaking(&user_id, speaking, Instant::now(), cx)
        }
    }
}

fn start_gif_search(
    services: Arc<AppServices>,
    weak: gpui::WeakEntity<ShellView>,
    tab: GifTab,
    query: String,
    cursor: Option<String>,
    cx: &mut gpui::Context<ShellView>,
) {
    let config = services.gif_config();
    let Some(provider) = GifProvider::parse(&config.provider) else {
        let _ = weak.update(cx, |view, cx| {
            view.fail_gif_results("GIFs are not configured.".to_owned(), cx)
        });
        return;
    };
    let request = match tab {
        GifTab::Search => GifRequest::search(query),
        GifTab::Trending => GifRequest::trending(),
    };
    let request = match cursor {
        Some(cursor) => request.with_cursor(cursor),
        None => request,
    };
    let append = request.cursor().is_some();
    let runtime = services.runtime().handle().clone();

    cx.spawn(async move |_this, cx| {
        let result = runtime
            .spawn(async move {
                let client = GifClient::new(provider, config.api_key)
                    .with_filters(Some(config.content_filter), Some(config.rating));
                client.fetch(&request).await
            })
            .await;
        let _ = weak.update(cx, |view, cx| match result {
            Ok(Ok(page)) => {
                let items = page.items.iter().map(gif_view_item).collect();
                view.apply_gif_results(
                    items,
                    page.next,
                    provider.attribution().to_owned(),
                    append,
                    cx,
                );
            }
            Ok(Err(error)) => view.fail_gif_results(error.user_message(), cx),
            Err(_) => view.fail_gif_results("The GIF request was cancelled.".to_owned(), cx),
        });
    })
    .detach();
}

fn gif_view_item(item: &huginn_gif::GifItem) -> huginn_ui::GifItem {
    huginn_ui::GifItem {
        provider: item.provider.clone(),
        provider_id: item.provider_id.clone(),
        title: item.title.clone(),
        url: item.url.clone(),
        preview_url: item.preview_url.clone(),
        width: item.width,
        height: item.height,
        rating: item.rating.clone(),
    }
}

fn chat_command(intent: ShellIntent) -> Option<ChatCommand> {
    match intent {
        ShellIntent::ChannelSelected { channel_id } => {
            Some(ChatCommand::SelectChannel { channel_id })
        }
        ShellIntent::SendMessage {
            channel_id,
            content,
            nonce,
            attachment_ids,
            embeds,
        } => Some(ChatCommand::Send {
            channel_id,
            content,
            nonce,
            attachment_ids,
            embeds: embeds.iter().map(chat::protocol_embed).collect(),
        }),
        ShellIntent::SendTyping { channel_id } => Some(ChatCommand::SendTyping { channel_id }),
        ShellIntent::CreateRoom { name } => Some(ChatCommand::CreateRoom { name }),
        ShellIntent::UpdateRoom { room_id, name } => {
            Some(ChatCommand::UpdateRoom { room_id, name })
        }
        ShellIntent::DeleteRoom { room_id } => Some(ChatCommand::DeleteRoom { room_id }),
        ShellIntent::CreateChannel {
            room_id,
            kind,
            name,
        } => Some(ChatCommand::CreateChannel {
            room_id,
            kind,
            name,
        }),
        ShellIntent::UpdateChannel { channel_id, name } => {
            Some(ChatCommand::UpdateChannel { channel_id, name })
        }
        ShellIntent::DeleteChannel { channel_id } => {
            Some(ChatCommand::DeleteChannel { channel_id })
        }
        ShellIntent::GifSearch { .. }
        | ShellIntent::JoinVoice { .. }
        | ShellIntent::LeaveVoice { .. }
        | ShellIntent::UpdateVoice { .. }
        | ShellIntent::SetVoiceVolume { .. }
        | ShellIntent::UpdateVideo { .. }
        | ShellIntent::SwitchNest { .. }
        | ShellIntent::JoinNest { .. }
        | ShellIntent::RegisterNest { .. }
        | ShellIntent::SearchFlocks { .. }
        | ShellIntent::AddFlock { .. }
        | ShellIntent::RemoveFlock { .. }
        | ShellIntent::SaveSettings(_)
        | ShellIntent::LoadSettingsDevices => None,
        ShellIntent::EditMessage {
            channel_id,
            message_id,
            content,
        } => Some(ChatCommand::Edit {
            channel_id,
            message_id,
            content,
        }),
        ShellIntent::DeleteMessage {
            channel_id,
            message_id,
        } => Some(ChatCommand::Delete {
            channel_id,
            message_id,
        }),
        ShellIntent::LoadOlder { channel_id, before } => {
            Some(ChatCommand::LoadOlder { channel_id, before })
        }
        ShellIntent::MarkRead {
            channel_id,
            message_id,
        } => Some(ChatCommand::MarkRead {
            channel_id,
            message_id,
        }),
        ShellIntent::UploadAttachment {
            upload_id,
            channel_id,
            path,
        } => Some(ChatCommand::UploadAttachment {
            upload_id,
            channel_id,
            path,
        }),
        ShellIntent::UploadPastedImage {
            upload_id,
            channel_id,
            bytes,
            extension,
        } => Some(ChatCommand::UploadPastedImage {
            upload_id,
            channel_id,
            bytes,
            extension,
        }),
        ShellIntent::CancelUpload { upload_id } => Some(ChatCommand::CancelUpload { upload_id }),
        ShellIntent::DownloadAttachment {
            attachment_id,
            url,
            filename,
        } => Some(ChatCommand::DownloadAttachment {
            attachment_id,
            url,
            filename,
        }),
        ShellIntent::AddReaction {
            channel_id,
            message_id,
            emoji,
        } => Some(ChatCommand::AddReaction {
            channel_id,
            message_id,
            emoji,
        }),
        ShellIntent::RemoveReaction {
            channel_id,
            message_id,
            emoji,
        } => Some(ChatCommand::RemoveReaction {
            channel_id,
            message_id,
            emoji,
        }),
        ShellIntent::OpenLink { url } => Some(ChatCommand::OpenLink { url }),
    }
}

async fn bootstrap_gateway(services: Arc<AppServices>) -> Result<GatewayBootstrap, String> {
    let worker = services.clone();
    let session = tokio::task::spawn_blocking(move || worker.load_session())
        .await
        .map_err(|error| format!("Session load failed: {error}"))?
        .map_err(|error| format!("Could not read the saved session: {error}"))?
        .ok_or_else(|| "No saved session. Sign in again.".to_owned())?;

    let client = NestClient::new(&session.nest_url).map_err(|error| error.user_message())?;
    let discovery = client
        .discover()
        .await
        .map_err(|error| error.user_message())?;

    let session = if access_needs_refresh(&session.access_expires_at, OffsetDateTime::now_utc()) {
        let tokens = client
            .refresh(&session.refresh_token)
            .await
            .map_err(|error| error.user_message())?;
        let refreshed = StoredSession::new(
            session.nest_url.as_str(),
            session.nest_name.as_str(),
            session.nest_id.as_str(),
            session.user_id.as_str(),
            session.public_key.as_str(),
            tokens.user.display_name.clone(),
            tokens.access_token.clone(),
            tokens.refresh_token.clone(),
            tokens.access_expires_at.as_str(),
            tokens.refresh_expires_at.as_str(),
        );
        let worker = services.clone();
        let to_save = refreshed.clone();
        tokio::task::spawn_blocking(move || worker.save_session(&to_save))
            .await
            .map_err(|error| format!("Session save failed: {error}"))?
            .map_err(|error| format!("Could not save the refreshed session: {error}"))?;
        refreshed
    } else {
        session
    };

    let config = GatewayConfig::new(
        discovery.gateway_url,
        session.access_token.as_str(),
        discovery.versions.gateway.to_string(),
    )
    .map_err(|error| error.user_message().to_owned())?;
    let nest_name = if session.nest_name.is_empty() {
        discovery.well_known.nest.name.clone()
    } else {
        session.nest_name.clone()
    };
    let attachment_limit_bytes = discovery
        .well_known
        .limits
        .as_ref()
        .map(|limits| u64::from(limits.attachment_mb) * 1024 * 1024)
        .unwrap_or(25 * 1024 * 1024);
    let voice_enabled = discovery.well_known.voice_enabled();
    let video_enabled = discovery.well_known.video_enabled();
    let chat = ChatBootstrap {
        client: Arc::new(client),
        access_token: config.access_token.clone(),
        nest_id: session.nest_id.clone(),
        user_id: session.user_id.clone(),
        nest_name,
        data_dir: services.data_dir().to_path_buf(),
        attachment_limit_bytes,
    };

    Ok(GatewayBootstrap {
        config,
        chat,
        voice_enabled,
        video_enabled,
    })
}

fn access_needs_refresh(expires_at: &str, now: OffsetDateTime) -> bool {
    Timestamp::new(expires_at)
        .parse()
        .map_or(true, |expiry| expiry <= now + Duration::seconds(60))
}

fn connection_state(status: GatewayStatus) -> ConnectionState {
    match status {
        GatewayStatus::Connecting => ConnectionState::Connecting,
        GatewayStatus::Online => ConnectionState::Online,
        GatewayStatus::Reconnecting => ConnectionState::Reconnecting,
        GatewayStatus::Offline => ConnectionState::Offline,
        GatewayStatus::Incompatible => ConnectionState::Incompatible,
    }
}

fn fatal_message(error: &huginn_gateway::GatewayError) -> String {
    match error.close_code() {
        Some(4002 | 4010) => "Your session expired. Sign in again.".to_owned(),
        _ => error.user_message().to_owned(),
    }
}

fn flatten<T>(result: Result<Result<T, String>, tokio::task::JoinError>) -> Result<T, String> {
    match result {
        Ok(inner) => inner,
        Err(error) => Err(format!("Background task failed: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::VisualContext as _;
    use huginn_api::VoiceSignal;
    use huginn_gateway::GatewayError;
    use huginn_ui::{
        ChannelEntry, ChannelKind, ChatMessage, ChatMessageState, NestEntry, RoomEntry, ShellState,
        VoiceParticipant,
    };
    use time::format_description::well_known::Rfc3339;

    fn now() -> OffsetDateTime {
        OffsetDateTime::parse("2026-12-09T12:00:00.000Z", &Rfc3339).expect("time")
    }

    fn message(id: &str, channel: &str, content: &str) -> ChatMessage {
        ChatMessage {
            id: id.to_owned(),
            nonce: None,
            channel_id: channel.to_owned(),
            author_id: "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            author_name: "Ada".to_owned(),
            content: content.to_owned(),
            created_at: "2026-12-09T12:00:00.000Z".to_owned(),
            edited_at: None,
            state: ChatMessageState::Sent,
            embeds: Vec::new(),
            attachments: Vec::new(),
            reactions: Vec::new(),
        }
    }

    #[test]
    fn access_token_refresh_window_is_one_minute() {
        assert!(access_needs_refresh("2026-12-09T11:59:00.000Z", now()));
        assert!(access_needs_refresh("2026-12-09T12:00:30.000Z", now()));
        assert!(access_needs_refresh("not-a-time", now()));
        assert!(!access_needs_refresh("2026-12-09T12:02:00.000Z", now()));
    }

    #[test]
    fn gateway_statuses_map_to_shell_connection_states() {
        assert_eq!(
            connection_state(GatewayStatus::Connecting),
            ConnectionState::Connecting
        );
        assert_eq!(
            connection_state(GatewayStatus::Online),
            ConnectionState::Online
        );
        assert_eq!(
            connection_state(GatewayStatus::Reconnecting),
            ConnectionState::Reconnecting
        );
        assert_eq!(
            connection_state(GatewayStatus::Offline),
            ConnectionState::Offline
        );
        assert_eq!(
            connection_state(GatewayStatus::Incompatible),
            ConnectionState::Incompatible
        );
    }

    #[test]
    fn expired_sessions_have_a_specific_message() {
        let expired = GatewayError::Closed {
            code: Some(4002),
            reason: String::new(),
        };
        assert_eq!(
            fatal_message(&expired),
            "Your session expired. Sign in again."
        );

        let revoked = GatewayError::Closed {
            code: Some(4010),
            reason: String::new(),
        };
        assert_eq!(
            fatal_message(&revoked),
            "Your session expired. Sign in again."
        );

        let transport = GatewayError::Transport("offline".to_owned());
        assert_eq!(fatal_message(&transport), transport.user_message());
    }

    #[test]
    fn shell_intents_map_to_chat_commands() {
        assert!(matches!(
            chat_command(ShellIntent::ChannelSelected {
                channel_id: "chn_1".to_owned()
            }),
            Some(ChatCommand::SelectChannel { .. })
        ));
        assert!(matches!(
            chat_command(ShellIntent::SendMessage {
                channel_id: "chn_1".to_owned(),
                content: "hi".to_owned(),
                nonce: "nonce-0123456789".to_owned(),
                attachment_ids: vec!["att_1".to_owned()],
                embeds: Vec::new(),
            }),
            Some(ChatCommand::Send { .. })
        ));
        assert!(matches!(
            chat_command(ShellIntent::AddReaction {
                channel_id: "chn_1".to_owned(),
                message_id: "msg_1".to_owned(),
                emoji: "👍".to_owned()
            }),
            Some(ChatCommand::AddReaction { .. })
        ));
        assert!(matches!(
            chat_command(ShellIntent::OpenLink {
                url: "https://example.test".to_owned()
            }),
            Some(ChatCommand::OpenLink { .. })
        ));
        assert!(matches!(
            chat_command(ShellIntent::LoadOlder {
                channel_id: "chn_1".to_owned(),
                before: "cursor".to_owned()
            }),
            Some(ChatCommand::LoadOlder { .. })
        ));
        assert!(chat_command(ShellIntent::GifSearch {
            tab: GifTab::Trending,
            query: String::new(),
            cursor: None,
        })
        .is_none());
    }

    #[test]
    fn gif_results_map_to_the_view_shape() {
        let item = huginn_gif::GifItem::new(
            GifProvider::Klipy,
            "gif-1",
            Some("Excited".to_owned()),
            "https://static.klipy.test/full.gif",
            "https://static.klipy.test/preview.jpg",
            320,
            180,
            None,
        )
        .expect("item");
        let view = gif_view_item(&item);
        assert_eq!(view.provider, "klipy");
        assert_eq!(view.provider_id, "gif-1");
        assert_eq!(view.url, item.url);
        assert_eq!(view.preview_url, item.preview_url);
        assert_eq!((view.width, view.height), (320, 180));
    }

    #[gpui::test]
    fn chat_updates_apply_to_the_shell(cx: &mut gpui::TestAppContext) {
        let state = huginn_ui::ShellState::with_nests(
            huginn_ui::SessionProfile::new("Ada", "Nest", "v1"),
            vec![NestEntry::named("Nest")],
            ConnectionState::Online,
        );
        let (view, cx) = cx.add_window_view(|_, cx| ShellView::new(state, cx));
        let channel = "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV";

        cx.update_window_entity(&view, |view, _window, cx| {
            apply_chat_update(
                view,
                ChatUpdate::Channels {
                    nest: NestEntry::with_rooms(
                        "Nest",
                        vec![RoomEntry::with_channels(
                            "General",
                            vec![huginn_ui::ChannelEntry::text("general")
                                .with_ids(channel, "rm_01ARZ3NDEKTSV4RRFFQ69G5FAV")],
                        )],
                    ),
                    open: Some(channel.to_owned()),
                },
                cx,
            );
            apply_chat_update(
                view,
                ChatUpdate::Opened {
                    channel_id: channel.to_owned(),
                    messages: vec![message("msg_01ARZ3NDEKTSV4RRFFQ69G5FAV", channel, "hello")],
                    has_more: false,
                    older_cursor: None,
                    unread: None,
                },
                cx,
            );
        });

        assert_eq!(
            view.read_with(cx, |view, _| view.chat().channel_id().map(str::to_owned)),
            Some(channel.to_owned())
        );
        assert_eq!(
            view.read_with(cx, |view, _| view
                .chat()
                .messages()
                .first()
                .map(|message| message.content.clone())),
            Some("hello".to_owned())
        );

        cx.update_window_entity(&view, |view, _window, cx| {
            apply_chat_update(
                view,
                ChatUpdate::Reloaded {
                    channel_id: channel.to_owned(),
                    messages: vec![message(
                        "msg_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                        channel,
                        "restored",
                    )],
                },
                cx,
            );
            apply_chat_update(
                view,
                ChatUpdate::Pruned {
                    channel_id: channel.to_owned(),
                    boundary: None,
                    cleared: true,
                },
                cx,
            );
        });
        assert!(view.read_with(cx, |view, _| view.chat().messages().is_empty()));
    }

    fn voice_shell_state() -> ShellState {
        ShellState::with_nests(
            huginn_ui::SessionProfile::new("Ada", "Nest", "REST v1"),
            vec![NestEntry::with_rooms(
                "Nest",
                vec![RoomEntry::with_channels(
                    "Voice",
                    vec![ChannelEntry::new("general", ChannelKind::Voice).with_ids(
                        "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                        "rm_01ARZ3NDEKTSV4RRFFQ69G5FAV",
                    )],
                )],
            )],
            ConnectionState::Online,
        )
    }

    #[gpui::test]
    fn voice_updates_apply_to_the_shell(cx: &mut gpui::TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| ShellView::new(voice_shell_state(), cx));
        let user = "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV";
        cx.update_window_entity(&view, |view, _window, cx| {
            apply_voice_update(view, VoiceUpdate::Supported(true), cx);
            apply_voice_update(
                view,
                VoiceUpdate::Session(crate::voice::VoiceSessionView {
                    channel_id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
                    session_id: "test-only-voice-session-0001".to_owned(),
                    own_user_id: user.to_owned(),
                    self_mute: false,
                    self_deaf: false,
                    self_video: false,
                    self_stream: false,
                    participants: vec![VoiceParticipant::new(user, "Ada")],
                }),
                cx,
            );
            apply_voice_update(
                view,
                VoiceUpdate::State {
                    channel_id: Some("chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned()),
                    participant: VoiceParticipant::new(user, "Ada"),
                },
                cx,
            );
            apply_voice_update(
                view,
                VoiceUpdate::Speaking {
                    user_id: user.to_owned(),
                    speaking: true,
                },
                cx,
            );
            let frame = huginn_ui::render_image(
                2,
                2,
                &[1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255],
            )
            .expect("frame");
            apply_voice_update(view, VoiceUpdate::VideoSupported(true), cx);
            apply_voice_update(
                view,
                VoiceUpdate::VideoDevices {
                    cameras: vec![huginn_ui::CameraChoice {
                        id: "camera-0".to_owned(),
                        name: "Built-in".to_owned(),
                    }],
                    screens: vec![huginn_ui::ScreenChoice {
                        id: 4,
                        name: "Display".to_owned(),
                        width: 1920,
                        height: 1080,
                        primary: true,
                    }],
                },
                cx,
            );
            apply_voice_update(
                view,
                VoiceUpdate::VideoSelfFlags {
                    camera: true,
                    screen: false,
                },
                cx,
            );
            apply_voice_update(view, VoiceUpdate::VideoPreview(frame.clone()), cx);
            apply_voice_update(
                view,
                VoiceUpdate::VideoFrame {
                    user_id: user.to_owned(),
                    track_id: "video-other-1".to_owned(),
                    width: 2,
                    height: 2,
                    frame,
                },
                cx,
            );
        });
        assert!(view.read_with(cx, |view, _| view.voice().is_supported()));
        assert!(view.read_with(cx, |view, _| view.voice().is_active()));
        assert!(view.read_with(cx, |view, _| view.video().is_supported()));
        assert_eq!(
            view.read_with(cx, |view, _| view.video().cameras().len()),
            1
        );
        assert!(view.read_with(cx, |view, _| view.video().local_preview().is_some()));
        assert_eq!(view.read_with(cx, |view, _| view.video().tile_count()), 1);
        assert_eq!(
            view.read_with(cx, |view, _| view
                .voice()
                .participant_count("chn_01ARZ3NDEKTSV4RRFFQ69G5FAV")),
            1
        );
        assert!(view.read_with(cx, |view, _| view
            .voice()
            .participant(user)
            .expect("participant")
            .speaking));

        cx.update_window_entity(&view, |view, _window, cx| {
            apply_voice_update(
                view,
                VoiceUpdate::VideoTrackEnded {
                    track_id: "video-other-1".to_owned(),
                },
                cx,
            );
        });
        assert_eq!(view.read_with(cx, |view, _| view.video().tile_count()), 0);

        cx.update_window_entity(&view, |view, _window, cx| {
            apply_voice_update(view, VoiceUpdate::Ended, cx);
        });
        assert!(!view.read_with(cx, |view, _| view.voice().is_active()));
        assert!(!view.read_with(cx, |view, _| view.video().is_active()));
    }

    #[gpui::test]
    fn voice_signals_are_routed_to_the_voice_worker(cx: &mut gpui::TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| ShellView::new(voice_shell_state(), cx));
        let (chat_tx, _chat_rx) = mpsc::unbounded_channel();
        let (voice_tx, mut voice_rx) = mpsc::unbounded_channel();
        cx.update_window_entity(&view, |view, _window, cx| {
            apply_event(
                view,
                &GatewayEvent::VoiceSignal(VoiceSignal::offer(
                    "test-only-voice-session-0001",
                    "negotiation-0001",
                    "v=0\r\n",
                )),
                &chat_tx,
                &voice_tx,
                cx,
            );
            apply_event(
                view,
                &GatewayEvent::Status(GatewayStatus::Reconnecting),
                &chat_tx,
                &voice_tx,
                cx,
            );
        });
        assert!(matches!(voice_rx.try_recv(), Ok(VoiceCommand::Signal(_))));
        assert!(matches!(
            voice_rx.try_recv(),
            Ok(VoiceCommand::GatewayOffline)
        ));
    }

    #[test]
    fn voice_intents_are_not_chat_commands() {
        assert!(chat_command(ShellIntent::JoinVoice {
            channel_id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned()
        })
        .is_none());
        assert!(chat_command(ShellIntent::LeaveVoice {
            channel_id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned()
        })
        .is_none());
        assert!(chat_command(ShellIntent::UpdateVoice {
            channel_id: "chn_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            self_mute: Some(true),
            self_deaf: None
        })
        .is_none());
        assert!(chat_command(ShellIntent::SetVoiceVolume {
            user_id: "usr_01ARZ3NDEKTSV4RRFFQ69G5FAV".to_owned(),
            volume_percent: 100
        })
        .is_none());
        assert!(chat_command(ShellIntent::SaveSettings(Box::default())).is_none());
        assert!(chat_command(ShellIntent::LoadSettingsDevices).is_none());
        assert!(chat_command(ShellIntent::SwitchNest {
            url: "https://nest.example/".to_owned(),
            name: "Nest".to_owned(),
        })
        .is_none());
        assert!(chat_command(ShellIntent::JoinNest {
            url: "https://nest.example/".to_owned(),
            invite_code: String::new(),
        })
        .is_none());
        assert!(chat_command(ShellIntent::RegisterNest {
            username: "ada".to_owned(),
            display_name: String::new(),
            invite_code: String::new(),
        })
        .is_none());
        assert!(chat_command(ShellIntent::SearchFlocks {
            query: String::new(),
            sort: huginn_ui::DiscoverySort::Name,
        })
        .is_none());
        assert!(chat_command(ShellIntent::AddFlock {
            url: "https://flock.example/".to_owned(),
        })
        .is_none());
        assert!(chat_command(ShellIntent::RemoveFlock {
            url: "https://flock.example/".to_owned(),
        })
        .is_none());
    }
}
