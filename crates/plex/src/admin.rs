use reqwest::{Method, RequestBuilder};

use crate::error::{PlexError, Result};
use crate::models::{
    Activity, ArtChoice, BandwidthSample, MatchCandidate, MediaItem, ResourceSample, Section, ServerInfo,
};
use crate::smart::SmartFilter;
use crate::wire::{
    ActivityContainer, ArtContainer, BandwidthContainer, Container, MatchContainer, Metadata, ResourcesContainer,
    ServerInfoContainer, http_client, identify, send, send_json,
};

/// Field edits sent to `PUT /library/sections/{sectionId}/all`.
#[derive(Debug, Clone, Default)]
pub struct FieldEdit {
    pub value: Option<String>,
    pub locked: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct FieldEdits {
    pub title: Option<FieldEdit>,
    pub title_sort: Option<FieldEdit>,
    pub original_title: Option<FieldEdit>,
    pub originally_available_at: Option<FieldEdit>,
    pub content_rating: Option<FieldEdit>,
    pub studio: Option<FieldEdit>,
    pub summary: Option<FieldEdit>,
    pub tagline: Option<FieldEdit>,
}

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

    /// Edit metadata fields and field locks on a movie (`1`), show (`2`), or collection (`18`).
    pub async fn edit_fields(
        &self,
        section_key: &str,
        item_type: u32,
        rating_key: &str,
        edits: &FieldEdits,
    ) -> Result<()> {
        let mut q: Vec<(String, String)> = vec![
            ("type".to_owned(), item_type.to_string()),
            ("id".to_owned(), rating_key.to_owned()),
        ];
        let mut push_field = |name: &str, edit: &Option<FieldEdit>| {
            if let Some(e) = edit {
                if let Some(v) = &e.value {
                    q.push((format!("{name}.value"), v.clone()));
                }
                if let Some(locked) = e.locked {
                    q.push((format!("{name}.locked"), if locked { "1" } else { "0" }.to_owned()));
                }
            }
        };
        push_field("title", &edits.title);
        push_field("titleSort", &edits.title_sort);
        push_field("originalTitle", &edits.original_title);
        push_field("originallyAvailableAt", &edits.originally_available_at);
        push_field("contentRating", &edits.content_rating);
        push_field("studio", &edits.studio);
        push_field("summary", &edits.summary);
        push_field("tagline", &edits.tagline);

        send(
            self.request(Method::PUT, &format!("/library/sections/{section_key}/all")).query(&q),
            "edit fields",
        )
        .await?;
        Ok(())
    }

    /// Add/remove tags (`genre`, `label`, `collection`, `mood`) and set the group lock.
    #[allow(clippy::too_many_arguments)]
    pub async fn edit_tags(
        &self,
        section_key: &str,
        item_type: u32,
        rating_key: &str,
        tag_kind: &str,
        add: &[String],
        remove: &[String],
        locked: bool,
    ) -> Result<()> {
        let mut q: Vec<(String, String)> = vec![
            ("type".to_owned(), item_type.to_string()),
            ("id".to_owned(), rating_key.to_owned()),
            (format!("{tag_kind}.locked"), if locked { "1" } else { "0" }.to_owned()),
        ];
        for (i, tag) in add.iter().enumerate() {
            q.push((format!("{tag_kind}[{i}].tag.tag"), tag.clone()));
        }
        if !remove.is_empty() {
            q.push((format!("{tag_kind}[].tag.tag-"), remove.join(",")));
        }

        send(
            self.request(Method::PUT, &format!("/library/sections/{section_key}/all")).query(&q),
            "edit tags",
        )
        .await?;
        Ok(())
    }

    /// Upload a poster image from raw bytes (`POST /library/metadata/{id}/posters`).
    pub async fn upload_poster(&self, rating_key: &str, bytes: Vec<u8>) -> Result<()> {
        send(
            self.request(Method::POST, &format!("/library/metadata/{rating_key}/posters")).body(bytes),
            "upload poster",
        )
        .await?;
        Ok(())
    }

    /// Upload a background/backdrop image from raw bytes (`POST /library/metadata/{id}/arts`).
    pub async fn upload_art(&self, rating_key: &str, bytes: Vec<u8>) -> Result<()> {
        send(
            self.request(Method::POST, &format!("/library/metadata/{rating_key}/arts")).body(bytes),
            "upload backdrop",
        )
        .await?;
        Ok(())
    }

    /// Set a poster from a URL (`POST /library/metadata/{id}/posters?url=...`).
    pub async fn poster_from_url(&self, rating_key: &str, url: &str) -> Result<()> {
        send(
            self.request(Method::POST, &format!("/library/metadata/{rating_key}/posters")).query(&[("url", url)]),
            "poster from url",
        )
        .await?;
        Ok(())
    }

    /// Set a background/backdrop from a URL (`POST /library/metadata/{id}/arts?url=...`).
    pub async fn art_from_url(&self, rating_key: &str, url: &str) -> Result<()> {
        send(
            self.request(Method::POST, &format!("/library/metadata/{rating_key}/arts")).query(&[("url", url)]),
            "backdrop from url",
        )
        .await?;
        Ok(())
    }

    /// Create a smart collection in Plex.
    pub async fn create_smart_collection(
        &self,
        section_key: &str,
        machine_id: &str,
        title: &str,
        filter: &SmartFilter,
    ) -> Result<()> {
        let uri = filter.to_plex_uri(machine_id, section_key);
        send(
            self.request(Method::POST, "/library/collections").query(&[
                ("type", filter.lib_type.max(1).to_string()),
                ("title", title.to_owned()),
                ("smart", "1".to_owned()),
                ("sectionId", section_key.to_owned()),
                ("uri", uri),
            ]),
            "create smart collection",
        )
        .await?;
        Ok(())
    }

    /// Update an existing smart collection's filter URI.
    pub async fn update_smart_filters(
        &self,
        collection_key: &str,
        section_key: &str,
        machine_id: &str,
        filter: &SmartFilter,
    ) -> Result<()> {
        let uri = filter.to_plex_uri(machine_id, section_key);
        send(
            self.request(Method::PUT, &format!("/library/collections/{collection_key}/items"))
                .query(&[("uri", uri)]),
            "update smart filters",
        )
        .await?;
        Ok(())
    }

    /// Promote or unpromote a collection on Plex Home.
    pub async fn promote_to_home(&self, section_key: &str, collection_key: &str, promote: bool) -> Result<()> {
        send(
            self.request(Method::POST, &format!("/hubs/sections/{section_key}/manage")).query(&[
                ("metadataItemId", collection_key),
                ("promotedToOwnHome", if promote { "1" } else { "0" }),
            ]),
            "promote collection",
        )
        .await?;
        Ok(())
    }

    /// Run a live filter preview against `/library/sections/{id}/all` returning `(totalSize, preview_items)`.
    pub async fn filter_preview(
        &self,
        section_key: &str,
        filter: &SmartFilter,
        limit: u32,
    ) -> Result<(u32, Vec<MediaItem>)> {
        let qs = filter.to_query_string();
        let path = format!("/library/sections/{section_key}/all?{qs}&X-Plex-Container-Start=0&X-Plex-Container-Size={limit}");
        let r: Container = send_json(self.request(Method::GET, &path), "filter preview").await?;
        let total = r.media_container.total_size.unwrap_or(0);
        let items = r
            .media_container
            .metadata
            .into_iter()
            .filter_map(Metadata::into_media_item)
            .collect();
        Ok((total, items))
    }
}
