//! Core state, configuration, pollers, "in Plex?" matching, and scan-after-copy orchestration.

pub mod config;
pub mod matcher;
pub mod poller;
pub mod scan;
pub mod state;

pub use config::{ConfigError, HubConfig, HubSecrets, LibraryMapping, PlexConfig};
pub use ferry_core;
pub use matcher::{InPlexStatus, ParsedName, PlexLibraryIndex, normalize_title, parse_remote_name};
pub use plex;
pub use poller::{PollerHandle, filter_last_seven_days, library_free_space, spawn_home_pollers};
pub use scan::scan_after_copy;
pub use state::{ActiveSession, HomeSnapshot, PlexStatus, RecentItem, SftpStatus};

#[cfg(test)]
mod tests {
    use std::path::Path;

    use plex::{EpisodeInfo, MediaExtra, MediaItem, MediaKind};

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
        assert_eq!(mapping.translate_path(Path::new("/mnt/other/file.mkv")), None);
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
        assert!(free.is_some());
    }

    #[test]
    fn matches_movies_shows_seasons_and_episodes() {
        let mut index = PlexLibraryIndex::new();
        index.insert_item(&MediaItem {
            id: "10".to_owned(),
            kind: MediaKind::Movie,
            title: "Orbitfall".to_owned(),
            subtitle: Some("2025".to_owned()),
            episode_label: None,
            duration_ms: None,
            resume_ms: None,
            poster: None,
            summary: None,
            extra: MediaExtra { year: Some(2025), ..Default::default() },
        });
        index.insert_item(&MediaItem {
            id: "20".to_owned(),
            kind: MediaKind::Series,
            title: "Salt & Signal".to_owned(),
            subtitle: Some("2024".to_owned()),
            episode_label: None,
            duration_ms: None,
            resume_ms: None,
            poster: None,
            summary: None,
            extra: MediaExtra { year: Some(2024), ..Default::default() },
        });
        index.insert_episodes(
            "20",
            &[EpisodeInfo {
                rating_key: "201".to_owned(),
                index: 5,
                season_index: 1,
                title: "Proofing".to_owned(),
                summary: None,
                duration_ms: None,
                view_offset_ms: None,
                view_count: 0,
                thumb: None,
            }],
        );

        assert_eq!(index.check("Orbitfall (2025)", None), InPlexStatus::InLibrary);
        assert_eq!(index.check("Orbitfall.2025.2160p.WEB-DL.mkv", None), InPlexStatus::InLibrary);
        assert_eq!(index.check("Orbitfall (2021)", None), InPlexStatus::NotInPlex);
        assert_eq!(index.check("Salt & Signal (2024)", None), InPlexStatus::InLibrary);
        assert_eq!(index.check("Season 01", Some("Salt & Signal (2024)")), InPlexStatus::InLibrary);
        assert_eq!(index.check("Season 02", Some("Salt & Signal (2024)")), InPlexStatus::NotInPlex);
        assert_eq!(index.check("Salt.and.Signal.S01E05.1080p.mkv", None), InPlexStatus::InLibrary);
        assert_eq!(index.check("Salt.and.Signal.S01E06.1080p.mkv", None), InPlexStatus::NotInPlex);
    }
}
