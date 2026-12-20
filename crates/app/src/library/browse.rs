use std::collections::HashMap;
use std::sync::Arc;

use hub_core::random_offsets;
use plex::{LibrarySort, MediaItem, PlexClient};
use slint::{ModelRc, VecModel, Weak};
use tokio::runtime::Runtime;

use crate::library::overview::to_poster_card;
use crate::{AppWindow, LetterBucket, PosterCardData};

const LETTERS: [&str; 27] = [
    "#", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V",
    "W", "X", "Y", "Z",
];

pub struct BrowseState {
    pub letter: Option<String>,
    pub unwatched_only: bool,
    pub sort: LibrarySort,
    pub shuffle_seed: u64,
    pub total_count: u32,
    pub letter_counts: Vec<(String, u32)>,
    pub items: Vec<MediaItem>,
    pub posters: HashMap<String, Vec<u8>>,
    pub can_load_more: bool,
    pub load_seq: u64,
}

impl Default for BrowseState {
    fn default() -> Self {
        Self {
            letter: None,
            unwatched_only: false,
            sort: LibrarySort::Title,
            shuffle_seed: 1,
            total_count: 0,
            letter_counts: Vec::new(),
            items: Vec::new(),
            posters: HashMap::new(),
            can_load_more: false,
            load_seq: 0,
        }
    }
}

pub fn load_browse(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    section_key: String,
    letter: Option<String>,
    unwatched_only: bool,
    sort: LibrarySort,
    seed: u64,
    start: u32,
    append: bool,
    seq: u64,
    app: &AppWindow,
    ui_weak: Weak<AppWindow>,
) {
    app.set_br_loading(true);
    app.set_br_sort_label(sort.label().into());
    app.set_br_is_all(letter.is_none());
    if !append {
        app.set_br_items(ModelRc::new(VecModel::from(Vec::<PosterCardData>::new())));
    }

    runtime.spawn(async move {
        let counts = client
            .section_letter_counts(&section_key, unwatched_only)
            .await
            .unwrap_or_default();
        let total_section = client
            .section_count_filtered(&section_key, unwatched_only)
            .await
            .unwrap_or(0);

        let (fetched, can_more) = if let Some(ch) = &letter {
            let (page, total) = client
                .section_letter_page(&section_key, ch, sort, unwatched_only, start, 60)
                .await
                .unwrap_or_default();
            let got = page.len() as u32;
            let more = match total {
                Some(t) => start + got < t,
                None => got >= 60,
            };
            (page, more)
        } else {
            let offsets = random_offsets(total_section, 12, seed);
            let mut out = Vec::with_capacity(offsets.len());
            for pos in offsets {
                if let Ok(Some(item)) = client.section_item_at(&section_key, pos, unwatched_only).await {
                    out.push(item);
                }
            }
            (out, false)
        };

        // Fetch posters concurrently (up to 8 in flight).
        let sem = Arc::new(tokio::sync::Semaphore::new(8));
        let mut set = tokio::task::JoinSet::new();
        for item in &fetched {
            if let Some(path) = item.poster.clone() {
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
        let mut new_posters = HashMap::new();
        while let Some(res) = set.join_next().await {
            if let Ok(Some((k, bytes))) = res {
                new_posters.insert(k, bytes);
            }
        }

        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                crate::with_library(|c| {
                    if c.browse.load_seq != seq {
                        return;
                    }
                    app.set_br_loading(false);
                    c.browse.total_count = total_section;
                    c.browse.letter_counts = counts;
                    c.browse.can_load_more = can_more;
                    if append {
                        c.browse.items.extend(fetched);
                        c.browse.posters.extend(new_posters);
                    } else {
                        c.browse.items = fetched;
                        c.browse.posters = new_posters;
                    }
                    sync_browse_ui(&c.browse, &app);
                });
            }
        });
    });
}

pub fn sync_browse_ui(state: &BrowseState, app: &AppWindow) {
    if let Some(ch) = &state.letter {
        app.set_br_headline(format!("Starting with “{ch}”").into());
        app.set_br_subheadline(format!("{} loaded", state.items.len()).into());
        app.set_br_is_all(false);
    } else {
        app.set_br_headline("12 random titles".into());
        app.set_br_subheadline(format!("from {} · pick a letter to see every title under it", state.total_count).into());
        app.set_br_is_all(true);
    }

    app.set_br_can_load_more(state.can_load_more);
    app.set_br_sort_label(state.sort.label().into());

    let buckets: Vec<LetterBucket> = LETTERS
        .iter()
        .map(|&l| {
            let count = state
                .letter_counts
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(l))
                .map(|(_, c)| *c as i32)
                .unwrap_or(0);
            LetterBucket {
                letter: l.into(),
                count,
                active: state.letter.as_deref() == Some(l),
            }
        })
        .collect();
    app.set_br_letters(ModelRc::new(VecModel::from(buckets)));

    let cards: Vec<PosterCardData> = state
        .items
        .iter()
        .enumerate()
        .map(|(i, item)| to_poster_card(item, &state.posters, i))
        .collect();
    app.set_br_items(ModelRc::new(VecModel::from(cards)));
}
