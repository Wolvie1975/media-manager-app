use plex::{MediaItem, Session};

/// Reachability and health state of the configured Plex server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PlexStatus {
    #[default]
    NotConfigured,
    Up {
        server_name: String,
        version: String,
        uptime_secs: u64,
    },
    Down {
        reason: String,
    },
}

/// Status of the configured Ferry SFTP/FTPS/FTP site.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SftpStatus {
    #[default]
    NotConfigured,
    Idle {
        site_name: String,
    },
    Connected {
        site_name: String,
    },
    Error {
        site_name: String,
        reason: String,
    },
}

/// A recently added item enriched with optional poster bytes and `VIA HUB` badge state.
#[derive(Debug, Clone)]
pub struct RecentItem {
    pub item: MediaItem,
    pub via_hub: bool,
    pub poster_bytes: Option<Vec<u8>>,
}

/// Active stream enriched with optional poster bytes.
#[derive(Debug, Clone)]
pub struct ActiveSession {
    pub session: Session,
    pub poster_bytes: Option<Vec<u8>>,
}

/// Snapshot of everything displayed on the Home screen and header status pills.
#[derive(Debug, Clone, Default)]
pub struct HomeSnapshot {
    pub plex_status: PlexStatus,
    pub sftp_status: SftpStatus,
    pub sessions: Vec<ActiveSession>,
    pub recently_added: Vec<RecentItem>,
    pub plex_cpu_pct: Option<f32>,
    pub library_free_bytes: Option<u64>,
}
