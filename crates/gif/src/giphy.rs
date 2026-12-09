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

//! Giphy adapter for the native GIF API.

use serde::Deserialize;

use crate::{
    error::GifError,
    model::{bounded_text, GifItem, GifPage, GifProvider, GifRequest},
};

#[derive(Deserialize)]
struct GiphyEnvelope {
    data: Vec<GiphyItem>,
    #[serde(default)]
    pagination: Option<GiphyPagination>,
}

#[derive(Deserialize)]
struct GiphyItem {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    rating: Option<String>,
    #[serde(default)]
    images: Option<GiphyImages>,
}

#[derive(Deserialize, Default)]
struct GiphyImages {
    #[serde(default)]
    original: Option<GiphyImage>,
    #[serde(default)]
    downsized: Option<GiphyImage>,
    #[serde(default)]
    fixed_height: Option<GiphyImage>,
    #[serde(default)]
    fixed_height_still: Option<GiphyImage>,
    #[serde(default)]
    downsized_still: Option<GiphyImage>,
    #[serde(default)]
    preview_gif: Option<GiphyImage>,
}

#[derive(Deserialize)]
struct GiphyImage {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    width: Option<String>,
    #[serde(default)]
    height: Option<String>,
}

#[derive(Deserialize)]
struct GiphyPagination {
    #[serde(default)]
    total_count: Option<u64>,
    #[serde(default)]
    count: Option<u64>,
    #[serde(default)]
    offset: Option<u64>,
}

pub(crate) fn parse(body: &[u8], request: &GifRequest) -> Result<GifPage, GifError> {
    let envelope: GiphyEnvelope =
        serde_json::from_slice(body).map_err(|_| GifError::InvalidResponse)?;
    let mut items = Vec::with_capacity(envelope.data.len());
    for item in envelope.data {
        if let Some(item) = convert(item) {
            items.push(item);
        }
    }

    let offset = request
        .cursor()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let next = envelope.pagination.and_then(|pagination| {
        let total = pagination.total_count?;
        let current = pagination.offset.unwrap_or(offset);
        let count = pagination.count.unwrap_or(items.len() as u64);
        let next = current.saturating_add(count);
        (next < total).then(|| next.to_string())
    });

    Ok(GifPage { items, next })
}

fn convert(item: GiphyItem) -> Option<GifItem> {
    let provider_id = item.id?.trim().to_owned();
    if provider_id.is_empty() {
        return None;
    }
    let images = item.images?;
    let full = images
        .downsized
        .as_ref()
        .or(images.fixed_height.as_ref())
        .or(images.original.as_ref())?;
    let preview = images
        .fixed_height_still
        .as_ref()
        .or(images.downsized_still.as_ref())
        .or(images.preview_gif.as_ref())?;
    let url = full.url.as_deref()?;
    let preview_url = preview.url.as_deref()?;
    let (width, height) = dimensions(full).or_else(|| dimensions(images.original.as_ref()?))?;
    let title = item
        .title
        .and_then(|value| bounded_text(&value, 256))
        .or_else(|| {
            images
                .original
                .as_ref()
                .and_then(|value| value.url.as_deref())
                .map(|_| "GIF".to_owned())
        });
    let rating = item.rating.and_then(|value| bounded_text(&value, 32));
    GifItem::new(
        GifProvider::Giphy,
        provider_id,
        title,
        url,
        preview_url,
        width,
        height,
        rating,
    )
    .ok()
}

fn dimensions(image: &GiphyImage) -> Option<(u32, u32)> {
    let width = image.width.as_deref()?.parse::<u32>().ok()?;
    let height = image.height.as_deref()?.parse::<u32>().ok()?;
    Some((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(media_url: &str, preview_url: &str) -> serde_json::Value {
        serde_json::json!({
            "data": [{
                "id": "abc123",
                "title": "Excited",
                "rating": "pg",
                "images": {
                    "original": {
                        "url": "https://media.giphy.example.test/original.gif",
                        "width": "480",
                        "height": "270"
                    },
                    "downsized": {
                        "url": media_url,
                        "width": "320",
                        "height": "180"
                    },
                    "fixed_height_still": {
                        "url": preview_url,
                        "width": "200",
                        "height": "112"
                    }
                }
            }],
            "pagination": {
                "total_count": 100,
                "count": 24,
                "offset": 24
            }
        })
    }

    #[test]
    fn native_payload_maps_media_preview_and_pagination() {
        let body = serde_json::to_vec(&payload(
            "https://media.giphy.example.test/downsized.gif",
            "https://media.giphy.example.test/still.webp",
        ))
        .expect("json");
        let page = parse(&body, &GifRequest::search("hello").with_cursor("24")).expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.next.as_deref(), Some("48"));
        let item = &page.items[0];
        assert_eq!(item.provider, "giphy");
        assert_eq!(item.provider_id, "abc123");
        assert_eq!(item.url, "https://media.giphy.example.test/downsized.gif");
        assert_eq!(
            item.preview_url,
            "https://media.giphy.example.test/still.webp"
        );
        assert_eq!((item.width, item.height), (320, 180));
        assert_eq!(item.rating.as_deref(), Some("pg"));
    }

    #[test]
    fn insecure_media_is_skipped_not_stored() {
        let body = serde_json::to_vec(&payload(
            "http://media.giphy.example.test/downsized.gif",
            "https://media.giphy.example.test/still.webp",
        ))
        .expect("json");
        let page = parse(&body, &GifRequest::trending()).expect("page");
        assert!(page.items.is_empty());
    }

    #[test]
    fn malformed_payloads_are_rejected() {
        assert_eq!(
            parse(b"{}", &GifRequest::trending()),
            Err(GifError::InvalidResponse)
        );
        assert_eq!(
            parse(b"not json", &GifRequest::trending()),
            Err(GifError::InvalidResponse)
        );
    }
}
