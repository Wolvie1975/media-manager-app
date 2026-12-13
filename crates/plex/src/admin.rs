use reqwest::{Method, RequestBuilder};

use crate::error::{PlexError, Result};
use crate::models::{Activity, ArtChoice, BandwidthSample, MatchCandidate, ResourceSample, Section, ServerInfo};
use crate::wire::{
    ActivityContainer, ArtContainer, BandwidthContainer, Container, MatchContainer, ResourcesContainer,
    ServerInfoContainer, http_client, identify, send, send_json,
};

/// Admin client for server stats, activities, scans, artwork, and match fixes.
#[derive(Clone)]
pub struct PlexAdmin {
    http: reqwest::Client,
    base: String,
    token: String,
    client_id: String,
}

impl PlexAdmin {
    pub fn new(server_url: &str, token: &str, client_id: &str) -> Result<Self> {
        let base = server_url.trim().trim_end_matches('/').to_owned();
        if base.is_empty() || token.is_empty() {
            return Err(PlexError::NotConfigured);
        }
        Ok(Self { http: http_client()?, base, token: token.to_owned(), client_id: client_id.to_owned() })
    }

    pub(crate) fn from_parts(http: reqwest::Client, base: String, token: String, client_id: String) -> Self {
        Self { http, base, token, client_id }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        identify(self.http.request(method, format!("{}{path}", self.base)), &self.client_id, Some(&self.token))
    }

    pub async fn server_info(&self) -> Result<ServerInfo> {
        let r: ServerInfoContainer = send_json(self.request(Method::GET, "/"), "server info").await?;
        Ok(r.media_container)
    }

    pub async fn resources(&self) -> Result<Vec<ResourceSample>> {
        let r: ResourcesContainer = send_json(
            self.request(Method::GET, "/statistics/resources").query(&[("timespan", "6")]),
            "statistics/resources",
        )
        .await?;
        Ok(r.media_container.statistics_resources)
    }

    pub async fn bandwidth(&self) -> Result<Vec<BandwidthSample>> {
        let r: BandwidthContainer = send_json(
            self.request(Method::GET, "/statistics/bandwidth").query(&[("timespan", "6")]),
            "statistics/bandwidth",
        )
        .await?;
        Ok(r.media_container.statistics_bandwidth)
    }

    pub async fn activities(&self) -> Result<Vec<Activity>> {
        let r: ActivityContainer = send_json(self.request(Method::GET, "/activities"), "activities").await?;
        Ok(r.media_container.activity)
    }

    pub async fn cancel_activity(&self, uuid: &str) -> Result<()> {
        send(self.request(Method::DELETE, &format!("/activities/{uuid}")), "cancel activity").await?;
        Ok(())
    }

    /// List library sections with total item counts.
    pub async fn sections(&self) -> Result<Vec<Section>> {
        let r: Container = send_json(self.request(Method::GET, "/library/sections"), "library sections").await?;
        let mut out = Vec::with_capacity(r.media_container.directory.len());
        for dir in r.media_container.directory {
            let item_count = self.section_count(&dir.key).await?;
            out.push(Section {
                key: dir.key,
                title: dir.title,
                kind: dir.kind,
                scanned_at: dir.scanned_at,
                refreshing: dir.refreshing,
                item_count,
            });
        }
        Ok(out)
    }

    async fn section_count(&self, key: &str) -> Result<u32> {
        let r: Container = send_json(
            self.request(Method::GET, &format!("/library/sections/{key}/all"))
                .query(&[("X-Plex-Container-Start", "0"), ("X-Plex-Container-Size", "0")]),
            "section count",
        )
        .await?;
        Ok(r.media_container.total_size.unwrap_or(0))
    }

    /// Trigger a full scan of one section (`Some(key)`) or all sections (`None`).
    pub async fn scan(&self, section_key: Option<&str>) -> Result<()> {
        let path = match section_key {
            Some(key) => format!("/library/sections/{key}/refresh"),
            None => "/library/sections/all/refresh".to_owned(),
        };
        send(self.request(Method::GET, &path), "scan library").await?;
        Ok(())
    }

    /// Trigger a partial scan for a specific path inside a library section.
    pub async fn scan_path(&self, section_key: &str, path: &str) -> Result<()> {
        send(
            self.request(Method::GET, &format!("/library/sections/{section_key}/refresh"))
                .query(&[("path", path)]),
            "partial scan",
        )
        .await?;
        Ok(())
    }

    pub async fn refresh_item(&self, rating_key: &str) -> Result<()> {
        send(self.request(Method::PUT, &format!("/library/metadata/{rating_key}/refresh")), "refresh item").await?;
        Ok(())
    }

    pub async fn posters(&self, rating_key: &str) -> Result<Vec<ArtChoice>> {
        let r: ArtContainer =
            send_json(self.request(Method::GET, &format!("/library/metadata/{rating_key}/posters")), "posters").await?;
        Ok(r.media_container.metadata)
    }

    pub async fn backs(&self, rating_key: &str) -> Result<Vec<ArtChoice>> {
        let r: ArtContainer =
            send_json(self.request(Method::GET, &format!("/library/metadata/{rating_key}/arts")), "backdrops").await?;
        Ok(r.media_container.metadata)
    }

    pub async fn artwork_thumbnail(&self, key: &str, backdrop: bool) -> Result<Vec<u8>> {
        let (width, height) = if backdrop { ("360", "203") } else { ("160", "240") };
        let response = send(
            self.request(Method::GET, "/photo/:/transcode").query(&[
                ("url", key),
                ("width", width),
                ("height", height),
                ("minSize", "1"),
                ("upscale", "1"),
            ]),
            "artwork thumbnail",
        )
        .await?;
        Ok(response.bytes().await?.to_vec())
    }

    pub async fn set_poster(&self, rating_key: &str, key: &str) -> Result<()> {
        send(
            self.request(Method::PUT, &format!("/library/metadata/{rating_key}/poster")).query(&[("url", key)]),
            "set poster",
        )
        .await?;
        Ok(())
    }

    pub async fn set_backdrop(&self, rating_key: &str, key: &str) -> Result<()> {
        send(
            self.request(Method::PUT, &format!("/library/metadata/{rating_key}/art")).query(&[("url", key)]),
            "set backdrop",
        )
        .await?;
        Ok(())
    }

    /// Search metadata match candidates for fixing an unmatched or misidentified item.
    pub async fn matches(
        &self,
        rating_key: &str,
        title: Option<&str>,
        year: Option<u32>,
    ) -> Result<Vec<MatchCandidate>> {
        let mut q: Vec<(&str, String)> = vec![("manual", "1".to_owned())];
        if let Some(t) = title {
            q.push(("title", t.to_owned()));
        }
        if let Some(y) = year {
            q.push(("year", y.to_string()));
        }
        let r: MatchContainer = send_json(
            self.request(Method::GET, &format!("/library/metadata/{rating_key}/matches")).query(&q),
            "search matches",
        )
        .await?;
        Ok(r.media_container.search_result)
    }

    /// Apply a selected match candidate (`guid`, `name`, optional `year`) to an item.
    pub async fn fix_match(&self, rating_key: &str, guid: &str, name: &str, year: Option<u32>) -> Result<()> {
        let mut q: Vec<(&str, String)> = vec![("guid", guid.to_owned()), ("name", name.to_owned())];
        if let Some(y) = year {
            q.push(("year", y.to_string()));
        }
        send(
            self.request(Method::PUT, &format!("/library/metadata/{rating_key}/match")).query(&q),
            "fix match",
        )
        .await?;
        Ok(())
    }

    pub async fn terminate(&self, session_id: &str, reason: &str) -> Result<()> {
        send(
            self.request(Method::GET, "/status/sessions/terminate")
                .query(&[("sessionId", session_id), ("reason", reason)]),
            "terminate stream",
        )
        .await?;
        Ok(())
    }
}
