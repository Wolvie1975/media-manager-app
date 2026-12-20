//! Media Hub: desktop media manager for Plex monitoring, library management, and Ferry downloads.

mod downloads;
mod format;
mod library;
mod settings;

use std::cell::RefCell;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use downloads::{DestOption, DownloadController};
use ferry_core::transfer::Command;
use hub_core::{HomeSnapshot, HubConfig, PlexStatus, SftpStatus, spawn_home_pollers};
use library::LibraryController;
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
    static LIBRARY: RefCell<Option<LibraryController>> = const { RefCell::new(None) };
}

pub(crate) fn with_downloads<F: FnOnce(&mut DownloadController)>(f: F) {
    DOWNLOADS.with(|cell| {
        if let Some(ctrl) = cell.borrow_mut().as_mut() {
            f(ctrl);
        }
    });
}

pub(crate) fn with_library<F: FnOnce(&mut LibraryController)>(f: F) {
    LIBRARY.with(|cell| {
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

    let ctrl = DownloadController::new(runtime.clone(), shared_config.clone(), poller.clone(), ui.as_weak());
    ctrl.refresh_plex_index(ui.as_weak());
    ctrl.sync_ui(&ui);
    DOWNLOADS.with(|cell| {
        *cell.borrow_mut() = Some(ctrl);
    });
    with_downloads(|c| {
        let weak = ui.as_weak();
        c.load_remote_dir(&ui, weak);
    });

    let lib_ctrl = LibraryController::new(runtime.clone(), shared_config.clone());
    LIBRARY.with(|cell| {
        *cell.borrow_mut() = Some(lib_ctrl);
    });

    settings::sync_settings_ui(&ui, &shared_config.read().unwrap());

    wire_download_callbacks(&ui, shared_config.clone(), poller.clone());
    wire_library_and_settings_callbacks(&ui, runtime.clone(), shared_config, poller);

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

fn wire_library_and_settings_callbacks(
    ui: &AppWindow,
    runtime: Arc<tokio::runtime::Runtime>,
    shared_config: Arc<RwLock<HubConfig>>,
    poller: hub_core::PollerHandle,
) {
    let w = ui.as_weak();
    let cfg_tab = shared_config.clone();
    ui.on_tab_changed(move |tab| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            if tab == 2 {
                with_library(|c| {
                    if c.sections.is_empty() {
                        c.load_sections_and_activities(&app, w);
                    }
                });
            } else if tab == 3 {
                settings::sync_settings_ui(&app, &cfg_tab.read().unwrap());
            }
        }
    });

    let w = ui.as_weak();
    ui.on_lib_select_section(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                c.active_section_idx = idx as usize;
                c.load_items(&app, w);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_lib_scan_section(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.scan_section(idx as usize, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_lib_select_filter(move |filter| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                c.active_filter = filter;
                app.set_lib_active_filter(filter);
                c.load_items(&app, w);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_lib_select_item(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                c.selected_idx = Some(idx as usize);
                c.sync_items_ui(&app);
                c.load_selected_detail(&app, w);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_lib_refresh_metadata(move || {
        if let Some(app) = w.upgrade() {
            with_library(|c| c.refresh_selected_metadata(&app));
        }
    });

    let w = ui.as_weak();
    ui.on_lib_open_poster_picker(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.open_poster_picker(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_lib_pick_poster(move |key| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.pick_poster(key.into(), &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_lib_toggle_watched(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.toggle_selected_watched(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_lib_open_fix_match(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.open_fix_match(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_lib_search_match(move |title, year| {
        let w = w.clone();
        with_library(|c| c.search_match(title.into(), year.into(), w));
    });

    let w = ui.as_weak();
    ui.on_lib_apply_match(move |guid, name, year| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.apply_match(guid.into(), name.into(), year.into(), &app, w));
        }
    });

    // Library PR1: SubBar, Overview, Browse
    let w = ui.as_weak();
    ui.on_lib_subtab_changed(move |tab| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.set_subtab(tab, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_lib_segment_changed(move |seg| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.set_segment(seg, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_lib_cycle_section(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.cycle_section(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_lib_search_submitted(move |q| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.search_library(q.into(), &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_br_shuffle(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.browse_shuffle(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_br_toggle_unwatched(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.browse_toggle_unwatched(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_br_cycle_sort(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.browse_cycle_sort(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_br_select_letter(move |ch| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.browse_select_letter(ch.into(), &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_br_load_more(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.browse_load_more(&app, w));
        }
    });

    // Clicking any poster card in Overview, Browse, or Collection opens its Movie/Show detail page.
    let w = ui.as_weak();
    ui.on_lib_card_clicked(move |id| {
        let w = w.clone();
        let id_str: String = id.into();
        if !id_str.is_empty() {
            with_library(|c| {
                if let Some(client) = c.client() {
                    library::detail::open_item_detail(&c.runtime, client, id_str, w);
                }
            });
        }
    });

    // Collections & Collection detail
    let w = ui.as_weak();
    ui.on_col_open(move |id| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.open_collection_by_id(&String::from(id), &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_col_set_order(move |mode| {
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                c.collections.order = match mode {
                    1 => hub_core::CollectionOrder::Release,
                    2 => hub_core::CollectionOrder::Title,
                    _ => hub_core::CollectionOrder::Collection,
                };
                app.set_col_order_mode(mode);
                library::collections::sync_collection_detail(&c.collections, &app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_col_toggle_hide_watched(move || {
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                c.collections.hide_watched = !c.collections.hide_watched;
                app.set_col_hide_watched(c.collections.hide_watched);
                library::collections::sync_collection_detail(&c.collections, &app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_col_refresh(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.refresh_active_collection(&app, w));
        }
    });

    // Detail view (Movie / Show / Collection)
    let w = ui.as_weak();
    ui.on_det_go_back(move || {
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                c.collections.load_seq = c.collections.load_seq.wrapping_add(1);
            });
            app.set_lib_detail_mode(0);
        }
    });

    let w = ui.as_weak();
    ui.on_det_toggle_watched(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.det_toggle_watched(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_det_refresh_metadata(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.det_refresh_metadata(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_det_fix_match(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.det_fix_match(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_det_scan_show(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.det_scan_show(&app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_det_select_season(move |idx| {
        let w = w.clone();
        let mut ctx = None;
        with_library(|c| {
            if let Some(client) = c.client() {
                ctx = Some((c.runtime.clone(), client));
            }
        });
        if let Some((rt, client)) = ctx {
            library::detail::select_season(&rt, client, idx as usize, w);
        }
    });

    let w = ui.as_weak();
    ui.on_det_toggle_episode_watched(move |idx| {
        let w = w.clone();
        let mut ctx = None;
        with_library(|c| {
            if let Some(client) = c.client() {
                ctx = Some((c.runtime.clone(), client));
            }
        });
        if let Some((rt, client)) = ctx {
            library::detail::toggle_episode_watched(&rt, client, idx as usize, w);
        }
    });

    let w = ui.as_weak();
    ui.on_det_toggle_season_watched(move || {
        let w = w.clone();
        let mut ctx = None;
        with_library(|c| {
            if let Some(client) = c.client() {
                ctx = Some((c.runtime.clone(), client));
            }
        });
        if let Some((rt, client)) = ctx {
            library::detail::toggle_season_watched(&rt, client, w);
        }
    });

    // Edit details modal
    let w = ui.as_weak();
    ui.on_ed_open_modal(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            let mode = app.get_lib_detail_mode();
            if mode == 3 {
                let mut col_opt = None;
                with_library(|c| col_opt = c.collections.active_collection.clone());
                if let Some(col) = col_opt {
                    library::edit::open_edit_for_collection(&col, &app);
                }
            } else {
                let mut args = None;
                with_library(|c| {
                    if let (Some(client), Some(sec), Some(item)) =
                        (c.client(), c.active_section().cloned(), c.detail.active_item.clone())
                    {
                        args = Some((c.runtime.clone(), client, sec.key, item));
                    }
                });
                if let Some((rt, client, sec_key, item)) = args {
                    library::edit::open_edit_for_item(&rt, client, sec_key, &item, &app, w);
                }
            }
        }
    });

    let w = ui.as_weak();
    ui.on_ed_save(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            let mut args = None;
            with_library(|c| {
                if let (Some(client), Some(sec)) = (c.client(), c.active_section().cloned()) {
                    args = Some((c.runtime.clone(), client, sec.key));
                }
            });
            if let Some((rt, client, sec_key)) = args {
                library::edit::save_edit_details(&rt, client, sec_key, &app, w);
            }
        }
    });

    let w = ui.as_weak();
    ui.on_ed_select_tag_group(move |g| {
        if let Some(app) = w.upgrade() {
            with_library(|c| library::edit::sync_tag_group_ui(&c.edit, g, &app));
        }
    });

    let w = ui.as_weak();
    ui.on_ed_add_tag(move |tag| {
        if let Some(app) = w.upgrade() {
            let t = String::from(tag).trim().to_owned();
            if !t.is_empty() {
                let g = app.get_ed_tag_group().clamp(0, 3) as usize;
                with_library(|c| {
                    if !c.edit.cur_tags[g].contains(&t) {
                        c.edit.cur_tags[g].push(t);
                        c.edit.tag_locked[g] = true;
                    }
                    app.set_ed_new_tag("".into());
                    library::edit::sync_tag_group_ui(&c.edit, g as i32, &app);
                });
            }
        }
    });

    let w = ui.as_weak();
    ui.on_ed_remove_tag(move |tag| {
        if let Some(app) = w.upgrade() {
            let t = String::from(tag);
            let g = app.get_ed_tag_group().clamp(0, 3) as usize;
            with_library(|c| {
                c.edit.cur_tags[g].retain(|x| x != &t);
                c.edit.tag_locked[g] = true;
                library::edit::sync_tag_group_ui(&c.edit, g as i32, &app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_ed_toggle_tag_lock(move || {
        if let Some(app) = w.upgrade() {
            let g = app.get_ed_tag_group().clamp(0, 3) as usize;
            with_library(|c| {
                c.edit.tag_locked[g] = !c.edit.tag_locked[g];
                library::edit::sync_tag_group_ui(&c.edit, g as i32, &app);
            });
        }
    });

    // Artwork dialog (Poster / Background, upload & URL)
    let w = ui.as_weak();
    ui.on_art_open_modal(move |is_backdrop| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            let mode = app.get_lib_detail_mode();
            let mut args = None;
            with_library(|c| {
                let target_id = if mode == 3 {
                    c.collections.active_collection.as_ref().map(|col| col.rating_key.clone())
                } else {
                    c.detail.active_item.as_ref().map(|it| it.id.clone())
                };
                if let (Some(client), Some(id)) = (c.client(), target_id) {
                    args = Some((c.runtime.clone(), client, id));
                }
            });
            if let Some((rt, client, id)) = args {
                library::edit::open_artwork_dialog(&rt, client, id, is_backdrop, &app, w);
            }
        }
    });

    let w = ui.as_weak();
    ui.on_art_switch_mode(move |is_backdrop| {
        let w = w.clone();
        with_library(|c| {
            if let Some(client) = c.client() {
                library::edit::load_artwork_choices(
                    &c.runtime,
                    client,
                    c.edit.art_target_id.clone(),
                    is_backdrop,
                    w,
                );
            }
        });
    });

    let w = ui.as_weak();
    ui.on_art_pick(move |key| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            let is_backdrop = app.get_art_is_backdrop();
            let mode = app.get_lib_detail_mode();
            app.set_art_open(false);
            let mut args = None;
            with_library(|c| {
                if let Some(client) = c.client() {
                    args = Some((c.runtime.clone(), client, c.edit.art_target_id.clone()));
                }
            });
            if let Some((rt, client, id)) = args {
                let key_s = String::from(key);
                let rt2 = rt.clone();
                rt.spawn(async move {
                    let admin = client.admin();
                    let res = if is_backdrop {
                        admin.set_backdrop(&id, &key_s).await
                    } else {
                        admin.set_poster(&id, &key_s).await
                    };
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = w.upgrade() {
                            match res {
                                Ok(()) => {
                                    library::detail::show_toast(&rt2, &app, app.as_weak(), "Artwork updated", false);
                                    if mode == 3 {
                                        let w2 = app.as_weak();
                                        with_library(|c| c.refresh_active_collection(&app, w2));
                                    } else {
                                        library::detail::open_item_detail(&rt2, client, id, app.as_weak());
                                    }
                                }
                                Err(e) => library::detail::show_toast(&rt2, &app, app.as_weak(), &e.to_string(), true),
                            }
                        }
                    });
                });
            }
        }
    });

    let w = ui.as_weak();
    ui.on_art_upload_file(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade()
            && let Some(file) = rfd::FileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
            && let Ok(bytes) = std::fs::read(&file)
        {
            let is_backdrop = app.get_art_is_backdrop();
            let mode = app.get_lib_detail_mode();
            app.set_art_open(false);
            let mut args = None;
            with_library(|c| {
                if let Some(client) = c.client() {
                    args = Some((c.runtime.clone(), client, c.edit.art_target_id.clone()));
                }
            });
            if let Some((rt, client, id)) = args {
                let rt2 = rt.clone();
                rt.spawn(async move {
                    let admin = client.admin();
                    let res = if is_backdrop {
                        admin.upload_art(&id, bytes).await
                    } else {
                        admin.upload_poster(&id, bytes).await
                    };
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = w.upgrade() {
                            match res {
                                Ok(()) => {
                                    library::detail::show_toast(&rt2, &app, app.as_weak(), "Uploaded artwork to Plex", false);
                                    if mode == 3 {
                                        let w2 = app.as_weak();
                                        with_library(|c| c.refresh_active_collection(&app, w2));
                                    } else {
                                        library::detail::open_item_detail(&rt2, client, id, app.as_weak());
                                    }
                                }
                                Err(e) => library::detail::show_toast(&rt2, &app, app.as_weak(), &e.to_string(), true),
                            }
                        }
                    });
                });
            }
        }
    });

    let w = ui.as_weak();
    ui.on_art_apply_url(move |url| {
        let w = w.clone();
        let url_s = String::from(url).trim().to_owned();
        if url_s.is_empty() {
            return;
        }
        if let Some(app) = w.upgrade() {
            let is_backdrop = app.get_art_is_backdrop();
            let mode = app.get_lib_detail_mode();
            app.set_art_open(false);
            let mut args = None;
            with_library(|c| {
                if let Some(client) = c.client() {
                    args = Some((c.runtime.clone(), client, c.edit.art_target_id.clone()));
                }
            });
            if let Some((rt, client, id)) = args {
                let rt2 = rt.clone();
                rt.spawn(async move {
                    let admin = client.admin();
                    let res = if is_backdrop {
                        admin.art_from_url(&id, &url_s).await
                    } else {
                        admin.poster_from_url(&id, &url_s).await
                    };
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = w.upgrade() {
                            match res {
                                Ok(()) => {
                                    library::detail::show_toast(&rt2, &app, app.as_weak(), "Updated artwork from URL", false);
                                    if mode == 3 {
                                        let w2 = app.as_weak();
                                        with_library(|c| c.refresh_active_collection(&app, w2));
                                    } else {
                                        library::detail::open_item_detail(&rt2, client, id, app.as_weak());
                                    }
                                }
                                Err(e) => library::detail::show_toast(&rt2, &app, app.as_weak(), &e.to_string(), true),
                            }
                        }
                    });
                });
            }
        }
    });

    // Smart collection builder
    let w = ui.as_weak();
    ui.on_sb_open_new(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            let mut sec_info = None;
            with_library(|c| {
                if let Some(sec) = c.active_section() {
                    sec_info = Some((sec.key.clone(), sec.kind == "show"));
                }
            });
            if let Some((key, is_tv)) = sec_info {
                library::smart::open_new(key, is_tv, &app, w);
            }
        }
    });

    let w = ui.as_weak();
    ui.on_sb_open_edit(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            let mut info = None;
            with_library(|c| {
                if let (Some(col), Some(sec)) = (&c.collections.active_collection, c.active_section()) {
                    info = Some((
                        col.rating_key.clone(),
                        col.title.clone(),
                        sec.key.clone(),
                        sec.kind == "show",
                        col.content.clone(),
                    ));
                }
            });
            if let Some((ckey, title, skey, is_tv, content)) = info {
                library::smart::open_edit(ckey, title, skey, is_tv, content.as_deref(), &app, w);
            }
        }
    });

    let w = ui.as_weak();
    ui.on_sb_toggle_match_any(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                c.smart.filter.mode = if c.smart.filter.mode == plex::MatchMode::All {
                    plex::MatchMode::Any
                } else {
                    plex::MatchMode::All
                };
                library::smart::sync_builder_ui(&c.smart, &app);
                c.schedule_smart_preview(w);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_sb_add_rule(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.add_smart_rule(false, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_sb_remove_rule(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.remove_smart_rule(false, idx as usize, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_sb_cycle_rule_field(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.set_smart_rule_field(false, idx as usize, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_sb_cycle_rule_op(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.set_smart_rule_op(false, idx as usize, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_sb_update_rule_value(move |idx, val| {
        let w = w.clone();
        with_library(|c| c.update_smart_rule_value(false, idx as usize, val.into(), w));
    });

    let w = ui.as_weak();
    ui.on_sb_add_group(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.add_smart_rule(true, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_sb_toggle_group_any(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                if let Some(grp) = &mut c.smart.filter.nested {
                    grp.mode = if grp.mode == plex::MatchMode::All {
                        plex::MatchMode::Any
                    } else {
                        plex::MatchMode::All
                    };
                }
                library::smart::sync_builder_ui(&c.smart, &app);
                c.schedule_smart_preview(w);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_sb_add_group_rule(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.add_smart_rule(true, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_sb_remove_group_rule(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.remove_smart_rule(true, idx as usize, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_sb_cycle_group_field(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.set_smart_rule_field(true, idx as usize, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_sb_cycle_group_op(move |idx| {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| c.set_smart_rule_op(true, idx as usize, &app, w));
        }
    });

    let w = ui.as_weak();
    ui.on_sb_update_group_value(move |idx, val| {
        let w = w.clone();
        with_library(|c| c.update_smart_rule_value(true, idx as usize, val.into(), w));
    });

    let w = ui.as_weak();
    ui.on_sb_cycle_sort(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                c.smart.filter.sort = library::smart::cycle_sort(c.smart.filter.sort);
                library::smart::sync_builder_ui(&c.smart, &app);
                c.schedule_smart_preview(w);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_sb_toggle_desc(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_library(|c| {
                c.smart.filter.descending = !c.smart.filter.descending;
                library::smart::sync_builder_ui(&c.smart, &app);
                c.schedule_smart_preview(w);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_sb_save(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            let mut args = None;
            with_library(|c| {
                if let Some(client) = c.client() {
                    args = Some((c.runtime.clone(), client));
                }
            });
            if let Some((rt, client)) = args {
                library::smart::save_smart_collection(&rt, client, &app, w);
            }
        }
    });

    // Settings
    let w = ui.as_weak();
    let rt_pin = runtime.clone();
    let cfg_pin = shared_config.clone();
    let pol_pin = poller.clone();
    ui.on_set_start_pin(move || {
        settings::start_pin_signin(&rt_pin, cfg_pin.clone(), pol_pin.clone(), w.clone());
    });

    let w = ui.as_weak();
    let cfg_save = shared_config.clone();
    let pol_save = poller.clone();
    ui.on_set_save_plex(move |url, token| {
        if let Some(app) = w.upgrade() {
            settings::save_manual_plex(&cfg_save, &pol_save, &app, url.into(), token.into());
        }
    });

    let w = ui.as_weak();
    ui.on_set_pick_mapping_folder(move || {
        if let Some(app) = w.upgrade()
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            app.set_set_new_map_local(folder.to_string_lossy().to_string().into());
        }
    });

    let w = ui.as_weak();
    let cfg_add = shared_config.clone();
    let pol_add = poller.clone();
    ui.on_set_add_mapping(move |local, key, title, prefix| {
        if let Some(app) = w.upgrade() {
            settings::add_mapping(
                &cfg_add,
                &pol_add,
                &app,
                local.into(),
                key.into(),
                title.into(),
                prefix.into(),
            );
        }
    });

    let w = ui.as_weak();
    let cfg_rem = shared_config;
    let pol_rem = poller;
    ui.on_set_remove_mapping(move |idx| {
        if let Some(app) = w.upgrade() {
            settings::remove_mapping(&cfg_rem, &pol_rem, &app, idx as usize);
        }
    });
}

fn wire_download_callbacks(
    ui: &AppWindow,
    shared_config: Arc<RwLock<HubConfig>>,
    poller: hub_core::PollerHandle,
) {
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
    ui.on_gn_disconnect_remote(move || {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| c.disconnect_remote(&app));
        }
    });

    let w = ui.as_weak();
    ui.on_gn_connect_remote(move || {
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
                c.select_destination(idx as usize);
                c.sync_ui(&app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_local_go_up(move || {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                c.local_go_up();
                c.sync_ui(&app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_local_click_entry(move |idx| {
        if let Some(app) = w.upgrade() {
            with_downloads(|c| {
                c.local_enter(idx as usize);
                c.sync_ui(&app);
            });
        }
    });

    let w = ui.as_weak();
    ui.on_gn_open_assign_library(move || {
        let w = w.clone();
        if let Some(app) = w.upgrade() {
            with_downloads(|c| c.open_assign_library(&app, w));
        }
    });

    let w = ui.as_weak();
    let cfg_assign = shared_config;
    let pol_assign = poller;
    ui.on_gn_save_library_mapping(move |local, key, title, prefix| {
        if let Some(app) = w.upgrade() {
            settings::add_mapping(
                &cfg_assign,
                &pol_assign,
                &app,
                local.into(),
                key.into(),
                title.into(),
                prefix.into(),
            );
        }
    });

    let w = ui.as_weak();
    ui.on_gn_browse_folder(move || {
        if let Some(app) = w.upgrade()
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            with_downloads(|c| {
                if let Some(pos) = c.destinations.iter().position(|d| d.path == folder) {
                    c.select_destination(pos);
                } else {
                    let name = folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Folder")
                        .to_owned();
                    c.destinations.push(DestOption {
                        name,
                        path: folder.clone(),
                        plex_badge: "Not watched".to_owned(),
                        watched: false,
                    });
                    c.select_destination(c.destinations.len() - 1);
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
                id: s.item.id.clone().into(),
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
                id: recent.item.id.clone().into(),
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
