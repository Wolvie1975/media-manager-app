use std::collections::HashMap;
use std::sync::Arc;

use hub_core::weekly_shuffle_seed;
use plex::{LibrarySort, MediaItem, MediaKind, PlexClient};
use slint::{ModelRc, VecModel, Weak};
use tokio::runtime::Runtime;

use crate::{AppWindow, PosterCardData, format};

pub fn to_poster_card(item: &MediaItem, posters: &HashMap<String, Vec<u8>>, idx: usize) -> PosterCardData {
    let decoded = posters.get(&item.id).and_then(|b| format::decode_slint_image(b));
    let subtitle = match item.kind {
        MediaKind::Episode => item
            .episode_label
            .clone()
            .or_else(|| item.subtitle.clone())
            .unwrap_or_default(),
        _ => item
            .extra
            .year
            .map(|y| y.to_string())
            .or_else(|| item.subtitle.clone())
            .unwrap_or_default(),
    };
    let progress = item.progress().unwrap_or(0.0);
    let has_progress = item.progress().is_some();
    let watched = match item.kind {
        MediaKind::Series => {
            let total = item.extra.leaf_count.unwrap_or(0);
            let viewed = item.extra.viewed_leaf_count.unwrap_or(0);
            total > 0 && viewed >= total
        }
        _ => item.extra.view_count.unwrap_or(0) > 0 && !has_progress,
    };
    let unwatched_count = match item.kind {
        MediaKind::Series => {
            let total = item.extra.leaf_count.unwrap_or(0);
            let viewed = item.extra.viewed_leaf_count.unwrap_or(0);
            total.saturating_sub(viewed) as i32
        }
        _ => 0,
    };

    PosterCardData {
        id: item.id.clone().into(),
        title: item.title.clone().into(),
        subtitle: subtitle.into(),
        badge: "".into(),
        progress,
        has_progress,
        watched,
        unwatched_count,
        has_poster: decoded.is_some(),
        poster: decoded.unwrap_or_default(),
        tint: format::poster_tint(idx),
    }
}

pub fn load_overview(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    section_key: String,
    is_tv: bool,
    seq: u64,
    app: &AppWindow,
    ui_weak: Weak<AppWindow>,
) {
    app.set_ov_loading(true);
    app.set_ov_is_tv(is_tv);
    let empty = || ModelRc::new(VecModel::from(Vec::<PosterCardData>::new()));
    app.set_ov_continue(empty());
    app.set_ov_added_week(empty());
    app.set_ov_recently_released(empty());
    app.set_ov_start_watching(empty());

    runtime.spawn(async move {
        let now_secs = jiff::Timestamp::now().as_second();
        let seven_days_ago = now_secs - 7 * 86_400;

        let on_deck = client.section_on_deck(&section_key, 12).await.unwrap_or_default();
        let added = client
            .added_since(&section_key, seven_days_ago, LibrarySort::DateAdded, 12)
            .await
            .unwrap_or_default();
        let released = client.recently_released(&section_key, is_tv, 12).await.unwrap_or_default();
        let start_watching = if is_tv {
            let _seed = weekly_shuffle_seed(now_secs);
            client.unstarted_random_shows(&section_key, 24).await.unwrap_or_default()
        } else {
            Vec::new()
        };

        // Fetch unique posters concurrently (up to 8 in flight).
        let sem = Arc::new(tokio::sync::Semaphore::new(8));
        let mut set = tokio::task::JoinSet::new();
        let mut seen = std::collections::HashSet::new();
        for item in on_deck
            .iter()
            .chain(added.iter())
            .chain(released.iter())
            .chain(start_watching.iter())
        {
            if seen.insert(item.id.clone())
                && let Some(path) = item.poster.clone()
            {
                let c = client.clone();
                let k = item.id.clone();
                let s = sem.clone();
                set.spawn(async move {
                    let _p = s.acquire().await.ok()?;
                    let bytes = c.poster(&path, 260).await.ok()?;
                    Some((k, bytes))
                });
            }
        }
        let mut posters = HashMap::new();
        while let Some(res) = set.join_next().await {
            if let Ok(Some((k, bytes))) = res {
                posters.insert(k, bytes);
            }
        }

        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                crate::with_library(|c| {
                    if c.overview_seq != seq {
                        return;
                    }
                    app.set_ov_loading(false);
                    let map_shelf = |items: &[MediaItem]| -> ModelRc<PosterCardData> {
                        let rows: Vec<PosterCardData> = items
                            .iter()
                            .enumerate()
                            .map(|(i, item)| to_poster_card(item, &posters, i))
                            .collect();
                        ModelRc::new(VecModel::from(rows))
                    };
                    app.set_ov_continue(map_shelf(&on_deck));
                    app.set_ov_added_week(map_shelf(&added));
                    app.set_ov_recently_released(map_shelf(&released));
                    app.set_ov_start_watching(map_shelf(&start_watching));
                });
            }
        });
    });
}
