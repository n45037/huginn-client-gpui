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

//! Provider-neutral GIF request and result types.
//!
//! The protocol only defines the `gif` message embed. Provider responses are
//! untrusted input: every media URL is HTTPS-only and every field is bounded
//! before it reaches the UI or a message create request.

use url::Url;

use crate::error::GifError;

/// A supported client-side GIF provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GifProvider {
    /// Klipy, the default provider.
    Klipy,
    /// Giphy, the fallback provider.
    Giphy,
}

impl GifProvider {
    /// Parses a configured provider name.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "klipy" => Some(Self::Klipy),
            "giphy" => Some(Self::Giphy),
            _ => None,
        }
    }

    /// The stable lowercase provider name stored in an embed.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Klipy => "klipy",
            Self::Giphy => "giphy",
        }
    }

    /// The provider display name.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Klipy => "KLIPY",
            Self::Giphy => "GIPHY",
        }
    }

    /// Required visible attribution for the picker.
    pub fn attribution(self) -> &'static str {
        match self {
            Self::Klipy => "Powered by KLIPY",
            Self::Giphy => "Powered by GIPHY",
        }
    }

    /// The required search placeholder for the picker.
    pub fn search_placeholder(self) -> &'static str {
        match self {
            Self::Klipy => "Search KLIPY",
            Self::Giphy => "Search GIPHY",
        }
    }
}

/// Which provider feed a request targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GifKind {
    /// Keyword search.
    Search,
    /// The provider's trending feed.
    Trending,
}

impl GifKind {
    /// The provider API path segment.
    pub(crate) fn path(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Trending => "trending",
        }
    }
}

/// One provider query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifRequest {
    kind: GifKind,
    query: String,
    cursor: Option<String>,
    limit: u8,
}

impl GifRequest {
    /// A keyword search.
    pub fn search(query: impl Into<String>) -> Self {
        Self {
            kind: GifKind::Search,
            query: query.into(),
            cursor: None,
            limit: 24,
        }
    }

    /// The trending feed.
    pub fn trending() -> Self {
        Self {
            kind: GifKind::Trending,
            query: String::new(),
            cursor: None,
            limit: 24,
        }
    }

    /// Sets an opaque provider page cursor.
    pub fn with_cursor(mut self, cursor: impl Into<String>) -> Self {
        self.cursor = Some(cursor.into());
        self
    }

    /// Sets the page size. Providers accept 8 to 50 items.
    pub fn with_limit(mut self, limit: u8) -> Self {
        self.limit = limit;
        self
    }

    /// The feed kind.
    pub fn kind(&self) -> GifKind {
        self.kind
    }

    /// The raw search query.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The opaque cursor, when paging.
    pub fn cursor(&self) -> Option<&str> {
        self.cursor.as_deref()
    }

    /// The requested page size.
    pub fn limit(&self) -> u8 {
        self.limit
    }

    /// Rejects empty searches, control characters, and out-of-range pages.
    pub fn validate(&self) -> Result<(), GifError> {
        if !(8..=50).contains(&self.limit) {
            return Err(GifError::InvalidRequest("GIF page size must be 8 to 50"));
        }
        if self.kind == GifKind::Search {
            let query = self.query.trim();
            if query.is_empty() {
                return Err(GifError::InvalidRequest("GIF search needs a query"));
            }
            if query.chars().count() > 100 || query.chars().any(char::is_control) {
                return Err(GifError::InvalidRequest("GIF search query is invalid"));
            }
        }
        if let Some(cursor) = &self.cursor {
            if cursor.is_empty()
                || cursor.len() > 64
                || !cursor.chars().all(|value| value.is_ascii_digit())
            {
                return Err(GifError::InvalidRequest("GIF page cursor is invalid"));
            }
        }
        Ok(())
    }
}

/// One validated provider result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifItem {
    /// Provider name stored in the embed.
    pub provider: String,
    /// Provider-specific media identifier.
    pub provider_id: String,
    /// Accessible title or caption.
    pub title: Option<String>,
    /// HTTPS URL of the full media asset.
    pub url: String,
    /// HTTPS URL of a static preview image.
    pub preview_url: String,
    /// Pixel width.
    pub width: u32,
    /// Pixel height.
    pub height: u32,
    /// Provider content rating, when reported.
    pub rating: Option<String>,
}

impl GifItem {
    /// Validates and builds a result. Unsafe URLs are rejected, not repaired.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        provider: GifProvider,
        provider_id: impl Into<String>,
        title: Option<String>,
        url: &str,
        preview_url: &str,
        width: u32,
        height: u32,
        rating: Option<String>,
    ) -> Result<Self, GifError> {
        let provider_id = provider_id.into();
        if !(1..=128).contains(&provider_id.len()) {
            return Err(GifError::InvalidResponse);
        }
        let url = https_media_url(url).ok_or(GifError::InvalidResponse)?;
        let preview_url = https_media_url(preview_url).ok_or(GifError::InvalidResponse)?;
        if !(1..=20_000).contains(&width) || !(1..=20_000).contains(&height) {
            return Err(GifError::InvalidResponse);
        }
        Ok(Self {
            provider: provider.as_str().to_owned(),
            provider_id,
            title: title.and_then(|value| bounded_text(&value, 256)),
            url,
            preview_url,
            width,
            height,
            rating: rating.and_then(|value| bounded_text(&value, 32)),
        })
    }
}

/// One validated provider page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GifPage {
    /// Results in the provider's order.
    pub items: Vec<GifItem>,
    /// Opaque cursor for the next page.
    pub next: Option<String>,
}

/// Trims and truncates text to a protocol field limit on a character boundary.
pub(crate) fn bounded_text(value: &str, max_chars: usize) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let text: String = trimmed.chars().take(max_chars).collect();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Accepts only absolute HTTPS URLs without credentials or a fragment.
pub(crate) fn https_media_url(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 2048 {
        return None;
    }
    let parsed = Url::parse(value).ok()?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    Some(parsed.to_string())
}

impl GifProvider {
    /// Whether a configured key is present and safe for a URL path.
    pub(crate) fn key_is_valid(self, key: &str) -> bool {
        if key.is_empty() {
            return false;
        }
        match self {
            Self::Klipy => key
                .chars()
                .all(|value| value.is_ascii_alphanumeric() || value == '-' || value == '_'),
            Self::Giphy => !key.chars().any(char::is_control),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_parse_and_carry_attribution() {
        assert_eq!(GifProvider::parse(" Klipy "), Some(GifProvider::Klipy));
        assert_eq!(GifProvider::parse("GIPHY"), Some(GifProvider::Giphy));
        assert_eq!(GifProvider::parse("tenor"), None);
        assert_eq!(GifProvider::Klipy.attribution(), "Powered by KLIPY");
        assert_eq!(GifProvider::Giphy.search_placeholder(), "Search GIPHY");
    }

    #[test]
    fn requests_validate_queries_cursors_and_limits() {
        assert!(GifRequest::search("cats").validate().is_ok());
        assert!(GifRequest::trending().with_cursor("2").validate().is_ok());
        assert!(GifRequest::search("   ").validate().is_err());
        assert!(GifRequest::search("cats").with_limit(7).validate().is_err());
        assert!(GifRequest::search("cats")
            .with_limit(51)
            .validate()
            .is_err());
        assert!(GifRequest::trending()
            .with_cursor("not-a-page")
            .validate()
            .is_err());
        assert!(GifRequest::search("bad\nquery").validate().is_err());
    }

    #[test]
    fn items_reject_insecure_or_malformed_media() {
        let item = GifItem::new(
            GifProvider::Klipy,
            "123",
            Some(" hello ".to_owned()),
            "https://static.example.test/full.gif",
            "https://static.example.test/preview.jpg",
            320,
            180,
            None,
        )
        .expect("valid item");
        assert_eq!(item.provider, "klipy");
        assert_eq!(item.title.as_deref(), Some("hello"));

        for url in [
            "http://static.example.test/full.gif",
            "file:///tmp/full.gif",
            "data:image/gif;base64,AAAA",
            "https://user:pass@static.example.test/full.gif",
            "not a url",
        ] {
            assert!(
                GifItem::new(
                    GifProvider::Klipy,
                    "123",
                    None,
                    url,
                    "https://static.example.test/preview.jpg",
                    320,
                    180,
                    None,
                )
                .is_err(),
                "{url} must be rejected"
            );
        }
    }

    #[test]
    fn text_is_bounded_without_splitting_characters() {
        let text = "é".repeat(300);
        let bounded = bounded_text(&text, 256).expect("bounded text");
        assert_eq!(bounded.chars().count(), 256);
        assert_eq!(bounded_text("   ", 10), None);
    }
}
