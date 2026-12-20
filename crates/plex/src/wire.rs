use std::time::Duration;

use reqwest::RequestBuilder;
use serde::{Deserialize, de::DeserializeOwned};

use crate::error::{PlexError, Result};
use crate::models::{
    Activity, ArtChoice, BandwidthSample, EpisodeInfo, Identity, MatchCandidate, MediaExtra, MediaFileInfo, MediaItem,
    MediaKind, PlayState, ResourceSample, SeasonInfo, ServerInfo, Session,
};

pub const PRODUCT: &str = "Media Hub";

pub(crate) fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("media-manager/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| PlexError::Protocol(format!("building HTTP client: {e}")))
}

pub(crate) fn identify(rb: RequestBuilder, client_id: &str, token: Option<&str>) -> RequestBuilder {
    let rb = rb
        .header("Accept", "application/json")
        .header("X-Plex-Product", PRODUCT)
        .header("X-Plex-Version", env!("CARGO_PKG_VERSION"))
        .header("X-Plex-Client-Identifier", client_id)
        .header("X-Plex-Device-Name", "media-manager")
        .header("X-Plex-Platform", "Linux");
    match token {
        Some(t) => rb.header("X-Plex-Token", t),
        None => rb,
    }
}

pub(crate) async fn send(rb: RequestBuilder, context: &str) -> Result<reqwest::Response> {
    let resp = rb.send().await?;
    let status = resp.status();
    if status.is_success() {
        Ok(resp)
    } else {
        Err(PlexError::from_status(status, context))
    }
}

pub(crate) async fn send_json<T: DeserializeOwned>(rb: RequestBuilder, context: &str) -> Result<T> {
    send(rb, context)
        .await?
        .json()
        .await
        .map_err(|e| PlexError::Protocol(format!("{context}: {e}")))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct Container {
    pub media_container: MediaContainer,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct MediaContainer {
    pub metadata: Vec<Metadata>,
    pub hub: Vec<Hub>,
    pub directory: Vec<Directory>,
    pub search_result: Vec<SearchResult>,
    #[serde(rename = "totalSize")]
    pub total_size: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct SearchResult {
    pub metadata: Option<Metadata>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct Hub {
    pub metadata: Vec<Metadata>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Directory {
    pub key: String,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub scanned_at: Option<u64>,
    pub refreshing: bool,
    pub size: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct IdentityContainer {
    pub media_container: Identity,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct ServerInfoContainer {
    pub media_container: ServerInfo,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct ResourcesContainer {
    pub media_container: ResourcesInner,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct ResourcesInner {
    pub statistics_resources: Vec<ResourceSample>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct BandwidthContainer {
    pub media_container: BandwidthInner,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct BandwidthInner {
    pub statistics_bandwidth: Vec<BandwidthSample>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct ActivityContainer {
    pub media_container: ActivityInner,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct ActivityInner {
    pub activity: Vec<Activity>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct ArtContainer {
    pub media_container: ArtInner,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct ArtInner {
    pub metadata: Vec<ArtChoice>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct MatchContainer {
    pub media_container: MatchInner,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct MatchInner {
    pub search_result: Vec<MatchCandidate>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Metadata {
    pub rating_key: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub subtype: Option<String>,
    pub extra_type: Option<u32>,
    pub title: String,
    pub title_sort: Option<String>,
    pub original_title: Option<String>,
    pub grandparent_title: Option<String>,
    pub grandparent_rating_key: Option<String>,
    pub parent_index: Option<u32>,
    pub index: Option<u32>,
    pub year: Option<u32>,
    pub duration: Option<u64>,
    pub view_offset: Option<u64>,
    pub thumb: Option<String>,
    pub grandparent_thumb: Option<String>,
    pub art: Option<String>,
    pub grandparent_art: Option<String>,
    pub content_rating: Option<String>,
    pub studio: Option<String>,
    pub tagline: Option<String>,
    pub originally_available_at: Option<String>,
    pub audience_rating: Option<f32>,
    pub rating: Option<f32>,
    pub added_at: Option<i64>,
    pub last_viewed_at: Option<i64>,
    pub summary: Option<String>,
    pub guid: Option<String>,
    pub content: Option<String>,
    pub leaf_count: Option<u32>,
    pub viewed_leaf_count: Option<u32>,
    pub view_count: Option<u32>,
    #[serde(default, deserialize_with = "opt_u32_flex")]
    pub child_count: Option<u32>,
    #[serde(default, deserialize_with = "opt_bool_flex")]
    pub smart: Option<bool>,
    #[serde(rename = "Media")]
    pub media: Vec<Media>,
    #[serde(rename = "Location")]
    pub location: Vec<Location>,
    #[serde(rename = "Field")]
    pub field: Vec<FieldLock>,
    #[serde(rename = "Player")]
    pub player: Option<Player>,
    #[serde(rename = "User")]
    pub user: Option<SessionUser>,
    #[serde(default, rename = "sessionKey", deserialize_with = "string_from_number")]
    pub session_key: Option<String>,
    #[serde(rename = "Genre")]
    pub genre: Vec<Tag>,
    #[serde(rename = "Director")]
    pub director: Vec<Tag>,
    #[serde(rename = "Writer")]
    pub writer: Vec<Tag>,
    #[serde(rename = "Label")]
    pub label: Vec<Tag>,
    #[serde(rename = "Collection")]
    pub collection: Vec<Tag>,
    #[serde(rename = "Mood")]
    pub mood: Vec<Tag>,
    #[serde(rename = "Role")]
    pub role: Vec<Tag>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Location {
    pub path: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct FieldLock {
    pub name: String,
    pub locked: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Tag {
    pub tag: String,
    pub role: Option<String>,
    pub thumb: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Media {
    #[serde(rename = "Part")]
    pub part: Vec<Part>,
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub video_resolution: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_channels: Option<u32>,
    pub video_decision: Option<String>,
    pub audio_decision: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Part {
    pub file: Option<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Player {
    pub title: Option<String>,
    pub product: Option<String>,
    pub state: String,
    pub machine_identifier: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct SessionUser {
    pub title: Option<String>,
}

impl Metadata {
    pub(crate) fn into_media_item(self) -> Option<MediaItem> {
        if self.rating_key.is_empty() {
            return None;
        }
        let kind = match self.kind.as_str() {
            "movie" => MediaKind::Movie,
            "show" => MediaKind::Series,
            "episode" => MediaKind::Episode,
            "season" | "artist" | "album" | "track" | "photo" => return None,
            _ => MediaKind::Other,
        };
        let (title, subtitle, episode_label, poster) = match kind {
            MediaKind::Episode => {
                let label = match (self.parent_index, self.index) {
                    (Some(s), Some(e)) => Some(format!("S{s} · E{e}")),
                    (None, Some(e)) => Some(format!("E{e}")),
                    _ => None,
                };
                (
                    self.grandparent_title.unwrap_or_else(|| self.title.clone()),
                    Some(self.title),
                    label,
                    self.grandparent_thumb.or(self.thumb),
                )
            }
            _ => (self.title, self.year.map(|y| y.to_string()), None, self.thumb),
        };
        let art = match kind {
            MediaKind::Episode => self.grandparent_art.or(self.art),
            _ => self.art,
        };
        let files = self
            .media
            .into_iter()
            .flat_map(|m| {
                let container = m.container;
                let video_codec = m.video_codec;
                let video_resolution = m.video_resolution;
                let audio_codec = m.audio_codec;
                let audio_channels = m.audio_channels;
                m.part.into_iter().filter_map(move |p| {
                    let file_path = p.file.filter(|f| !f.is_empty())?;
                    Some(MediaFileInfo {
                        file_path,
                        size_bytes: p.size,
                        container: container.clone(),
                        video_codec: video_codec.clone(),
                        video_resolution: video_resolution.clone(),
                        audio_codec: audio_codec.clone(),
                        audio_channels,
                    })
                })
            })
            .collect();
        let extra = MediaExtra {
            art,
            year: self.year,
            genres: self.genre.into_iter().map(|g| g.tag).filter(|s| !s.is_empty()).collect(),
            cast: self.role.into_iter().map(|r| r.tag).filter(|s| !s.is_empty()).take(4).collect(),
            content_rating: self.content_rating.filter(|s| !s.is_empty()),
            added_at: self.added_at,
            last_viewed_at: self.last_viewed_at,
            view_count: self.view_count,
            leaf_count: self.leaf_count,
            viewed_leaf_count: self.viewed_leaf_count,
            child_count: self.child_count,
            guid: self.guid.filter(|s| !s.is_empty()),
            files,
            locations: self.location.into_iter().map(|l| l.path).filter(|s| !s.is_empty()).collect(),
            studio: self.studio.filter(|s| !s.is_empty()),
            tagline: self.tagline.filter(|s| !s.is_empty()),
            original_title: self.original_title.filter(|s| !s.is_empty()),
            title_sort: self.title_sort.filter(|s| !s.is_empty()),
            originally_available_at: self.originally_available_at.filter(|s| !s.is_empty()),
            audience_rating: self.audience_rating,
            rating: self.rating,
            labels: self.label.into_iter().map(|l| l.tag).filter(|s| !s.is_empty()).collect(),
            collections: self.collection.into_iter().map(|c| c.tag).filter(|s| !s.is_empty()).collect(),
            moods: self.mood.into_iter().map(|m| m.tag).filter(|s| !s.is_empty()).collect(),
            locked_fields: self.field.into_iter().filter(|f| f.locked).map(|f| f.name).collect(),
            grandparent_rating_key: self.grandparent_rating_key.filter(|s| !s.is_empty()),
        };
        Some(MediaItem {
            id: self.rating_key,
            kind,
            title,
            subtitle,
            episode_label,
            duration_ms: self.duration,
            resume_ms: self.view_offset.filter(|&v| v > 0),
            poster,
            summary: self.summary.filter(|s| !s.is_empty()),
            extra,
        })
    }

    pub(crate) fn into_session(mut self) -> Option<Session> {
        let player = self.player.take().unwrap_or_default();
        let user = self.user.take().and_then(|u| u.title).filter(|s| !s.is_empty());
        let position_ms = self.view_offset.unwrap_or(0);
        let session_id = self.session_key.clone();
        let transcoding = self.media.iter().any(|media| {
            media.video_decision.as_deref() == Some("transcode")
                || media.audio_decision.as_deref() == Some("transcode")
        });
        let item = self.into_media_item()?;
        Some(Session {
            item,
            user,
            device: player.title.or(player.product).unwrap_or_else(|| "Unknown device".into()),
            session_id,
            transcoding,
            state: if player.state == "paused" { PlayState::Paused } else { PlayState::Playing },
            position_ms,
        })
    }

    pub(crate) fn into_season(self) -> SeasonInfo {
        SeasonInfo {
            rating_key: self.rating_key,
            index: self.index.unwrap_or(0),
            title: self.title,
            leaf_count: self.leaf_count.unwrap_or(0),
            viewed_leaf_count: self.viewed_leaf_count.unwrap_or(0),
        }
    }

    pub(crate) fn into_episode(self) -> EpisodeInfo {
        EpisodeInfo {
            rating_key: self.rating_key,
            index: self.index.unwrap_or(0),
            season_index: self.parent_index.unwrap_or(0),
            title: self.title,
            summary: self.summary.filter(|s| !s.is_empty()),
            duration_ms: self.duration,
            view_offset_ms: self.view_offset,
            view_count: self.view_count.unwrap_or(0),
            thumb: self.thumb,
        }
    }
}

fn opt_u32_flex<'de, D>(deserializer: D) -> std::result::Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flex {
        Num(u64),
        Str(String),
    }
    Option::<Flex>::deserialize(deserializer).map(|opt| {
        opt.and_then(|v| match v {
            Flex::Num(n) => u32::try_from(n).ok(),
            Flex::Str(s) => s.trim().parse::<u32>().ok(),
        })
    })
}

fn opt_bool_flex<'de, D>(deserializer: D) -> std::result::Result<Option<bool>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flex {
        Bool(bool),
        Num(i64),
        Str(String),
    }
    Option::<Flex>::deserialize(deserializer).map(|opt| {
        opt.and_then(|v| match v {
            Flex::Bool(b) => Some(b),
            Flex::Num(n) => Some(n != 0),
            Flex::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" => Some(true),
                "0" | "false" | "no" => Some(false),
                _ => None,
            },
        })
    })
}

fn string_from_number<'de, D>(deserializer: D) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrNumber {
        String(String),
        Number(u64),
    }
    Option::<StringOrNumber>::deserialize(deserializer).map(|value| {
        value.map(|value| match value {
            StringOrNumber::String(value) => value,
            StringOrNumber::Number(value) => value.to_string(),
        })
    })
}
