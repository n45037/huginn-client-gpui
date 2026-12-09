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

//! Small platform integrations that do not fit the GPUI element model.
//!
//! The macOS dock badge uses safe `objc2` bindings and must run on the main
//! thread. Other platforms fall back to the window title, which the shell
//! updates with the same unread total.

/// Sets the macOS dock badge, or does nothing on other platforms.
pub fn set_dock_badge(count: u32) {
    imp::set_badge(count);
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    pub fn set_badge(count: u32) {
        let Some(marker) = MainThreadMarker::new() else {
            return;
        };
        let label = if count == 0 || count > 99_999 {
            None
        } else {
            Some(NSString::from_str(&count.to_string()))
        };
        NSApplication::sharedApplication(marker)
            .dockTile()
            .setBadgeLabel(label.as_deref());
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub fn set_badge(_count: u32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_updates_do_not_panic_off_the_main_thread() {
        set_dock_badge(0);
        set_dock_badge(3);
    }
}
