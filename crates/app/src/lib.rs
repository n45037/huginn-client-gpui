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

//! Application lifecycle and dependency wiring for the Huginn desktop client.
//!
//! The app crate owns startup, configuration, window creation, and the
//! foreground/background bridge. Business logic belongs in the other
//! `huginn-*` crates.

use gpui::{px, size, App, AppContext as _, Application, Bounds, WindowBounds, WindowOptions};
use huginn_ui::{RootView, Theme};
use tracing::{error, info};

pub mod config;
pub mod crash;
pub mod logging;

/// Runs the desktop application until the last window closes.
pub fn run() -> anyhow::Result<()> {
    let loaded = config::LoadedConfig::load()?;
    let theme = Theme::for_mode(loaded.config.theme_mode()?);

    logging::init(&loaded.config.logging.filter)?;
    crash::install(loaded.paths.data_dir.join("crash.log"));

    info!(
        version = env!("CARGO_PKG_VERSION"),
        spec_version = huginn_api::spec_version(),
        config = %loaded.paths.config_file.display(),
        "starting Huginn client"
    );

    Application::new().run(move |cx: &mut App| {
        cx.set_global(theme);
        if let Err(error) = open_main_window(cx, theme) {
            error!(%error, "failed to open the main window");
            cx.quit();
        }
    });

    info!("event loop exited");
    Ok(())
}

/// Opens the single main window with the foundation root view.
fn open_main_window(cx: &mut App, theme: Theme) -> anyhow::Result<()> {
    let bounds = Bounds::centered(None, size(px(960.0), px(640.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(640.0), px(480.0))),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("Huginn".into()),
            ..Default::default()
        }),
        ..Default::default()
    };

    cx.open_window(options, move |_, cx| cx.new(|_| RootView::new(theme)))?;
    cx.activate(true);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_config_resolves_a_theme() {
        let config = config::Config::default();
        assert_eq!(
            config.theme_mode().expect("default theme"),
            huginn_ui::ThemeMode::Dark
        );
    }
}
