#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod media;
mod state;
mod theme;
mod views;

use gpui::*;
use gpui_component::Root;
use gpui_component_assets::Assets;
use state::AppStore;
use views::KanalCastApp;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "kanalcast_gpui=info,kanalcast_core=info".into()),
        )
        .init();

    Application::new().with_assets(Assets).run(|cx| {
        gpui_component::init(cx);

        let store = cx.new(|_| AppStore::initialize());
        let initial_mode = store.read(cx).theme_mode;
        theme::sync_gpui_theme(initial_mode, None, cx);

        let window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1340.0), px(840.0)),
            cx,
        )));

        let options = WindowOptions {
            window_bounds,
            titlebar: Some(TitlebarOptions {
                title: Some("KanalCast (GPUI Native)".into()),
                ..Default::default()
            }),
            ..Default::default()
        };

        cx.spawn(async move |cx| {
            cx.open_window(options, |window, cx| {
                let app_view = cx.new(|cx| KanalCastApp::new(store.clone(), window, cx));
                cx.new(|cx| Root::new(app_view, window, cx))
            })
            .expect("Failed to open KanalCast GPUI window");
        })
        .detach();
    });
}
