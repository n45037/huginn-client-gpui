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

//! Validated RGBA and I420 video frames.
//!
//! Capture backends produce RGBA; the WebRTC track uses tightly packed I420.
//! Frames are validated at construction so a bad device or decoder cannot make
//! the rest of the pipeline index outside its buffer.

use image::{
    imageops::{replace, resize, FilterType},
    Rgba, RgbaImage,
};

use crate::MediaError;

/// The largest frame dimension accepted from a capture backend or decoder.
pub const MAX_DIMENSION: u32 = 16_383;

/// The largest number of pixels accepted in one frame.
pub const MAX_PIXELS: u64 = 7680 * 4320;

/// One tightly packed RGBA8 frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoFrame {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl VideoFrame {
    /// Validates and creates an RGBA8 frame.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, MediaError> {
        if width == 0
            || height == 0
            || width > MAX_DIMENSION
            || height > MAX_DIMENSION
            || u64::from(width) * u64::from(height) > MAX_PIXELS
        {
            return Err(MediaError::InvalidFrame);
        }
        let expected = usize::try_from(width)
            .ok()
            .and_then(|width| {
                usize::try_from(height)
                    .ok()
                    .and_then(|height| width.checked_mul(height))
            })
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(MediaError::InvalidFrame)?;
        if rgba.len() != expected {
            return Err(MediaError::InvalidFrame);
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    /// A black frame of the requested size.
    pub fn black(width: u32, height: u32) -> Result<Self, MediaError> {
        let len = usize::try_from(width)
            .ok()
            .and_then(|width| {
                usize::try_from(height)
                    .ok()
                    .and_then(|height| width.checked_mul(height))
            })
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(MediaError::InvalidFrame)?;
        let mut rgba = vec![0u8; len];
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Self::new(width, height, rgba)
    }

    /// Frame width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Frame height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Tightly packed RGBA bytes.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Copies the RGBA bytes out of the frame.
    pub fn into_rgba(self) -> Vec<u8> {
        self.rgba
    }

    /// Whether the frame has no pixels.
    pub fn is_empty(&self) -> bool {
        self.rgba.is_empty()
    }

    /// Scales the frame to fit inside `max_width` x `max_height`, preserving
    /// aspect ratio. Smaller frames are returned unchanged; this never
    /// upscales.
    pub fn fit_within(&self, max_width: u32, max_height: u32) -> Result<Self, MediaError> {
        if max_width == 0 || max_height == 0 {
            return Err(MediaError::InvalidFrame);
        }
        if self.width <= max_width && self.height <= max_height {
            return Ok(self.clone());
        }
        let scale = (f64::from(max_width) / f64::from(self.width))
            .min(f64::from(max_height) / f64::from(self.height));
        let width = ((f64::from(self.width) * scale).round() as u32).max(1);
        let height = ((f64::from(self.height) * scale).round() as u32).max(1);
        self.resize_to(width, height)
    }

    /// Scales the frame into exactly `width` x `height`, preserving aspect
    /// ratio and adding black bars when the aspect ratios differ.
    pub fn letterbox(&self, width: u32, height: u32) -> Result<Self, MediaError> {
        if width == 0
            || height == 0
            || width > MAX_DIMENSION
            || height > MAX_DIMENSION
            || u64::from(width) * u64::from(height) > MAX_PIXELS
        {
            return Err(MediaError::InvalidFrame);
        }
        if self.width == width && self.height == height {
            return Ok(self.clone());
        }
        let scale = (f64::from(width) / f64::from(self.width))
            .min(f64::from(height) / f64::from(self.height));
        let scaled_width = ((f64::from(self.width) * scale).round() as u32).max(1);
        let scaled_height = ((f64::from(self.height) * scale).round() as u32).max(1);
        let scaled = self.resize_to(scaled_width, scaled_height)?;
        let source = rgba_image(&scaled)?;
        let mut canvas = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 255]));
        let x = i64::from(width.saturating_sub(scaled_width)) / 2;
        let y = i64::from(height.saturating_sub(scaled_height)) / 2;
        replace(&mut canvas, &source, x, y);
        Self::new(width, height, canvas.into_raw())
    }

    fn resize_to(&self, width: u32, height: u32) -> Result<Self, MediaError> {
        let source = rgba_image(self)?;
        let resized = resize(&source, width, height, FilterType::Triangle);
        Self::new(width, height, resized.into_raw())
    }

    /// Converts the frame to tightly packed I420 (Y, then U, then V).
    pub fn to_i420(&self) -> I420Frame {
        I420Frame::from_rgba(self)
    }
}

/// One tightly packed I420 frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct I420Frame {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl I420Frame {
    /// Wraps a tightly packed I420 buffer, returning `None` when it is too
    /// short for the stated dimensions.
    pub fn new(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
            return None;
        }
        let width = usize::try_from(width).ok()?;
        let height = usize::try_from(height).ok()?;
        let chroma_width = width.div_ceil(2);
        let chroma_height = height.div_ceil(2);
        let expected = width
            .checked_mul(height)?
            .checked_add(chroma_width.checked_mul(chroma_height)?.checked_mul(2)?)?;
        if data.len() < expected {
            return None;
        }
        Some(Self {
            width: u32::try_from(width).ok()?,
            height: u32::try_from(height).ok()?,
            data,
        })
    }

    /// Frame width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Frame height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Tightly packed I420 bytes.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Converts tightly packed I420 to RGBA8.
    pub fn to_rgba(&self) -> Result<VideoFrame, MediaError> {
        let width = usize::try_from(self.width).map_err(|_| MediaError::InvalidFrame)?;
        let height = usize::try_from(self.height).map_err(|_| MediaError::InvalidFrame)?;
        let chroma_width = width.div_ceil(2);
        let chroma_height = height.div_ceil(2);
        let y_len = width * height;
        let chroma_len = chroma_width * chroma_height;
        if self.data.len() < y_len + 2 * chroma_len {
            return Err(MediaError::InvalidFrame);
        }
        let y_plane = &self.data[..y_len];
        let u_plane = &self.data[y_len..y_len + chroma_len];
        let v_plane = &self.data[y_len + chroma_len..y_len + 2 * chroma_len];
        let mut rgba = vec![0u8; y_len * 4];
        for row in 0..height {
            for column in 0..width {
                let y = i32::from(y_plane[row * width + column]) - 16;
                let u = i32::from(u_plane[(row / 2) * chroma_width + column / 2]) - 128;
                let v = i32::from(v_plane[(row / 2) * chroma_width + column / 2]) - 128;
                let r = ((298 * y + 409 * v + 128) >> 8).clamp(0, 255) as u8;
                let g = ((298 * y - 100 * u - 208 * v + 128) >> 8).clamp(0, 255) as u8;
                let b = ((298 * y + 516 * u + 128) >> 8).clamp(0, 255) as u8;
                let offset = (row * width + column) * 4;
                rgba[offset] = r;
                rgba[offset + 1] = g;
                rgba[offset + 2] = b;
                rgba[offset + 3] = 255;
            }
        }
        VideoFrame::new(self.width, self.height, rgba)
    }

    fn from_rgba(frame: &VideoFrame) -> Self {
        let width = frame.width as usize;
        let height = frame.height as usize;
        let chroma_width = width.div_ceil(2);
        let chroma_height = height.div_ceil(2);
        let y_len = width * height;
        let chroma_len = chroma_width * chroma_height;
        let mut data = vec![0u8; y_len + 2 * chroma_len];
        let rgba = &frame.rgba;

        for row in 0..height {
            for column in 0..width {
                let offset = (row * width + column) * 4;
                let r = i32::from(rgba[offset]);
                let g = i32::from(rgba[offset + 1]);
                let b = i32::from(rgba[offset + 2]);
                data[row * width + column] =
                    (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16).clamp(0, 255) as u8;
            }
        }

        for chroma_row in 0..chroma_height {
            for chroma_column in 0..chroma_width {
                let mut u_sum = 0i32;
                let mut v_sum = 0i32;
                let mut count = 0i32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let row = chroma_row * 2 + dy;
                        let column = chroma_column * 2 + dx;
                        if row >= height || column >= width {
                            continue;
                        }
                        let offset = (row * width + column) * 4;
                        let r = i32::from(rgba[offset]);
                        let g = i32::from(rgba[offset + 1]);
                        let b = i32::from(rgba[offset + 2]);
                        u_sum += ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
                        v_sum += ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
                        count += 1;
                    }
                }
                let index = chroma_row * chroma_width + chroma_column;
                data[y_len + index] = (u_sum / count).clamp(0, 255) as u8;
                data[y_len + chroma_len + index] = (v_sum / count).clamp(0, 255) as u8;
            }
        }

        Self {
            width: frame.width,
            height: frame.height,
            data,
        }
    }
}

fn rgba_image(frame: &VideoFrame) -> Result<RgbaImage, MediaError> {
    RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone())
        .ok_or(MediaError::InvalidFrame)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, color: [u8; 4]) -> VideoFrame {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            rgba.extend_from_slice(&color);
        }
        VideoFrame::new(width, height, rgba).expect("frame")
    }

    #[test]
    fn invalid_frames_are_rejected() {
        assert!(VideoFrame::new(0, 10, Vec::new()).is_err());
        assert!(VideoFrame::new(10, 0, Vec::new()).is_err());
        assert!(VideoFrame::new(2, 2, vec![0; 15]).is_err());
        assert!(VideoFrame::new(2, 2, vec![0; 16]).is_ok());
        assert!(VideoFrame::new(MAX_DIMENSION + 1, 1, Vec::new()).is_err());
    }

    #[test]
    fn black_frame_has_opaque_pixels() {
        let frame = VideoFrame::black(3, 2).expect("black");
        assert_eq!(frame.rgba().len(), 3 * 2 * 4);
        assert!(frame
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn i420_round_trip_preserves_solid_colors() {
        for color in [
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
        ] {
            let frame = solid(16, 16, color);
            let decoded = frame.to_i420().to_rgba().expect("rgba");
            let pixel = &decoded.rgba()[..4];
            for (actual, expected) in pixel.iter().zip(color.iter()) {
                let difference = i32::from(*actual) - i32::from(*expected);
                assert!(difference.abs() <= 4, "color {color:?} became {pixel:?}");
            }
        }
    }

    #[test]
    fn odd_dimensions_round_trip() {
        let frame = solid(7, 5, [20, 40, 200, 255]);
        let decoded = frame.to_i420().to_rgba().expect("rgba");
        assert_eq!(decoded.width(), 7);
        assert_eq!(decoded.height(), 5);
        assert_eq!(decoded.rgba().len(), 7 * 5 * 4);
    }

    #[test]
    fn letterbox_preserves_aspect_and_adds_bars() {
        let frame = solid(4, 2, [255, 0, 0, 255]);
        let padded = frame.letterbox(4, 4).expect("letterbox");
        assert_eq!(padded.width(), 4);
        assert_eq!(padded.height(), 4);
        assert_eq!(&padded.rgba()[..4], &[0, 0, 0, 255]);
        let middle = 2 * 4 * 4;
        assert_eq!(&padded.rgba()[middle..middle + 3], &[255, 0, 0]);
    }

    #[test]
    fn fit_within_never_upscales() {
        let frame = solid(8, 4, [1, 2, 3, 255]);
        let same = frame.fit_within(16, 16).expect("same");
        assert_eq!(same.width(), 8);
        assert_eq!(same.height(), 4);
        let smaller = frame.fit_within(4, 4).expect("smaller");
        assert_eq!(smaller.width(), 4);
        assert_eq!(smaller.height(), 2);
    }

    #[test]
    fn i420_rejects_short_buffers() {
        assert!(I420Frame::new(4, 4, vec![0; 23]).is_none());
        assert!(I420Frame::new(4, 4, vec![0; 24]).is_some());
    }
}
