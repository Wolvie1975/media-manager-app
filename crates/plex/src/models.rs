use std::time::Duration;

use serde::{Deserialize, Serialize};

/// A PIN waiting to be linked at `plex.tv/link`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub id: u64,
    /// 4 characters, shown to the user.
    pub code: String,
    /// How long the code stays valid.
    pub expires_in: Duration,
}

/// A media server the account can reach, with the best reachable connection selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredServer {
    pub name: String,
    pub url: String,
    /// Server-specific token (same as the account token for owned servers).
    pub access_token: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Movie,
    Series,
    Episode,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayState {
    Playing,
    Paused,
    Stopped,
}

/// File and stream metadata for a Plex media item.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFileInfo {
    pub file_path: String,
    pub size_bytes: Option<u64>,
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub video_resolution: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_channels: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibrarySort {
    Title,
    Year,
    DateAdded,
    Rating,
}

impl LibrarySort {
    pub fn plex_sort(self) -> &'static str {
        match self {
            Self::Title => "titleSort",
            Self::Year => "year:desc",
            Self::DateAdded => "addedAt:desc",
            Self::Rating => "rating:desc",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Year => "Year",
            Self::DateAdded => "Date added",
            Self::Rating => "Rating",
        }
    }
}

/// Extended metadata for library browsing and detail views.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MediaExtra {
    pub art: Option<String>,
    pub year: Option<u32>,
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    pub content_rating: Option<String>,
    pub added_at: Option<i64>,
    pub last_viewed_at: Option<i64>,
    pub view_count: Option<u32>,
    pub leaf_count: Option<u32>,
    pub viewed_leaf_count: Option<u32>,
    pub child_count: Option<u32>,
    pub guid: Option<String>,
    pub files: Vec<MediaFileInfo>,
    pub locations: Vec<String>,
    pub studio: Option<String>,
    pub tagline: Option<String>,
    pub original_title: Option<String>,
    pub title_sort: Option<String>,
    pub originally_available_at: Option<String>,
    pub audience_rating: Option<f32>,
    pub rating: Option<f32>,
    pub labels: Vec<String>,
    pub collections: Vec<String>,
    pub moods: Vec<String>,
    pub locked_fields: Vec<String>,
    pub grandparent_rating_key: Option<String>,
}

/// One movie, show, or episode from Plex.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaItem {
    /// Plex `ratingKey`.
    pub id: String,
    pub kind: MediaKind,
    pub title: String,
    /// Episode title (for episodes) or year string (for movies/shows).
    pub subtitle: Option<String>,
    /// e.g. `"S2 · E5"`.
    pub episode_label: Option<String>,
    pub duration_ms: Option<u64>,
    pub resume_ms: Option<u64>,
    /// Server-relative poster path.
    pub poster: Option<String>,
    pub summary: Option<String>,
    pub extra: MediaExtra,
}

impl MediaItem {
    /// Watched fraction `0.0..=1.0` when both resume point and duration are known.
    pub fn progress(&self) -> Option<f32> {
        match (self.resume_ms, self.duration_ms) {
            (Some(pos), Some(dur)) if dur > 0 => Some((pos as f32 / dur as f32).clamp(0.0, 1.0)),
            _ => None,
        }
    }
}

/// An active playback session on Plex.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub item: MediaItem,
    /// Plex username playing the stream.
    pub user: Option<String>,
    /// Device/player name reported by Plex.
    pub device: String,
    /// Server-side session ID (used for stopping a stream).
    pub session_id: Option<String>,
    pub transcoding: bool,
    pub state: PlayState,
    pub position_ms: u64,
}

/// Basic server identity returned by `/identity`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Identity {
    pub machine_identifier: String,
    pub version: String,
    pub claimed: bool,
}

/// Season summary for a TV show.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonInfo {
    pub rating_key: String,
    pub index: u32,
    pub title: String,
    pub leaf_count: u32,
    pub viewed_leaf_count: u32,
}

/// Episode summary within a season.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeInfo {
    pub rating_key: String,
    pub index: u32,
    pub season_index: u32,
    pub title: String,
    pub summary: Option<String>,
    pub duration_ms: Option<u64>,
    pub view_offset_ms: Option<u64>,
    pub view_count: u32,
    pub thumb: Option<String>,
}

/// A Plex library section (e.g. Movies, TV Shows).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Section {
    pub key: String,
    pub title: String,
    pub kind: String,
    pub scanned_at: Option<u64>,
    pub refreshing: bool,
    pub item_count: u32,
}

/// A poster or backdrop choice from `/library/metadata/{id}/posters` or `/arts`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtChoice {
    pub key: String,
    pub thumb: Option<String>,
    pub selected: bool,
    pub provider: Option<String>,
}

/// Summary of a Plex collection in a library section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionInfo {
    pub rating_key: String,
    pub title: String,
    pub title_sort: Option<String>,
    pub child_count: u32,
    pub watched_count: u32,
    pub smart: bool,
    pub content: Option<String>,
    pub content_rating: Option<String>,
    pub thumb: Option<String>,
    pub summary: Option<String>,
    pub min_year: Option<i32>,
    pub max_year: Option<i32>,
    pub total_duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtraKind {
    Trailer,
    BehindTheScenes,
    Interview,
    Featurette,
    DeletedScene,
    Short,
    Other,
}

impl ExtraKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Trailer => "Trailer",
            Self::BehindTheScenes => "Behind the scenes",
            Self::Interview => "Interview",
            Self::Featurette => "Featurette",
            Self::DeletedScene => "Deleted scene",
            Self::Short => "Short",
            Self::Other => "Extra",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtraItem {
    pub item: MediaItem,
    pub kind: ExtraKind,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    pub role: Option<String>,
    pub thumb: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovieDetail {
    pub item: MediaItem,
    pub tagline: Option<String>,
    pub studio: Option<String>,
    pub directors: Vec<String>,
    pub writers: Vec<String>,
    pub cast: Vec<Person>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct TagSuggestion {
    pub key: String,
    pub title: String,
}

/// A candidate returned by `/library/metadata/{id}/matches` for fixing a match.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchCandidate {
    pub guid: String,
    pub name: String,
    pub year: Option<u32>,
    pub score: Option<u32>,
    pub thumb: Option<String>,
    pub summary: Option<String>,
}

/// CPU/memory sample from `/statistics/resources`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResourceSample {
    pub at: i64,
    pub host_cpu_utilization: Option<f32>,
    pub process_cpu_utilization: Option<f32>,
    pub host_memory_utilization: Option<f32>,
    pub process_memory_utilization: Option<f32>,
}

/// Bandwidth sample from `/statistics/bandwidth`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BandwidthSample {
    pub at: i64,
    pub lan: bool,
    pub bytes: u64,
    #[serde(rename = "deviceID")]
    pub device_id: Option<String>,
}

impl BandwidthSample {
    /// Convert byte count over `window_seconds` into bits per second.
    pub fn bits_per_second(&self, window_seconds: u64) -> u64 {
        if window_seconds == 0 {
            return 0;
        }
        self.bytes.saturating_mul(8) / window_seconds
    }
}

/// Background Plex server activity from `/activities`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Activity {
    pub uuid: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub subtype: Option<String>,
    pub title: String,
    pub subtitle: String,
    pub progress: Option<f32>,
    pub cancellable: bool,
}

/// Server overview from `/`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerInfo {
    pub friendly_name: String,
    pub version: String,
    pub platform: Option<String>,
    #[serde(deserialize_with = "string_from_value")]
    pub my_plex_subscription: Option<String>,
}

impl ServerInfo {
    /// Returns `true` when the server reports an active Plex Pass subscription.
    pub fn has_plex_pass(&self) -> bool {
        self.my_plex_subscription.as_deref().is_some_and(|subscription| {
            !matches!(subscription.trim().to_ascii_lowercase().as_str(), "" | "0" | "false" | "none" | "no")
        })
    }
}

fn string_from_value<'de, D>(deserializer: D) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.map(|value| match value {
        serde_json::Value::String(value) => value,
        serde_json::Value::Bool(value) => value.to_string(),
        serde_json::Value::Number(value) => value.to_string(),
        _ => String::new(),
    }))
}
