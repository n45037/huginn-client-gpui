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

//! Pure video-stage state and RGBA-to-GPUI frame conversion.
//!
//! The app owns capture, encode, and decode; this module only stores device
//! choices, which local source is on, remote tiles, and the last rendered
//! frame for each tile. No device or network call happens here.

use std::{collections::BTreeMap, sync::Arc};

use gpui::RenderImage;
use image::{Frame, ImageBuffer, Rgba};

/// Converts a validated RGBA frame into a GPUI render image.
///
/// GPUI's render images are BGRA; the conversion happens here, off the
/// foreground thread when the app calls it. Invalid dimensions or a short
/// buffer return `None` instead of panicking.
pub fn render_image(width: u32, height: u32, rgba: &[u8]) -> Option<Arc<RenderImage>> {
    let expected = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return None;
    }
    let mut bgra = rgba.to_vec();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new([Frame::new(buffer)])))
}

/// One selectable camera.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraChoice {
    /// Configured device identifier.
    pub id: String,
    /// Human-readable name.
    pub name: String,
}

/// One selectable screen or monitor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenChoice {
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

/// Local video state and errors.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum VideoStatus {
    /// No local video is active.
    #[default]
    Idle,
    /// A camera or screen source is starting.
    Starting,
    /// A local video source is live.
    Live,
    /// The last operation failed; the message is safe to show.
    Error {
        /// User-presentable error text.
        message: String,
    },
}

impl VideoStatus {
    /// Builds an error status.
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
        }
    }
}

/// The stream shown in the large preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoFocus {
    /// The local camera or screen preview.
    Local,
    /// One remote track.
    Remote(String),
}

/// One decoded remote video tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoTile {
    /// Publisher user ID.
    pub user_id: String,
    /// Display name resolved from the member list.
    pub display_name: String,
    /// SFU track ID; v1 has no camera/screen label.
    pub track_id: String,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Last decoded frame.
    pub frame: Arc<RenderImage>,
    /// Monotonic frame generation.
    pub generation: u64,
}

/// Video-stage state shared by the voice panel and the source picker.
#[derive(Clone, Debug, Default)]
pub struct VideoModel {
    supported: bool,
    status: VideoStatus,
    camera_enabled: bool,
    screen_enabled: bool,
    camera_device: Option<String>,
    screen_source: Option<u32>,
    cameras: Vec<CameraChoice>,
    screens: Vec<ScreenChoice>,
    local_preview: Option<Arc<RenderImage>>,
    tiles: BTreeMap<String, VideoTile>,
    focus: Option<VideoFocus>,
    picker_open: bool,
    generation: u64,
}

impl VideoModel {
    /// Creates an empty model. Video starts hidden until a feature flag enables it.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enables or disables the video surface. Disabling clears all video state.
    pub fn set_supported(&mut self, supported: bool) {
        self.supported = supported;
        if supported {
            if !self.is_active() {
                self.status = VideoStatus::Idle;
            }
        } else {
            self.clear();
        }
    }

    /// Whether the nest advertises video and a supported codec.
    pub fn is_supported(&self) -> bool {
        self.supported
    }

    /// The current local video status.
    pub fn status(&self) -> &VideoStatus {
        &self.status
    }

    /// Sets the local status.
    pub fn set_status(&mut self, status: VideoStatus) {
        self.status = status;
    }

    /// Whether the local camera is on.
    pub fn camera_enabled(&self) -> bool {
        self.camera_enabled
    }

    /// Whether the local screen share is on.
    pub fn screen_enabled(&self) -> bool {
        self.screen_enabled
    }

    /// Whether a local camera or screen source is on.
    pub fn is_active(&self) -> bool {
        self.camera_enabled || self.screen_enabled
    }

    /// Replaces the selectable devices and keeps a valid selection.
    pub fn set_devices(&mut self, cameras: Vec<CameraChoice>, screens: Vec<ScreenChoice>) {
        if self
            .camera_device
            .as_ref()
            .is_some_and(|id| !cameras.iter().any(|camera| &camera.id == id))
        {
            self.camera_device = None;
        }
        if self
            .screen_source
            .is_some_and(|id| !screens.iter().any(|screen| screen.id == id))
        {
            self.screen_source = None;
        }
        self.cameras = cameras;
        self.screens = screens;
    }

    /// The selectable cameras.
    pub fn cameras(&self) -> &[CameraChoice] {
        &self.cameras
    }

    /// The selectable screens.
    pub fn screens(&self) -> &[ScreenChoice] {
        &self.screens
    }

    /// The selected camera device ID.
    pub fn camera_device(&self) -> Option<&str> {
        self.camera_device.as_deref()
    }

    /// The selected screen source ID.
    pub fn screen_source(&self) -> Option<u32> {
        self.screen_source
    }

    /// Selects a camera by device ID.
    pub fn select_camera(&mut self, device_id: impl Into<String>) {
        self.camera_device = Some(device_id.into());
    }

    /// Selects a screen by backend ID.
    pub fn select_screen(&mut self, source_id: u32) {
        self.screen_source = Some(source_id);
    }

    /// Turns the camera on or off. Enabling selects the first camera when none
    /// is selected.
    pub fn set_camera_enabled(&mut self, enabled: bool) {
        self.camera_enabled = enabled && self.supported;
        if self.camera_enabled {
            if self.camera_device.is_none() {
                self.camera_device = self.cameras.first().map(|camera| camera.id.clone());
            }
            self.status = if self.screen_enabled {
                VideoStatus::Live
            } else {
                VideoStatus::Starting
            };
        } else if !self.screen_enabled {
            self.clear_local_preview();
            if matches!(self.status, VideoStatus::Starting | VideoStatus::Live) {
                self.status = VideoStatus::Idle;
            }
        }
    }

    /// Turns the screen share on or off. Enabling selects the primary screen
    /// when none is selected.
    pub fn set_screen_enabled(&mut self, enabled: bool) {
        self.screen_enabled = enabled && self.supported;
        if self.screen_enabled {
            if self.screen_source.is_none() {
                self.screen_source = self
                    .screens
                    .iter()
                    .find(|screen| screen.primary)
                    .or_else(|| self.screens.first())
                    .map(|screen| screen.id);
            }
            self.status = if self.camera_enabled {
                VideoStatus::Live
            } else {
                VideoStatus::Starting
            };
        } else if !self.camera_enabled {
            self.clear_local_preview();
            if matches!(self.status, VideoStatus::Starting | VideoStatus::Live) {
                self.status = VideoStatus::Idle;
            }
        }
    }

    /// Marks the local source live after the first frame or a successful start.
    pub fn mark_live(&mut self) {
        if self.is_active() {
            self.status = VideoStatus::Live;
        }
    }

    /// Stores a local preview frame.
    pub fn set_local_preview(&mut self, frame: Arc<RenderImage>) {
        self.local_preview = Some(frame);
        self.mark_live();
    }

    /// Clears the local preview and any local focus.
    pub fn clear_local_preview(&mut self) {
        self.local_preview = None;
        if matches!(self.focus, Some(VideoFocus::Local)) {
            self.focus = None;
        }
    }

    /// The last local preview frame.
    pub fn local_preview(&self) -> Option<&Arc<RenderImage>> {
        self.local_preview.as_ref()
    }

    /// The stream currently shown in the large preview.
    pub fn focus(&self) -> Option<&VideoFocus> {
        self.focus.as_ref()
    }

    /// Whether one remote track is focused.
    pub fn is_tile_focused(&self, track_id: &str) -> bool {
        matches!(self.focus, Some(VideoFocus::Remote(ref id)) if id == track_id)
    }

    /// Focuses the local preview, or clears focus when it is already focused.
    pub fn toggle_local_focus(&mut self) {
        if matches!(self.focus, Some(VideoFocus::Local)) {
            self.focus = None;
        } else if self.local_preview.is_some() {
            self.focus = Some(VideoFocus::Local);
        }
    }

    /// Focuses one remote tile, or clears focus when it is already focused.
    pub fn toggle_tile_focus(&mut self, track_id: &str) {
        if self.is_tile_focused(track_id) {
            self.focus = None;
        } else if self.tiles.contains_key(track_id) {
            self.focus = Some(VideoFocus::Remote(track_id.to_owned()));
        }
    }

    /// Restores the tile grid.
    pub fn clear_focus(&mut self) {
        self.focus = None;
    }

    /// Records a local failure, stopping both local sources but keeping remote
    /// tiles visible.
    pub fn fail(&mut self, message: impl Into<String>) {
        self.camera_enabled = false;
        self.screen_enabled = false;
        self.clear_local_preview();
        self.status = VideoStatus::error(message);
    }

    /// Stops the camera after a camera-specific failure.
    pub fn fail_camera(&mut self, message: impl Into<String>) {
        self.camera_enabled = false;
        if !self.screen_enabled {
            self.clear_local_preview();
        }
        self.status = VideoStatus::error(message);
    }

    /// Stops the screen share after a screen-specific failure.
    pub fn fail_screen(&mut self, message: impl Into<String>) {
        self.screen_enabled = false;
        if !self.camera_enabled {
            self.clear_local_preview();
        }
        self.status = VideoStatus::error(message);
    }

    /// Applies authoritative self flags from `voice.state`.
    pub fn set_self_flags(&mut self, self_video: bool, self_stream: bool) {
        let video_changed = self.camera_enabled != self_video;
        let stream_changed = self.screen_enabled != self_stream;
        self.camera_enabled = self_video && self.supported;
        self.screen_enabled = self_stream && self.supported;
        if video_changed || stream_changed {
            if !self.is_active() {
                self.clear_local_preview();
            }
            if self.is_active() {
                self.status = VideoStatus::Starting;
            } else if matches!(self.status, VideoStatus::Starting | VideoStatus::Live) {
                self.status = VideoStatus::Idle;
            }
        }
    }

    /// Inserts or replaces one remote tile and bumps its generation.
    pub fn upsert_tile(
        &mut self,
        track_id: impl Into<String>,
        user_id: impl Into<String>,
        display_name: impl Into<String>,
        width: u32,
        height: u32,
        frame: Arc<RenderImage>,
    ) {
        let track_id = track_id.into();
        self.generation = self.generation.wrapping_add(1);
        self.tiles.insert(
            track_id.clone(),
            VideoTile {
                user_id: user_id.into(),
                display_name: display_name.into(),
                track_id,
                width,
                height,
                frame,
                generation: self.generation,
            },
        );
    }

    /// Removes one remote tile and drops focus when it was the large preview.
    pub fn remove_tile(&mut self, track_id: &str) {
        self.tiles.remove(track_id);
        if self.is_tile_focused(track_id) {
            self.focus = None;
        }
    }

    /// Removes every tile for a publisher and returns the removed track IDs.
    pub fn remove_user_tiles(&mut self, user_id: &str) -> Vec<String> {
        let removed: Vec<String> = self
            .tiles
            .values()
            .filter(|tile| tile.user_id == user_id)
            .map(|tile| tile.track_id.clone())
            .collect();
        for track_id in &removed {
            self.tiles.remove(track_id);
        }
        if matches!(&self.focus, Some(VideoFocus::Remote(id)) if removed.contains(id)) {
            self.focus = None;
        }
        removed
    }

    /// Refreshes display names from the member list.
    pub fn refresh_names(&mut self, names: &BTreeMap<String, String>) {
        for tile in self.tiles.values_mut() {
            if let Some(name) = names.get(&tile.user_id) {
                tile.display_name = name.clone();
            }
        }
    }

    /// The remote tiles in track-ID order.
    pub fn tiles(&self) -> impl Iterator<Item = &VideoTile> {
        self.tiles.values()
    }

    /// The number of remote tiles.
    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// One remote tile by track ID.
    pub fn tile(&self, track_id: &str) -> Option<&VideoTile> {
        self.tiles.get(track_id)
    }

    /// Whether the source picker is open.
    pub fn is_picker_open(&self) -> bool {
        self.picker_open
    }

    /// Opens the source picker when video is supported.
    pub fn open_picker(&mut self) {
        if self.supported {
            self.picker_open = true;
        }
    }

    /// Closes the source picker.
    pub fn close_picker(&mut self) {
        self.picker_open = false;
    }

    /// Clears local and remote video state. Devices and support stay as they are.
    pub fn end_session(&mut self) {
        self.camera_enabled = false;
        self.screen_enabled = false;
        self.local_preview = None;
        self.tiles.clear();
        self.focus = None;
        self.picker_open = false;
        self.status = VideoStatus::Idle;
    }

    /// Clears every video field, including devices, and hides the surface.
    pub fn clear(&mut self) {
        self.status = VideoStatus::Idle;
        self.camera_enabled = false;
        self.screen_enabled = false;
        self.camera_device = None;
        self.screen_source = None;
        self.cameras.clear();
        self.screens.clear();
        self.local_preview = None;
        self.tiles.clear();
        self.focus = None;
        self.picker_open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> Arc<RenderImage> {
        render_image(
            2,
            2,
            &[
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 1, 2, 3, 255,
            ],
        )
        .expect("image")
    }

    fn devices(model: &mut VideoModel) {
        model.set_devices(
            vec![
                CameraChoice {
                    id: "camera-0".to_owned(),
                    name: "Built-in".to_owned(),
                },
                CameraChoice {
                    id: "camera-1".to_owned(),
                    name: "USB".to_owned(),
                },
            ],
            vec![
                ScreenChoice {
                    id: 1,
                    name: "Display".to_owned(),
                    width: 1920,
                    height: 1080,
                    primary: true,
                },
                ScreenChoice {
                    id: 2,
                    name: "Side".to_owned(),
                    width: 1280,
                    height: 720,
                    primary: false,
                },
            ],
        );
    }

    #[test]
    fn render_image_swaps_rgba_to_bgra() {
        let rendered = render_image(1, 1, &[255, 0, 0, 255]).expect("image");
        assert_eq!(rendered.as_bytes(0).expect("bytes"), &[0, 0, 255, 255]);
        assert!(render_image(0, 1, &[]).is_none());
        assert!(render_image(2, 2, &[0; 15]).is_none());
    }

    #[test]
    fn unsupported_clears_state_and_cannot_enable() {
        let mut model = VideoModel::new();
        devices(&mut model);
        model.set_supported(false);
        assert!(!model.is_supported());
        assert!(model.cameras().is_empty());
        assert!(model.screens().is_empty());
        model.set_camera_enabled(true);
        model.set_screen_enabled(true);
        assert!(!model.camera_enabled());
        assert!(!model.screen_enabled());

        model.set_supported(true);
        devices(&mut model);
        model.set_camera_enabled(true);
        assert!(model.camera_enabled());
        assert_eq!(model.camera_device(), Some("camera-0"));
    }

    #[test]
    fn enabling_screen_selects_the_primary_source() {
        let mut model = VideoModel::new();
        model.set_supported(true);
        devices(&mut model);
        model.set_screen_enabled(true);
        assert_eq!(model.screen_source(), Some(1));
        assert_eq!(model.status(), &VideoStatus::Starting);
        model.set_local_preview(image());
        assert_eq!(model.status(), &VideoStatus::Live);
    }

    #[test]
    fn device_refresh_drops_stale_selections() {
        let mut model = VideoModel::new();
        model.set_supported(true);
        devices(&mut model);
        model.select_camera("camera-1");
        model.select_screen(2);
        model.set_devices(
            vec![CameraChoice {
                id: "camera-0".to_owned(),
                name: "Built-in".to_owned(),
            }],
            vec![ScreenChoice {
                id: 1,
                name: "Display".to_owned(),
                width: 1920,
                height: 1080,
                primary: true,
            }],
        );
        assert_eq!(model.camera_device(), None);
        assert_eq!(model.screen_source(), None);
    }

    #[test]
    fn tiles_upsert_remove_and_refresh_names() {
        let mut model = VideoModel::new();
        model.upsert_tile("video-a-1", "user-a", "User A", 320, 180, image());
        model.upsert_tile("video-b-1", "user-b", "User B", 320, 180, image());
        assert_eq!(model.tile_count(), 2);
        let generation = model.tile("video-a-1").expect("tile").generation;
        model.upsert_tile("video-a-1", "user-a", "User A", 320, 180, image());
        assert!(model.tile("video-a-1").expect("tile").generation > generation);

        let mut names = BTreeMap::new();
        names.insert("user-a".to_owned(), "Ada".to_owned());
        model.refresh_names(&names);
        assert_eq!(model.tile("video-a-1").expect("tile").display_name, "Ada");

        assert_eq!(model.remove_user_tiles("user-b"), vec!["video-b-1"]);
        assert_eq!(model.tile_count(), 1);
        model.remove_tile("video-a-1");
        assert_eq!(model.tile_count(), 0);
    }

    #[test]
    fn large_preview_focus_tracks_local_and_remote_streams() {
        let mut model = VideoModel::new();
        model.set_supported(true);
        devices(&mut model);
        model.set_camera_enabled(true);
        model.set_local_preview(image());
        model.toggle_local_focus();
        assert_eq!(model.focus(), Some(&VideoFocus::Local));
        model.toggle_local_focus();
        assert!(model.focus().is_none());

        model.upsert_tile("video-a-1", "user-a", "User A", 320, 180, image());
        model.toggle_tile_focus("video-a-1");
        assert!(model.is_tile_focused("video-a-1"));
        model.remove_tile("video-a-1");
        assert!(model.focus().is_none());

        model.set_local_preview(image());
        model.toggle_local_focus();
        model.clear_local_preview();
        assert!(model.focus().is_none());
    }

    #[test]
    fn failure_stops_local_video_but_keeps_remote_tiles() {
        let mut model = VideoModel::new();
        model.set_supported(true);
        devices(&mut model);
        model.set_camera_enabled(true);
        model.upsert_tile("video-a-1", "user-a", "User A", 320, 180, image());
        model.fail("Camera permission was denied.");
        assert!(!model.camera_enabled());
        assert!(matches!(model.status(), VideoStatus::Error { .. }));
        assert_eq!(model.tile_count(), 1);
    }

    #[test]
    fn self_flags_are_authoritative_and_clear_the_preview() {
        let mut model = VideoModel::new();
        model.set_supported(true);
        devices(&mut model);
        model.set_camera_enabled(true);
        model.set_local_preview(image());
        model.set_self_flags(false, false);
        assert!(!model.camera_enabled());
        assert!(model.local_preview().is_none());
        model.set_self_flags(true, false);
        assert!(model.camera_enabled());
    }

    #[test]
    fn source_failures_stop_only_that_source() {
        let mut model = VideoModel::new();
        model.set_supported(true);
        devices(&mut model);
        model.set_camera_enabled(true);
        model.set_screen_enabled(true);
        model.fail_camera("Camera permission was denied.");
        assert!(!model.camera_enabled());
        assert!(model.screen_enabled());
        assert!(matches!(model.status(), VideoStatus::Error { .. }));
    }

    #[test]
    fn picker_opens_only_when_supported() {
        let mut model = VideoModel::new();
        model.open_picker();
        assert!(!model.is_picker_open());
        model.set_supported(true);
        model.open_picker();
        assert!(model.is_picker_open());
        model.close_picker();
        assert!(!model.is_picker_open());
    }

    #[test]
    fn end_session_clears_video_but_keeps_devices() {
        let mut model = VideoModel::new();
        model.set_supported(true);
        devices(&mut model);
        model.set_camera_enabled(true);
        model.set_local_preview(image());
        model.upsert_tile("video-a-1", "user-a", "User A", 320, 180, image());
        model.end_session();
        assert!(!model.is_active());
        assert!(model.local_preview().is_none());
        assert_eq!(model.tile_count(), 0);
        assert_eq!(model.cameras().len(), 2);
        assert_eq!(model.screens().len(), 2);
    }
}
