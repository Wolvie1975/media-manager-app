use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use directories::UserDirs;
use ferry_core::config::{Config as FerryConfig, OnExists, Protocol, SortOrder};
use ferry_core::filezilla::{self, Import};
use ferry_core::remote::{RemoteEntry, sort_entries_by};
use ferry_core::transfer::{Command, Event, JobId, session_factory, spawn_engine};
use ferry_core::{HostKeys, Secrets, Session};
use hub_core::{HubConfig, InPlexStatus, PlexLibraryIndex, PollerHandle, scan_after_copy};
use plex::PlexClient;
use slint::{ModelRc, VecModel, Weak};
use tokio::runtime::Runtime;
use tokio::sync::mpsc::UnboundedSender;

use crate::{
    AppWindow, DestCard, ImportSiteRow, ImportSkippedRow, LocalEntryRow, PlexSectionOption, QueueJobRow, RemoteRow,
    RootChip, format,
};

#[derive(Clone)]
pub struct QueueEntry {
    pub id: u64,
    pub name: String,
    pub local_dir: PathBuf,
    pub status: String,
    pub done_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: u64,
    pub retryable: bool,
    pub failed: bool,
    pub done: bool,
    pub active: bool,
    pub detail: String,
}

#[derive(Clone)]
pub struct DestOption {
    pub name: String,
    pub path: PathBuf,
    pub plex_badge: String,
    pub watched: bool,
}

pub struct DownloadController {
    pub runtime: Arc<Runtime>,
    pub hub_config: Arc<RwLock<HubConfig>>,
    pub poller: PollerHandle,
    pub ferry_config: FerryConfig,
    pub sites: Arc<RwLock<Vec<ferry_core::Site>>>,
    pub secrets: Secrets,
    pub hostkeys: HostKeys,
    pub engine_tx: UnboundedSender<Command>,

    pub active_site_idx: usize,
    pub active_root_idx: usize,
    pub site_connected: bool,
    pub current_dir: String,
    pub raw_entries: Vec<RemoteEntry>,
    pub visible_entries: Vec<RemoteEntry>,
    pub selected_paths: HashSet<String>,
    pub search_query: String,
    pub newest_first: bool,
    pub hide_in_plex: bool,

    pub destinations: Vec<DestOption>,
    pub active_dest_idx: usize,
    pub current_local_dir: PathBuf,
    pub local_entries: Vec<(String, PathBuf, bool, u64)>,
    pub library_index: Arc<RwLock<PlexLibraryIndex>>,

    pub queue: Vec<QueueEntry>,
    pub pending_exists: Vec<(JobId, PathBuf)>,
    pub apply_exists_to_batch: Option<OnExists>,
    pub pending_import: Option<(PathBuf, Import, Vec<bool>)>,
}

impl DownloadController {
    pub fn new(
        runtime: Arc<Runtime>,
        hub_config: Arc<RwLock<HubConfig>>,
        poller: PollerHandle,
        ui_weak: Weak<AppWindow>,
    ) -> Self {
        let ferry_config = FerryConfig::load().unwrap_or_default();
        let secrets = Secrets::new();
        let hostkeys = HostKeys::load().unwrap_or_else(|_| HostKeys::at(PathBuf::from("/tmp/media-manager-hostkeys")));
        let sites = Arc::new(RwLock::new(ferry_config.sites.clone()));

        let (engine_tx, mut events) = {
            let _guard = runtime.enter();
            spawn_engine(
                ferry_config.transfers.clone(),
                session_factory(sites.clone(), secrets.clone(), hostkeys.clone()),
            )
        };

        let destinations = build_destinations(&hub_config.read().unwrap());
        let current_local_dir = destinations
            .first()
            .map(|d| d.path.clone())
            .unwrap_or_else(|| PathBuf::from("/"));
        let current_dir = ferry_config
            .sites
            .first()
            .and_then(|s| s.roots.first())
            .map(|r| r.path.clone())
            .unwrap_or_else(|| "/".to_owned());

        let library_index = Arc::new(RwLock::new(PlexLibraryIndex::new()));

        let mut ctrl = Self {
            runtime: runtime.clone(),
            hub_config: hub_config.clone(),
            poller,
            ferry_config,
            sites,
            secrets,
            hostkeys,
            engine_tx,
            active_site_idx: 0,
            active_root_idx: 0,
            site_connected: false,
            current_dir,
            raw_entries: Vec::new(),
            visible_entries: Vec::new(),
            selected_paths: HashSet::new(),
            search_query: String::new(),
            newest_first: true,
            hide_in_plex: false,
            destinations,
            active_dest_idx: 0,
            current_local_dir,
            local_entries: Vec::new(),
            library_index: library_index.clone(),
            queue: Vec::new(),
            pending_exists: Vec::new(),
            apply_exists_to_batch: None,
            pending_import: None,
        };

        // Listen for transfer events from ferry-core.
        runtime.spawn(async move {
            while let Some(ev) = events.recv().await {
                let weak = ui_weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = weak.upgrade() {
                        crate::with_downloads(|c| c.handle_transfer_event(&app, ev));
                    }
                });
            }
        });

        ctrl.refresh_local_dir();
        ctrl
    }

    pub fn refresh_local_dir(&mut self) {
        let mut entries = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.current_local_dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let meta = entry.metadata().ok();
                let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                entries.push((name, path, is_dir, size));
            }
        }
        entries.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
        });
        self.local_entries = entries;
    }

    pub fn select_destination(&mut self, idx: usize) {
        if let Some(dest) = self.destinations.get(idx) {
            self.active_dest_idx = idx;
            self.current_local_dir = dest.path.clone();
            self.refresh_local_dir();
        }
    }

    pub fn local_go_up(&mut self) {
        if let Some(parent) = self.current_local_dir.parent() {
            self.current_local_dir = parent.to_path_buf();
            self.refresh_local_dir();
        }
    }

    pub fn local_enter(&mut self, idx: usize) {
        if let Some((_, path, is_dir, _)) = self.local_entries.get(idx)
            && *is_dir
        {
            self.current_local_dir = path.clone();
            self.refresh_local_dir();
        }
    }

    pub fn open_assign_library(&self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let local_str = self.current_local_dir.to_string_lossy().to_string();
        app.set_assign_local_dir(local_str.into());
        app.set_assign_docker_prefix("".into());
        app.set_assign_error("".into());
        app.set_assign_sections(ModelRc::new(VecModel::from(Vec::<PlexSectionOption>::new())));
        app.set_assign_open(true);

        let cfg = self.hub_config.read().unwrap().clone();
        let (url, token) = cfg.resolve_plex_credentials();
        let (Some(url), Some(token)) = (url, token) else {
            app.set_assign_error("Connect Plex in Settings first.".into());
            return;
        };

        self.runtime.spawn(async move {
            let result = match PlexClient::new(&url, &token, &cfg.plex.client_id) {
                Ok(client) => client.sections().await.map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    match result {
                        Ok(sections) => {
                            let rows: Vec<PlexSectionOption> = sections
                                .into_iter()
                                .filter(|s| s.kind == "movie" || s.kind == "show")
                                .map(|s| PlexSectionOption {
                                    key: s.key.into(),
                                    title: s.title.into(),
                                    kind: s.kind.into(),
                                })
                                .collect();
                            if rows.is_empty() {
                                app.set_assign_error("No movie or TV libraries found on Plex.".into());
                            }
                            app.set_assign_sections(ModelRc::new(VecModel::from(rows)));
                        }
                        Err(err) => {
                            app.set_assign_error(err.into());
                        }
                    }
                }
            });
        });
    }

    pub fn refresh_destinations(&mut self, cfg: &HubConfig) {
        self.destinations = build_destinations(cfg);
        if self.active_dest_idx >= self.destinations.len() {
            self.active_dest_idx = 0;
        }
    }

    pub fn refresh_plex_index(&self, ui_weak: Weak<AppWindow>) {
        let cfg = self.hub_config.read().unwrap().clone();
        let (url, token) = cfg.resolve_plex_credentials();
        let (Some(url), Some(token)) = (url, token) else {
            return;
        };
        let index_arc = self.library_index.clone();
        self.runtime.spawn(async move {
            let Ok(client) = PlexClient::new(&url, &token, &cfg.plex.client_id) else {
                return;
            };
            let Ok(sections) = client.sections().await else {
                return;
            };
            let mut idx = PlexLibraryIndex::new();
            for sec in sections {
                if sec.kind != "movie" && sec.kind != "show" {
                    continue;
                }
                if let Ok((items, _)) = client.section_items(&sec.key, 0, 500, &[]).await {
                    for item in items {
                        idx.insert_item(&item);
                        if sec.kind == "show"
                            && let Ok(seasons) = client.show_seasons(&item.id).await
                        {
                            for season in seasons {
                                idx.insert_season(&item.id, season.index);
                                if let Ok(eps) = client.season_episodes(&season.rating_key).await {
                                    idx.insert_episodes(&item.id, &eps);
                                }
                            }
                        }
                    }
                }
            }
            *index_arc.write().unwrap() = idx;
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    crate::with_downloads(|c| {
                        c.recompute_visible();
                        c.sync_ui(&app);
                    });
                }
            });
        });
    }

    pub fn load_remote_dir(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let site = {
            let guard = self.sites.read().unwrap();
            guard.get(self.active_site_idx).cloned()
        };
        let Some(site) = site else {
            self.sync_ui(app);
            return;
        };

        let dir = self.current_dir.clone();
        let secrets = self.secrets.clone();
        let hostkeys = self.hostkeys.clone();
        app.set_gn_loading(true);
        app.set_gn_error_banner("".into());

        self.runtime.spawn(async move {
            let result = match Session::open(site, &secrets, &hostkeys).await {
                Ok(mut session) => {
                    let res = session.list(&dir).await;
                    session.close().await;
                    res.map_err(|e| e.to_string())
                }
                Err(e) => Err(e.to_string()),
            };
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    crate::with_downloads(|c| {
                        app.set_gn_loading(false);
                        match result {
                            Ok(entries) => {
                                c.site_connected = true;
                                c.raw_entries = entries;
                                c.selected_paths.clear();
                                c.recompute_visible();
                            }
                            Err(err) => {
                                c.site_connected = false;
                                app.set_gn_error_banner(err.into());
                            }
                        }
                        c.sync_ui(&app);
                    });
                }
            });
        });
    }

    pub fn disconnect_remote(&mut self, app: &AppWindow) {
        self.site_connected = false;
        self.raw_entries.clear();
        self.visible_entries.clear();
        self.selected_paths.clear();
        app.set_gn_error_banner("".into());
        app.set_sftp_pill_detail("SFTP · disconnected".into());
        app.set_sftp_pill_color(crate::COLOR_MUTED);
        self.sync_ui(app);
    }

    pub fn recompute_visible(&mut self) {
        let mut list = self.raw_entries.clone();
        let order = if self.newest_first {
            SortOrder::Newest
        } else {
            SortOrder::Name
        };
        sort_entries_by(&mut list, order);

        let q = self.search_query.trim().to_ascii_lowercase();
        let parent_ctx = self.parent_context();
        let index = self.library_index.read().unwrap();

        list.retain(|e| {
            if !q.is_empty() && !e.name.to_ascii_lowercase().contains(&q) {
                return false;
            }
            if self.hide_in_plex && index.check(&e.name, parent_ctx.as_deref()) == InPlexStatus::InLibrary {
                return false;
            }
            true
        });

        self.visible_entries = list;
    }

    pub fn sync_ui(&self, app: &AppWindow) {
        let site_opt = self.sites.read().unwrap().get(self.active_site_idx).cloned();
        if let Some(site) = &site_opt {
            app.set_gn_site_configured(true);
            app.set_gn_site_connected(self.site_connected);
            app.set_gn_site_label(site.name.to_uppercase().into());
            app.set_gn_site_detail(format!("{} · read-only", protocol_label(site.protocol)).into());
            if self.site_connected {
                app.set_sftp_pill_label(site.name.clone().into());
                app.set_sftp_pill_detail("SFTP · connected".into());
                app.set_sftp_pill_color(crate::COLOR_OK);
            }

            let chips: Vec<RootChip> = site
                .roots
                .iter()
                .enumerate()
                .map(|(i, r)| RootChip {
                    id: r.path.clone().into(),
                    label: r.label.clone().into(),
                    active: i == self.active_root_idx,
                })
                .collect();
            app.set_gn_roots(ModelRc::new(VecModel::from(chips)));

            let at_root = site
                .roots
                .get(self.active_root_idx)
                .is_some_and(|r| r.path.trim_end_matches('/') == self.current_dir.trim_end_matches('/'));
            app.set_gn_can_go_up(!at_root && self.current_dir != "/");
        } else {
            app.set_gn_site_configured(false);
            app.set_gn_site_connected(false);
            app.set_gn_roots(ModelRc::new(VecModel::from(Vec::<RootChip>::new())));
            app.set_gn_can_go_up(false);
        }

        app.set_gn_breadcrumb(self.current_dir.clone().into());

        let copying_names: HashSet<&str> = self
            .queue
            .iter()
            .filter(|q| q.active)
            .map(|q| q.name.as_str())
            .collect();

        let parent_ctx = self.parent_context();
        let index = self.library_index.read().unwrap();

        let rows: Vec<RemoteRow> = self
            .visible_entries
            .iter()
            .map(|e| {
                let is_copying = copying_names.contains(e.name.as_str());
                let (in_plex_text, in_plex_state) = if is_copying {
                    ("Copying…", 2)
                } else if index.check(&e.name, parent_ctx.as_deref()) == InPlexStatus::InLibrary {
                    ("In library", 1)
                } else {
                    ("Not in Plex", 0)
                };
                RemoteRow {
                    name: e.name.clone().into(),
                    size_text: if e.is_dir() {
                        "—".into()
                    } else {
                        e.size.map(format::format_bytes).unwrap_or_else(|| "—".to_owned()).into()
                    },
                    added_text: format::format_added_at(
                        e.modified
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs() as i64),
                    )
                    .into(),
                    in_plex_text: in_plex_text.into(),
                    in_plex_state,
                    is_dir: e.is_dir(),
                    selected: self.selected_paths.contains(&e.path),
                }
            })
            .collect();
        app.set_gn_entries(ModelRc::new(VecModel::from(rows)));

        let sel_bytes: u64 = self
            .visible_entries
            .iter()
            .filter(|e| self.selected_paths.contains(&e.path))
            .filter_map(|e| e.size)
            .sum();
        app.set_gn_selected_count(self.selected_paths.len() as i32);
        app.set_gn_selected_size(format::format_bytes(sel_bytes).into());

        // Destinations
        app.set_gn_dest_path(self.current_local_dir.to_string_lossy().to_string().into());
        app.set_gn_local_can_go_up(self.current_local_dir.parent().is_some());
        let local_rows: Vec<LocalEntryRow> = self
            .local_entries
            .iter()
            .map(|(name, _, is_dir, size)| LocalEntryRow {
                name: name.clone().into(),
                is_dir: *is_dir,
                size_text: if *is_dir {
                    "—".into()
                } else {
                    format::format_bytes(*size).into()
                },
            })
            .collect();
        app.set_gn_local_entries(ModelRc::new(VecModel::from(local_rows)));
        let dest_cards: Vec<DestCard> = self
            .destinations
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let free = fs4::available_space(&d.path).ok();
                let total = fs4::total_space(&d.path).ok();
                let (free_text, used_ratio) = match (free, total) {
                    (Some(f), Some(t)) if t > 0 => (
                        format!("{} of {}", format::format_free_bytes(f), format::format_bytes(t)),
                        ((t - f) as f32 / t as f32).clamp(0.0, 1.0),
                    ),
                    (Some(f), _) => (format::format_free_bytes(f), 0.15),
                    _ => ("Unavailable".to_owned(), 0.0),
                };
                DestCard {
                    name: d.name.clone().into(),
                    path: d.path.to_string_lossy().to_string().into(),
                    free_text: free_text.into(),
                    used_ratio,
                    plex_badge: d.plex_badge.clone().into(),
                    watched: d.watched,
                    selected: i == self.active_dest_idx,
                }
            })
            .collect();
        app.set_gn_destinations(ModelRc::new(VecModel::from(dest_cards)));

        self.sync_queue_ui(app);
    }

    fn sync_queue_ui(&self, app: &AppWindow) {
        let rows: Vec<QueueJobRow> = self
            .queue
            .iter()
            .rev()
            .map(|q| {
                let progress = match q.total_bytes {
                    Some(t) if t > 0 => (q.done_bytes as f32 / t as f32).clamp(0.0, 1.0),
                    _ if q.done => 1.0,
                    _ => 0.0,
                };
                QueueJobRow {
                    id: q.id as i32,
                    name: q.name.clone().into(),
                    status: q.status.clone().into(),
                    progress,
                    detail: q.detail.clone().into(),
                    retryable: q.retryable,
                    failed: q.failed,
                    done: q.done,
                    active: q.active,
                }
            })
            .collect();
        app.set_queue_jobs(ModelRc::new(VecModel::from(rows)));

        let active_count = self.queue.iter().filter(|q| q.active).count();
        app.set_finished_downloads((self.queue.len() - active_count) as i32);
        if let Some(current) = self.queue.iter().find(|q| q.active && q.status == "Downloading") {
            let pct = match current.total_bytes {
                Some(t) if t > 0 => (current.done_bytes as f32 / t as f32).clamp(0.0, 1.0),
                _ => 0.0,
            };
            let speed = format::format_speed(current.speed_bps);
            app.set_gn_queue_headline(
                format!("{} · {:.0}% · {}", current.name, pct * 100.0, speed).into(),
            );
            app.set_gn_queue_progress(pct);
            app.set_gn_queue_active(true);
        } else {
            app.set_gn_queue_headline(
                if active_count > 0 {
                    format!("{active_count} queued")
                } else {
                    "No active downloads".to_owned()
                }
                .into(),
            );
            app.set_gn_queue_progress(0.0);
            app.set_gn_queue_active(active_count > 0);
        }
        app.set_queue_modal_summary(format!("{} total · {} active", self.queue.len(), active_count).into());
    }

    pub fn copy_selected(&mut self, app: &AppWindow) {
        let Some(site) = self.sites.read().unwrap().get(self.active_site_idx).cloned() else {
            return;
        };
        if self.destinations.is_empty() && !self.current_local_dir.exists() {
            return;
        }
        let items: Vec<RemoteEntry> = self
            .visible_entries
            .iter()
            .filter(|e| self.selected_paths.contains(&e.path))
            .cloned()
            .collect();
        if items.is_empty() {
            return;
        }
        self.apply_exists_to_batch = None;
        let _ = self.engine_tx.send(Command::Copy {
            site_id: site.id,
            items,
            local_dir: self.current_local_dir.clone(),
        });
        app.set_gn_queue_headline("Checking…".into());
    }

    fn handle_transfer_event(&mut self, app: &AppWindow, ev: Event) {
        match ev {
            Event::Scanning { files, path } => {
                app.set_gn_queue_headline(format!("Scanning ({files} files): {path}").into());
            }
            Event::Queued(job) => {
                let name = job.name().to_owned();
                let detail = format!("→ {}", job.local_dir.display());
                self.queue.push(QueueEntry {
                    id: job.id,
                    name,
                    local_dir: job.local_dir,
                    status: "Queued".to_owned(),
                    done_bytes: 0,
                    total_bytes: job.size,
                    speed_bps: 0,
                    retryable: false,
                    failed: false,
                    done: false,
                    active: true,
                    detail,
                });
            }
            Event::Started(id) => {
                if let Some(q) = self.queue.iter_mut().find(|q| q.id == id) {
                    q.status = "Downloading".to_owned();
                }
            }
            Event::Progress {
                id,
                done,
                total,
                bytes_per_sec,
            } => {
                if let Some(q) = self.queue.iter_mut().find(|q| q.id == id) {
                    q.done_bytes = done;
                    q.total_bytes = total.or(q.total_bytes);
                    q.speed_bps = bytes_per_sec;
                    let total_str = q.total_bytes.map(format::format_bytes).unwrap_or_else(|| "?".into());
                    q.detail = format!(
                        "{} of {} · {}",
                        format::format_bytes(done),
                        total_str,
                        format::format_speed(bytes_per_sec)
                    );
                }
            }
            Event::Exists { id, local } => {
                if let Some(choice) = self.apply_exists_to_batch {
                    let _ = self.engine_tx.send(Command::ResolveExists(id, choice));
                } else {
                    self.pending_exists.push((id, local));
                    if self.pending_exists.len() == 1 {
                        app.set_exists_path(self.pending_exists[0].1.to_string_lossy().to_string().into());
                        app.set_exists_open(true);
                    }
                }
            }
            Event::Skipped { id, .. } => {
                if let Some(q) = self.queue.iter_mut().find(|q| q.id == id) {
                    q.status = "Skipped".to_owned();
                    q.active = false;
                }
            }
            Event::Done { id, local } => {
                let mut completed_dir: Option<PathBuf> = None;
                let mut completed_name = String::new();
                if let Some(q) = self.queue.iter_mut().find(|q| q.id == id) {
                    q.status = "Done".to_owned();
                    q.done = true;
                    q.active = false;
                    q.done_bytes = q.total_bytes.unwrap_or(q.done_bytes);
                    completed_dir = Some(q.local_dir.clone());
                    completed_name = q.name.clone();
                }

                // Refresh local folder listing so finished files appear immediately.
                self.refresh_local_dir();
                self.sync_ui(app);

                // Trigger Plex partial scan once all active jobs for this folder finish.
                if let Some(dir) = completed_dir {
                    let still_running_in_dir = self.queue.iter().any(|q| q.active && q.local_dir == dir);
                    if !still_running_in_dir {
                        let mut cfg = self.hub_config.write().unwrap();
                        if !completed_name.is_empty() && !cfg.recent_via_hub.contains(&completed_name) {
                            cfg.recent_via_hub.push(completed_name);
                            let _ = cfg.save();
                        }
                        let cfg_clone = cfg.clone();
                        drop(cfg);

                        let poller = self.poller.clone();
                        self.runtime.spawn(async move {
                            let _ = scan_after_copy(&cfg_clone, &local).await;
                            poller.trigger_refresh();
                        });
                    }
                }
            }
            Event::Failed {
                id,
                error,
                retryable,
            } => {
                if let Some(q) = self.queue.iter_mut().find(|q| q.id == id) {
                    q.status = "Failed".to_owned();
                    q.failed = true;
                    q.active = false;
                    q.retryable = retryable;
                    q.detail = error;
                }
            }
            Event::Cancelled(id) => {
                if let Some(q) = self.queue.iter_mut().find(|q| q.id == id) {
                    q.status = "Cancelled".to_owned();
                    q.active = false;
                }
            }
            Event::NotEnoughSpace { needed, free, dir } => {
                app.set_gn_error_banner(
                    format!(
                        "Not enough space in {}: need {}, only {} free",
                        dir.display(),
                        format::format_bytes(needed),
                        format::format_bytes(free)
                    )
                    .into(),
                );
            }
            Event::CopyFailed { error } => {
                app.set_gn_error_banner(error.into());
            }
            Event::BatchQueued { count, bytes } => {
                app.set_gn_queue_headline(
                    format!("Queued {count} files ({})", format::format_bytes(bytes)).into(),
                );
            }
        }
        self.sync_queue_ui(app);
    }

    pub fn resolve_exists(&mut self, app: &AppWindow, choice_idx: i32, apply_all: bool) {
        let choice = match choice_idx {
            1 => OnExists::Overwrite,
            2 => OnExists::Rename,
            _ => OnExists::Skip,
        };
        if apply_all {
            self.apply_exists_to_batch = Some(choice);
        }
        if let Some((id, _)) = self.pending_exists.first().cloned() {
            self.pending_exists.remove(0);
            let _ = self.engine_tx.send(Command::ResolveExists(id, choice));
        }
        if apply_all {
            for (id, _) in self.pending_exists.drain(..) {
                let _ = self.engine_tx.send(Command::ResolveExists(id, choice));
            }
        } else if let Some((_, next_path)) = self.pending_exists.first() {
            app.set_exists_path(next_path.to_string_lossy().to_string().into());
            app.set_exists_open(true);
        }
    }

    pub fn open_filezilla_default(&mut self, app: &AppWindow) {
        app.set_filezilla_error("".into());
        match filezilla::find() {
            Ok(path) => self.load_filezilla_path(app, path),
            Err(e) => {
                app.set_filezilla_source("".into());
                app.set_filezilla_error(e.to_string().into());
                app.set_filezilla_sites(ModelRc::new(VecModel::from(Vec::<ImportSiteRow>::new())));
                app.set_filezilla_skipped(ModelRc::new(VecModel::from(Vec::<ImportSkippedRow>::new())));
            }
        }
        app.set_filezilla_open(true);
    }

    pub fn load_filezilla_path(&mut self, app: &AppWindow, path: PathBuf) {
        app.set_filezilla_source(path.to_string_lossy().to_string().into());
        match filezilla::import_file(&path) {
            Ok(import) => {
                let selected = vec![true; import.sites.len()];
                self.pending_import = Some((path, import, selected));
                self.sync_filezilla_ui(app);
            }
            Err(e) => {
                app.set_filezilla_error(e.to_string().into());
            }
        }
    }

    pub fn sync_filezilla_ui(&self, app: &AppWindow) {
        let Some((_, import, selected)) = &self.pending_import else {
            return;
        };
        let site_rows: Vec<ImportSiteRow> = import
            .sites
            .iter()
            .enumerate()
            .map(|(i, s)| ImportSiteRow {
                name: s.site.name.clone().into(),
                protocol: protocol_label(s.site.protocol).into(),
                target: format!("{}@{}:{}", s.site.user, s.site.host, s.site.port).into(),
                note: s.note.clone().unwrap_or_default().into(),
                selected: selected.get(i).copied().unwrap_or(true),
            })
            .collect();
        let skip_rows: Vec<ImportSkippedRow> = import
            .skipped
            .iter()
            .map(|(n, r)| ImportSkippedRow {
                name: n.clone().into(),
                reason: r.clone().into(),
            })
            .collect();
        app.set_filezilla_sites(ModelRc::new(VecModel::from(site_rows)));
        app.set_filezilla_skipped(ModelRc::new(VecModel::from(skip_rows)));
        app.set_filezilla_error("".into());
    }

    pub fn confirm_filezilla_import(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some((_, mut import, selected)) = self.pending_import.take() else {
            return;
        };
        let mut sel_iter = selected.into_iter();
        import.sites.retain(|_| sel_iter.next().unwrap_or(false));

        let (added, _skipped) = filezilla::merge(&mut self.ferry_config, import, &[]);
        for item in &added {
            if let Some(pw) = &item.password {
                let _ = self.secrets.set_password(&item.site.id, pw.expose());
            }
        }
        let _ = self.ferry_config.save();
        *self.sites.write().unwrap() = self.ferry_config.sites.clone();
        if let Some(first) = self.ferry_config.sites.first() {
            self.active_site_idx = 0;
            self.active_root_idx = 0;
            self.current_dir = first
                .roots
                .first()
                .map(|r| r.path.clone())
                .unwrap_or_else(|| "/".to_owned());
        }
        app.set_filezilla_open(false);
        self.poller.trigger_refresh();
        self.load_remote_dir(app, ui_weak);
    }

    fn parent_context(&self) -> Option<String> {
        let trimmed = self.current_dir.trim_end_matches('/');
        let name = trimmed.rsplit('/').next()?;
        (!name.is_empty()).then(|| name.to_owned())
    }
}

fn build_destinations(cfg: &HubConfig) -> Vec<DestOption> {
    let mut out: Vec<DestOption> = cfg
        .mappings
        .iter()
        .map(|m| DestOption {
            name: m.section_title.clone(),
            path: m.local_dir.clone(),
            plex_badge: format!("Plex: {}", m.section_title),
            watched: true,
        })
        .collect();

    let downloads = UserDirs::new()
        .and_then(|u| u.download_dir().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("~/Downloads"));

    let mut pinned: Vec<PathBuf> = cfg.mappings.iter().map(|m| m.local_dir.clone()).collect();
    pinned.push(downloads.clone());

    for drive in ferry_core::drives::local_drives(&pinned) {
        if !out.iter().any(|d| d.path == drive.mount) {
            out.push(DestOption {
                name: drive.label.clone(),
                path: drive.mount.clone(),
                plex_badge: drive.meta(),
                watched: false,
            });
        }
    }

    if !out.iter().any(|d| d.path == downloads) {
        out.push(DestOption {
            name: "Downloads".to_owned(),
            path: downloads,
            plex_badge: "Not watched".to_owned(),
            watched: false,
        });
    }
    out
}

fn protocol_label(p: Protocol) -> &'static str {
    match p {
        Protocol::Sftp => "SFTP",
        Protocol::Ftps => "FTPS",
        Protocol::Ftp => "FTP",
    }
}

/// Handle `media-manager --import-filezilla [file] --dry-run` from the CLI.
pub fn try_cli_import_filezilla() -> Option<anyhow::Result<()>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let idx = args.iter().position(|a| a == "--import-filezilla")?;
    let dry_run = args.iter().any(|a| a == "--dry-run");
    let file_arg = args.get(idx + 1).filter(|a| !a.starts_with('-')).map(PathBuf::from);

    let res = (|| -> anyhow::Result<()> {
        let path = match file_arg {
            Some(p) => p,
            None => filezilla::find()?,
        };
        let import = filezilla::import_file(&path)?;
        println!("FileZilla source: {}", path.display());
        println!("Sites to import ({}):", import.sites.len());
        for s in &import.sites {
            println!("  - {} ({}) {}@{}:{}", s.site.name, protocol_label(s.site.protocol), s.site.user, s.site.host, s.site.port);
        }
        if !import.skipped.is_empty() {
            println!("Skipped ({}):", import.skipped.len());
            for (name, reason) in &import.skipped {
                println!("  - {name}: {reason}");
            }
        }
        if dry_run {
            println!("Dry run: no changes saved.");
        }
        Ok(())
    })();

    Some(res)
}
