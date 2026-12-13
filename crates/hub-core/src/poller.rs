use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use plex::PlexClient;
use sysinfo::Disks;
use tokio::sync::{Notify, watch};
use tracing::{debug, warn};

use crate::config::{HubConfig, LibraryMapping};
use crate::state::{ActiveSession, HomeSnapshot, PlexStatus, RecentItem, SftpStatus};

const SESSIONS_INTERVAL: Duration = Duration::from_secs(5);
const HEALTH_INTERVAL: Duration = Duration::from_secs(30);
const RECENT_INTERVAL: Duration = Duration::from_secs(180);
const SEVEN_DAYS_SECS: i64 = 7 * 86_400;

/// Handle to control or trigger immediate refreshes on the background Home pollers.
#[derive(Clone)]
pub struct PollerHandle {
    refresh_notify: Arc<Notify>,
}

impl PollerHandle {
    /// Wake the pollers immediately (e.g. after saving Settings or finishing a download).
    pub fn trigger_refresh(&self) {
        self.refresh_notify.notify_waiters();
    }
}

/// Spawn background Tokio tasks for Home polling and return a `watch::Receiver<HomeSnapshot>`.
pub fn spawn_home_pollers(
    config: Arc<RwLock<HubConfig>>,
) -> (watch::Receiver<HomeSnapshot>, PollerHandle) {
    let (tx, rx) = watch::channel(HomeSnapshot::default());
    let notify = Arc::new(Notify::new());
    let handle = PollerHandle { refresh_notify: notify.clone() };

    let state = Arc::new(tokio::sync::Mutex::new(HomeSnapshot::default()));
    let poster_cache = Arc::new(tokio::sync::Mutex::new(HashMap::<String, Vec<u8>>::new()));

    // Spawn combined coordinator loop using independent intervals so all updates merge cleanly.
    tokio::spawn(async move {
        let mut sessions_tick = tokio::time::interval(SESSIONS_INTERVAL);
        let mut health_tick = tokio::time::interval(HEALTH_INTERVAL);
        let mut recent_tick = tokio::time::interval(RECENT_INTERVAL);
        let mut up_since: Option<Instant> = None;

        loop {
            tokio::select! {
                _ = sessions_tick.tick() => {
                    poll_sessions(&config, &state, &poster_cache).await;
                }
                _ = health_tick.tick() => {
                    poll_health(&config, &state, &mut up_since).await;
                }
                _ = recent_tick.tick() => {
                    poll_recent(&config, &state, &poster_cache).await;
                }
                _ = notify.notified() => {
                    poll_health(&config, &state, &mut up_since).await;
                    poll_sessions(&config, &state, &poster_cache).await;
                    poll_recent(&config, &state, &poster_cache).await;
                }
            }

            let snap = state.lock().await.clone();
            let _ = tx.send(snap);
        }
    });

    (rx, handle)
}

fn build_client(config: &Arc<RwLock<HubConfig>>) -> Option<(PlexClient, HubConfig)> {
    let cfg = config.read().ok()?.clone();
    let (url, token) = cfg.resolve_plex_credentials();
    let (url, token) = (url?, token?);
    match PlexClient::new(&url, &token, &cfg.plex.client_id) {
        Ok(client) => Some((client, cfg)),
        Err(e) => {
            warn!("invalid Plex client config: {e}");
            None
        }
    }
}

async fn poll_sessions(
    config: &Arc<RwLock<HubConfig>>,
    state: &Arc<tokio::sync::Mutex<HomeSnapshot>>,
    poster_cache: &Arc<tokio::sync::Mutex<HashMap<String, Vec<u8>>>>,
) {
    let Some((client, _)) = build_client(config) else {
        return;
    };

    match client.now_playing().await {
        Ok(sessions) => {
            let mut active = Vec::with_capacity(sessions.len());
            for session in sessions {
                let poster_bytes = fetch_poster_cached(&client, poster_cache, session.item.poster.as_deref(), 220).await;
                active.push(ActiveSession { session, poster_bytes });
            }
            state.lock().await.sessions = active;
        }
        Err(e) => {
            debug!("now_playing poll failed: {e}");
        }
    }
}

async fn poll_health(
    config: &Arc<RwLock<HubConfig>>,
    state: &Arc<tokio::sync::Mutex<HomeSnapshot>>,
    up_since: &mut Option<Instant>,
) {
    let sftp_status = detect_sftp_status();
    let mappings = config.read().map(|c| c.mappings.clone()).unwrap_or_default();
    let free_bytes = library_free_space(&mappings);

    let Some((client, cfg)) = build_client(config) else {
        *up_since = None;
        let mut guard = state.lock().await;
        guard.plex_status = PlexStatus::NotConfigured;
        guard.sftp_status = sftp_status;
        guard.plex_cpu_pct = None;
        guard.library_free_bytes = free_bytes;
        return;
    };

    match client.identity().await {
        Ok(id) => {
            let since = *up_since.get_or_insert_with(Instant::now);
            let uptime_secs = since.elapsed().as_secs();
            let admin = client.admin();
            let server_name = match admin.server_info().await {
                Ok(info) if !info.friendly_name.is_empty() => info.friendly_name,
                _ => cfg.plex.server_name.clone().unwrap_or_else(|| "Plex".to_owned()),
            };
            let cpu_pct = match admin.resources().await {
                Ok(samples) => samples
                    .last()
                    .and_then(|s| s.process_cpu_utilization.or(s.host_cpu_utilization)),
                Err(e) => {
                    debug!("resources poll failed: {e}");
                    None
                }
            };

            let mut guard = state.lock().await;
            guard.plex_status = PlexStatus::Up {
                server_name,
                version: id.version,
                uptime_secs,
            };
            guard.sftp_status = sftp_status;
            guard.plex_cpu_pct = cpu_pct;
            guard.library_free_bytes = free_bytes;
        }
        Err(e) => {
            *up_since = None;
            let mut guard = state.lock().await;
            guard.plex_status = PlexStatus::Down { reason: e.to_string() };
            guard.sftp_status = sftp_status;
            guard.plex_cpu_pct = None;
            guard.library_free_bytes = free_bytes;
        }
    }
}

async fn poll_recent(
    config: &Arc<RwLock<HubConfig>>,
    state: &Arc<tokio::sync::Mutex<HomeSnapshot>>,
    poster_cache: &Arc<tokio::sync::Mutex<HashMap<String, Vec<u8>>>>,
) {
    let Some((client, cfg)) = build_client(config) else {
        return;
    };

    let now_ts = jiff::Timestamp::now().as_second();
    match client.recently_added(32).await {
        Ok(items) => {
            let recent_items = filter_last_seven_days(items, now_ts);
            let via_hub_set: HashSet<String> = cfg
                .recent_via_hub
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect();

            let mut out = Vec::with_capacity(recent_items.len());
            for item in recent_items {
                let via_hub = via_hub_set.contains(&item.id.to_ascii_lowercase())
                    || via_hub_set.contains(&item.title.to_ascii_lowercase());
                let poster_bytes = fetch_poster_cached(&client, poster_cache, item.poster.as_deref(), 280).await;
                out.push(RecentItem { item, via_hub, poster_bytes });
            }
            state.lock().await.recently_added = out;
        }
        Err(e) => {
            debug!("recently_added poll failed: {e}");
        }
    }
}

async fn fetch_poster_cached(
    client: &PlexClient,
    cache: &Arc<tokio::sync::Mutex<HashMap<String, Vec<u8>>>>,
    thumb: Option<&str>,
    max_h: u32,
) -> Option<Vec<u8>> {
    let path = thumb?;
    let key = format!("{path}@{max_h}");
    if let Some(bytes) = cache.lock().await.get(&key) {
        return Some(bytes.clone());
    }
    match client.poster(path, max_h).await {
        Ok(bytes) => {
            cache.lock().await.insert(key, bytes.clone());
            Some(bytes)
        }
        Err(e) => {
            debug!("poster fetch failed for {path}: {e}");
            None
        }
    }
}

/// Keep items added within the last 7 days (or items without an `added_at` timestamp).
pub fn filter_last_seven_days(items: Vec<plex::MediaItem>, now_unix_secs: i64) -> Vec<plex::MediaItem> {
    let cutoff = now_unix_secs - SEVEN_DAYS_SECS;
    items
        .into_iter()
        .filter(|item| item.extra.added_at.is_none_or(|ts| ts >= cutoff))
        .take(12)
        .collect()
}

/// Compute total free bytes across unique mount points of mapped library directories,
/// or fall back to `/` if no library directories are mapped yet.
pub fn library_free_space(mappings: &[LibraryMapping]) -> Option<u64> {
    let disks = Disks::new_with_refreshed_list().ok()?;
    let mut paths: Vec<&Path> = mappings
        .iter()
        .map(|m| m.local_dir.as_path())
        .filter(|p| p.exists())
        .collect();
    if paths.is_empty() {
        paths.push(Path::new("/"));
    }

    let mut seen_mounts = HashSet::new();
    let mut total_free = 0u64;
    for path in &paths {
        if let Some(disk) = disks
            .iter()
            .filter(|d| path.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len())
            && seen_mounts.insert(disk.mount_point().to_path_buf())
        {
            total_free = total_free.saturating_add(disk.available_space());
        }
    }

    if !seen_mounts.is_empty() {
        return Some(total_free);
    }

    // Fallback when mount points aren't listed (e.g. restricted container/overlayfs).
    let fallback: u64 = paths.iter().filter_map(|p| fs4::available_space(p).ok()).sum();
    (fallback > 0).then_some(fallback)
}

fn detect_sftp_status() -> SftpStatus {
    match ferry_core::Config::load() {
        Ok(cfg) => match cfg.sites.first() {
            Some(site) => SftpStatus::Idle { site_name: site.name.clone() },
            None => SftpStatus::NotConfigured,
        },
        Err(_) => SftpStatus::NotConfigured,
    }
}
