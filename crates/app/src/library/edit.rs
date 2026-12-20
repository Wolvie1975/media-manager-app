use std::collections::HashSet;
use std::sync::Arc;

use plex::{CollectionInfo, FieldEdit, FieldEdits, MediaItem, MediaKind, PlexClient};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use tokio::runtime::Runtime;
use tracing::info;

use crate::library::detail::{open_item_detail, show_toast};
use crate::{AppWindow, PosterOptionRow, TagChipRow, format};

#[derive(Default)]
pub struct EditState {
    pub target_id: String,
    pub target_type: u32, // 1=movie, 2=show, 18=collection
    pub orig_title: String,
    pub orig_title_sort: String,
    pub orig_original_title: String,
    pub orig_release_date: String,
    pub orig_content_rating: String,
    pub orig_studio: String,
    pub orig_tagline: String,
    pub orig_summary: String,
    pub orig_locked: HashSet<String>,

    // Tag groups: 0=genre, 1=label, 2=collection, 3=mood
    pub orig_tags: [Vec<String>; 4],
    pub cur_tags: [Vec<String>; 4],
    pub tag_locked: [bool; 4],
    pub suggestions: [Vec<String>; 4],

    // Artwork dialog target
    pub art_target_id: String,
}

const TAG_KINDS: [&str; 4] = ["genre", "label", "collection", "mood"];

pub fn open_edit_for_item(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    section_key: String,
    item: &MediaItem,
    app: &AppWindow,
    ui_weak: Weak<AppWindow>,
) {
    let item_type = match item.kind {
        MediaKind::Series => 2,
        _ => 1,
    };
    let locked: HashSet<String> = item.extra.locked_fields.iter().cloned().collect();
    let mut state = EditState {
        target_id: item.id.clone(),
        target_type: item_type,
        orig_title: item.title.clone(),
        orig_title_sort: item.extra.title_sort.clone().unwrap_or_default(),
        orig_original_title: item.extra.original_title.clone().unwrap_or_default(),
        orig_release_date: item.extra.originally_available_at.clone().unwrap_or_default(),
        orig_content_rating: item.extra.content_rating.clone().unwrap_or_default(),
        orig_studio: item.extra.studio.clone().unwrap_or_default(),
        orig_tagline: item.extra.tagline.clone().unwrap_or_default(),
        orig_summary: item.summary.clone().unwrap_or_default(),
        orig_locked: locked.clone(),
        orig_tags: [
            item.extra.genres.clone(),
            item.extra.labels.clone(),
            item.extra.collections.clone(),
            item.extra.moods.clone(),
        ],
        cur_tags: [
            item.extra.genres.clone(),
            item.extra.labels.clone(),
            item.extra.collections.clone(),
            item.extra.moods.clone(),
        ],
        tag_locked: [
            locked.contains("genre"),
            locked.contains("label"),
            locked.contains("collection"),
            locked.contains("mood"),
        ],
        suggestions: Default::default(),
        art_target_id: item.id.clone(),
    };

    sync_edit_modal(&state, app, false);
    app.set_ed_open(true);

    crate::with_library(|c| c.edit = std::mem::take(&mut state));

    runtime.spawn(async move {
        let mut sugg: [Vec<String>; 4] = Default::default();
        for (i, kind) in TAG_KINDS.iter().enumerate() {
            if let Ok(list) = client.section_tags(&section_key, kind).await {
                sugg[i] = list.into_iter().take(12).map(|t| t.title).collect();
            }
        }
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                crate::with_library(|c| {
                    c.edit.suggestions = sugg;
                    sync_tag_group_ui(&c.edit, app.get_ed_tag_group(), &app);
                });
            }
        });
    });
}

pub fn open_edit_for_collection(col: &CollectionInfo, app: &AppWindow) {
    let state = EditState {
        target_id: col.rating_key.clone(),
        target_type: 18,
        orig_title: col.title.clone(),
        orig_title_sort: col.title_sort.clone().unwrap_or_default(),
        orig_content_rating: col.content_rating.clone().unwrap_or_default(),
        orig_summary: col.summary.clone().unwrap_or_default(),
        ..Default::default()
    };
    sync_edit_modal(&state, app, true);
    app.set_ed_open(true);
    crate::with_library(|c| c.edit = state);
}

fn sync_edit_modal(state: &EditState, app: &AppWindow, is_collection: bool) {
    app.set_ed_is_collection(is_collection);
    app.set_ed_title(state.orig_title.clone().into());
    app.set_ed_lock_title(state.orig_locked.contains("title"));
    app.set_ed_title_sort(state.orig_title_sort.clone().into());
    app.set_ed_lock_title_sort(state.orig_locked.contains("titleSort"));
    app.set_ed_original_title(state.orig_original_title.clone().into());
    app.set_ed_lock_original_title(state.orig_locked.contains("originalTitle"));
    app.set_ed_release_date(state.orig_release_date.clone().into());
    app.set_ed_lock_release_date(state.orig_locked.contains("originallyAvailableAt"));
    app.set_ed_content_rating(state.orig_content_rating.clone().into());
    app.set_ed_lock_content_rating(state.orig_locked.contains("contentRating"));
    app.set_ed_studio(state.orig_studio.clone().into());
    app.set_ed_lock_studio(state.orig_locked.contains("studio"));
    app.set_ed_tagline(state.orig_tagline.clone().into());
    app.set_ed_lock_tagline(state.orig_locked.contains("tagline"));
    app.set_ed_summary(state.orig_summary.clone().into());
    app.set_ed_lock_summary(state.orig_locked.contains("summary"));
    app.set_ed_tag_group(0);
    app.set_ed_new_tag("".into());
    sync_tag_group_ui(state, 0, app);
}

pub fn sync_tag_group_ui(state: &EditState, group: i32, app: &AppWindow) {
    let g = (group.clamp(0, 3)) as usize;
    let chips: Vec<TagChipRow> = state.cur_tags[g]
        .iter()
        .map(|t| TagChipRow { tag: t.clone().into() })
        .collect();
    app.set_ed_tags(ModelRc::new(VecModel::from(chips)));
    app.set_ed_tag_locked(state.tag_locked[g]);

    let sugg: Vec<SharedString> = state.suggestions[g]
        .iter()
        .filter(|s| !state.cur_tags[g].contains(s))
        .take(8)
        .map(|s| s.clone().into())
        .collect();
    app.set_ed_tag_suggestions(ModelRc::new(VecModel::from(sugg)));
}

pub fn save_edit_details(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    section_key: String,
    app: &AppWindow,
    ui_weak: Weak<AppWindow>,
) {
    let mut edits = FieldEdits::default();
    let mut tag_ops: Vec<(&'static str, Vec<String>, Vec<String>, bool)> = Vec::new();
    let mut target_id = String::new();
    let mut target_type = 1u32;

    let title: String = app.get_ed_title().into();
    let lock_title = app.get_ed_lock_title();
    let title_sort: String = app.get_ed_title_sort().into();
    let lock_title_sort = app.get_ed_lock_title_sort();
    let orig_title: String = app.get_ed_original_title().into();
    let lock_orig = app.get_ed_lock_original_title();
    let rel_date: String = app.get_ed_release_date().into();
    let lock_rel = app.get_ed_lock_release_date();
    let cr: String = app.get_ed_content_rating().into();
    let lock_cr = app.get_ed_lock_content_rating();
    let studio: String = app.get_ed_studio().into();
    let lock_studio = app.get_ed_lock_studio();
    let tagline: String = app.get_ed_tagline().into();
    let lock_tagline = app.get_ed_lock_tagline();
    let summary: String = app.get_ed_summary().into();
    let lock_summary = app.get_ed_lock_summary();

    crate::with_library(|c| {
        let s = &c.edit;
        target_id = s.target_id.clone();
        target_type = s.target_type;

        let diff = |cur: &str, orig: &str, lock: bool, key: &str| -> Option<FieldEdit> {
            let was_locked = s.orig_locked.contains(key);
            if cur != orig || lock != was_locked {
                Some(FieldEdit {
                    value: (cur != orig).then(|| cur.to_owned()),
                    locked: Some(lock),
                })
            } else {
                None
            }
        };

        edits.title = diff(&title, &s.orig_title, lock_title, "title");
        edits.title_sort = diff(&title_sort, &s.orig_title_sort, lock_title_sort, "titleSort");
        edits.original_title = diff(&orig_title, &s.orig_original_title, lock_orig, "originalTitle");
        edits.originally_available_at = diff(&rel_date, &s.orig_release_date, lock_rel, "originallyAvailableAt");
        edits.content_rating = diff(&cr, &s.orig_content_rating, lock_cr, "contentRating");
        edits.studio = diff(&studio, &s.orig_studio, lock_studio, "studio");
        edits.tagline = diff(&tagline, &s.orig_tagline, lock_tagline, "tagline");
        edits.summary = diff(&summary, &s.orig_summary, lock_summary, "summary");

        if s.target_type != 18 {
            for (i, kind) in TAG_KINDS.iter().enumerate() {
                let add: Vec<String> = s.cur_tags[i]
                    .iter()
                    .filter(|t| !s.orig_tags[i].contains(t))
                    .cloned()
                    .collect();
                let remove: Vec<String> = s.orig_tags[i]
                    .iter()
                    .filter(|t| !s.cur_tags[i].contains(t))
                    .cloned()
                    .collect();
                let lock_changed = s.tag_locked[i] != s.orig_locked.contains(*kind);
                if !add.is_empty() || !remove.is_empty() || lock_changed {
                    tag_ops.push((*kind, add, remove, s.tag_locked[i]));
                }
            }
        }
    });

    app.set_ed_open(false);
    let rt = runtime.clone();
    runtime.spawn(async move {
        let admin = client.admin();
        info!(%target_id, target_type, "saving edited details to Plex");
        let mut err_msg: Option<String> = None;

        let has_field_edits = edits.title.is_some()
            || edits.title_sort.is_some()
            || edits.original_title.is_some()
            || edits.originally_available_at.is_some()
            || edits.content_rating.is_some()
            || edits.studio.is_some()
            || edits.tagline.is_some()
            || edits.summary.is_some();
        if has_field_edits
            && let Err(e) = admin.edit_fields(&section_key, target_type, &target_id, &edits).await
        {
            err_msg = Some(e.to_string());
        }

        if err_msg.is_none() {
            for (kind, add, remove, locked) in tag_ops {
                if let Err(e) = admin
                    .edit_tags(&section_key, target_type, &target_id, kind, &add, &remove, locked)
                    .await
                {
                    err_msg = Some(e.to_string());
                    break;
                }
            }
        }

        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                if let Some(err) = err_msg {
                    show_toast(&rt, &app, app.as_weak(), &err, true);
                } else {
                    show_toast(&rt, &app, app.as_weak(), "Saved changes to Plex", false);
                    if target_type == 18 {
                        let w2 = app.as_weak();
                        crate::with_library(|c| c.refresh_active_collection(&app, w2));
                    } else {
                        open_item_detail(&rt, client, target_id, app.as_weak());
                    }
                }
            }
        });
    });
}

pub fn open_artwork_dialog(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    rating_key: String,
    is_backdrop: bool,
    app: &AppWindow,
    ui_weak: Weak<AppWindow>,
) {
    crate::with_library(|c| c.edit.art_target_id = rating_key.clone());
    app.set_art_is_backdrop(is_backdrop);
    app.set_art_url_input("".into());
    app.set_art_options(ModelRc::new(VecModel::from(Vec::<PosterOptionRow>::new())));
    app.set_art_status("Loading artwork from Plex…".into());
    app.set_art_open(true);

    load_artwork_choices(runtime, client, rating_key, is_backdrop, ui_weak);
}

pub fn load_artwork_choices(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    rating_key: String,
    is_backdrop: bool,
    ui_weak: Weak<AppWindow>,
) {
    let ui_status = ui_weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(app) = ui_status.upgrade() {
            app.set_art_options(ModelRc::new(VecModel::from(Vec::<PosterOptionRow>::new())));
            app.set_art_status("Loading artwork from Plex…".into());
        }
    });

    runtime.spawn(async move {
        let admin = client.admin();
        let choices_res = if is_backdrop {
            admin.backs(&rating_key).await
        } else {
            admin.posters(&rating_key).await
        };
        let choices = match choices_res {
            Ok(list) => list,
            Err(err) => {
                tracing::warn!(%rating_key, is_backdrop, %err, "failed to load artwork choices from Plex");
                let msg = format!("Could not load artwork from Plex: {err}");
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = ui_weak.upgrade() {
                        app.set_art_status(msg.into());
                    }
                });
                return;
            }
        };

        if choices.is_empty() {
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    app.set_art_status("No alternative artwork found in Plex.".into());
                }
            });
            return;
        }

        let capped: Vec<_> = choices.into_iter().take(24).collect();
        let sem = Arc::new(tokio::sync::Semaphore::new(8));
        let mut set = tokio::task::JoinSet::new();
        for (idx, ch) in capped.into_iter().enumerate() {
            let client = client.clone();
            let sem = sem.clone();
            set.spawn(async move {
                let _permit = sem.acquire_owned().await.ok();
                let thumb_url = ch.thumb.as_deref().unwrap_or(&ch.key);
                let bytes = client.admin().artwork_thumbnail(thumb_url, is_backdrop).await.ok();
                (idx, ch, bytes)
            });
        }
        let mut indexed = Vec::new();
        while let Some(res) = set.join_next().await {
            if let Ok(item) = res {
                indexed.push(item);
            }
        }
        indexed.sort_by_key(|(idx, _, _)| *idx);

        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                let ui_rows: Vec<PosterOptionRow> = indexed
                    .into_iter()
                    .map(|(_, ch, bytes)| {
                        let img = bytes.as_deref().and_then(format::decode_slint_image);
                        PosterOptionRow {
                            key: ch.key.into(),
                            provider: ch.provider.unwrap_or_default().into(),
                            selected: ch.selected,
                            has_thumb: img.is_some(),
                            thumb: img.unwrap_or_default(),
                        }
                    })
                    .collect();
                app.set_art_status("".into());
                app.set_art_options(ModelRc::new(VecModel::from(ui_rows)));
            }
        });
    });
}
