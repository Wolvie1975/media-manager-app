use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use hub_core::{CollectionOrder, rebuild_collection_items};
use plex::{CollectionInfo, MediaItem, PlexClient, SmartFilter};
use slint::{ModelRc, VecModel, Weak};
use tokio::runtime::Runtime;

use crate::library::overview::to_poster_card;
use crate::{AppWindow, PosterCardData, format};

#[derive(Default)]
pub struct CollectionsState {
    pub collections: Vec<CollectionInfo>,
    pub posters: HashMap<String, Vec<u8>>,
    pub active_collection: Option<CollectionInfo>,
    pub active_items: Vec<MediaItem>,
    pub watched_keys: HashSet<String>,
    pub order: CollectionOrder,
    pub hide_watched: bool,
    pub load_seq: u64,
}

pub fn load_collections(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    section_key: String,
    app: &AppWindow,
    ui_weak: Weak<AppWindow>,
) {
    app.set_col_loading(true);
    runtime.spawn(async move {
        let cols = client.collections(&section_key).await.unwrap_or_default();
        let mut posters = HashMap::new();
        for col in &cols {
            if let Some(thumb) = &col.thumb
                && let Ok(bytes) = client.poster(thumb, 260).await
            {
                posters.insert(col.rating_key.clone(), bytes);
            }
        }
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                crate::with_library(|c| {
                    app.set_col_loading(false);
                    c.collections.collections = cols;
                    c.collections.posters = posters;
                    sync_collections_grid(&c.collections, &app);
                });
            }
        });
    });
}

pub fn sync_collections_grid(state: &CollectionsState, app: &AppWindow) {
    let cards: Vec<PosterCardData> = state
        .collections
        .iter()
        .enumerate()
        .map(|(i, col)| {
            let decoded = state
                .posters
                .get(&col.rating_key)
                .and_then(|b| format::decode_slint_image(b));
            PosterCardData {
                id: col.rating_key.clone().into(),
                title: col.title.clone().into(),
                subtitle: format!("{} items", col.child_count).into(),
                badge: if col.smart { "SMART" } else { "" }.into(),
                progress: 0.0,
                has_progress: false,
                watched: col.child_count > 0 && col.watched_count >= col.child_count,
                unwatched_count: 0,
                has_poster: decoded.is_some(),
                poster: decoded.unwrap_or_default(),
                tint: format::poster_tint(i),
            }
        })
        .collect();
    app.set_col_grid(ModelRc::new(VecModel::from(cards)));
}

pub fn open_collection(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    col: CollectionInfo,
    seq: u64,
    app: &AppWindow,
    ui_weak: Weak<AppWindow>,
) {
    app.set_lib_detail_mode(3);
    app.set_col_title(col.title.clone().into());
    app.set_col_smart(col.smart);
    app.set_col_summary(col.summary.clone().unwrap_or_default().into());
    let rule_line = col
        .content
        .as_deref()
        .and_then(SmartFilter::from_plex_uri)
        .map(|f| f.to_human_line())
        .unwrap_or_default();
    app.set_col_rule_line(rule_line.into());
    app.set_col_has_poster(false);
    app.set_col_progress_text("Loading…".into());
    app.set_col_up_next_title("".into());
    app.set_col_up_next_key("".into());
    app.set_col_items(ModelRc::new(VecModel::from(Vec::<PosterCardData>::new())));

    let key = col.rating_key.clone();
    runtime.spawn(async move {
        let (items, watched) = client.collection_entries(&key).await.unwrap_or_default();

        // Fetch collection poster + item posters concurrently (up to 8 in flight).
        let sem = Arc::new(tokio::sync::Semaphore::new(8));
        let mut set = tokio::task::JoinSet::new();

        if let Some(thumb) = col.thumb.clone() {
            let c = client.clone();
            let k = col.rating_key.clone();
            let s = sem.clone();
            set.spawn(async move {
                let _p = s.acquire().await.ok()?;
                let bytes = c.poster(&thumb, 260).await.ok()?;
                Some((k, bytes))
            });
        }

        for item in &items {
            if let Some(thumb) = item.poster.clone() {
                let c = client.clone();
                let k = item.id.clone();
                let s = sem.clone();
                set.spawn(async move {
                    let _p = s.acquire().await.ok()?;
                    let bytes = c.poster(&thumb, 240).await.ok()?;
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
                    if c.collections.load_seq != seq {
                        return;
                    }
                    c.collections.active_collection = Some(col);
                    c.collections.active_items = items;
                    c.collections.watched_keys = watched.into_iter().collect();
                    c.collections.posters.extend(posters);
                    sync_collection_detail(&c.collections, &app);
                });
            }
        });
    });
}

pub fn sync_collection_detail(state: &CollectionsState, app: &AppWindow) {
    let Some(col) = &state.active_collection else {
        return;
    };
    let decoded = state
        .posters
        .get(&col.rating_key)
        .and_then(|b| format::decode_slint_image(b));
    app.set_col_has_poster(decoded.is_some());
    app.set_col_poster(decoded.unwrap_or_default());

    let total = state.active_items.len();
    let watched_count = state
        .active_items
        .iter()
        .filter(|i| state.watched_keys.contains(&i.id))
        .count();
    app.set_col_progress_text(format!("{watched_count} of {total} watched").into());

    let (ordered, up_next_key) = rebuild_collection_items(
        &state.active_items,
        &state.watched_keys,
        state.order,
        state.hide_watched,
    );
    if let Some(uk) = &up_next_key
        && let Some(item) = state.active_items.iter().find(|i| &i.id == uk)
    {
        app.set_col_up_next_key(uk.clone().into());
        app.set_col_up_next_title(item.title.clone().into());
    } else {
        app.set_col_up_next_key("".into());
        app.set_col_up_next_title("".into());
    }

    let cards: Vec<PosterCardData> = ordered
        .into_iter()
        .enumerate()
        .map(|(i, item)| {
            let mut card = to_poster_card(item, &state.posters, i);
            card.watched = state.watched_keys.contains(&item.id);
            card
        })
        .collect();
    app.set_col_items(ModelRc::new(VecModel::from(cards)));
}
