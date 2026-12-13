use std::path::{Path, PathBuf};

use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SERVICE_NAME: &str = "media-manager";
const PLEX_TOKEN_KEY: &str = "plex-token";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("could not determine config directory")]
    NoConfigDir,
    #[error("reading config: {0}")]
    Io(#[from] std::io::Error),
    #[error("parsing config: {0}")]
    TomlDe(#[from] toml::de::Error),
    #[error("serializing config: {0}")]
    TomlSer(#[from] toml::ser::Error),
    #[error("keyring error: {0}")]
    Keyring(#[from] keyring::Error),
}

/// Top-level application config stored at `~/.config/media-manager/config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HubConfig {
    pub plex: PlexConfig,
    pub mappings: Vec<LibraryMapping>,
    /// Titles or rating keys recently imported through Media Hub (for the `VIA HUB` badge).
    pub recent_via_hub: Vec<String>,
    /// Last selected Library tab (`0` Movies, `1` TV Shows, `2` Collections).
    pub last_library_tab: Option<u8>,
    /// Last selected Plex library section key.
    pub last_library_section_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlexConfig {
    pub url: String,
    pub client_id: String,
    pub server_name: Option<String>,
}

impl Default for PlexConfig {
    fn default() -> Self {
        Self {
            url: String::new(),
            client_id: default_client_id(),
            server_name: None,
        }
    }
}

/// Maps a local download destination folder to a Plex library section,
/// with optional host-to-container path translation for Dockerized Plex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryMapping {
    pub local_dir: PathBuf,
    pub section_key: String,
    pub section_title: String,
    /// Path prefix inside Plex's Docker container corresponding to `local_dir`.
    pub plex_path_prefix: Option<String>,
}

impl LibraryMapping {
    /// Translate a local path under `self.local_dir` to the path Plex sees.
    pub fn translate_path(&self, local_path: &Path) -> Option<String> {
        let rel = local_path.strip_prefix(&self.local_dir).ok()?;
        let base = self
            .plex_path_prefix
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.local_dir.to_str().unwrap_or_default());
        let base = base.trim_end_matches('/');
        if rel.as_os_str().is_empty() {
            Some(base.to_owned())
        } else {
            Some(format!("{base}/{}", rel.to_string_lossy().trim_start_matches('/')))
        }
    }
}

impl HubConfig {
    /// Returns `~/.config/media-manager/config.toml`.
    pub fn path() -> Result<PathBuf, ConfigError> {
        let base = BaseDirs::new().ok_or(ConfigError::NoConfigDir)?;
        Ok(base.config_dir().join("media-manager").join("config.toml"))
    }

    /// Load config from disk, returning defaults if the file does not exist yet.
    pub fn load() -> Result<Self, ConfigError> {
        let path = Self::path()?;
        match std::fs::read_to_string(&path) {
            Ok(raw) => Ok(toml::from_str(&raw)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(ConfigError::Io(e)),
        }
    }

    /// Persist config to disk, creating parent directories if needed.
    pub fn save(&self) -> Result<(), ConfigError> {
        let path = Self::path()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self)?;
        std::fs::write(path, body)?;
        Ok(())
    }

    /// Resolve effective `(url, token)` from config/keyring, falling back to `PLEX_URL` / `PLEX_TOKEN` env vars.
    pub fn resolve_plex_credentials(&self) -> (Option<String>, Option<String>) {
        let url = if !self.plex.url.trim().is_empty() {
            Some(self.plex.url.trim().to_owned())
        } else {
            std::env::var("PLEX_URL").ok().filter(|s| !s.trim().is_empty())
        };
        let token = HubSecrets::get_plex_token()
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| std::env::var("PLEX_TOKEN").ok().filter(|s| !s.trim().is_empty()));
        (url, token)
    }
}

/// System keyring wrapper for sensitive credentials (Plex token).
pub struct HubSecrets;

impl HubSecrets {
    pub fn get_plex_token() -> Result<Option<String>, ConfigError> {
        let entry = keyring::Entry::new(SERVICE_NAME, PLEX_TOKEN_KEY)?;
        match entry.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(ConfigError::Keyring(e)),
        }
    }

    pub fn set_plex_token(token: &str) -> Result<(), ConfigError> {
        let entry = keyring::Entry::new(SERVICE_NAME, PLEX_TOKEN_KEY)?;
        entry.set_password(token)?;
        Ok(())
    }

    pub fn delete_plex_token() -> Result<(), ConfigError> {
        let entry = keyring::Entry::new(SERVICE_NAME, PLEX_TOKEN_KEY)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(ConfigError::Keyring(e)),
        }
    }
}

fn default_client_id() -> String {
    let host = sysinfo::System::host_name().unwrap_or_else(|_| "fedora".to_owned());
    format!("media-manager-{host}")
}
