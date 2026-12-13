//! Core state, configuration, pollers, "in Plex?" matching, and scan-after-copy orchestration.

pub mod config;
pub mod poller;
pub mod state;

pub use config::{ConfigError, HubConfig, HubSecrets, LibraryMapping, PlexConfig};
pub use ferry_core;
pub use plex;
pub use poller::{PollerHandle, filter_last_seven_days, library_free_space, spawn_home_pollers};
pub use state::{ActiveSession, HomeSnapshot, PlexStatus, RecentItem, SftpStatus};

#[cfg(test)]
mod tests {
    use std::path::Path;

    use plex::{MediaExtra, MediaItem, MediaKind};

    use super::*;

    #[test]
    fn ferry_core_linked() {
        let _cfg = ferry_core::Config::default();
    }

    #[test]
    fn docker_path_translation_rewrites_prefix() {
        let mapping = LibraryMapping {
            local_dir: "/mnt/media/movies".into(),
            section_key: "1".to_owned(),
            section_title: "Movies".to_owned(),
            plex_path_prefix: Some("/data/movies/".to_owned()),
        };

        assert_eq!(
            mapping.translate_path(Path::new("/mnt/media/movies/Orbitfall (2025)")).as_deref(),
            Some("/data/movies/Orbitfall (2025)")
        );
        assert_eq!(
            mapping.translate_path(Path::new("/mnt/media/movies")).as_deref(),
            Some("/data/movies")
        );
        assert_eq!(
            mapping.translate_path(Path::new("/mnt/other/file.mkv")),
            None
        );
    }

    #[test]
    fn filters_recently_added_to_seven_days() {
        let now = 1_700_000_000i64;
        let mk = |id: &str, added_at: Option<i64>| MediaItem {
            id: id.to_owned(),
            kind: MediaKind::Movie,
            title: id.to_owned(),
            subtitle: None,
            episode_label: None,
            duration_ms: None,
            resume_ms: None,
            poster: None,
            summary: None,
            extra: MediaExtra { added_at, ..Default::default() },
        };

        let items = vec![
            mk("recent", Some(now - 3 * 86_400)),
            mk("old", Some(now - 10 * 86_400)),
            mk("unknown", None),
        ];

        let filtered = filter_last_seven_days(items, now);
        let ids: Vec<&str> = filtered.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["recent", "unknown"]);
    }

    #[test]
    fn computes_library_free_space_on_root() {
        let free = library_free_space(&[]);
        if sysinfo::Disks::new_with_refreshed_list().is_ok_and(|d| !d.is_empty()) {
            assert!(free.is_some());
        }
    }
}
