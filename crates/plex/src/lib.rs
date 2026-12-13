//! Plex client, admin, and `plex.tv` PIN sign-in crate.

pub mod account;
pub mod admin;
pub mod client;
pub mod error;
pub mod models;
pub mod smart;
mod wire;

pub use account::{DEFAULT_ACCOUNT_URL, PlexAccount};
pub use admin::{FieldEdit, FieldEdits, PlexAdmin};
pub use client::PlexClient;
pub use error::{PlexError, Result};
pub use models::{
    Activity, ArtChoice, BandwidthSample, CollectionInfo, DiscoveredServer, EpisodeInfo, ExtraItem, ExtraKind,
    Identity, LibrarySort, MatchCandidate, MediaExtra, MediaFileInfo, MediaItem, MediaKind, MovieDetail, Person, Pin,
    PlayState, ResourceSample, SeasonInfo, Section, ServerInfo, Session, TagSuggestion,
};
pub use smart::{FilterField, FilterGroup, FilterOp, FilterRule, MatchMode, SmartFilter, SmartSort};

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::account::{PinResponse, Resource};
    use crate::wire::{
        ActivityContainer, BandwidthContainer, Container, IdentityContainer, MatchContainer, Metadata,
        ResourcesContainer, ServerInfoContainer,
    };

    #[test]
    fn maps_episode_and_movie() {
        let c: Container = serde_json::from_value(json!({
            "MediaContainer": {
                "size": 3,
                "Metadata": [
                    {
                        "ratingKey": "101",
                        "type": "episode",
                        "title": "The Pilot",
                        "grandparentTitle": "Some Show",
                        "parentIndex": 2,
                        "index": 5,
                        "duration": 2_700_000,
                        "viewOffset": 900_000,
                        "thumb": "/library/metadata/101/thumb/1",
                        "grandparentThumb": "/library/metadata/100/thumb/1"
                    },
                    {
                        "ratingKey": "200",
                        "type": "movie",
                        "title": "A Film",
                        "year": 1999,
                        "thumb": "/t/200",
                        "Media": [{
                            "container": "mkv",
                            "videoCodec": "hevc",
                            "videoResolution": "1080",
                            "audioCodec": "aac",
                            "audioChannels": 6,
                            "Part": [{ "file": "/data/movies/A Film (1999)/A Film.mkv", "size": 4_200_000_000u64 }]
                        }]
                    },
                    { "ratingKey": "300", "type": "track", "title": "Song" }
                ]
            }
        }))
        .unwrap();

        let items: Vec<MediaItem> =
            c.media_container.metadata.into_iter().filter_map(Metadata::into_media_item).collect();
        assert_eq!(items.len(), 2, "music track skipped");
        assert_eq!(items[0].title, "Some Show");
        assert_eq!(items[0].episode_label.as_deref(), Some("S2 · E5"));
        assert_eq!(items[0].poster.as_deref(), Some("/library/metadata/100/thumb/1"));
        assert_eq!(items[0].resume_ms, Some(900_000));
        assert_eq!(items[1].subtitle.as_deref(), Some("1999"));
        assert_eq!(items[1].extra.files.len(), 1);
        assert_eq!(items[1].extra.files[0].file_path, "/data/movies/A Film (1999)/A Film.mkv");
        assert_eq!(items[1].extra.files[0].video_codec.as_deref(), Some("hevc"));
    }

    #[test]
    fn maps_session_with_user_and_transcode() {
        let m: Metadata = serde_json::from_value(json!({
            "ratingKey": "200",
            "type": "movie",
            "title": "A Film",
            "viewOffset": 60_000,
            "sessionKey": 123,
            "User": { "title": "jason" },
            "Media": [{ "videoDecision": "transcode" }],
            "Player": { "title": "Bedroom TV", "state": "paused", "machineIdentifier": "abc" }
        }))
        .unwrap();
        let s = m.into_session().unwrap();
        assert_eq!(s.user.as_deref(), Some("jason"));
        assert_eq!(s.device, "Bedroom TV");
        assert_eq!(s.session_id.as_deref(), Some("123"));
        assert!(s.transcoding);
        assert_eq!(s.state, PlayState::Paused);
        assert_eq!(s.position_ms, 60_000);
    }

    #[test]
    fn parses_identity_and_server_info() {
        let id: IdentityContainer = serde_json::from_value(json!({
            "MediaContainer": {
                "machineIdentifier": "xyz",
                "version": "1.41.0",
                "claimed": true
            }
        }))
        .unwrap();
        assert_eq!(id.media_container.machine_identifier, "xyz");
        assert!(id.media_container.claimed);

        let info: ServerInfoContainer = serde_json::from_value(json!({
            "MediaContainer": {
                "friendlyName": "Plex box",
                "version": "1.41.0",
                "myPlexSubscription": "0"
            }
        }))
        .unwrap();
        assert_eq!(info.media_container.friendly_name, "Plex box");
        assert!(!info.media_container.has_plex_pass());
    }

    #[test]
    fn parses_admin_and_match_payloads() {
        let r: ResourcesContainer = serde_json::from_value(json!({
            "MediaContainer": {
                "StatisticsResources": [{
                    "at": 1_700_000_000,
                    "hostCpuUtilization": 23.4,
                    "processCpuUtilization": 18.1,
                    "hostMemoryUtilization": 41.5,
                    "processMemoryUtilization": 29.2
                }]
            }
        }))
        .unwrap();
        assert_eq!(r.media_container.statistics_resources[0].host_cpu_utilization, Some(23.4));

        let b: BandwidthContainer = serde_json::from_value(json!({
            "MediaContainer": {
                "StatisticsBandwidth": [{
                    "at": 1_700_000_006,
                    "lan": true,
                    "bytes": 600,
                    "deviceID": "eth0"
                }]
            }
        }))
        .unwrap();
        assert_eq!(b.media_container.statistics_bandwidth[0].bits_per_second(6), 800);

        let a: ActivityContainer = serde_json::from_value(json!({
            "MediaContainer": {
                "Activity": [{
                    "uuid": "abc",
                    "type": "scan",
                    "title": "Scanning Movies",
                    "subtitle": "Server",
                    "progress": 72.0,
                    "cancellable": true
                }]
            }
        }))
        .unwrap();
        assert_eq!(a.media_container.activity[0].kind, "scan");
        assert!(a.media_container.activity[0].cancellable);

        let mc: MatchContainer = serde_json::from_value(json!({
            "MediaContainer": {
                "SearchResult": [{
                    "guid": "plex://movie/5d776825880197001ec90392",
                    "name": "Orbitfall",
                    "year": 2025,
                    "score": 100
                }]
            }
        }))
        .unwrap();
        assert_eq!(mc.media_container.search_result[0].name, "Orbitfall");
        assert_eq!(mc.media_container.search_result[0].year, Some(2025));
    }

    #[test]
    fn connection_preference_and_pin() {
        let p: PinResponse = serde_json::from_value(json!({
            "id": 7,
            "code": "AB12",
            "authToken": null,
            "expiresIn": 1800
        }))
        .unwrap();
        assert_eq!((p.id, p.code.as_str(), p.auth_token, p.expires_in), (7, "AB12", None, Some(1800)));

        let r: Resource = serde_json::from_value(json!({
            "name": "s",
            "provides": "server",
            "connections": [
                { "uri": "https://relay.plex.direct:8443", "address": "45.0.0.1", "port": 8443, "local": false, "relay": true },
                { "uri": "https://1-2-3-4.abc.plex.direct:26163", "address": "1.2.3.4", "port": 26163, "local": false, "relay": false },
                { "uri": "https://192-168-1-100.abc.plex.direct:32400", "address": "192.168.1.100", "port": 32400, "local": true, "relay": false }
            ]
        }))
        .unwrap();
        assert_eq!(
            r.candidate_uris(),
            [
                "https://192-168-1-100.abc.plex.direct:32400",
                "http://192.168.1.100:32400",
                "https://1-2-3-4.abc.plex.direct:26163",
                "https://relay.plex.direct:8443",
            ]
        );
    }

    #[tokio::test]
    async fn client_reads_identity_and_sessions_over_http() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf).await.unwrap();
            let body = r#"{"MediaContainer":{"machineIdentifier":"m1","version":"1.41.0","claimed":true}}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
        });

        let client = PlexClient::new(&format!("http://{addr}"), "test-token", "test-client").unwrap();
        let id = client.identity().await.unwrap();
        assert_eq!(id.machine_identifier, "m1");
        assert!(id.claimed);
        server.await.unwrap();
    }

    #[test]
    fn smart_filter_round_trip_and_human_line() {
        let filter = SmartFilter {
            lib_type: 1,
            mode: MatchMode::All,
            rules: vec![
                FilterRule {
                    field: FilterField::Director,
                    op: FilterOp::Is,
                    value: "Ana Marsh".to_owned(),
                },
                FilterRule {
                    field: FilterField::Year,
                    op: FilterOp::After,
                    value: "2015".to_owned(),
                },
                FilterRule {
                    field: FilterField::Unwatched,
                    op: FilterOp::IsTrue,
                    value: String::new(),
                },
            ],
            nested: Some(FilterGroup {
                mode: MatchMode::Any,
                rules: vec![
                    FilterRule {
                        field: FilterField::Genre,
                        op: FilterOp::Is,
                        value: "Drama".to_owned(),
                    },
                    FilterRule {
                        field: FilterField::Genre,
                        op: FilterOp::Is,
                        value: "Sci-Fi".to_owned(),
                    },
                ],
            }),
            sort: SmartSort::Year,
            descending: true,
            limit: Some(25),
        };

        let uri = filter.to_plex_uri("mach1", "1");
        let parsed = SmartFilter::from_plex_uri(&uri).expect("should parse round trip");
        assert_eq!(parsed.lib_type, 1);
        assert_eq!(parsed.rules.len(), 3);
        assert_eq!(parsed.nested.as_ref().unwrap().mode, MatchMode::Any);
        assert_eq!(parsed.nested.as_ref().unwrap().rules.len(), 2);
        assert_eq!(parsed.sort, SmartSort::Year);
        assert!(parsed.descending);
        assert_eq!(parsed.limit, Some(25));

        let human = parsed.to_human_line();
        assert!(human.contains("Director is Ana Marsh"));
        assert!(human.contains("Year is after 2015"));
        assert!(human.contains("Unwatched"));
    }

    /// Live smoke test against a real Plex server.
    /// Run with: `PLEX_URL=http://localhost:32400 PLEX_TOKEN=... cargo test -p plex -- --ignored`
    #[tokio::test]
    #[ignore = "requires live Plex server (PLEX_URL and PLEX_TOKEN)"]
    async fn live_plex_smoke_test() {
        let url = std::env::var("PLEX_URL").expect("set PLEX_URL");
        let token = std::env::var("PLEX_TOKEN").expect("set PLEX_TOKEN");
        let client = PlexClient::new(&url, &token, "media-manager-test").unwrap();

        let id = client.identity().await.unwrap();
        assert!(!id.machine_identifier.is_empty());

        let sections = client.admin().sections().await.unwrap();
        assert!(!sections.is_empty());
    }
}
