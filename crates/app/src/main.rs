//! Media Hub: desktop media manager for Plex monitoring, library management, and Ferry downloads.

use slint::ComponentHandle;

slint::include_modules!();

pub const APP_ID: &str = "io.github.wolvie1975.MediaManager";

fn main() -> anyhow::Result<()> {
    let _log = ferry_core::logging::init();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Media Hub starting");

    let _runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(4)
        .build()?;

    let _ = slint::set_xdg_app_id(APP_ID);
    let ui = AppWindow::new()?;
    ui.run()?;
    Ok(())
}
