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

use std::sync::Arc;

use gpui::{px, size, App, AppContext as _, Application, Bounds, WindowBounds, WindowOptions};
use huginn_ui::{OnboardingView, Theme};
use tracing::{error, info};

pub mod chat;
pub mod cli;
pub mod config;
pub mod crash;
pub mod gateway;
pub mod http_client;
pub mod logging;
pub mod notifications;
pub mod onboarding;
pub mod services;
pub mod settings;
pub mod voice;

/// Runs the requested command, starting the desktop application when there are
/// no arguments.
pub fn run() -> anyhow::Result<()> {
    match cli::parse_args(std::env::args_os().skip(1)).map_err(anyhow::Error::msg)? {
        cli::Command::Run => run_app(),
        cli::Command::Version => {
            println!("{}", cli::version_text());
            Ok(())
        }
        cli::Command::Help => {
            println!("{}", cli::help_text());
            Ok(())
        }
    }
}

/// Runs the desktop application until the last window closes.
fn run_app() -> anyhow::Result<()> {
    let loaded = config::LoadedConfig::load()?;
    let key_store = loaded.config.key_store_mode()?;
    let _ = loaded.config.theme_mode()?;
    let _ = loaded.config.gif_provider()?;
    let flock_urls = loaded
        .config
        .flock_urls()?
        .into_iter()
        .map(|url| url.as_str().to_owned())
        .collect();

    logging::init(&loaded.config.logging.filter)?;
    crash::install(loaded.paths.data_dir.join("crash.log"));

    let services = Arc::new(services::AppServices::new(&loaded.paths.data_dir)?);
    let settings = settings::load(services.cache(), &loaded.config);
    services.configure_settings(settings.clone());
    services.configure_gif(settings::gif_config(&settings));
    services.configure_voice(settings::voice_config(&settings));
    services.configure_video(settings::video_config(&settings));
    services.configure_notifications(config::NotificationsConfig {
        desktop: settings.desktop_notifications,
    });
    services.install_discovery_flocks(flock_urls)?;
    services.install_known_nests()?;

    let theme = Theme::for_mode(settings.theme);
    let gif_provider = huginn_gif::GifProvider::parse(&settings.gif_provider)
        .unwrap_or(huginn_gif::GifProvider::Klipy);

    info!(
        version = env!("CARGO_PKG_VERSION"),
        spec_version = huginn_api::spec_version(),
        key_store = key_store.as_str(),
        gif_provider = gif_provider.as_str(),
        gif_autoplay = settings.gif_autoplay,
        config = %loaded.paths.config_file.display(),
        "starting Huginn client"
    );

    let startup = onboarding::prepare(&services, key_store);
    let http_client = http_client::ReqwestHttpClient::new(services.runtime().handle().clone())?;

    Application::new()
        .with_http_client(Arc::new(http_client))
        .run(move |cx: &mut App| {
            cx.set_global(theme);
            huginn_ui::bind_shell_keys(cx);
            if let Err(error) = open_main_window(cx, services, startup) {
                error!(%error, "failed to open the main window");
                cx.quit();
            }
        });

    info!("event loop exited");
    Ok(())
}

/// Opens the single main window with the onboarding view.
fn open_main_window(
    cx: &mut App,
    services: Arc<services::AppServices>,
    startup: onboarding::Startup,
) -> anyhow::Result<()> {
    let phase = startup.phase;
    let view = cx.new(|cx| OnboardingView::new(huginn_api::spec_version(), phase, cx));
    onboarding::start(services, startup, view.clone(), cx);

    let bounds = Bounds::centered(None, size(px(1180.0), px(760.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(720.0), px(520.0))),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("Huginn".into()),
            ..Default::default()
        }),
        ..Default::default()
    };

    cx.open_window(options, move |_, _| view.clone())?;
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
        assert_eq!(
            config.key_store_mode().expect("default key store"),
            config::KeyStoreMode::Keychain
        );
    }
}
