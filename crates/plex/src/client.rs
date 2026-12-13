use reqwest::{Method, RequestBuilder};

use crate::admin::PlexAdmin;
use crate::error::{PlexError, Result};
use crate::models::{EpisodeInfo, Identity, MediaItem, SeasonInfo, Section, Session};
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
}
