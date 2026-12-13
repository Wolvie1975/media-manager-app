//! Media Hub: desktop media manager for Plex monitoring, library management, and Ferry downloads.

mod format;

use std::sync::{Arc, RwLock};
use std::time::Duration;

use hub_core::{HomeSnapshot, HubConfig, PlexStatus, SftpStatus, spawn_home_pollers};
use plex::MediaKind;
use slint::{Color, ComponentHandle, ModelRc, VecModel};

slint::include_modules!();

pub const APP_ID: &str = "io.github.wolvie1975.MediaManager";

const COLOR_OK: Color = Color::from_rgb_u8(0x5f, 0xd3, 0x9a);
const COLOR_DANGER: Color = Color::from_rgb_u8(0xf2, 0x66, 0x5a);
const COLOR_MUTED: Color = Color::from_rgb_u8(0x9a, 0xa1, 0xab);
const COLOR_AMBER: Color = Color::from_rgb_u8(0xe8, 0xb8, 0x4a);

fn main() -> anyhow::Result<()> {
    let _log = ferry_core::logging::init();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Media Hub starting");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(4)
        .build()?;

    let config = match HubConfig::load() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("config: {e}; starting with defaults");
            HubConfig::default()
        }
    };
    let shared_config = Arc::new(RwLock::new(config));

    let (mut rx, _poller) = {
        let _guard = runtime.enter();
        spawn_home_pollers(shared_config)
    };

    let _ = slint::set_xdg_app_id(APP_ID);
    let ui = AppWindow::new()?;
    ui.set_clock_text(format::format_clock().into());

    let ui_weak = ui.as_weak();
    runtime.spawn(async move {
        // Apply initial snapshot immediately, then listen for updates.
        loop {
            let snap = rx.borrow_and_update().clone();
            let weak = ui_weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = weak.upgrade() {
                    apply_snapshot(&app, &snap);
                }
            });
            if rx.changed().await.is_err() {
                break;
            }
        }
    });

    // Update header clock every 15 seconds.
    let clock_weak = ui.as_weak();
    runtime.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        loop {
            tick.tick().await;
            let weak = clock_weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = weak.upgrade() {
                    app.set_clock_text(format::format_clock().into());
                }
            });
        }
    });

    ui.run()?;
    Ok(())
}

fn apply_snapshot(app: &AppWindow, snap: &HomeSnapshot) {
    match &snap.plex_status {
        PlexStatus::NotConfigured => {
            app.set_plex_configured(false);
            app.set_plex_pill_detail("Not configured".into());
            app.set_plex_pill_color(COLOR_MUTED);
        }
        PlexStatus::Up { uptime_secs, .. } => {
            app.set_plex_configured(true);
            app.set_plex_pill_detail(format::format_uptime(*uptime_secs).into());
            app.set_plex_pill_color(COLOR_OK);
        }
        PlexStatus::Down { .. } => {
            app.set_plex_configured(true);
            app.set_plex_pill_detail("Unreachable".into());
            app.set_plex_pill_color(COLOR_DANGER);
        }
    }

    match &snap.sftp_status {
        SftpStatus::NotConfigured => {
            app.set_sftp_pill_label("SFTP".into());
            app.set_sftp_pill_detail("Not configured".into());
            app.set_sftp_pill_color(COLOR_MUTED);
        }
        SftpStatus::Idle { site_name } => {
            app.set_sftp_pill_label(site_name.clone().into());
            app.set_sftp_pill_detail("SFTP · ready".into());
            app.set_sftp_pill_color(COLOR_OK);
        }
        SftpStatus::Connected { site_name } => {
            app.set_sftp_pill_label(site_name.clone().into());
            app.set_sftp_pill_detail("SFTP · connected".into());
            app.set_sftp_pill_color(COLOR_OK);
        }
        SftpStatus::Error { site_name, .. } => {
            app.set_sftp_pill_label(site_name.clone().into());
            app.set_sftp_pill_detail("SFTP · error".into());
            app.set_sftp_pill_color(COLOR_AMBER);
        }
    }

    app.set_plex_cpu(match snap.plex_cpu_pct {
        Some(pct) => format!("{pct:.0}%").into(),
        None => "--".into(),
    });

    app.set_library_free(match snap.library_free_bytes {
        Some(bytes) => format::format_free_bytes(bytes).into(),
        None => "--".into(),
    });

    let session_rows: Vec<SessionRow> = snap
        .sessions
        .iter()
        .map(|active| {
            let s = &active.session;
            let meta = match s.item.kind {
                MediaKind::Episode => match (&s.item.episode_label, &s.item.subtitle) {
                    (Some(ep), Some(sub)) => format!("{ep} · {sub}"),
                    (Some(ep), None) => ep.clone(),
                    _ => s.item.subtitle.clone().unwrap_or_default(),
                },
                _ => s.item.subtitle.clone().unwrap_or_default(),
            };
            let progress = match s.item.duration_ms {
                Some(dur) if dur > 0 => (s.position_ms as f32 / dur as f32).clamp(0.0, 1.0),
                _ => 0.0,
            };
            let decoded = active.poster_bytes.as_deref().and_then(format::decode_slint_image);
            SessionRow {
                title: s.item.title.clone().into(),
                meta: meta.into(),
                user: s.user.clone().unwrap_or_default().into(),
                device: s.device.clone().into(),
                transcoding: s.transcoding,
                progress,
                elapsed: format::format_hms(s.position_ms).into(),
                remaining: format::format_remaining(s.position_ms, s.item.duration_ms).into(),
                has_poster: decoded.is_some(),
                poster: decoded.unwrap_or_default(),
            }
        })
        .collect();
    app.set_sessions(ModelRc::new(VecModel::from(session_rows)));

    let recent_rows: Vec<RecentRow> = snap
        .recently_added
        .iter()
        .enumerate()
        .map(|(idx, recent)| {
            let kind_label = match recent.item.kind {
                MediaKind::Movie => "Movie",
                MediaKind::Series | MediaKind::Episode => "TV",
                MediaKind::Other => "Media",
            };
            let detail = match recent.item.kind {
                MediaKind::Episode => recent
                    .item
                    .episode_label
                    .clone()
                    .unwrap_or_else(|| format::format_added_at(recent.item.extra.added_at)),
                _ => format::format_added_at(recent.item.extra.added_at),
            };
            let decoded = recent.poster_bytes.as_deref().and_then(format::decode_slint_image);
            RecentRow {
                title: recent.item.title.clone().into(),
                meta: format!("{kind_label} · {detail}").into(),
                via_hub: recent.via_hub,
                has_poster: decoded.is_some(),
                poster: decoded.unwrap_or_default(),
                tint: format::poster_tint(idx),
            }
        })
        .collect();
    app.set_recent_items(ModelRc::new(VecModel::from(recent_rows)));
}
