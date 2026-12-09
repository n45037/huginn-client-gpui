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

//! Pure discovery state for direct nests and multi-flock search.
//!
//! Flock listings are hints. This model keeps source-flock attribution, status,
//! and partial failures so the view can present direct URLs and other flocks
//! even when one directory is down. It performs no network I/O.

/// Health of one configured flock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlockHealth {
    /// Not queried yet.
    Unknown,
    /// Discovery and search succeeded.
    Ready,
    /// The last query failed.
    Failed(String),
}

impl FlockHealth {
    /// Whether the flock failed its last query.
    pub fn is_failed(&self) -> bool {
        matches!(self, Self::Failed(_))
    }
}

/// One configured flock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockEntry {
    /// Normalized flock URL.
    pub url: String,
    /// Display name from the flock well-known, when loaded.
    pub name: Option<String>,
    /// Last query health.
    pub health: FlockHealth,
}

impl FlockEntry {
    /// Builds an unqueried flock entry.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            name: None,
            health: FlockHealth::Unknown,
        }
    }

    /// Human-readable label.
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or(self.url.as_str())
    }
}

/// Public status of a search result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscoveryStatus {
    /// The flock reports the nest as listed.
    Listed,
    /// The flock reports the nest as unreachable.
    Unreachable,
}

/// One merged search result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryResult {
    /// Nest ID with the `nst_` prefix.
    pub nest_id: String,
    /// Canonical nest URL to verify and connect to.
    pub url: String,
    /// Display name.
    pub name: String,
    /// Public description.
    pub description: Option<String>,
    /// Icon URL.
    pub icon_url: Option<String>,
    /// Search tags.
    pub tags: Vec<String>,
    /// True feature flags.
    pub features: Vec<String>,
    /// Flock status snapshot.
    pub status: DiscoveryStatus,
    /// Flock URL that supplied the result.
    pub source_flock: String,
}

/// Result ordering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiscoverySort {
    /// Case-insensitive name ascending.
    #[default]
    Name,
    /// Newest last-seen first.
    LastSeen,
    /// Newest created first.
    Created,
}

impl DiscoverySort {
    /// Human-readable label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::LastSeen => "Recently seen",
            Self::Created => "Newest",
        }
    }
}

/// Multi-flock discovery and search state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryState {
    query: String,
    tag_filter: String,
    feature_filter: String,
    sort: DiscoverySort,
    flocks: Vec<FlockEntry>,
    results: Vec<DiscoveryResult>,
    searching: bool,
    error: Option<String>,
    selected: Option<usize>,
}

impl Default for DiscoveryState {
    fn default() -> Self {
        Self {
            query: String::new(),
            tag_filter: String::new(),
            feature_filter: String::new(),
            sort: DiscoverySort::Name,
            flocks: Vec::new(),
            results: Vec::new(),
            searching: false,
            error: None,
            selected: None,
        }
    }
}

impl DiscoveryState {
    /// Builds empty discovery state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds state with configured flock URLs.
    pub fn with_flocks(flocks: Vec<String>) -> Self {
        let mut state = Self::default();
        state.set_flock_urls(flocks);
        state
    }

    /// Replaces configured flock URLs, preserving known names and health.
    pub fn set_flock_urls(&mut self, flocks: Vec<String>) {
        let previous = std::mem::take(&mut self.flocks);
        self.flocks = flocks
            .into_iter()
            .filter(|url| !url.trim().is_empty())
            .map(|url| {
                let url = url.trim().to_owned();
                if let Some(existing) = previous
                    .iter()
                    .find(|entry| entry.url.trim_end_matches('/') == url.trim_end_matches('/'))
                {
                    existing.clone()
                } else {
                    FlockEntry::new(url)
                }
            })
            .collect();
        self.dedupe_flocks();
    }

    /// Replaces the full flock list.
    pub fn set_flocks(&mut self, flocks: Vec<FlockEntry>) {
        self.flocks = flocks;
        self.dedupe_flocks();
    }

    fn dedupe_flocks(&mut self) {
        let mut unique: Vec<FlockEntry> = Vec::with_capacity(self.flocks.len());
        for flock in std::mem::take(&mut self.flocks) {
            if !unique.iter().any(|existing| {
                existing.url.trim_end_matches('/') == flock.url.trim_end_matches('/')
            }) {
                unique.push(flock);
            }
        }
        self.flocks = unique;
    }

    /// Adds one flock URL. Returns false when it is empty or already present.
    pub fn add_flock(&mut self, url: impl Into<String>) -> bool {
        let url = url.into().trim().to_owned();
        if url.is_empty()
            || self
                .flocks
                .iter()
                .any(|flock| flock.url.trim_end_matches('/') == url.trim_end_matches('/'))
        {
            return false;
        }
        self.flocks.push(FlockEntry::new(url));
        true
    }

    /// Removes one flock URL. Returns whether it was present.
    pub fn remove_flock(&mut self, url: &str) -> bool {
        let normalized = url.trim_end_matches('/');
        let before = self.flocks.len();
        self.flocks
            .retain(|flock| flock.url.trim_end_matches('/') != normalized);
        self.flocks.len() != before
    }

    /// Drops results supplied by one flock.
    pub fn remove_flock_results(&mut self, url: &str) {
        let normalized = url.trim_end_matches('/');
        self.results
            .retain(|result| result.source_flock.trim_end_matches('/') != normalized);
        if self
            .selected
            .is_some_and(|index| index >= self.results.len())
        {
            self.selected = None;
        }
    }

    /// Sets one flock's display name.
    pub fn set_flock_name(&mut self, url: &str, name: impl Into<String>) {
        let normalized = url.trim_end_matches('/');
        if let Some(flock) = self
            .flocks
            .iter_mut()
            .find(|flock| flock.url.trim_end_matches('/') == normalized)
        {
            flock.name = Some(name.into());
        }
    }

    /// Sets one flock's health.
    pub fn set_flock_health(&mut self, url: &str, health: FlockHealth) {
        let normalized = url.trim_end_matches('/');
        if let Some(flock) = self
            .flocks
            .iter_mut()
            .find(|flock| flock.url.trim_end_matches('/') == normalized)
        {
            flock.health = health;
        }
    }

    /// Configured flocks in display order.
    pub fn flocks(&self) -> &[FlockEntry] {
        &self.flocks
    }

    /// Whether any flock is configured.
    pub fn has_flocks(&self) -> bool {
        !self.flocks.is_empty()
    }

    /// The current text query.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Sets the text query.
    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
    }

    /// The raw tag filter input.
    pub fn tag_filter(&self) -> &str {
        &self.tag_filter
    }

    /// Sets the raw tag filter input (comma-separated).
    pub fn set_tag_filter(&mut self, tags: impl Into<String>) {
        self.tag_filter = tags.into();
    }

    /// The raw feature filter input.
    pub fn feature_filter(&self) -> &str {
        &self.feature_filter
    }

    /// Sets the raw feature filter input (comma-separated).
    pub fn set_feature_filter(&mut self, features: impl Into<String>) {
        self.feature_filter = features.into();
    }

    /// The selected sort order.
    pub fn sort(&self) -> DiscoverySort {
        self.sort
    }

    /// Sets the sort order.
    pub fn set_sort(&mut self, sort: DiscoverySort) {
        self.sort = sort;
    }

    /// Starts a search, clearing old results and errors.
    pub fn begin_search(&mut self) {
        self.searching = true;
        self.error = None;
        self.selected = None;
    }

    /// Whether a search is running.
    pub fn is_searching(&self) -> bool {
        self.searching
    }

    /// The last search error.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Replaces results with merged, deduplicated, sorted rows.
    pub fn set_results(&mut self, results: Vec<DiscoveryResult>) {
        self.searching = false;
        self.error = None;
        self.results = merge_results(results);
        if self
            .selected
            .is_some_and(|index| index >= self.results.len())
        {
            self.selected = None;
        }
    }

    /// Marks the search failed.
    pub fn fail_search(&mut self, message: impl Into<String>) {
        self.searching = false;
        self.error = Some(message.into());
    }

    /// Merged search results.
    pub fn results(&self) -> &[DiscoveryResult] {
        &self.results
    }

    /// Selects a result by index.
    pub fn select(&mut self, index: usize) -> bool {
        if index >= self.results.len() {
            return false;
        }
        self.selected = Some(index);
        true
    }

    /// Clears the selected result.
    pub fn clear_selection(&mut self) {
        self.selected = None;
    }

    /// The selected result.
    pub fn selected_result(&self) -> Option<&DiscoveryResult> {
        self.selected.and_then(|index| self.results.get(index))
    }
}

/// Splits a comma-separated filter input into trimmed, non-empty values.
pub fn filter_values(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn merge_results(results: Vec<DiscoveryResult>) -> Vec<DiscoveryResult> {
    let mut merged: Vec<DiscoveryResult> = Vec::with_capacity(results.len());
    for result in results {
        if let Some(existing) = merged
            .iter_mut()
            .find(|existing| existing.nest_id == result.nest_id)
        {
            if existing.status == DiscoveryStatus::Unreachable
                && result.status == DiscoveryStatus::Listed
            {
                *existing = result;
            }
        } else {
            merged.push(result);
        }
    }
    merged.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.nest_id.cmp(&right.nest_id))
    });
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(nest_id: &str, name: &str, status: DiscoveryStatus, flock: &str) -> DiscoveryResult {
        DiscoveryResult {
            nest_id: nest_id.to_owned(),
            url: format!("https://{name}.example.test"),
            name: name.to_owned(),
            description: None,
            icon_url: None,
            tags: vec!["gaming".to_owned()],
            features: vec!["voice".to_owned()],
            status,
            source_flock: flock.to_owned(),
        }
    }

    #[test]
    fn flocks_add_dedupe_and_remove() {
        let mut state = DiscoveryState::with_flocks(vec![
            "https://flock.example.test/".to_owned(),
            "https://flock.example.test".to_owned(),
        ]);
        assert_eq!(state.flocks().len(), 1);
        assert!(state.add_flock("https://flock2.example.test"));
        assert!(!state.add_flock("https://flock2.example.test/"));
        assert!(!state.add_flock("   "));
        assert_eq!(state.flocks().len(), 2);
        state.set_flock_name("https://flock2.example.test", "Second Flock");
        assert_eq!(state.flocks()[1].label(), "Second Flock");
        assert!(state.remove_flock("https://flock.example.test/"));
        assert!(!state.remove_flock("https://flock.example.test"));
    }

    #[test]
    fn results_dedupe_and_prefer_listed_rows() {
        let mut state = DiscoveryState::new();
        state.set_results(vec![
            result("nst_2", "Zeta", DiscoveryStatus::Unreachable, "https://a"),
            result("nst_1", "Alpha", DiscoveryStatus::Listed, "https://b"),
            result("nst_2", "Zeta", DiscoveryStatus::Listed, "https://b"),
        ]);
        assert_eq!(state.results().len(), 2);
        assert_eq!(state.results()[0].name, "Alpha");
        assert_eq!(state.results()[1].name, "Zeta");
        assert_eq!(state.results()[1].status, DiscoveryStatus::Listed);
        assert_eq!(state.results()[1].source_flock, "https://b");
    }

    #[test]
    fn search_state_tracks_loading_errors_and_selection() {
        let mut state = DiscoveryState::new();
        assert!(!state.is_searching());
        state.begin_search();
        assert!(state.is_searching());
        state.set_results(vec![
            result("nst_1", "Alpha", DiscoveryStatus::Listed, "https://a"),
            result("nst_2", "Beta", DiscoveryStatus::Listed, "https://a"),
        ]);
        assert!(!state.is_searching());
        assert_eq!(state.error(), None);
        assert!(state.select(1));
        assert_eq!(state.selected_result().expect("selected").name, "Beta");
        assert!(!state.select(5));
        state.begin_search();
        assert!(state.selected_result().is_none());

        state.fail_search("All flocks failed.");
        assert_eq!(state.error(), Some("All flocks failed."));
        assert!(!state.is_searching());
    }

    #[test]
    fn filter_inputs_split_and_trim() {
        assert_eq!(
            filter_values(" gaming, community ,, "),
            vec!["gaming".to_owned(), "community".to_owned()]
        );
        assert!(filter_values("  ").is_empty());
    }

    #[test]
    fn flock_health_is_preserved_when_urls_are_reloaded() {
        let mut state = DiscoveryState::with_flocks(vec!["https://a".to_owned()]);
        state.set_flock_health("https://a", FlockHealth::Failed("offline".to_owned()));
        state.set_flock_urls(vec!["https://a/".to_owned(), "https://b".to_owned()]);
        assert!(state.flocks()[0].health.is_failed());
        assert_eq!(state.flocks()[1].health, FlockHealth::Unknown);
        assert!(state.has_flocks());
    }
}
