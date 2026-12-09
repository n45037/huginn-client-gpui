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

//! Klipy adapter for the native GIF API.
//!
//! Klipy returns nested `file.{hd,md,sm}.{gif,jpg}` renditions. The client
//! stores only one full media URL, one static preview URL, and dimensions.

use serde::Deserialize;
use serde_json::Value;

use crate::{
    error::GifError,
    model::{bounded_text, GifItem, GifPage, GifProvider},
};

#[derive(Deserialize)]
struct KlipyEnvelope {
    data: KlipyPayload,
}

#[derive(Deserialize)]
struct KlipyPayload {
    data: Vec<KlipyItem>,
    #[serde(default)]
    current_page: Option<u32>,
    #[serde(default)]
    has_next: Option<bool>,
}

#[derive(Deserialize)]
struct KlipyItem {
    id: Value,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    file: Option<KlipyFile>,
}

#[derive(Deserialize)]
struct KlipyFile {
    #[serde(default)]
    hd: Option<KlipyRendition>,
    #[serde(default)]
    md: Option<KlipyRendition>,
    #[serde(default)]
    sm: Option<KlipyRendition>,
}

#[derive(Deserialize)]
struct KlipyRendition {
    #[serde(default)]
    gif: Option<KlipyMedia>,
    #[serde(default)]
    jpg: Option<KlipyMedia>,
}

#[derive(Deserialize)]
struct KlipyMedia {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
}

pub(crate) fn parse(body: &[u8]) -> Result<GifPage, GifError> {
    let envelope: KlipyEnvelope =
        serde_json::from_slice(body).map_err(|_| GifError::InvalidResponse)?;
    let mut items = Vec::with_capacity(envelope.data.data.len());
    for item in envelope.data.data {
        if let Some(item) = convert(item) {
            items.push(item);
        }
    }
    let page = envelope.data.current_page.unwrap_or(1);
    let next = if envelope.data.has_next.unwrap_or(false) {
        Some(page.saturating_add(1).to_string())
    } else {
        None
    };
    Ok(GifPage { items, next })
}

fn convert(item: KlipyItem) -> Option<GifItem> {
    let provider_id = value_to_id(&item.id)?;
    let file = item.file?;
    let full = file
        .md
        .as_ref()
        .and_then(|value| value.gif.as_ref())
        .or_else(|| file.hd.as_ref().and_then(|value| value.gif.as_ref()))
        .or_else(|| file.sm.as_ref().and_then(|value| value.gif.as_ref()))?;
    let preview = file
        .md
        .as_ref()
        .and_then(|value| value.jpg.as_ref())
        .or_else(|| file.sm.as_ref().and_then(|value| value.jpg.as_ref()))
        .or_else(|| file.hd.as_ref().and_then(|value| value.jpg.as_ref()))?;
    let url = full.url.as_deref()?;
    let preview_url = preview.url.as_deref()?;
    let width = full.width?;
    let height = full.height?;
    let title = item
        .title
        .or(item.slug)
        .and_then(|value| bounded_text(&value, 256));
    GifItem::new(
        GifProvider::Klipy,
        provider_id,
        title,
        url,
        preview_url,
        width,
        height,
        None,
    )
    .ok()
}

fn value_to_id(value: &Value) -> Option<String> {
    match value {
        Value::String(value) if !value.trim().is_empty() => Some(value.trim().to_owned()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(media_url: &str, preview_url: &str) -> serde_json::Value {
        serde_json::json!({
            "result": true,
            "data": {
                "current_page": 2,
                "per_page": 24,
                "has_next": true,
                "data": [{
                    "id": 8041071659142944u64,
                    "slug": "hello-hi-662",
                    "title": "Hello",
                    "file": {
                        "md": {
                            "gif": {
                                "url": media_url,
                                "width": 498,
                                "height": 270,
                                "size": 3721260
                            },
                            "jpg": {
                                "url": preview_url,
                                "width": 498,
                                "height": 270
                            }
                        },
                        "hd": {
                            "gif": {
                                "url": "https://static.klipy.example.test/hd.gif",
                                "width": 640,
                                "height": 360
                            }
                        }
                    }
                }, {
                    "id": "second",
                    "file": {
                        "sm": {
                            "gif": {
                                "url": "https://static.klipy.example.test/sm.gif",
                                "width": 220,
                                "height": 220
                            },
                            "jpg": {
                                "url": "https://static.klipy.example.test/sm.jpg",
                                "width": 220,
                                "height": 220
                            }
                        }
                    }
                }]
            }
        })
    }

    #[test]
    fn native_payload_maps_full_media_and_static_preview() {
        let body = serde_json::to_vec(&payload(
            "https://static.klipy.example.test/md.gif",
            "https://static.klipy.example.test/md.jpg",
        ))
        .expect("json");
        let page = parse(&body).expect("page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.next.as_deref(), Some("3"));
        let item = &page.items[0];
        assert_eq!(item.provider, "klipy");
        assert_eq!(item.provider_id, "8041071659142944");
        assert_eq!(item.url, "https://static.klipy.example.test/md.gif");
        assert_eq!(item.preview_url, "https://static.klipy.example.test/md.jpg");
        assert_eq!((item.width, item.height), (498, 270));
        assert_eq!(item.title.as_deref(), Some("Hello"));
        assert_eq!(page.items[1].provider_id, "second");
    }

    #[test]
    fn insecure_media_is_skipped_not_stored() {
        let body = serde_json::to_vec(&payload(
            "http://static.klipy.example.test/md.gif",
            "https://static.klipy.example.test/md.jpg",
        ))
        .expect("json");
        let page = parse(&body).expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].provider_id, "second");
    }

    #[test]
    fn malformed_payloads_are_rejected() {
        assert_eq!(parse(b"not json"), Err(GifError::InvalidResponse));
        assert_eq!(parse(b"{\"data\":[]}"), Err(GifError::InvalidResponse));
    }
}
