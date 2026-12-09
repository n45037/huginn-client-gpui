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

//! cpal capture/playback and the per-user mixing buffer.
//!
//! The cpal streams live on one dedicated audio thread. Capture frames and
//! decoded remote frames cross threads through bounded/unbounded Tokio
//! channels. The GPUI foreground thread never touches a device.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc as std_mpsc, Arc, Mutex,
    },
    thread::JoinHandle,
    time::Duration,
};

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, Sample, SampleFormat, StreamConfig, SupportedStreamConfig,
};
use tokio::sync::mpsc;
use tracing::debug;

use crate::{
    codec::{downmix, AudioFrame, PlaybackFrame, CAPTURE_FRAME_SAMPLES},
    AudioError,
};

/// Whether a device is an input or an output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioDeviceKind {
    /// Microphone or other capture device.
    Input,
    /// Speaker, headphones, or other playback device.
    Output,
}

/// One enumerated audio device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    /// Stable cpal device ID for configuration.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Capture or playback.
    pub kind: AudioDeviceKind,
}

/// Capture and playback device selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioConfig {
    /// Preferred input device ID; the default device is used when absent.
    pub input_device: Option<String>,
    /// Preferred output device ID; the default device is used when absent.
    pub output_device: Option<String>,
}

/// Events emitted by the audio thread after startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioEvent {
    /// A stream reported a device or backend error.
    Error(String),
}

/// Either a captured frame or a post-startup audio event.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioInput {
    /// One captured PCM frame.
    Capture(AudioFrame),
    /// One engine event.
    Event(AudioEvent),
}

/// Commands accepted by the audio engine.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioCommand {
    /// Mute or unmute the capture callback.
    SetMuted(bool),
    /// Silence or restore playback.
    SetDeafened(bool),
    /// Set per-user playback volume in the 0.0–2.0 range.
    SetVolume {
        /// Participant user ID.
        user_id: String,
        /// Clamped volume.
        volume: f32,
    },
    /// Stop the engine and release the devices.
    Stop,
}

/// A running audio engine.
pub struct AudioHandle {
    capture: mpsc::Receiver<AudioFrame>,
    playback: mpsc::UnboundedSender<PlaybackFrame>,
    events: mpsc::UnboundedReceiver<AudioEvent>,
    commands: std_mpsc::Sender<AudioCommand>,
    thread: Option<JoinHandle<()>>,
}

impl AudioHandle {
    /// The next capture frame.
    pub async fn recv_capture(&mut self) -> Option<AudioFrame> {
        self.capture.recv().await
    }

    /// Waits for the next capture frame or engine event.
    pub async fn recv_input(&mut self) -> Option<AudioInput> {
        tokio::select! {
            frame = self.capture.recv() => frame.map(AudioInput::Capture),
            event = self.events.recv() => event.map(AudioInput::Event),
        }
    }

    /// Takes one capture frame without waiting.
    pub fn try_recv_capture(&mut self) -> Option<AudioFrame> {
        self.capture.try_recv().ok()
    }

    /// Queues one decoded remote frame for playback.
    pub fn queue_playback(&self, frame: PlaybackFrame) -> bool {
        self.playback.send(frame).is_ok()
    }

    /// A sender for decoded remote frames, used by the RTC peer.
    pub fn playback_sender(&self) -> mpsc::UnboundedSender<PlaybackFrame> {
        self.playback.clone()
    }

    /// The next post-startup audio event.
    pub async fn recv_event(&mut self) -> Option<AudioEvent> {
        self.events.recv().await
    }

    /// Mutes or unmutes capture.
    pub fn set_muted(&self, muted: bool) {
        let _ = self.commands.send(AudioCommand::SetMuted(muted));
    }

    /// Silences or restores playback.
    pub fn set_deafened(&self, deafened: bool) {
        let _ = self.commands.send(AudioCommand::SetDeafened(deafened));
    }

    /// Sets one participant's playback volume.
    pub fn set_volume(&self, user_id: impl Into<String>, volume: f32) {
        let _ = self.commands.send(AudioCommand::SetVolume {
            user_id: user_id.into(),
            volume: volume.clamp(0.0, 2.0),
        });
    }

    /// Stops the engine.
    pub fn stop(&self) {
        let _ = self.commands.send(AudioCommand::Stop);
    }
}

impl Drop for AudioHandle {
    fn drop(&mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
        }
    }
}

/// Starts a capture and playback engine on a dedicated thread.
pub fn start(config: AudioConfig) -> Result<AudioHandle, AudioError> {
    let (capture_tx, capture_rx) = mpsc::channel(32);
    let (playback_tx, playback_rx) = mpsc::unbounded_channel();
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let (commands_tx, commands_rx) = std_mpsc::channel();
    let (ready_tx, ready_rx) = std_mpsc::sync_channel(1);

    let thread = std::thread::Builder::new()
        .name("huginn-audio".to_owned())
        .spawn(move || {
            run(
                config,
                capture_tx,
                playback_rx,
                commands_rx,
                events_tx,
                ready_tx,
            );
        })
        .map_err(|error| AudioError::Thread(error.to_string()))?;

    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(AudioHandle {
            capture: capture_rx,
            playback: playback_tx,
            events: events_rx,
            commands: commands_tx,
            thread: Some(thread),
        }),
        Ok(Err(error)) => {
            let _ = thread.join();
            Err(error)
        }
        Err(_) => {
            let _ = commands_tx.send(AudioCommand::Stop);
            Err(AudioError::Thread("audio startup timed out".to_owned()))
        }
    }
}

/// Lists every capture and playback device on the default host.
pub fn list_devices() -> Result<Vec<AudioDeviceInfo>, AudioError> {
    let host = cpal::default_host();
    let mut devices = Vec::new();
    for (device, kind) in host
        .input_devices()
        .map_err(|error| AudioError::Host(error.to_string()))?
        .map(|device| (device, AudioDeviceKind::Input))
        .chain(
            host.output_devices()
                .map_err(|error| AudioError::Host(error.to_string()))?
                .map(|device| (device, AudioDeviceKind::Output)),
        )
    {
        let Ok(id) = device.id() else {
            continue;
        };
        let name = device
            .description()
            .map(|description| description.name().to_owned())
            .unwrap_or_else(|_| "Unknown audio device".to_owned());
        devices.push(AudioDeviceInfo {
            id: id.to_string(),
            name,
            kind,
        });
    }
    Ok(devices)
}

fn run(
    config: AudioConfig,
    capture_tx: mpsc::Sender<AudioFrame>,
    mut playback_rx: mpsc::UnboundedReceiver<PlaybackFrame>,
    commands: std_mpsc::Receiver<AudioCommand>,
    events: mpsc::UnboundedSender<AudioEvent>,
    ready: std_mpsc::SyncSender<Result<(), AudioError>>,
) {
    let host = cpal::default_host();
    let input_device = match find_device(&host, config.input_device.as_deref(), true) {
        Ok(device) => device,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let output_device = match find_device(&host, config.output_device.as_deref(), false) {
        Ok(device) => device,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let input_config = match pick_config(&input_device, true) {
        Ok(config) => config,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let output_config = match pick_config(&output_device, false) {
        Ok(config) => config,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };

    let muted = Arc::new(AtomicBool::new(false));
    let deafened = Arc::new(AtomicBool::new(false));
    let mixer = Arc::new(Mutex::new(PlaybackMixer::default()));

    let input_stream = match build_input(
        &input_device,
        input_config,
        capture_tx,
        muted.clone(),
        events.clone(),
    ) {
        Ok(stream) => stream,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let output_stream = match build_output(
        &output_device,
        output_config,
        mixer.clone(),
        deafened.clone(),
        events,
    ) {
        Ok(stream) => stream,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    if let Err(error) = input_stream.play().and_then(|()| output_stream.play()) {
        let _ = ready.send(Err(AudioError::Stream(error.to_string())));
        return;
    }
    debug!("audio streams started");
    let _ = ready.send(Ok(()));

    loop {
        while let Ok(frame) = playback_rx.try_recv() {
            if let Ok(mut mixer) = mixer.lock() {
                mixer.push(frame);
            }
        }
        match commands.recv_timeout(Duration::from_millis(10)) {
            Ok(AudioCommand::SetMuted(value)) => muted.store(value, Ordering::Relaxed),
            Ok(AudioCommand::SetDeafened(value)) => deafened.store(value, Ordering::Relaxed),
            Ok(AudioCommand::SetVolume { user_id, volume }) => {
                if let Ok(mut mixer) = mixer.lock() {
                    mixer.set_volume(&user_id, volume);
                }
            }
            Ok(AudioCommand::Stop) | Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std_mpsc::RecvTimeoutError::Timeout) => {}
        }
    }

    drop(input_stream);
    drop(output_stream);
    debug!("audio streams stopped");
}

fn find_device(host: &cpal::Host, id: Option<&str>, input: bool) -> Result<Device, AudioError> {
    match id {
        Some(id) => {
            let id = id
                .parse()
                .map_err(|_| AudioError::DeviceNotFound(id.to_owned()))?;
            host.device_by_id(&id)
                .ok_or_else(|| AudioError::DeviceNotFound(id.to_string()))
        }
        None if input => host.default_input_device().ok_or(AudioError::NoInputDevice),
        None => host
            .default_output_device()
            .ok_or(AudioError::NoOutputDevice),
    }
}

fn pick_config(device: &Device, input: bool) -> Result<SupportedStreamConfig, AudioError> {
    let ranges = if input {
        device
            .supported_input_configs()
            .map_err(|error| AudioError::Config(error.to_string()))?
            .collect::<Vec<_>>()
    } else {
        device
            .supported_output_configs()
            .map_err(|error| AudioError::Config(error.to_string()))?
            .collect::<Vec<_>>()
    };
    for range in ranges {
        if range.contains_rate(crate::codec::OPUS_SAMPLE_RATE)
            && matches!(range.sample_format(), SampleFormat::F32 | SampleFormat::I16)
        {
            return Ok(range.with_sample_rate(crate::codec::OPUS_SAMPLE_RATE));
        }
    }
    Err(AudioError::UnsupportedSampleRate)
}

fn build_input(
    device: &Device,
    supported: SupportedStreamConfig,
    capture: mpsc::Sender<AudioFrame>,
    muted: Arc<AtomicBool>,
    events: mpsc::UnboundedSender<AudioEvent>,
) -> Result<cpal::Stream, AudioError> {
    let config: StreamConfig = supported.config();
    let channels = usize::from(config.channels);
    match supported.sample_format() {
        SampleFormat::F32 => {
            let mut pending = Vec::<f32>::new();
            let capture = capture.clone();
            let muted = muted.clone();
            let error_events = events.clone();
            device
                .build_input_stream(
                    config,
                    move |data: &[f32], _| {
                        if muted.load(Ordering::Relaxed) {
                            return;
                        }
                        pending.extend_from_slice(&downmix(data, channels));
                        while pending.len() >= CAPTURE_FRAME_SAMPLES {
                            let frame: Vec<f32> = pending.drain(..CAPTURE_FRAME_SAMPLES).collect();
                            let _ = capture.try_send(AudioFrame::new(frame));
                        }
                    },
                    move |error| {
                        let _ = error_events.send(AudioEvent::Error(error.to_string()));
                    },
                    None,
                )
                .map_err(|error| AudioError::Stream(error.to_string()))
        }
        SampleFormat::I16 => {
            let mut pending = Vec::<f32>::new();
            let capture = capture.clone();
            let muted = muted.clone();
            let error_events = events.clone();
            device
                .build_input_stream(
                    config,
                    move |data: &[i16], _| {
                        if muted.load(Ordering::Relaxed) {
                            return;
                        }
                        let samples: Vec<f32> =
                            data.iter().map(|value| f32::from_sample(*value)).collect();
                        pending.extend_from_slice(&downmix(&samples, channels));
                        while pending.len() >= CAPTURE_FRAME_SAMPLES {
                            let frame: Vec<f32> = pending.drain(..CAPTURE_FRAME_SAMPLES).collect();
                            let _ = capture.try_send(AudioFrame::new(frame));
                        }
                    },
                    move |error| {
                        let _ = error_events.send(AudioEvent::Error(error.to_string()));
                    },
                    None,
                )
                .map_err(|error| AudioError::Stream(error.to_string()))
        }
        _ => Err(AudioError::UnsupportedSampleFormat),
    }
}

fn build_output(
    device: &Device,
    supported: SupportedStreamConfig,
    mixer: Arc<Mutex<PlaybackMixer>>,
    deafened: Arc<AtomicBool>,
    events: mpsc::UnboundedSender<AudioEvent>,
) -> Result<cpal::Stream, AudioError> {
    let config: StreamConfig = supported.config();
    let channels = usize::from(config.channels);
    let error_events = events.clone();
    match supported.sample_format() {
        SampleFormat::F32 => device
            .build_output_stream(
                config,
                move |data: &mut [f32], _| {
                    fill_f32(data, channels, &mixer, &deafened);
                },
                move |error| {
                    let _ = error_events.send(AudioEvent::Error(error.to_string()));
                },
                None,
            )
            .map_err(|error| AudioError::Stream(error.to_string())),
        SampleFormat::I16 => device
            .build_output_stream(
                config,
                move |data: &mut [i16], _| {
                    let mut mixed = vec![0.0f32; data.len() / channels.max(1)];
                    fill_f32(&mut mixed, 1, &mixer, &deafened);
                    for (index, value) in data.iter_mut().enumerate() {
                        *value = i16::from_sample(mixed[index / channels.max(1)]);
                    }
                },
                move |error| {
                    let _ = error_events.send(AudioEvent::Error(error.to_string()));
                },
                None,
            )
            .map_err(|error| AudioError::Stream(error.to_string())),
        _ => Err(AudioError::UnsupportedSampleFormat),
    }
}

fn fill_f32(
    data: &mut [f32],
    channels: usize,
    mixer: &Arc<Mutex<PlaybackMixer>>,
    deafened: &AtomicBool,
) {
    if deafened.load(Ordering::Relaxed) {
        data.fill(0.0);
        return;
    }
    let Ok(mut mixer) = mixer.lock() else {
        data.fill(0.0);
        return;
    };
    for frame in data.chunks_mut(channels.max(1)) {
        let sample = mixer.next_sample();
        for value in frame {
            *value = sample;
        }
    }
}

#[derive(Default)]
struct PlaybackMixer {
    buffers: BTreeMap<String, VecDeque<f32>>,
    volumes: BTreeMap<String, f32>,
}

impl PlaybackMixer {
    const MAX_SAMPLES_PER_USER: usize = 48_000;

    fn push(&mut self, frame: PlaybackFrame) {
        let buffer = self.buffers.entry(frame.user_id).or_default();
        buffer.extend(frame.samples);
        while buffer.len() > Self::MAX_SAMPLES_PER_USER {
            buffer.pop_front();
        }
    }

    fn set_volume(&mut self, user_id: &str, volume: f32) {
        self.volumes
            .insert(user_id.to_owned(), volume.clamp(0.0, 2.0));
    }

    fn next_sample(&mut self) -> f32 {
        let mut mixed = 0.0f32;
        for (user_id, buffer) in &mut self.buffers {
            if let Some(sample) = buffer.pop_front() {
                let volume = self.volumes.get(user_id).copied().unwrap_or(1.0);
                mixed += sample * volume;
            }
        }
        mixed.clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_sums_users_and_applies_volume() {
        let mut mixer = PlaybackMixer::default();
        mixer.push(PlaybackFrame {
            user_id: "usr_a".to_owned(),
            samples: vec![0.2, 0.2],
        });
        mixer.push(PlaybackFrame {
            user_id: "usr_b".to_owned(),
            samples: vec![0.1, 0.1],
        });
        mixer.set_volume("usr_b", 2.0);
        assert!((mixer.next_sample() - 0.4).abs() < 0.0001);
        assert!((mixer.next_sample() - 0.4).abs() < 0.0001);
        assert_eq!(mixer.next_sample(), 0.0);
    }

    #[test]
    fn mixer_bounds_each_user_buffer() {
        let mut mixer = PlaybackMixer::default();
        mixer.push(PlaybackFrame {
            user_id: "usr_a".to_owned(),
            samples: vec![0.1; PlaybackMixer::MAX_SAMPLES_PER_USER + 100],
        });
        assert_eq!(
            mixer.buffers["usr_a"].len(),
            PlaybackMixer::MAX_SAMPLES_PER_USER
        );
    }

    #[test]
    fn mixer_clamps_and_clamps_volume() {
        let mut mixer = PlaybackMixer::default();
        mixer.set_volume("usr_a", 99.0);
        mixer.push(PlaybackFrame {
            user_id: "usr_a".to_owned(),
            samples: vec![1.0],
        });
        assert_eq!(mixer.next_sample(), 1.0);
    }

    #[test]
    fn device_listing_is_a_typed_result() {
        match list_devices() {
            Ok(devices) => {
                for device in devices {
                    assert!(!device.id.is_empty());
                    assert!(!device.name.is_empty());
                }
            }
            Err(AudioError::Host(_)) => {}
            Err(error) => panic!("unexpected device error: {error}"),
        }
    }
}
