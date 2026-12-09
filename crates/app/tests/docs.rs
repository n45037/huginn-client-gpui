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

//! Repository documentation checks.
//!
//! The guide is a release deliverable, so broken relative links, stale pending
//! sections, and a mismatched pinned protocol version are build failures.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const GUIDE_SECTIONS: [&str; 21] = [
    "## 1. What a client is and is not",
    "## 2. System overview and trust boundaries",
    "## 3. Identity, key storage, recovery phrase",
    "## 4. Discovery: well-known, flock, direct URL, invites",
    "## 5. Authentication and token refresh",
    "## 6. REST conventions and error handling",
    "## 7. Gateway lifecycle: hello, identify, ready, heartbeat, resume, dispatch",
    "## 8. Local state and cache model",
    "## 9. Text messages, pagination, optimistic sends, edits, deletes",
    "## 10. Attachments, reactions, and message embeds",
    "## 11. GIF provider integration and attribution",
    "## 12. Voice/video signaling and media pipeline",
    "## 13. Permissions and UI gating",
    "## 14. Version negotiation and feature flags",
    "## 15. Reconnect, offline, and error UX",
    "## 16. Security requirements",
    "## 17. Minimum viable client walkthrough",
    "## 18. Testing against a local nest and flock",
    "## 19. Reference implementation map",
    "## 20. Glossary",
    "## 21. AI usage guide",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the app crate lives under <repo>/crates/app")
        .to_path_buf()
}

fn markdown_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root).expect("read the repository root") {
        let entry = entry.expect("read a repository entry");
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_file() && path.extension().is_some_and(|extension| extension == "md") {
            files.push(path);
        } else if path.is_dir() && (name == "docs" || name == "plans") {
            collect_markdown(&path, &mut files);
        }
    }
    files.sort();
    files
}

fn collect_markdown(directory: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).expect("read a documentation directory") {
        let entry = entry.expect("read a documentation entry");
        let path = entry.path();
        if path.is_dir() {
            collect_markdown(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            files.push(path);
        }
    }
}

fn links_in(markdown: &str) -> Vec<(usize, String)> {
    let mut links = Vec::new();
    let mut fenced = false;
    for (index, line) in markdown.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let mut search_from = 0;
        while let Some(relative) = line[search_from..].find("](") {
            let target_start = search_from + relative + 2;
            let Some(remaining) = line.get(target_start..) else {
                break;
            };
            let Some(target_end) = remaining.find(')') else {
                break;
            };
            let raw = line[target_start..target_start + target_end].trim();
            if !raw.is_empty() {
                links.push((index + 1, raw.to_owned()));
            }
            search_from = target_start + target_end + 1;
        }
    }
    links
}

fn local_target(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let trimmed = if let Some(rest) = trimmed.strip_prefix('<') {
        rest.split_once('>')
            .map_or(trimmed, |(target, _)| target.trim())
    } else {
        trimmed
    };
    if trimmed.is_empty()
        || trimmed.starts_with('#')
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("mailto:")
        || trimmed.starts_with("tel:")
        || trimmed.starts_with("data:")
    {
        return trimmed.starts_with('#').then(|| trimmed.to_owned());
    }
    let target = trimmed.split_whitespace().next().unwrap_or(trimmed);
    if target.contains("://") {
        None
    } else {
        Some(target.to_owned())
    }
}

fn slugify(heading: &str) -> String {
    let mut slug = String::new();
    for character in heading.chars() {
        if character.is_alphanumeric() {
            slug.extend(character.to_lowercase());
        } else if character == ' ' || character == '-' || character == '_' {
            slug.push(character);
        }
    }
    slug.trim().replace(' ', "-")
}

fn heading_anchors(markdown: &str) -> HashSet<String> {
    let mut anchors = HashSet::new();
    let mut fenced = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let Some(rest) = trimmed.strip_prefix('#') else {
            continue;
        };
        let rest = rest.trim_start_matches('#').trim_start();
        if rest.is_empty() {
            continue;
        }
        let heading = rest.trim_end_matches('#').trim();
        anchors.insert(slugify(heading));
    }
    anchors
}

fn validate_target(root: &Path, source: &Path, raw: &str) -> Result<(), String> {
    let Some(target) = local_target(raw) else {
        return Ok(());
    };
    let (path_part, anchor) = target.split_once('#').unwrap_or((&target, ""));
    let target_path = if path_part.is_empty() {
        source.to_path_buf()
    } else if path_part.starts_with('/') {
        root.join(path_part.trim_start_matches('/'))
    } else {
        source.parent().unwrap_or(root).join(path_part)
    };
    if !target_path.exists() {
        return Err(format!("missing target `{}`", target_path.display()));
    }
    if !anchor.is_empty()
        && target_path
            .extension()
            .is_some_and(|extension| extension == "md")
    {
        let markdown = fs::read_to_string(&target_path)
            .map_err(|error| format!("cannot read `{}`: {error}", target_path.display()))?;
        if !heading_anchors(&markdown).contains(anchor) {
            return Err(format!(
                "missing anchor `#{anchor}` in `{}`",
                target_path.display()
            ));
        }
    }
    Ok(())
}

fn version_mismatches(
    root_version: &str,
    spec_version: &str,
    manifest_version: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    if root_version != spec_version {
        problems.push(format!(
            "SPEC_VERSION `{root_version}` does not match spec/SPEC_VERSION `{spec_version}`"
        ));
    }
    if root_version != manifest_version {
        problems.push(format!(
            "SPEC_VERSION `{root_version}` does not match spec/manifest.json `{manifest_version}`"
        ));
    }
    problems
}

fn pending_markers(markdown: &str) -> Vec<usize> {
    markdown
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let trimmed = line.trim_start();
            (trimmed.starts_with("**Pending") || trimmed.contains("pending, C13"))
                .then_some(index + 1)
        })
        .collect()
}

#[test]
fn documentation_links_anchors_and_versions_are_consistent() {
    let root = repo_root();
    let mut problems = Vec::new();

    for file in markdown_files(&root) {
        let markdown = fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", file.display()));
        for (line, target) in links_in(&markdown) {
            if let Err(error) = validate_target(&root, &file, &target) {
                problems.push(format!("{}:{line}: {error}", file.display()));
            }
        }
    }

    let guide_path = root.join("CLIENT_GUIDE.md");
    let guide = fs::read_to_string(&guide_path).expect("read CLIENT_GUIDE.md");
    let headings: HashSet<&str> = guide
        .lines()
        .map(str::trim_end)
        .filter(|line| line.starts_with("## "))
        .collect();
    for section in GUIDE_SECTIONS {
        if !headings.contains(section) {
            problems.push(format!("CLIENT_GUIDE.md is missing `{section}`"));
        }
    }
    for line in pending_markers(&guide) {
        problems.push(format!("CLIENT_GUIDE.md:{line}: unfinished pending marker"));
    }

    let root_version = fs::read_to_string(root.join("SPEC_VERSION"))
        .expect("read SPEC_VERSION")
        .trim()
        .to_owned();
    let spec_version = fs::read_to_string(root.join("spec/SPEC_VERSION"))
        .expect("read spec/SPEC_VERSION")
        .trim()
        .to_owned();
    let manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(root.join("spec/manifest.json")).expect("read manifest"),
    )
    .expect("parse spec/manifest.json");
    let manifest_version = manifest
        .get("spec_version")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    problems.extend(version_mismatches(
        &root_version,
        &spec_version,
        manifest_version,
    ));

    assert!(
        problems.is_empty(),
        "documentation checks failed:\n{}",
        problems.join("\n")
    );
}

#[test]
fn relative_links_are_checked_against_files_and_anchors() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    fs::write(
        root.join("target.md"),
        "# Hello World\n\n## Second Section\n",
    )
    .expect("write target");
    let source = root.join("source.md");

    assert!(validate_target(root, &source, "target.md").is_ok());
    assert!(validate_target(root, &source, "target.md#hello-world").is_ok());
    assert!(validate_target(root, &source, "target.md#second-section").is_ok());
    assert!(validate_target(root, &source, "missing.md").is_err());
    assert!(validate_target(root, &source, "target.md#missing-anchor").is_err());
}

#[test]
fn fenced_links_and_external_urls_are_ignored() {
    let markdown = "\
[a](target.md)
```text
[ignored](missing.md)
```
[b](https://example.test/path)
[c](#local-anchor)
";
    let links = links_in(markdown);
    assert_eq!(
        links,
        vec![
            (1, "target.md".to_owned()),
            (5, "https://example.test/path".to_owned()),
            (6, "#local-anchor".to_owned()),
        ]
    );
    assert_eq!(local_target("target.md").as_deref(), Some("target.md"));
    assert_eq!(
        local_target("#local-anchor").as_deref(),
        Some("#local-anchor")
    );
    assert_eq!(local_target("https://example.test/path"), None);
}

#[test]
fn github_style_anchors_match_the_guide_contents() {
    assert_eq!(
        slugify("7. Gateway lifecycle: hello, identify, ready, heartbeat, resume, dispatch"),
        "7-gateway-lifecycle-hello-identify-ready-heartbeat-resume-dispatch"
    );
    assert_eq!(
        slugify("12. Voice/video signaling and media pipeline"),
        "12-voicevideo-signaling-and-media-pipeline"
    );
    assert_eq!(
        slugify("18. Testing against a local nest and flock"),
        "18-testing-against-a-local-nest-and-flock"
    );
}

#[test]
fn pending_markers_are_detected_but_plain_pending_wording_is_allowed() {
    assert_eq!(pending_markers("**Pending (C13).** Fill this in."), vec![1]);
    assert!(pending_markers("a pending row is allowed").is_empty());
    assert!(pending_markers("the invite is pending").is_empty());
}

#[test]
fn version_mismatches_are_reported() {
    assert!(version_mismatches("1.0.0-rc.1", "1.0.0-rc.1", "1.0.0-rc.1").is_empty());
    let problems = version_mismatches("1.0.0", "1.0.1", "1.0.0");
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("spec/SPEC_VERSION"));
    let problems = version_mismatches("1.0.0", "1.0.0", "2.0.0");
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("spec/manifest.json"));
}
