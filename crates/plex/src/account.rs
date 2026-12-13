use std::time::Duration;

use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use tracing::{debug, info, warn};

use crate::error::{PlexError, Result};
use crate::models::{DiscoveredServer, Pin};
use crate::wire::{http_client, identify, send_json};

pub const DEFAULT_ACCOUNT_URL: &str = "https://plex.tv";

/// Client for `plex.tv` PIN sign-in and server discovery.
pub struct PlexAccount {
    http: reqwest::Client,
    base: String,
    client_id: String,
}

impl PlexAccount {
    /// `base` is normally [`DEFAULT_ACCOUNT_URL`].
    pub fn new(base: &str, client_id: &str) -> Result<Self> {
        Ok(Self {
            http: http_client()?,
            base: base.trim_end_matches('/').to_owned(),
            client_id: client_id.to_owned(),
        })
    }

    fn request(&self, method: Method, path: &str, token: Option<&str>) -> RequestBuilder {
        identify(self.http.request(method, format!("{}{path}", self.base)), &self.client_id, token)
    }

    /// Create a 4-character PIN to be linked at `plex.tv/link`.
    pub async fn create_pin(&self) -> Result<Pin> {
        let r: PinResponse = send_json(self.request(Method::POST, "/api/v2/pins", None), "Plex PIN").await?;
        Ok(Pin { id: r.id, code: r.code, expires_in: Duration::from_secs(r.expires_in.unwrap_or(900)) })
    }

    /// Poll a previously created PIN; returns `Some(token)` once linked.
    pub async fn check_pin(&self, id: u64) -> Result<Option<String>> {
        let rb = self.request(Method::GET, &format!("/api/v2/pins/{id}"), None);
        match send_json::<PinResponse>(rb, "Plex PIN").await {
            Ok(r) => Ok(r.auth_token.filter(|t| !t.is_empty())),
            Err(PlexError::NotFound) => Err(PlexError::Protocol("the code expired — try again".into())),
            Err(e) => Err(e),
        }
    }

    /// Find the account's media servers and pick the first reachable connection.
    /// Owned servers first; per server: local -> remote -> relay.
    pub async fn discover(&self, token: &str) -> Result<DiscoveredServer> {
        let rb = self
            .request(Method::GET, "/api/v2/resources", Some(token))
            .query(&[("includeHttps", "1"), ("includeRelay", "1")]);
        let mut resources: Vec<Resource> = send_json(rb, "Plex servers").await?;
        resources.retain(|r| r.provides.split(',').any(|p| p == "server"));
        resources.sort_by_key(|r| !r.owned);
        if resources.is_empty() {
            return Err(PlexError::Protocol("no Plex Media Server found on this account".into()));
        }
        for res in resources {
            let server_token = res.access_token.clone().unwrap_or_else(|| token.to_owned());
            for uri in res.candidate_uris() {
                debug!(server = %res.name, %uri, "trying Plex connection");
                match self.reachable(&uri, &server_token).await {
                    Ok(()) => {
                        if uri.starts_with("http://") {
                            warn!(server = %res.name, %uri, "using plain-HTTP local address");
                        }
                        info!(server = %res.name, %uri, "using Plex connection");
                        return Ok(DiscoveredServer {
                            name: res.name,
                            url: uri.trim_end_matches('/').to_owned(),
                            access_token: server_token,
                        });
                    }
                    Err(why) => debug!(%uri, %why, "Plex connection failed"),
                }
            }
        }
        Err(PlexError::Unreachable("none of the Plex server's addresses answered".into()))
    }

    async fn reachable(&self, uri: &str, token: &str) -> std::result::Result<(), String> {
        let rb = identify(
            self.http.get(format!("{}/identity", uri.trim_end_matches('/'))).timeout(Duration::from_secs(4)),
            &self.client_id,
            Some(token),
        );
        match rb.send().await {
            Ok(r) if r.status().is_success() => Ok(()),
            Ok(r) => Err(format!("HTTP {}", r.status())),
            Err(e) => Err(error_chain(&e)),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PinResponse {
    pub id: u64,
    pub code: String,
    #[serde(default)]
    pub auth_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Resource {
    pub name: String,
    pub provides: String,
    pub owned: bool,
    pub access_token: Option<String>,
    pub connections: Vec<Connection>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Connection {
    pub uri: String,
    pub address: String,
    pub port: u16,
    pub local: bool,
    pub relay: bool,
}

impl Resource {
    /// Addresses to try, best first. Local `*.plex.direct` is followed by its plain
    /// `http://IP:port` fallback in case DNS rebinding protection blocks `plex.direct`.
    pub(crate) fn candidate_uris(&self) -> Vec<String> {
        let mut out = Vec::new();
        for c in self.ordered_connections() {
            out.push(c.uri.clone());
            if c.local && !c.relay && !c.address.is_empty() && c.port != 0 {
                let plain = format!("http://{}:{}", c.address, c.port);
                if !out.contains(&plain) {
                    out.push(plain);
                }
            }
        }
        out
    }

    pub(crate) fn ordered_connections(&self) -> Vec<Connection> {
        let mut c = self.connections.clone();
        c.sort_by_key(|c| match (c.relay, c.local) {
            (false, true) => 0,
            (false, false) => 1,
            (true, _) => 2,
        });
        c
    }
}

fn error_chain(e: &dyn std::error::Error) -> String {
    let mut s = e.to_string();
    let mut src = e.source();
    while let Some(inner) = src {
        s.push_str(": ");
        s.push_str(&inner.to_string());
        src = inner.source();
    }
    s
}
