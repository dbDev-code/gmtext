#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Gmtext desktop application entry point.

mod actions;
mod ui;

pub use gmtext::{bookmarks, config, engine, file_assoc, i18n, markdown, single_instance};

use std::borrow::Cow;
use std::path::PathBuf;

use gpui::{
    AppContext as _, AssetSource, Bounds, SharedString, WindowBounds, WindowOptions, point, px,
    size,
};
use gpui_component::{Root, TitleBar};
use gpui_kit_assets::AllAssets;

use gmtext::config::ConfigStore;

use crate::actions::register_keybindings;
use crate::ui::common::theme_palette::apply_theme;
use crate::ui::shell::app_shell::GmtextApp;

const BRAND_LOGO_PATH: &str = "brand/gmtext.png";
const BRAND_LOGO_BYTES: &[u8] = include_bytes!("../assets/icons/gmtext.png");

struct GmtextAssets;

impl AssetSource for GmtextAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == BRAND_LOGO_PATH {
            return Ok(Some(Cow::Borrowed(BRAND_LOGO_BYTES)));
        }
        AllAssets.load(path)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut items = AllAssets.list(path)?;
        if path.is_empty() || path == "brand" || path == "brand/" {
            items.push(BRAND_LOGO_PATH.into());
        }
        Ok(items)
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("gmtext=info,warn")),
        )
        .init();

    let initial_paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let single_instance = match gmtext::single_instance::acquire_or_forward(&initial_paths) {
        gmtext::single_instance::InstanceRole::Primary(server) => Some(server),
        gmtext::single_instance::InstanceRole::ForwardedToPrimary => return,
    };
    let config_store = ConfigStore::new_default();
    let config = config_store.load();

    let app = gpui_platform::application().with_assets(GmtextAssets);

    app.run(move |cx| {
        gpui_component::init(cx);
        register_keybindings(cx);
        apply_theme(
            config.theme_mode,
            config.color_scheme,
            config.mono_font_family.as_deref(),
            config.ui_font_family.as_deref(),
            None,
            cx,
        );

        let initial_bounds = match &config.window_state {
            Some(ws) => {
                let rect =
                    Bounds::new(point(px(ws.x), px(ws.y)), size(px(ws.width), px(ws.height)));
                if ws.maximized {
                    WindowBounds::Maximized(rect)
                } else {
                    WindowBounds::Windowed(rect)
                }
            }
            None => WindowBounds::Windowed(Bounds::centered(None, size(px(1280.0), px(820.0)), cx)),
        };
        let options = WindowOptions {
            window_bounds: Some(initial_bounds),
            window_min_size: Some(size(px(760.0), px(520.0))),
            ..TitleBar::window_options()
        };

        let store_clone = config_store.clone();
        let config_clone = config.clone();
        let paths_clone = initial_paths.clone();

        cx.open_window(options, move |window, cx| {
            // Re-apply System theme now that the window handle exists on Windows/macOS.
            apply_theme(
                config_clone.theme_mode,
                config_clone.color_scheme,
                config_clone.mono_font_family.as_deref(),
                config_clone.ui_font_family.as_deref(),
                Some(window),
                cx,
            );
            let view = cx.new(|cx| {
                GmtextApp::new(
                    store_clone,
                    config_clone,
                    paths_clone,
                    single_instance,
                    window,
                    cx,
                )
            });
            cx.new(|cx| Root::new(view, window, cx))
        })
        .expect("Failed to open Gmtext main window");

        cx.activate(true);
    });
}
