use std::path::Path;

use tracing::{info, warn};

use crate::config::HubConfig;

/// Find the matching [`crate::LibraryMapping`] for `local_path` and trigger a Plex
/// partial scan for the translated path.
pub async fn scan_after_copy(config: &HubConfig, local_path: &Path) -> Result<Option<String>, plex::PlexError> {
    let Some(mapping) = config
        .mappings
        .iter()
        .filter(|m| local_path.starts_with(&m.local_dir))
        .max_by_key(|m| m.local_dir.as_os_str().len())
    else {
        return Ok(None);
    };

    let scan_target = local_path.parent().unwrap_or(local_path);
    let Some(plex_path) = mapping.translate_path(scan_target) else {
        return Ok(None);
    };

    let (url, token) = config.resolve_plex_credentials();
    let (Some(url), Some(token)) = (url, token) else {
        return Ok(None);
    };

    let client = plex::PlexClient::new(&url, &token, &config.plex.client_id)?;
    info!(section = %mapping.section_key, %plex_path, "triggering Plex partial scan after copy");
    if let Err(e) = client.admin().scan_path(&mapping.section_key, &plex_path).await {
        warn!(%plex_path, "Plex partial scan failed: {e}");
        return Err(e);
    }

    Ok(Some(plex_path))
}
