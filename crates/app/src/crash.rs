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

//! Panic hook and crash-log writer.
//!
//! The crash log records the panic location and message, plus the client
//! version and a Unix timestamp. It deliberately does not dump the
//! environment, configuration, tokens, keys, or message contents. Panic
//! messages raised by this codebase must stay free of secrets as well.

use std::{
    fmt::Write as _,
    io::Write as _,
    panic::PanicHookInfo,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Maximum length of the panic message written to disk.
const MAX_MESSAGE_CHARS: usize = 500;

/// The record appended to `crash.log`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashRecord {
    /// Seconds since the Unix epoch.
    pub unix_ts: u64,
    /// The client version.
    pub version: String,
    /// The panic site, if the standard library reported one.
    pub location: String,
    /// A bounded panic message.
    pub message: String,
}

impl CrashRecord {
    /// Builds a record from a panic payload and location.
    pub fn from_panic(info: &PanicHookInfo<'_>, unix_ts: u64) -> Self {
        let location = info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown".to_owned());

        Self {
            unix_ts,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            location,
            message: panic_message(info.payload()),
        }
    }

    /// Renders one line-oriented crash record.
    pub fn render(&self) -> String {
        let mut rendered = String::new();
        let _ = writeln!(rendered, "unix_ts={}", self.unix_ts);
        let _ = writeln!(rendered, "version={}", self.version);
        let _ = writeln!(rendered, "location={}", self.location);
        let _ = writeln!(rendered, "message={}", self.message);
        rendered
    }
}

/// Installs a panic hook that appends to `crash_log_path` and then runs the
/// previous hook so the panic still reaches the terminal.
pub fn install(crash_log_path: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let record = CrashRecord::from_panic(info, now_unix_ts());
        if let Err(error) = append_crash_log(&crash_log_path, &record) {
            // Logging may itself be unavailable during a panic; keep this to
            // the error kind, not the panic payload.
            eprintln!("huginn-client: could not write crash log: {error}");
        }
        previous(info);
    }));
}

/// Appends a record to the crash log, creating parent directories if needed.
pub fn append_crash_log(path: &Path, record: &CrashRecord) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(record.render().as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()
}

fn now_unix_ts() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let message = if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string panic payload".to_owned()
    };

    let mut bounded: String = message.chars().take(MAX_MESSAGE_CHARS).collect();
    if message.chars().count() > MAX_MESSAGE_CHARS {
        bounded.push('…');
    }
    bounded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_record() -> CrashRecord {
        CrashRecord {
            unix_ts: 1_800_000_000,
            version: "0.1.0".to_owned(),
            location: "crates/app/src/main.rs:10:5".to_owned(),
            message: "boom".to_owned(),
        }
    }

    #[test]
    fn rendered_record_has_one_field_per_line() {
        let rendered = sample_record().render();
        let lines: Vec<_> = rendered.lines().collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], "unix_ts=1800000000");
        assert_eq!(lines[1], "version=0.1.0");
        assert_eq!(lines[2], "location=crates/app/src/main.rs:10:5");
        assert_eq!(lines[3], "message=boom");
    }

    #[test]
    fn append_creates_directories_and_appends_records() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("nested").join("crash.log");

        append_crash_log(&path, &sample_record()).expect("first write");
        append_crash_log(&path, &sample_record()).expect("second write");

        let contents = std::fs::read_to_string(&path).expect("read crash log");
        assert_eq!(contents.matches("message=boom").count(), 2);
        assert!(contents.ends_with('\n'));
    }

    #[test]
    fn append_propagates_io_errors() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("crash.log");
        std::fs::create_dir(&path).expect("directory at file path");

        let error = append_crash_log(&path, &sample_record()).expect_err("must fail");

        #[cfg(unix)]
        assert_eq!(error.kind(), std::io::ErrorKind::IsADirectory);

        #[cfg(windows)]
        assert!(matches!(
            error.kind(),
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::Other
        ));
    }

    #[test]
    fn non_string_payloads_are_described_without_debug_output() {
        let payload = 42_u8;
        let message = panic_message(&payload);
        assert_eq!(message, "non-string panic payload");
    }

    #[test]
    fn long_messages_are_bounded() {
        let message = "x".repeat(MAX_MESSAGE_CHARS + 10);
        let bounded = panic_message(&message);
        assert_eq!(bounded.chars().count(), MAX_MESSAGE_CHARS + 1);
        assert!(bounded.ends_with('…'));
    }

    #[test]
    fn crash_record_captures_current_version() {
        let record = CrashRecord {
            unix_ts: 1,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            location: "somewhere".to_owned(),
            message: "message".to_owned(),
        };
        assert_eq!(record.version, "0.1.0");
    }
}
