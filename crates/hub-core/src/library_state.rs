use std::collections::HashSet;

use plex::{LibrarySort, MediaItem};

/// Active top-level sub-tab inside the Library screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryTab {
    #[default]
    Movies,
    TvShows,
    Collections,
}

/// Active segment under Movies / TV Shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibrarySegment {
    #[default]
    Overview,
    Browse,
    Manage,
}

/// Ordering for collection items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CollectionOrder {
    #[default]
    Collection,
    Release,
    Title,
}

/// Persisted/in-memory UI state for the Library screen.
#[derive(Debug, Clone, Default)]
pub struct LibraryUiState {
    pub tab: LibraryTab,
    pub segment: LibrarySegment,
    pub section_key: Option<String>,
    pub browse_letter: Option<String>,
    pub browse_unwatched: bool,
    pub browse_sort: Option<LibrarySort>,
    pub shuffle_seed: u64,
    pub collection_order: CollectionOrder,
    pub collection_hide_watched: bool,
}

/// Deterministic weekly seed (ISO week-ish bucket) for "Start watching" random shows.
pub fn weekly_shuffle_seed(now_unix_secs: i64) -> u64 {
    (now_unix_secs / (7 * 86_400)).max(0) as u64
}

/// Pick up to `count` distinct pseudo-random offsets in `0..total` from `seed`.
pub fn random_offsets(total: u32, count: usize, seed: u64) -> Vec<u32> {
    if total == 0 || count == 0 {
        return Vec::new();
    }
    let target = count.min(total as usize);
    let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut seen = HashSet::with_capacity(target);
    let mut out = Vec::with_capacity(target);
    let mut attempts = 0usize;
    while out.len() < target && attempts < target * 16 {
        attempts += 1;
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let idx = ((state >> 32) as u32) % total;
        if seen.insert(idx) {
            out.push(idx);
        }
    }
    for idx in 0..total {
        if out.len() >= target {
            break;
        }
        if seen.insert(idx) {
            out.push(idx);
        }
    }
    out
}

/// Build ordered collection items, filter watched if requested, and pick the "Up next" rating key.
pub fn rebuild_collection_items<'a>(
    items: &'a [MediaItem],
    watched_keys: &HashSet<String>,
    order: CollectionOrder,
    hide_watched: bool,
) -> (Vec<&'a MediaItem>, Option<String>) {
    let up_next = items
        .iter()
        .find(|item| !watched_keys.contains(&item.id))
        .map(|item| item.id.clone());

    let mut filtered: Vec<&MediaItem> = items
        .iter()
        .filter(|item| !hide_watched || !watched_keys.contains(&item.id))
        .collect();

    match order {
        CollectionOrder::Collection => {}
        CollectionOrder::Release => {
            filtered.sort_by(|a, b| {
                let ya = a.extra.year.unwrap_or(0);
                let yb = b.extra.year.unwrap_or(0);
                ya.cmp(&yb).then_with(|| a.title.cmp(&b.title))
            });
        }
        CollectionOrder::Title => {
            filtered.sort_by(|a, b| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()));
        }
    }

    (filtered, up_next)
}
