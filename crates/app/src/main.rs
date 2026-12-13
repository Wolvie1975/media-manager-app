//! Media Hub: desktop media manager for Plex monitoring, library management, and Ferry downloads.

mod downloads;
mod format;

use std::cell::RefCell;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use downloads::{DestOption, DownloadController};
use ferry_core::transfer::Command;
use hub_core::{HomeSnapshot, HubConfig, PlexStatus, SftpStatus, spawn_home_pollers};
use plex::MediaKind;
use slint::{Color, ComponentHandle, ModelRc, VecModel};

slint::include_modules!();

pub const APP_ID: &str = "io.github.wolvie1975.MediaManager";

const COLOR_OK: Color = Color::from_rgb_u8(0x5f, 0xd3, 0x9a);
const COLOR_DANGER: Color = Color::from_rgb_u8(0xf2, 0x66, 0x5a);
const COLOR_MUTED: Color = Color::from_rgb_u8(0x9a, 0xa1, 0xab);
const COLOR_AMBER: Color = Color::from_rgb_u8(0xe8, 0xb8, 0x4a);

thread_local! {
    static DOWNLOADS: RefCell<Option<DownloadController>> = const { RefCell::new(None) };
}

pub(crate) fn with_downloads<F: FnOnce(&mut DownloadController)>(f: F) {
    DOWNLOADS.with(|cell| {
        if let Some(ctrl) = cell.borrow_mut().as_mut() {
            f(ctrl);
        }
    });
}

fn main() -> anyhow::Result<()> {
    if let Some(cli_res) = downloads::try_cli_import_filezilla() {
        return cli_res;
    }

    let _log = ferry_core::logging::init();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Media Hub starting");

    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(4)
            .build()?,
    );

    let config = match HubConfig::load() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("config: {e}; starting with defaults");
            HubConfig::default()
        }
    };
    let shared_config = Arc::new(RwLock::new(config));

    let (mut rx, poller) = {
        let _guard = runtime.enter();
        spawn_home_pollers(shared_config.clone())
    };

    let _ = slint::set_xdg_app_id(APP_ID);
    let ui = AppWindow::new()?;
    ui.set_clock_text(format::format_clock().into());

    let ctrl = DownloadController::new(runtime.clone(), shared_config, poller, ui.as_weak());
    ctrl.refresh_plex_index(ui.as_weak());
    ctrl.sync_ui(&ui);
    DOWNLOADS.with(|cell| {
        *cell.borrow_mut() = Some(ctrl);
    });
    with_downloads(|c| {
        let weak = ui.as_weak();
        c.load_remote_dir(&ui, weak);
    });

    wire_download_callbacks(&ui);

    let ui_weak = ui.as_weak();
    runtime.spawn(async move {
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

fn wire_download_callbacks(ui: &AppWindow) {
    let w = ui.as_weak();
    ui.on_gn_select_root(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                c.active_root_idx = idx as usize;
                let root_path = c
                    .sites
                    .read()
                    .unwrap()
                    .get(c.active_site_idx)
                    .and_then(|s| s.roots.get(c.active_root_idx))
                    .map(|r| r.path.clone());
                if let Some(path) = root_path {
                    c.current_dir = path;
                    c.load_remote_dir(&app, w);
                }
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_go_up(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                let trimmed = c.current_dir.trim_end_matches('/');
                if let Some((parent, _)) = trimmed.rsplit_once('/') {
                    c.current_dir = if parent.is_empty() { "/".to_owned() } else { parent.to_owned() };
                    c.load_remote_dir(&app, w);
                }
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_refresh_remote(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_downloads(|c| c.load_remote_dir(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_gn_search_changed(move |q| {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                c.search_query = q.into();
                c.recompute_visible();
                c.sync_ui(&app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_toggle_newest(move || {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                c.newest_first = !c.newest_first;
                app.set_gn_newest_first(c.newest_first);
                c.recompute_visible();
                c.sync_ui(&app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_toggle_hide_plex(move || {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                c.hide_in_plex = !c.hide_in_plex;
                app.set_gn_hide_in_plex(c.hide_in_plex);
                c.recompute_visible();
                c.sync_ui(&app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_click_entry(move |idx, _ctrl, _shift| {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                if let Some(entry) = c.visible_entries.get(idx as usize) {
                    let path = entry.path.clone();
                    if !c.selected_paths.remove(&path) {
                        c.selected_paths.insert(path);
                    }
                    c.sync_ui(&app);
                }
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_double_click_entry(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                if let Some(entry) = c.visible_entries.get(idx as usize).cloned() {
                    if entry.is_dir() {
                        c.current_dir = entry.path;
                        c.load_remote_dir(&app, w);
                    } else {
                        c.selected_paths.clear();
                        c.selected_paths.insert(entry.path);
                        c.copy_selected(&app);
                        c.sync_ui(&app);
                    }
                }
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_copy_selected(move || {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| c.copy_selected(&app));
        }
    });

    let w = ui.as_weak();
    ui.on_gn_select_destination(move |idx| {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                if (idx as usize) < c.destinations.len() {
                    c.active_dest_idx = idx as usize;
                    c.sync_ui(&app);
                }
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_browse_folder(move || {
        if let Some(app) = w.upgrade()
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            with_downloads(|c| {
                if let Some(pos) = c.destinations.iter().position(|d| d.path == folder) {
                    c.active_dest_idx = pos;
                } else {
                    let name = folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Folder")
                        .to_owned();
                    c.destinations.push(DestOption {
                        name,
                        path: folder,
                        plex_badge: "Not watched".to_owned(),
                        watched: false,
                    });
                    c.active_dest_idx = c.destinations.len() - 1;
                }
                c.sync_ui(&app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_exists_resolve(move |choice, apply_all| {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| c.resolve_exists(&app, choice, apply_all));
        }
    });

    ui.on_queue_cancel_job(move |id| {
        with_downloads(|c| {
            let _ = c.engine_tx.send(Command::Cancel(id as u64));
        });
    });

    ui.on_queue_retry_job(move |id| {
        with_downloads(|c| {
            let _ = c.engine_tx.send(Command::Retry(id as u64));
        });
    });

    ui.on_queue_cancel_all(move || {
        with_downloads(|c| {
            let _ = c.engine_tx.send(Command::CancelAll);
        });
    });

    let w = ui.as_weak();
    ui.on_queue_clear_done(move || {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                c.queue.retain(|q| q.active);
                c.sync_ui(&app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_filezilla_open_modal(move || {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| c.open_filezilla_default(&app));
        }
    });

    let w = ui.as_weak();
    ui.on_filezilla_browse(move || {
        if let Some(app) = w.upgrade()
            && let Some(file) = rfd::FileDialog::new()
                .add_filter("FileZilla XML", &["xml"])
                .pick_file()
        {
            with_downloads(|c| c.load_filezilla_path(&app, file));
        }
    });

    let w = ui.as_weak();
    ui.on_filezilla_toggle_site(move |idx| {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                if let Some((_, _, selected)) = &mut c.pending_import
                    && let Some(flag) = selected.get_mut(idx as usize)
                {
                    *flag = !*flag;
                }
                c.sync_filezilla_ui(&app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_filezilla_confirm(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_downloads(|c| c.confirm_filezilla_import(&app, w));
        }
    });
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
