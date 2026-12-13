use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use hub_core::{HubConfig, HubSecrets, LibraryMapping, PollerHandle};
use plex::{DEFAULT_ACCOUNT_URL, PlexAccount};
use slint::{ModelRc, VecModel, Weak};
use tokio::runtime::Runtime;

use crate::{AppWindow, MappingRow, SiteSummaryRow};

pub fn sync_settings_ui(app: &AppWindow, cfg: &HubConfig) {
    let url = if cfg.plex.url.trim().is_empty() {
        "http://192.168.1.100:32400".to_owned()
    } else {
        cfg.plex.url.clone()
    };
    app.set_set_plex_url(url.into());

    if let Ok(Some(tok)) = HubSecrets::get_plex_token() {
        app.set_set_plex_token(tok.into());
    }

    let mappings: Vec<MappingRow> = cfg
        .mappings
        .iter()
        .map(|m| MappingRow {
            local_dir: m.local_dir.to_string_lossy().to_string().into(),
            section_title: format!("{} (id {})", m.section_title, m.section_key).into(),
            plex_prefix: m.plex_path_prefix.clone().unwrap_or_default().into(),
        })
        .collect();
    app.set_set_mappings(ModelRc::new(VecModel::from(mappings)));

    let ferry_cfg = ferry_core::Config::load().unwrap_or_default();
    let sites: Vec<SiteSummaryRow> = ferry_cfg
        .sites
        .iter()
        .map(|s| SiteSummaryRow {
            name: s.name.clone().into(),
            detail: format!("{}@{}:{} ({} roots)", s.user, s.host, s.port, s.roots.len()).into(),
        })
        .collect();
    app.set_set_sites(ModelRc::new(VecModel::from(sites)));
}

pub fn start_pin_signin(
    runtime: &Arc<Runtime>,
    hub_config: Arc<RwLock<HubConfig>>,
    poller: PollerHandle,
    ui_weak: Weak<AppWindow>,
) {
    let client_id = hub_config.read().unwrap().plex.client_id.clone();
    runtime.spawn(async move {
        let Ok(acct) = PlexAccount::new(DEFAULT_ACCOUNT_URL, &client_id) else {
            return;
        };
        let Ok(pin) = acct.create_pin().await else {
            return;
        };
        let code = pin.code.clone();
        let w = ui_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = w.upgrade() {
                app.set_set_plex_pin_code(code.into());
                app.set_set_plex_status("Waiting for plex.tv/link…".into());
            }
        });

        for _ in 0..90 {
            tokio::time::sleep(Duration::from_secs(2)).await;
            match acct.check_pin(pin.id).await {
                Ok(Some(token)) => {
                    let discovered = acct.discover(&token).await;
                    let (url, final_token, server_name) = match discovered {
                        Ok(srv) => (srv.url, srv.access_token, Some(srv.name)),
                        Err(_) => ("http://192.168.1.100:32400".to_owned(), token, None),
                    };
                    let _ = HubSecrets::set_plex_token(&final_token);
                    {
                        let mut cfg = hub_config.write().unwrap();
                        cfg.plex.url = url.clone();
                        cfg.plex.server_name = server_name;
                        let _ = cfg.save();
                    }
                    poller.trigger_refresh();
                    let w = ui_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = w.upgrade() {
                            app.set_set_plex_pin_code("".into());
                            app.set_set_plex_url(url.into());
                            app.set_set_plex_token(final_token.into());
                            app.set_set_plex_status("Signed in and saved to keyring".into());
                        }
                    });
                    return;
                }
                Ok(None) => continue,
                Err(e) => {
                    let msg = e.to_string();
                    let w = ui_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = w.upgrade() {
                            app.set_set_plex_pin_code("".into());
                            app.set_set_plex_status(msg.into());
                        }
                    });
                    return;
                }
            }
        }
    });
}

pub fn save_manual_plex(
    hub_config: &Arc<RwLock<HubConfig>>,
    poller: &PollerHandle,
    app: &AppWindow,
    url: String,
    token: String,
) {
    if !token.trim().is_empty() {
        let _ = HubSecrets::set_plex_token(token.trim());
    }
    {
        let mut cfg = hub_config.write().unwrap();
        cfg.plex.url = url.trim().to_owned();
        let _ = cfg.save();
    }
    poller.trigger_refresh();
    app.set_set_plex_status("Saved Plex settings".into());
}

pub fn add_mapping(
    hub_config: &Arc<RwLock<HubConfig>>,
    poller: &PollerHandle,
    app: &AppWindow,
    local_dir: String,
    section_key: String,
    section_title: String,
    plex_prefix: String,
) {
    let local = local_dir.trim();
    if local.is_empty() {
        return;
    }
    let mapping = LibraryMapping {
        local_dir: PathBuf::from(local),
        section_key: section_key.trim().to_owned(),
        section_title: section_title.trim().to_owned(),
        plex_path_prefix: {
            let p = plex_prefix.trim();
            (!p.is_empty()).then(|| p.to_owned())
        },
    };
    let cfg_snapshot = {
        let mut cfg = hub_config.write().unwrap();
        cfg.mappings.push(mapping);
        let _ = cfg.save();
        cfg.clone()
    };
    poller.trigger_refresh();
    sync_settings_ui(app, &cfg_snapshot);
    crate::with_downloads(|d| {
        d.refresh_destinations(&cfg_snapshot);
        d.sync_ui(app);
    });
}

pub fn remove_mapping(
    hub_config: &Arc<RwLock<HubConfig>>,
    poller: &PollerHandle,
    app: &AppWindow,
    idx: usize,
) {
    let cfg_snapshot = {
        let mut cfg = hub_config.write().unwrap();
        if idx < cfg.mappings.len() {
            cfg.mappings.remove(idx);
            let _ = cfg.save();
        }
        cfg.clone()
    };
    poller.trigger_refresh();
    sync_settings_ui(app, &cfg_snapshot);
    crate::with_downloads(|d| {
        d.refresh_destinations(&cfg_snapshot);
        d.sync_ui(app);
    });
}
