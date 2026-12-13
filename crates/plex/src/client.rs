use reqwest::{Method, RequestBuilder};

use crate::admin::PlexAdmin;
use crate::error::{PlexError, Result};
use crate::models::{
    CollectionInfo, EpisodeInfo, ExtraItem, ExtraKind, Identity, LibrarySort, MediaItem, MediaKind, MovieDetail,
    Person, SeasonInfo, Section, Session, TagSuggestion,
};
use crate::wire::{Container, IdentityContainer, Metadata, http_client, identify, send, send_json};

/// Client for reading Plex library, sessions, recently added, and artwork.
#[derive(Clone)]
pub struct PlexClient {
    http: reqwest::Client,
    base: String,
    token: String,
    client_id: String,
}

impl PlexClient {
    pub fn new(server_url: &str, token: &str, client_id: &str) -> Result<Self> {
        let base = server_url.trim().trim_end_matches('/').to_owned();
        if base.is_empty() || token.is_empty() {
            return Err(PlexError::NotConfigured);
        }
        Ok(Self { http: http_client()?, base, token: token.to_owned(), client_id: client_id.to_owned() })
    }

    /// Derive a [`PlexAdmin`] sharing the same connection pool and credentials.
    pub fn admin(&self) -> PlexAdmin {
        PlexAdmin::from_parts(self.http.clone(), self.base.clone(), self.token.clone(), self.client_id.clone())
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        identify(self.http.request(method, format!("{}{path}", self.base)), &self.client_id, Some(&self.token))
    }

    async fn metadata_page(
        &self,
        path: &str,
        query: &[(&str, String)],
        context: &str,
    ) -> Result<(Vec<Metadata>, Option<u32>)> {
        let r: Container = send_json(self.request(Method::GET, path).query(query), context).await?;
        Ok((r.media_container.metadata, r.media_container.total_size))
    }

    async fn metadata(&self, path: &str, query: &[(&str, String)], context: &str) -> Result<Vec<Metadata>> {
        let (meta, _) = self.metadata_page(path, query, context).await?;
        Ok(meta)
    }

    /// Ping `/identity` to verify the server is reachable.
    pub async fn identity(&self) -> Result<Identity> {
        let r: IdentityContainer = send_json(self.request(Method::GET, "/identity"), "identity").await?;
        Ok(r.media_container)
    }

    /// Active playback sessions from `/status/sessions`.
    pub async fn now_playing(&self) -> Result<Vec<Session>> {
        let meta = self.metadata("/status/sessions", &[], "sessions").await?;
        Ok(meta.into_iter().filter_map(Metadata::into_session).collect())
    }

    /// Recently added items across all libraries.
    pub async fn recently_added(&self, limit: u32) -> Result<Vec<MediaItem>> {
        let q = [("X-Plex-Container-Start", "0".to_owned()), ("X-Plex-Container-Size", limit.to_string())];
        let meta = self.metadata("/library/recentlyAdded", &q, "recently added").await?;
        Ok(meta.into_iter().filter_map(Metadata::into_media_item).collect())
    }

    /// List library sections without fetching per-section item counts.
    pub async fn sections(&self) -> Result<Vec<Section>> {
        let r: Container = send_json(self.request(Method::GET, "/library/sections"), "library sections").await?;
        Ok(r.media_container
            .directory
            .into_iter()
            .map(|d| Section {
                key: d.key,
                title: d.title,
                kind: d.kind,
                scanned_at: d.scanned_at,
                refreshing: d.refreshing,
                item_count: 0,
            })
            .collect())
    }

    /// Page items in a library section, optionally passing Plex filter query params (e.g. `unwatched=1`).
    pub async fn section_items(
        &self,
        section_key: &str,
        start: u32,
        size: u32,
        extra_query: &[(&str, &str)],
    ) -> Result<(Vec<MediaItem>, Option<u32>)> {
        let mut q: Vec<(&str, String)> = vec![
            ("X-Plex-Container-Start", start.to_string()),
            ("X-Plex-Container-Size", size.to_string()),
        ];
        for (k, v) in extra_query {
            q.push((*k, (*v).to_owned()));
        }
        let (meta, total) =
            self.metadata_page(&format!("/library/sections/{section_key}/all"), &q, "section items").await?;
        let items = meta.into_iter().filter_map(Metadata::into_media_item).collect();
        Ok((items, total))
    }

    /// Fetch full metadata (including file details) for one item.
    pub async fn item(&self, rating_key: &str) -> Result<Option<MediaItem>> {
        let meta = self.metadata(&format!("/library/metadata/{rating_key}"), &[], "item").await?;
        Ok(meta.into_iter().next().and_then(Metadata::into_media_item))
    }

    /// List seasons for a show `rating_key`.
    pub async fn show_seasons(&self, show_key: &str) -> Result<Vec<SeasonInfo>> {
        let meta = self.metadata(&format!("/library/metadata/{show_key}/children"), &[], "show seasons").await?;
        Ok(meta.into_iter().map(Metadata::into_season).collect())
    }

    /// List episodes for a season `rating_key`.
    pub async fn season_episodes(&self, season_key: &str) -> Result<Vec<EpisodeInfo>> {
        let meta = self.metadata(&format!("/library/metadata/{season_key}/children"), &[], "season episodes").await?;
        Ok(meta.into_iter().map(Metadata::into_episode).collect())
    }

    /// Search across Plex hubs.
    pub async fn search(&self, query: &str) -> Result<Vec<MediaItem>> {
        let rb = self.request(Method::GET, "/hubs/search").query(&[("query", query), ("limit", "20")]);
        let r: Container = send_json(rb, "search").await?;
        Ok(r.media_container.hub.into_iter().flat_map(|h| h.metadata).filter_map(Metadata::into_media_item).collect())
    }

    /// Mark an item watched (`true`) or unwatched (`false`).
    pub async fn scrobble(&self, rating_key: &str, watched: bool) -> Result<()> {
        let path = if watched { "/:/scrobble" } else { "/:/unscrobble" };
        send(
            self.request(Method::GET, path).query(&[("identifier", "com.plexapp.plugins.library"), ("key", rating_key)]),
            "scrobble",
        )
        .await?;
        Ok(())
    }

    /// Download a transcoded poster thumbnail for a server-relative `thumb` path.
    pub async fn poster(&self, thumb_path: &str, max_h: u32) -> Result<Vec<u8>> {
        let rb = self.request(Method::GET, "/photo/:/transcode").query(&[
            ("url", thumb_path.to_owned()),
            ("height", max_h.to_string()),
            ("width", (max_h * 2 / 3).to_string()),
            ("minSize", "1".into()),
            ("upscale", "1".into()),
        ]);
        Ok(send(rb, "poster").await?.bytes().await?.to_vec())
    }

    /// Continue watching / onDeck items for a specific library section.
    pub async fn section_on_deck(&self, section_key: &str, limit: u32) -> Result<Vec<MediaItem>> {
        let q = [
            ("X-Plex-Container-Start", "0".to_owned()),
            ("X-Plex-Container-Size", limit.to_string()),
        ];
        let meta = self
            .metadata(&format!("/library/sections/{section_key}/onDeck"), &q, "section onDeck")
            .await?;
        Ok(meta.into_iter().filter_map(Metadata::into_media_item).collect())
    }

    /// Next on-deck episode for a show.
    pub async fn show_on_deck(&self, show_key: &str) -> Result<Option<EpisodeInfo>> {
        let meta = self
            .metadata(&format!("/library/metadata/{show_key}/onDeck"), &[], "show onDeck")
            .await?;
        Ok(meta.into_iter().find(|m| m.kind == "episode").map(Metadata::into_episode))
    }

    /// Items added to a section since `since_epoch` (Unix seconds).
    pub async fn added_since(
        &self,
        section_key: &str,
        since_epoch: i64,
        sort: LibrarySort,
        limit: u32,
    ) -> Result<Vec<MediaItem>> {
        let q = [
            ("addedAt>=", since_epoch.to_string()),
            ("sort", sort.plex_sort().to_owned()),
            ("X-Plex-Container-Start", "0".into()),
            ("X-Plex-Container-Size", limit.to_string()),
        ];
        let meta = self
            .metadata(&format!("/library/sections/{section_key}/all"), &q, "added since")
            .await?;
        Ok(meta.into_iter().filter_map(Metadata::into_media_item).collect())
    }

    /// Items in a section sorted by `originallyAvailableAt:desc`.
    pub async fn recently_released(&self, section_key: &str, is_tv: bool, limit: u32) -> Result<Vec<MediaItem>> {
        let mut q = vec![
            ("sort", "originallyAvailableAt:desc".to_owned()),
            ("X-Plex-Container-Start", "0".into()),
            ("X-Plex-Container-Size", limit.to_string()),
        ];
        if is_tv {
            q.push(("type", "2".to_owned()));
        }
        let meta = self
            .metadata(&format!("/library/sections/{section_key}/all"), &q, "recently released")
            .await?;
        Ok(meta.into_iter().filter_map(Metadata::into_media_item).collect())
    }

    /// Random unstarted TV shows (`viewedLeafCount == 0`) in a section.
    pub async fn unstarted_random_shows(&self, section_key: &str, limit: u32) -> Result<Vec<MediaItem>> {
        let q = [
            ("type", "2".to_owned()),
            ("unwatched", "1".to_owned()),
            ("sort", "random".to_owned()),
            ("X-Plex-Container-Start", "0".into()),
            ("X-Plex-Container-Size", limit.to_string()),
        ];
        let meta = self
            .metadata(&format!("/library/sections/{section_key}/all"), &q, "unstarted shows")
            .await?;
        Ok(meta
            .into_iter()
            .filter_map(Metadata::into_media_item)
            .filter(|s| s.kind == MediaKind::Series && s.extra.viewed_leaf_count.unwrap_or(0) == 0)
            .take(12)
            .collect())
    }

    /// Fetch multiple items by rating key in one `/library/metadata/{keys}` call.
    pub async fn items_by_keys(&self, keys: &[String]) -> Result<Vec<MediaItem>> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let joined = keys.join(",");
        let meta = self
            .metadata(&format!("/library/metadata/{joined}"), &[], "items by keys")
            .await?;
        Ok(meta.into_iter().filter_map(Metadata::into_media_item).collect())
    }

    /// Total count of items in a section, optionally filtered to unwatched only.
    pub async fn section_count_filtered(&self, section_key: &str, unwatched_only: bool) -> Result<u32> {
        let mut q = vec![
            ("X-Plex-Container-Start", "0".into()),
            ("X-Plex-Container-Size", "0".into()),
        ];
        if unwatched_only {
            q.push(("unwatched", "1".into()));
        }
        let (_, total) = self
            .metadata_page(&format!("/library/sections/{section_key}/all"), &q, "section count filtered")
            .await?;
        Ok(total.unwrap_or(0))
    }

    /// Fetch a single item at offset `pos` in `titleSort` order.
    pub async fn section_item_at(
        &self,
        section_key: &str,
        pos: u32,
        unwatched_only: bool,
    ) -> Result<Option<MediaItem>> {
        let mut q = vec![
            ("sort", "titleSort".to_owned()),
            ("X-Plex-Container-Start", pos.to_string()),
            ("X-Plex-Container-Size", "1".into()),
        ];
        if unwatched_only {
            q.push(("unwatched", "1".into()));
        }
        let (meta, _) = self
            .metadata_page(&format!("/library/sections/{section_key}/all"), &q, "browse item")
            .await?;
        Ok(meta.into_iter().filter_map(Metadata::into_media_item).next())
    }

    /// Page items whose first character is `ch` (`"#"` = digits/symbols).
    pub async fn section_letter_page(
        &self,
        section_key: &str,
        ch: &str,
        sort: LibrarySort,
        unwatched_only: bool,
        start: u32,
        size: u32,
    ) -> Result<(Vec<MediaItem>, Option<u32>)> {
        let path = format!("/library/sections/{section_key}/firstCharacter/{}", encode_path_segment(ch));
        let mut q = vec![
            ("sort", sort.plex_sort().to_owned()),
            ("X-Plex-Container-Start", start.to_string()),
            ("X-Plex-Container-Size", size.to_string()),
        ];
        if unwatched_only {
            q.push(("unwatched", "1".into()));
        }
        let (meta, total) = self.metadata_page(&path, &q, "browse letter").await?;
        Ok((meta.into_iter().filter_map(Metadata::into_media_item).collect(), total))
    }

    /// Per-letter item counts from `/library/sections/{section_key}/firstCharacter`.
    pub async fn section_letter_counts(&self, section_key: &str, unwatched_only: bool) -> Result<Vec<(String, u32)>> {
        let mut req = self.request(Method::GET, &format!("/library/sections/{section_key}/firstCharacter"));
        if unwatched_only {
            req = req.query(&[("unwatched", "1")]);
        }
        let r: Container = send_json(req, "section letter counts").await?;
        Ok(r.media_container
            .directory
            .into_iter()
            .filter_map(|d| d.size.map(|sz| (d.title, sz)))
            .collect())
    }

    /// List all collections in a library section.
    pub async fn collections(&self, section_key: &str) -> Result<Vec<CollectionInfo>> {
        let meta = self
            .metadata(&format!("/library/sections/{section_key}/collections"), &[], "collections")
            .await?;
        Ok(meta
            .into_iter()
            .map(|m| CollectionInfo {
                rating_key: m.rating_key,
                title: m.title,
                title_sort: m.title_sort,
                child_count: m.child_count.unwrap_or(0),
                watched_count: m.viewed_leaf_count.unwrap_or(0),
                smart: m.smart.unwrap_or(false),
                content: m.content,
                content_rating: m.content_rating,
                thumb: m.thumb,
                summary: m.summary.filter(|s| !s.is_empty()),
                min_year: m.year.map(|y| y as i32),
                max_year: None,
                total_duration_ms: 0,
            })
            .collect())
    }

    /// Items inside a collection, optionally sorted.
    pub async fn collection_items(&self, collection_key: &str, sort: Option<&str>) -> Result<Vec<MediaItem>> {
        let q: Vec<(&str, String)> = sort.map(|s| vec![("sort", s.to_owned())]).unwrap_or_default();
        let meta = self
            .metadata(&format!("/library/collections/{collection_key}/children"), &q, "collection items")
            .await?;
        Ok(meta.into_iter().filter_map(Metadata::into_media_item).collect())
    }

    /// Collection items plus the `ratingKey`s of items that are completely watched.
    pub async fn collection_entries(&self, collection_key: &str) -> Result<(Vec<MediaItem>, Vec<String>)> {
        let meta = self
            .metadata(&format!("/library/collections/{collection_key}/children"), &[], "collection items")
            .await?;
        let watched_keys: Vec<String> = meta
            .iter()
            .filter(|m| m.view_count.unwrap_or(0) > 0 && m.view_offset.unwrap_or(0) == 0)
            .map(|m| m.rating_key.clone())
            .collect();
        Ok((meta.into_iter().filter_map(Metadata::into_media_item).collect(), watched_keys))
    }

    /// Full movie detail (tagline, studio, directors, writers, cast).
    pub async fn movie_detail(&self, rating_key: &str) -> Result<MovieDetail> {
        let meta = self
            .metadata(&format!("/library/metadata/{rating_key}"), &[], "movie detail")
            .await?;
        let m = meta.into_iter().next().ok_or(PlexError::NotFound)?;
        let tagline = m.tagline.clone().filter(|s| !s.is_empty());
        let studio = m.studio.clone().filter(|s| !s.is_empty());
        let directors: Vec<String> = m.director.iter().map(|t| t.tag.clone()).filter(|s| !s.is_empty()).collect();
        let writers: Vec<String> = m.writer.iter().map(|t| t.tag.clone()).filter(|s| !s.is_empty()).collect();
        let cast: Vec<Person> = m
            .role
            .iter()
            .take(12)
            .map(|r| Person {
                name: r.tag.clone(),
                role: r.role.clone().filter(|s| !s.is_empty()),
                thumb: r.thumb.clone().filter(|s| !s.is_empty()),
            })
            .collect();
        let item = m.into_media_item().ok_or(PlexError::NotFound)?;
        Ok(MovieDetail {
            item,
            tagline,
            studio,
            directors,
            writers,
            cast,
        })
    }

    /// Extras for a show or movie (listed only, not played).
    pub async fn extras(&self, rating_key: &str) -> Result<Vec<ExtraItem>> {
        let meta = self
            .metadata(&format!("/library/metadata/{rating_key}/extras"), &[], "extras")
            .await?;
        let mut trailers = Vec::new();
        let mut rest = Vec::new();
        for m in meta {
            let kind = match m.subtype.as_deref() {
                Some("trailer") => ExtraKind::Trailer,
                Some("behindTheScenes") => ExtraKind::BehindTheScenes,
                Some("interview") => ExtraKind::Interview,
                Some("featurette") => ExtraKind::Featurette,
                Some("deletedScene") => ExtraKind::DeletedScene,
                Some("short") => ExtraKind::Short,
                _ => match m.extra_type {
                    Some(1) => ExtraKind::Trailer,
                    Some(2) => ExtraKind::DeletedScene,
                    Some(5) => ExtraKind::BehindTheScenes,
                    Some(6) => ExtraKind::Interview,
                    Some(7) => ExtraKind::Featurette,
                    Some(8) => ExtraKind::Short,
                    _ => ExtraKind::Other,
                },
            };
            let duration_ms = m.duration;
            if let Some(mut item) = m.into_media_item() {
                item.resume_ms = None;
                let entry = ExtraItem { item, kind, duration_ms };
                if kind == ExtraKind::Trailer {
                    trailers.push(entry);
                } else {
                    rest.push(entry);
                }
            }
        }
        trailers.extend(rest);
        Ok(trailers)
    }

    /// Existing tags in a section (`kind`: `"genre"`, `"label"`, `"collection"`, or `"mood"`).
    pub async fn section_tags(&self, section_key: &str, kind: &str) -> Result<Vec<TagSuggestion>> {
        let r: Container = send_json(
            self.request(Method::GET, &format!("/library/sections/{section_key}/{kind}")),
            "section tags",
        )
        .await?;
        Ok(r.media_container
            .directory
            .into_iter()
            .map(|d| TagSuggestion { key: d.key, title: d.title })
            .collect())
    }
}

fn encode_path_segment(seg: &str) -> String {
    if seg == "#" {
        "%23".to_owned()
    } else {
        seg.to_owned()
    }
}
