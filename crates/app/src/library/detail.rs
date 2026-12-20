use std::sync::Arc;
use std::time::Duration;

use plex::{EpisodeInfo, MediaItem, MediaKind, PlexClient, SeasonInfo};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use tokio::runtime::Runtime;
use tracing::info;

use crate::{AppWindow, CastRow, EpisodeRow, ExtraRow, SeasonRow, format};

#[derive(Default)]
pub struct DetailState {
    pub active_item: Option<MediaItem>,
    pub seasons: Vec<SeasonInfo>,
    pub active_season_idx: usize,
    pub episodes: Vec<EpisodeInfo>,
}

pub fn show_toast(runtime: &Arc<Runtime>, app: &AppWindow, ui_weak: Weak<AppWindow>, msg: &str, is_error: bool) {
    app.set_toast_text(msg.into());
    app.set_toast_error(is_error);
    let expected = msg.to_owned();
    runtime.spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade()
                && app.get_toast_text().as_str() == expected
            {
                app.set_toast_text("".into());
            }
        });
    });
}

pub fn open_item_detail(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    rating_key: String,
    ui_weak: Weak<AppWindow>,
) {
    runtime.spawn(async move {
        let Ok(Some(initial_item)) = client.item(&rating_key).await else {
            return;
        };

        // If the user clicked an episode card (e.g. Continue Watching or Added This Week),
        // open its parent TV show detail page so all seasons and episodes are shown.
        let (target_key, item) = if initial_item.kind == MediaKind::Episode
            && let Some(show_key) = initial_item.extra.grandparent_rating_key.clone()
            && let Ok(Some(show_item)) = client.item(&show_key).await
        {
            (show_key, show_item)
        } else {
            (rating_key, initial_item)
        };

        let poster_bytes = match &item.poster {
            Some(p) => client.poster(p, 340).await.ok(),
            None => None,
        };
        let extras = client.extras(&target_key).await.unwrap_or_default();

        if item.kind == MediaKind::Series {
            let seasons = client.show_seasons(&target_key).await.unwrap_or_default();
            let first_episodes = if let Some(s) = seasons.first() {
                client.season_episodes(&s.rating_key).await.unwrap_or_default()
            } else {
                Vec::new()
            };
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    crate::with_library(|c| {
                        c.detail.active_item = Some(item.clone());
                        c.detail.seasons = seasons;
                        c.detail.active_season_idx = 0;
                        c.detail.episodes = first_episodes;
                        apply_show_ui(&c.detail, &item, poster_bytes.as_deref(), &extras, &app);
                    });
                }
            });
        } else {
            let detail = client.movie_detail(&target_key).await.ok();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    crate::with_library(|c| {
                        c.detail.active_item = Some(item.clone());
                        apply_movie_ui(
                            &item,
                            detail.as_ref(),
                            poster_bytes.as_deref(),
                            &extras,
                            &app,
                        );
                    });
                }
            });
        }
    });
}

fn format_extras(extras: &[plex::ExtraItem]) -> Vec<ExtraRow> {
    extras
        .iter()
        .map(|e| ExtraRow {
            title: e.item.title.clone().into(),
            kind: e.kind.label().into(),
            duration: e
                .duration_ms
                .map(format::format_hms)
                .unwrap_or_default()
                .into(),
        })
        .collect()
}

fn apply_movie_ui(
    item: &MediaItem,
    detail: Option<&plex::MovieDetail>,
    poster_bytes: Option<&[u8]>,
    extras: &[plex::ExtraItem],
    app: &AppWindow,
) {
    app.set_lib_detail_mode(1);
    app.set_mv_title(item.title.clone().into());

    let mut meta = Vec::new();
    if let Some(y) = item.extra.year {
        meta.push(y.to_string());
    }
    if let Some(d) = item.duration_ms {
        let mins = d / 60_000;
        meta.push(format!("{}h {}m", mins / 60, mins % 60));
    }
    if let Some(cr) = &item.extra.content_rating {
        meta.push(cr.clone());
    }
    app.set_mv_meta(meta.join(" · ").into());
    app.set_mv_studio(item.extra.studio.clone().unwrap_or_default().into());
    app.set_mv_genres(item.extra.genres.join(", ").into());
    app.set_mv_summary(item.summary.clone().unwrap_or_default().into());
    app.set_mv_is_watched(item.extra.view_count.unwrap_or(0) > 0);

    let decoded = poster_bytes.and_then(format::decode_slint_image);
    app.set_mv_has_poster(decoded.is_some());
    app.set_mv_poster(decoded.unwrap_or_default());

    if let Some(f) = item.extra.files.first() {
        app.set_mv_file_path(f.file_path.clone().into());
        app.set_mv_file_size(f.size_bytes.map(format::format_bytes).unwrap_or_else(|| "—".into()).into());
        let v = [f.video_resolution.as_deref(), f.video_codec.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        app.set_mv_video_info(if v.is_empty() { "—" } else { &v }.into());
        let a = [
            f.audio_codec.as_deref(),
            f.audio_channels.map(|c| format!("{c}ch")).as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        app.set_mv_audio_info(if a.is_empty() { "—" } else { &a }.into());
    } else {
        app.set_mv_file_path("—".into());
        app.set_mv_file_size("—".into());
        app.set_mv_video_info("—".into());
        app.set_mv_audio_info("—".into());
    }

    app.set_mv_added_at(format::format_added_at(item.extra.added_at).into());
    app.set_mv_last_viewed(
        item.extra
            .last_viewed_at
            .map(|t| format::format_added_at(Some(t)))
            .unwrap_or_else(|| "Never".into())
            .into(),
    );
    app.set_mv_view_count(item.extra.view_count.unwrap_or(0).to_string().into());
    app.set_mv_guid(item.extra.guid.clone().unwrap_or_else(|| "—".into()).into());

    let cast_rows: Vec<CastRow> = detail
        .map(|d| {
            d.cast
                .iter()
                .take(8)
                .map(|p| CastRow {
                    name: p.name.clone().into(),
                    role: p.role.clone().unwrap_or_default().into(),
                })
                .collect()
        })
        .unwrap_or_default();
    app.set_mv_cast(ModelRc::new(VecModel::from(cast_rows)));
    app.set_mv_extras(ModelRc::new(VecModel::from(format_extras(extras))));
}

fn apply_show_ui(
    state: &DetailState,
    item: &MediaItem,
    poster_bytes: Option<&[u8]>,
    extras: &[plex::ExtraItem],
    app: &AppWindow,
) {
    app.set_lib_detail_mode(2);
    app.set_sh_title(item.title.clone().into());
    let mut meta = Vec::new();
    if let Some(y) = item.extra.year {
        meta.push(y.to_string());
    }
    if let Some(cr) = &item.extra.content_rating {
        meta.push(cr.clone());
    }
    app.set_sh_meta(meta.join(" · ").into());
    app.set_sh_studio(item.extra.studio.clone().unwrap_or_default().into());
    app.set_sh_genres(item.extra.genres.join(", ").into());
    app.set_sh_summary(item.summary.clone().unwrap_or_default().into());

    let decoded = poster_bytes.and_then(format::decode_slint_image);
    app.set_sh_has_poster(decoded.is_some());
    app.set_sh_poster(decoded.unwrap_or_default());

    sync_seasons_and_episodes(state, app);
    app.set_sh_extras(ModelRc::new(VecModel::from(format_extras(extras))));
}

pub fn sync_seasons_and_episodes(state: &DetailState, app: &AppWindow) {
    let s_rows: Vec<SeasonRow> = state
        .seasons
        .iter()
        .enumerate()
        .map(|(i, s)| SeasonRow {
            rating_key: s.rating_key.clone().into(),
            title: s.title.clone().into(),
            watched_text: format!("{}/{}", s.viewed_leaf_count, s.leaf_count).into(),
            active: i == state.active_season_idx,
        })
        .collect();
    app.set_sh_seasons(ModelRc::new(VecModel::from(s_rows)));

    let all_watched = !state.episodes.is_empty() && state.episodes.iter().all(|e| e.view_count > 0);
    app.set_sh_season_all_watched(all_watched);

    let e_rows: Vec<EpisodeRow> = state
        .episodes
        .iter()
        .map(|e| EpisodeRow {
            rating_key: e.rating_key.clone().into(),
            number: format!("E{:02}", e.index).into(),
            title: e.title.clone().into(),
            duration: e.duration_ms.map(format::format_hms).unwrap_or_default().into(),
            summary: e.summary.clone().unwrap_or_default().into(),
            watched: e.view_count > 0,
        })
        .collect();
    app.set_sh_episodes(ModelRc::new(VecModel::from(e_rows)));
}

pub fn select_season(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    idx: usize,
    ui_weak: Weak<AppWindow>,
) {
    let mut season_key = None;
    crate::with_library(|c| {
        if let Some(s) = c.detail.seasons.get(idx) {
            c.detail.active_season_idx = idx;
            season_key = Some(s.rating_key.clone());
        }
    });
    let Some(key) = season_key else {
        return;
    };
    runtime.spawn(async move {
        let eps = client.season_episodes(&key).await.unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                crate::with_library(|c| {
                    c.detail.episodes = eps;
                    sync_seasons_and_episodes(&c.detail, &app);
                });
            }
        });
    });
}

pub fn toggle_episode_watched(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    ep_idx: usize,
    ui_weak: Weak<AppWindow>,
) {
    let mut target = None;
    crate::with_library(|c| {
        if let Some(ep) = c.detail.episodes.get(ep_idx) {
            target = Some((ep.rating_key.clone(), ep.view_count == 0));
        }
    });
    let Some((ep_key, next_watched)) = target else {
        return;
    };
    runtime.spawn(async move {
        info!(%ep_key, next_watched, "toggling episode watched");
        let res = client.scrobble(&ep_key, next_watched).await;
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                match res {
                    Ok(()) => {
                        let w2 = app.as_weak();
                        crate::with_library(|c| {
                            if let Some(ep) = c.detail.episodes.get_mut(ep_idx) {
                                ep.view_count = if next_watched { 1 } else { 0 };
                            }
                            sync_seasons_and_episodes(&c.detail, &app);
                            show_toast(
                                &c.runtime,
                                &app,
                                w2,
                                if next_watched { "Marked watched" } else { "Marked unwatched" },
                                false,
                            );
                        });
                    }
                    Err(e) => {
                        let w2 = app.as_weak();
                        crate::with_library(|c| show_toast(&c.runtime, &app, w2, &e.to_string(), true));
                    }
                }
            }
        });
    });
}

pub fn toggle_season_watched(runtime: &Arc<Runtime>, client: PlexClient, ui_weak: Weak<AppWindow>) {
    let mut target = None;
    crate::with_library(|c| {
        if let Some(s) = c.detail.seasons.get(c.detail.active_season_idx) {
            let all_watched = !c.detail.episodes.is_empty() && c.detail.episodes.iter().all(|e| e.view_count > 0);
            target = Some((s.rating_key.clone(), !all_watched));
        }
    });
    let Some((season_key, next_watched)) = target else {
        return;
    };
    runtime.spawn(async move {
        info!(%season_key, next_watched, "toggling season watched");
        let res = client.scrobble(&season_key, next_watched).await;
        let eps = client.season_episodes(&season_key).await.unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                match res {
                    Ok(()) => {
                        let w2 = app.as_weak();
                        crate::with_library(|c| {
                            c.detail.episodes = eps;
                            sync_seasons_and_episodes(&c.detail, &app);
                            show_toast(
                                &c.runtime,
                                &app,
                                w2,
                                if next_watched { "Season marked watched" } else { "Season marked unwatched" },
                                false,
                            );
                        });
                    }
                    Err(e) => {
                        let w2 = app.as_weak();
                        crate::with_library(|c| show_toast(&c.runtime, &app, w2, &e.to_string(), true));
                    }
                }
            }
        });
    });
}
