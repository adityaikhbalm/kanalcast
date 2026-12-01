#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]
#![deny(clippy::all, clippy::unwrap_used, clippy::expect_used)]

mod application;
mod domain;
mod infrastructure;
mod ui;

use iced::Size;
use infrastructure::ProductionPorts;
use std::sync::Arc;
use ui::KanalCastIcedApp;

/// Concrete statically-dispatched application type bound once in the Composition Root.
type ProductionApp = KanalCastIcedApp<ProductionPorts>;

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "kanalcast_iced=info,kanalcast_core=info".into()),
        )
        .init();

    let ports = Arc::new(ProductionPorts::default());

    iced::application(
        move || ProductionApp::boot(Arc::clone(&ports)),
        ProductionApp::update,
        ProductionApp::view,
    )
    .title(ProductionApp::title)
    .theme(ProductionApp::theme)
    .subscription(ProductionApp::subscription)
    .antialiasing(false)
    .window_size(Size::new(1380.0, 860.0))
    .centered()
    .run()
}
