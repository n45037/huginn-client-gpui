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

//! Camera and screen capture on a dedicated thread.
//!
//! Device calls are blocking, so every source runs on its own named thread.
//! Frames are validated, letterboxed to the configured size, encoded as VP8,
//! and sent through a Tokio channel. The unencoded letterboxed frame is emitted
//! as the local self-view before encoding, at most every 33ms. Screen capture
//! streams through the platform recorder where available and falls back to
//! polling. Capture never touches the GPUI foreground thread.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use nokhwa::{
    pixel_format::RgbFormat,
    utils::{
        ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType,
    },
    Camera, NokhwaError,
};
use tokio::sync::mpsc::UnboundedSender;
use tracing::{debug, warn};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use xcap::{OutputSize, VideoRecorderOptions};

use crate::{
    codec::{EncodedVideoFrame, Vp8Encoder, MAX_BITRATE_BPS, MIN_BITRATE_BPS},
    MediaError, VideoFrame, MAX_PIXELS,
};

/// The smallest capture dimension accepted.
pub const MIN_DIMENSION: u32 = 16;

/// The largest capture width accepted.
pub const MAX_WIDTH: u32 = 3840;

/// The largest capture height accepted.
pub const MAX_HEIGHT: u32 = 2160;

/// The shortest interval between local self-view frames.
const PREVIEW_INTERVAL: Duration = Duration::from_millis(33);

/// One enumerated camera.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraDevice {
    /// Stable backend identifier; the configured device ID.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Backend index.
    pub index: u32,
}

/// One enumerated screen or monitor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenSource {
    /// Backend identifier.
    pub id: u32,
    /// Human-readable name.
    pub name: String,
    /// Current pixel width.
    pub width: u32,
    /// Current pixel height.
    pub height: u32,
    /// Whether this is the primary display.
    pub primary: bool,
}

/// A selected capture source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    /// A camera, by configured device ID. `None` selects the first camera.
    Camera {
        /// Configured camera device ID.
        device_id: Option<String>,
    },
    /// A screen, by backend ID. `None` selects the primary screen.
    Screen {
        /// Configured screen source ID.
        source_id: Option<u32>,
    },
}

/// Capture, scaling, and encode settings for one source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureConfig {
    /// Camera or screen.
    pub source: CaptureSource,
    /// Target width after letterboxing.
    pub width: u32,
    /// Target height after letterboxing.
    pub height: u32,
    /// Target frame rate.
    pub fps: u32,
    /// Target VP8 bitrate.
    pub bitrate_bps: u32,
}

impl CaptureConfig {
    /// Validates all bounds before a capture thread is spawned.
    pub fn validate(&self) -> Result<(), MediaError> {
        if self.width < MIN_DIMENSION
            || self.height < MIN_DIMENSION
            || self.width > MAX_WIDTH
            || self.height > MAX_HEIGHT
            || u64::from(self.width) * u64::from(self.height) > MAX_PIXELS
        {
            return Err(MediaError::InvalidConfig(
                "video capture dimensions are invalid",
            ));
        }
        if self.fps == 0 || self.fps > 60 {
            return Err(MediaError::InvalidConfig(
                "video capture frame rate is invalid",
            ));
        }
        if !(MIN_BITRATE_BPS..=MAX_BITRATE_BPS).contains(&self.bitrate_bps) {
            return Err(MediaError::InvalidConfig(
                "video capture bitrate is invalid",
            ));
        }
        Ok(())
    }
}

/// Events emitted by a capture thread.
#[derive(Clone, Debug)]
pub enum CaptureEvent {
    /// The source opened and the encoder is ready.
    Started,
    /// A full-size local self-view frame, sent before encoding.
    Preview(Arc<VideoFrame>),
    /// One encoded VP8 frame.
    Encoded(EncodedVideoFrame),
    /// The source failed. The thread exits after this event.
    Error(MediaError),
}

/// A running capture thread.
pub struct VideoCapture {
    stop: Arc<AtomicBool>,
    keyframe: Arc<AtomicBool>,
    finished: Option<mpsc::Receiver<()>>,
    thread: Option<JoinHandle<()>>,
}

impl VideoCapture {
    /// Requests shutdown and waits briefly for the thread to release its
    /// device. The thread is detached rather than joined so a stuck device
    /// cannot block the voice worker forever.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(finished) = self.finished.take() {
            let _ = finished.recv_timeout(Duration::from_secs(2));
        }
        self.thread.take();
    }

    /// Requests a keyframe on the next encoded frame. Repeated requests
    /// coalesce.
    pub fn request_keyframe(&self) {
        self.keyframe.store(true, Ordering::Relaxed);
    }

    /// Whether shutdown has been requested.
    pub fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl Drop for VideoCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Enumerates cameras through the native backend.
///
/// The call is blocking and may trigger an OS permission prompt. Call it from
/// a blocking task, never from the GPUI foreground thread.
pub fn enumerate_cameras() -> Result<Vec<CameraDevice>, MediaError> {
    let _ = nokhwa::nokhwa_check();
    let devices = nokhwa::query(ApiBackend::Auto).map_err(map_nokhwa)?;
    Ok(devices
        .iter()
        .enumerate()
        .map(|(fallback, info)| CameraDevice {
            id: info.index().as_string(),
            name: {
                let name = info.human_name();
                if name.trim().is_empty() {
                    format!("Camera {}", fallback + 1)
                } else {
                    name
                }
            },
            index: info.index().as_index().unwrap_or(fallback as u32),
        })
        .collect())
}

/// Enumerates screens and monitors.
///
/// The call is blocking and may trigger an OS screen-recording permission
/// prompt. Call it from a blocking task.
pub fn enumerate_screens() -> Result<Vec<ScreenSource>, MediaError> {
    let monitors = xcap::Monitor::all().map_err(map_xcap)?;
    let mut sources = Vec::with_capacity(monitors.len());
    for (index, monitor) in monitors.iter().enumerate() {
        let id = monitor.id().map_err(map_xcap)?;
        let name = monitor
            .name()
            .or_else(|_| monitor.friendly_name())
            .map_err(map_xcap)?;
        sources.push(ScreenSource {
            id,
            name: if name.trim().is_empty() {
                format!("Display {}", index + 1)
            } else {
                name
            },
            width: monitor.width().unwrap_or(0),
            height: monitor.height().unwrap_or(0),
            primary: monitor.is_primary().unwrap_or(false),
        });
    }
    Ok(sources)
}

/// Starts a capture thread. Errors opening the source arrive as
/// [`CaptureEvent::Error`].
pub fn start_capture(
    config: CaptureConfig,
    events: UnboundedSender<CaptureEvent>,
) -> Result<VideoCapture, MediaError> {
    config.validate()?;
    let stop = Arc::new(AtomicBool::new(false));
    let keyframe = Arc::new(AtomicBool::new(false));
    let (finished_tx, finished_rx) = mpsc::channel();
    let stop_thread = stop.clone();
    let keyframe_thread = keyframe.clone();
    let config_thread = config.clone();
    let thread = thread::Builder::new()
        .name("huginn-video-capture".to_owned())
        .spawn(move || {
            let result = match config_thread.source {
                CaptureSource::Camera { .. } => {
                    run_camera(&config_thread, &stop_thread, &keyframe_thread, &events)
                }
                CaptureSource::Screen { .. } => {
                    run_screen(&config_thread, &stop_thread, &keyframe_thread, &events)
                }
            };
            if let Err(error) = result {
                let _ = events.send(CaptureEvent::Error(error));
            }
            let _ = finished_tx.send(());
        })
        .map_err(|error| MediaError::Capture(format!("capture thread: {error}")))?;
    Ok(VideoCapture {
        stop,
        keyframe,
        finished: Some(finished_rx),
        thread: Some(thread),
    })
}

fn run_camera(
    config: &CaptureConfig,
    stop: &AtomicBool,
    keyframe: &AtomicBool,
    events: &UnboundedSender<CaptureEvent>,
) -> Result<(), MediaError> {
    let source = match &config.source {
        CaptureSource::Camera { device_id } => device_id,
        CaptureSource::Screen { .. } => return Err(MediaError::InvalidConfig("not a camera")),
    };
    let index = resolve_camera(source.as_deref())?;
    let requested = RequestedFormat::with_formats(
        RequestedFormatType::Closest(CameraFormat::new_from(
            config.width,
            config.height,
            FrameFormat::YUYV,
            config.fps,
        )),
        &[FrameFormat::YUYV, FrameFormat::RAWRGB],
    );
    let mut camera = Camera::new(CameraIndex::Index(index), requested).map_err(map_nokhwa)?;
    camera.open_stream().map_err(map_nokhwa)?;
    let mut encoder = Vp8Encoder::new(config.width, config.height, config.fps, config.bitrate_bps)?;
    let _ = events.send(CaptureEvent::Started);
    let interval = frame_interval(config.fps);
    let mut last_preview = None;
    let mut timings = CaptureTimings::new();

    while !stop.load(Ordering::Relaxed) {
        let tick = Instant::now();
        let buffer = camera.frame().map_err(map_nokhwa)?;
        let rgb = buffer
            .decode_image::<RgbFormat>()
            .map_err(|error| MediaError::Capture(format!("camera frame: {error}")))?;
        let (width, height) = rgb.dimensions();
        let frame = rgba_from_rgb(width, height, rgb.into_raw())?;
        let captured = tick.elapsed();

        let scale_started = Instant::now();
        let frame = frame.letterbox(config.width, config.height)?;
        let scaled = scale_started.elapsed();

        let (encode, preview) = publish(&mut encoder, frame, events, &mut last_preview, keyframe)?;
        timings.record(captured, scaled, encode, preview);
        timings.log_if_due("camera");
        throttle(tick, interval);
    }
    let _ = camera.stop_stream();
    Ok(())
}

fn run_screen(
    config: &CaptureConfig,
    stop: &AtomicBool,
    keyframe: &AtomicBool,
    events: &UnboundedSender<CaptureEvent>,
) -> Result<(), MediaError> {
    let monitor = resolve_screen(config)?;

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let logical_width = monitor.width().unwrap_or(config.width);
        let logical_height = monitor.height().unwrap_or(config.height);
        let output_size = if config.width <= logical_width && config.height <= logical_height {
            OutputSize::Logical
        } else {
            OutputSize::Native
        };
        let options = VideoRecorderOptions::default()
            .fps(config.fps)
            .captures_cursor(true)
            .excludes_own_windows(true)
            .output_size(output_size);
        match monitor.video_recorder_with_options(options) {
            Ok((recorder, frames)) => {
                return run_screen_recorder(config, stop, keyframe, events, recorder, frames);
            }
            Err(error) => {
                debug!(%error, "screen recorder unavailable; using polling capture");
            }
        }
    }

    run_screen_polling(config, stop, keyframe, events, monitor)
}

fn run_screen_polling(
    config: &CaptureConfig,
    stop: &AtomicBool,
    keyframe: &AtomicBool,
    events: &UnboundedSender<CaptureEvent>,
    monitor: xcap::Monitor,
) -> Result<(), MediaError> {
    let mut encoder = Vp8Encoder::new(config.width, config.height, config.fps, config.bitrate_bps)?;
    let _ = events.send(CaptureEvent::Started);
    let interval = frame_interval(config.fps);
    let mut last_preview = None;
    let mut timings = CaptureTimings::new();

    while !stop.load(Ordering::Relaxed) {
        let tick = Instant::now();
        let image = monitor.capture_image().map_err(map_xcap)?;
        let (width, height) = image.dimensions();
        let frame = VideoFrame::new(width, height, image.into_raw())?;
        let captured = tick.elapsed();

        let scale_started = Instant::now();
        let frame = frame.letterbox(config.width, config.height)?;
        let scaled = scale_started.elapsed();

        let (encode, preview) = publish(&mut encoder, frame, events, &mut last_preview, keyframe)?;
        timings.record(captured, scaled, encode, preview);
        timings.log_if_due("screen");
        throttle(tick, interval);
    }
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn run_screen_recorder(
    config: &CaptureConfig,
    stop: &AtomicBool,
    keyframe: &AtomicBool,
    events: &UnboundedSender<CaptureEvent>,
    recorder: xcap::VideoRecorder,
    frames: mpsc::Receiver<xcap::Frame>,
) -> Result<(), MediaError> {
    let mut encoder = Vp8Encoder::new(config.width, config.height, config.fps, config.bitrate_bps)?;
    recorder.start().map_err(map_xcap)?;
    let _ = events.send(CaptureEvent::Started);
    let mut last_preview = None;
    let mut timings = CaptureTimings::new();

    let result = loop {
        if stop.load(Ordering::Relaxed) {
            break Ok(());
        }
        let tick = Instant::now();
        let frame = match frames.recv_timeout(Duration::from_millis(100)) {
            Ok(frame) => frame,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break Err(MediaError::Capture(
                    "the screen recorder stopped unexpectedly".to_owned(),
                ));
            }
        };
        let captured = tick.elapsed();

        let frame = VideoFrame::new(frame.width, frame.height, frame.raw)?;
        let scale_started = Instant::now();
        let frame = frame.letterbox(config.width, config.height)?;
        let scaled = scale_started.elapsed();

        let (encode, preview) = publish(&mut encoder, frame, events, &mut last_preview, keyframe)?;
        timings.record(captured, scaled, encode, preview);
        timings.log_if_due("screen");
    };

    // Dropping the receiver first unblocks a callback waiting to hand off a
    // frame, so `stop` can drain the ScreenCaptureKit stream promptly.
    drop(frames);
    let _ = recorder.stop();
    result
}

fn resolve_screen(config: &CaptureConfig) -> Result<xcap::Monitor, MediaError> {
    let requested = match &config.source {
        CaptureSource::Screen { source_id } => *source_id,
        CaptureSource::Camera { .. } => return Err(MediaError::InvalidConfig("not a screen")),
    };
    let mut monitors = xcap::Monitor::all().map_err(map_xcap)?;
    match requested {
        Some(id) => monitors
            .into_iter()
            .find(|monitor| monitor.id().ok() == Some(id))
            .ok_or(MediaError::DeviceUnavailable),
        None => {
            let index = monitors
                .iter()
                .position(|monitor| monitor.is_primary().unwrap_or(false))
                .unwrap_or(0);
            if monitors.is_empty() {
                return Err(MediaError::DeviceUnavailable);
            }
            Ok(monitors.remove(index))
        }
    }
}

fn publish(
    encoder: &mut Vp8Encoder,
    frame: VideoFrame,
    events: &UnboundedSender<CaptureEvent>,
    last_preview: &mut Option<Instant>,
    keyframe: &AtomicBool,
) -> Result<(Duration, Duration), MediaError> {
    let frame = Arc::new(frame);
    let preview_started = Instant::now();
    if last_preview.is_none_or(|at| at.elapsed() >= PREVIEW_INTERVAL) {
        let _ = events.send(CaptureEvent::Preview(frame.clone()));
        *last_preview = Some(Instant::now());
    }
    let preview = preview_started.elapsed();

    let encode_started = Instant::now();
    let force_keyframe = keyframe.swap(false, Ordering::Relaxed);
    if let Some(encoded) = encoder.encode_with_keyframe(frame.as_ref(), force_keyframe)? {
        let _ = events.send(CaptureEvent::Encoded(encoded));
    }
    let encode = encode_started.elapsed();
    Ok((encode, preview))
}

/// Per-source throughput counters, logged once per second at debug level.
struct CaptureTimings {
    window: Instant,
    frames: u32,
    capture: Duration,
    scale: Duration,
    encode: Duration,
    preview: Duration,
}

impl CaptureTimings {
    fn new() -> Self {
        Self {
            window: Instant::now(),
            frames: 0,
            capture: Duration::ZERO,
            scale: Duration::ZERO,
            encode: Duration::ZERO,
            preview: Duration::ZERO,
        }
    }

    fn record(&mut self, capture: Duration, scale: Duration, encode: Duration, preview: Duration) {
        self.frames = self.frames.saturating_add(1);
        self.capture += capture;
        self.scale += scale;
        self.encode += encode;
        self.preview += preview;
    }

    fn log_if_due(&mut self, source: &str) {
        let elapsed = self.window.elapsed();
        if self.frames == 0 || elapsed < Duration::from_secs(1) {
            return;
        }
        let frames = f64::from(self.frames);
        let average = |value: Duration| value.as_secs_f64() * 1000.0 / frames;
        debug!(
            kind = source,
            fps = frames / elapsed.as_secs_f64(),
            capture_ms = average(self.capture),
            scale_ms = average(self.scale),
            encode_ms = average(self.encode),
            preview_ms = average(self.preview),
            "video capture throughput"
        );
        *self = Self::new();
    }
}

fn resolve_camera(device_id: Option<&str>) -> Result<u32, MediaError> {
    let device_id = device_id.filter(|id| !id.trim().is_empty());
    let devices = enumerate_cameras()?;
    match device_id {
        Some(id) => {
            if let Ok(index) = id.parse::<u32>() {
                return Ok(index);
            }
            devices
                .iter()
                .find(|device| device.id == id)
                .map(|device| device.index)
                .ok_or(MediaError::DeviceUnavailable)
        }
        None => devices
            .first()
            .map(|device| device.index)
            .ok_or(MediaError::DeviceUnavailable),
    }
}

fn rgba_from_rgb(width: u32, height: u32, rgb: Vec<u8>) -> Result<VideoFrame, MediaError> {
    let pixels = usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or(MediaError::InvalidFrame)?;
    if rgb.len() < pixels * 3 {
        return Err(MediaError::InvalidFrame);
    }
    let mut rgba = Vec::with_capacity(pixels * 4);
    for pixel in rgb.as_chunks::<3>().0 {
        rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
    }
    VideoFrame::new(width, height, rgba)
}

fn frame_interval(fps: u32) -> Duration {
    Duration::from_secs_f64(1.0 / f64::from(fps.max(1)))
}

fn throttle(started: Instant, interval: Duration) {
    if let Some(remaining) = interval.checked_sub(started.elapsed()) {
        thread::sleep(remaining);
    }
}

fn map_nokhwa(error: NokhwaError) -> MediaError {
    let text = error.to_string();
    if permission_like(&text) {
        MediaError::PermissionDenied
    } else {
        debug!(%text, "camera capture failed");
        MediaError::DeviceUnavailable
    }
}

fn map_xcap(error: xcap::XCapError) -> MediaError {
    let text = error.to_string();
    if permission_like(&text) {
        MediaError::PermissionDenied
    } else {
        warn!(%text, "screen capture failed");
        MediaError::Capture("screen capture failed".to_owned())
    }
}

fn permission_like(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "permission",
        "denied",
        "not authorized",
        "authorization",
        "screen recording",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> CaptureConfig {
        CaptureConfig {
            source: CaptureSource::Camera { device_id: None },
            width: 640,
            height: 360,
            fps: 15,
            bitrate_bps: 700_000,
        }
    }

    #[test]
    fn capture_config_is_validated() {
        assert!(config().validate().is_ok());
        let mut broken = config();
        broken.width = 0;
        assert!(broken.validate().is_err());
        broken = config();
        broken.fps = 0;
        assert!(broken.validate().is_err());
        broken = config();
        broken.bitrate_bps = 1;
        assert!(broken.validate().is_err());
        broken = config();
        broken.width = MAX_WIDTH + 1;
        assert!(broken.validate().is_err());
    }

    #[test]
    fn rgb_conversion_pads_alpha() {
        let frame = rgba_from_rgb(2, 1, vec![1, 2, 3, 4, 5, 6]).expect("frame");
        assert_eq!(frame.rgba(), &[1, 2, 3, 255, 4, 5, 6, 255]);
        assert!(rgba_from_rgb(2, 1, vec![1, 2, 3]).is_err());
    }

    #[test]
    fn permission_errors_are_recognized() {
        assert!(permission_like("Permission denied by the user"));
        assert!(permission_like("camera is not authorized"));
        assert!(permission_like("screen recording is not allowed"));
        assert!(!permission_like("device busy"));
    }

    #[test]
    fn frame_interval_has_a_floor() {
        assert_eq!(frame_interval(0), Duration::from_secs(1));
        assert_eq!(frame_interval(10), Duration::from_millis(100));
    }

    #[test]
    fn publish_sends_the_preview_before_the_encoded_frame() {
        let mut encoder = Vp8Encoder::new(16, 16, 30, 500_000).expect("encoder");
        let (events, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let keyframe = AtomicBool::new(false);
        let mut last_preview = None;
        let frame = VideoFrame::black(16, 16).expect("frame");

        publish(&mut encoder, frame, &events, &mut last_preview, &keyframe).expect("publish");

        let first = receiver.try_recv().expect("preview");
        match first {
            CaptureEvent::Preview(frame) => {
                assert_eq!(frame.width(), 16);
                assert_eq!(frame.height(), 16);
            }
            other => panic!("expected the preview first, got {other:?}"),
        }
        let second = receiver.try_recv().expect("encoded frame");
        match second {
            CaptureEvent::Encoded(frame) => assert!(frame.keyframe),
            other => panic!("expected an encoded frame, got {other:?}"),
        }
    }

    #[test]
    fn previews_are_time_throttled_and_keyframes_coalesce() {
        let mut encoder = Vp8Encoder::new(16, 16, 30, 500_000).expect("encoder");
        let (events, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let keyframe = AtomicBool::new(false);
        let mut last_preview = None;

        publish(
            &mut encoder,
            VideoFrame::black(16, 16).expect("frame"),
            &events,
            &mut last_preview,
            &keyframe,
        )
        .expect("first publish");
        while receiver.try_recv().is_ok() {}

        last_preview = Some(Instant::now());
        keyframe.store(true, Ordering::Relaxed);
        publish(
            &mut encoder,
            VideoFrame::black(16, 16).expect("frame"),
            &events,
            &mut last_preview,
            &keyframe,
        )
        .expect("second publish");

        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push(event);
        }
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, CaptureEvent::Preview(_))),
            "the preview interval was not honored"
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, CaptureEvent::Encoded(frame) if frame.keyframe)),
            "the requested keyframe was not forced"
        );
    }

    #[test]
    fn capture_handle_stops_without_a_thread() {
        let (events, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut capture = start_capture(
            CaptureConfig {
                source: CaptureSource::Screen {
                    source_id: Some(u32::MAX),
                },
                ..config()
            },
            events,
        )
        .expect("capture handle");
        capture.stop();
        assert!(capture.is_stopped());
    }

    #[test]
    fn enumeration_does_not_panic_without_hardware() {
        let _ = enumerate_cameras();
        let _ = enumerate_screens();
    }
}
