use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use hub_core::HubConfig;
use plex::{MediaItem, PlexClient, Section};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use tokio::runtime::Runtime;

use crate::{
    ActivityRow, AppWindow, LibraryItemRow, LibrarySectionRow, MatchOptionRow, PosterOptionRow, format,
};

pub struct LibraryController {
    pub runtime: Arc<Runtime>,
    pub hub_config: Arc<RwLock<HubConfig>>,
    pub sections: Vec<Section>,
    pub active_section_idx: usize,
    pub active_filter: i32,
    pub items: Vec<MediaItem>,
    pub posters: HashMap<String, Vec<u8>>,
    pub selected_idx: Option<usize>,
    pub selected_detail: Option<MediaItem>,
}

impl LibraryController {
    pub fn new(runtime: Arc<Runtime>, hub_config: Arc<RwLock<HubConfig>>) -> Self {
        Self {
            runtime,
            hub_config,
            sections: Vec::new(),
            active_section_idx: 0,
            active_filter: 0,
            items: Vec::new(),
            posters: HashMap::new(),
            selected_idx: None,
            selected_detail: None,
        }
    }

    fn client(&self) -> Option<PlexClient> {
        let cfg = self.hub_config.read().ok()?;
        let (url, token) = cfg.resolve_plex_credentials();
        PlexClient::new(&url?, &token?, &cfg.plex.client_id).ok()
    }

    pub fn load_sections_and_activities(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(client) = self.client() else {
            return;
        };
        app.set_lib_loading(true);
        self.runtime.spawn(async move {
            let admin = client.admin();
            let sections = admin.sections().await.unwrap_or_default();
            let activities = admin.activities().await.unwrap_or_default();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    let weak2 = app.as_weak();
                    crate::with_library(|c| {
                        c.sections = sections;
                        c.sync_sections_and_activities(&app, &activities);
                        c.load_items(&app, weak2);
                    });
                }
            });
        });
    }

    fn sync_sections_and_activities(&self, app: &AppWindow, activities: &[plex::Activity]) {
        let sec_rows: Vec<LibrarySectionRow> = self
            .sections
            .iter()
            .enumerate()
            .map(|(i, s)| LibrarySectionRow {
                key: s.key.clone().into(),
                title: s.title.clone().into(),
                count_text: format!("{} items", s.item_count).into(),
                refreshing: s.refreshing,
                active: i == self.active_section_idx,
            })
            .collect();
        app.set_lib_sections(ModelRc::new(VecModel::from(sec_rows)));

        if let Some(sec) = self.sections.get(self.active_section_idx) {
            app.set_lib_active_section_title(sec.title.clone().into());
        }

        let act_rows: Vec<ActivityRow> = activities
            .iter()
            .map(|a| ActivityRow {
                title: a.title.clone().into(),
                subtitle: a.subtitle.clone().into(),
                progress: a.progress.unwrap_or(0.0) / 100.0,
                has_progress: a.progress.is_some(),
            })
            .collect();
        app.set_lib_activities(ModelRc::new(VecModel::from(act_rows)));
    }

    pub fn load_items(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(client) = self.client() else {
            app.set_lib_loading(false);
            return;
        };
        let Some(sec) = self.sections.get(self.active_section_idx).cloned() else {
            app.set_lib_loading(false);
            return;
        };

        let filter = self.active_filter;
        app.set_lib_loading(true);
        app.set_lib_action_status("".into());

        self.runtime.spawn(async move {
            let query: &[(&str, &str)] = match filter {
                0 => &[("sort", "addedAt:desc")],
                1 => &[("unwatched", "1")],
                4 => &[("duplicate", "1")],
                _ => &[],
            };
            let limit = if filter == 2 || filter == 3 { 200 } else { 30 };
            let mut items = client
                .section_items(&sec.key, 0, limit, query)
                .await
                .map(|(list, _)| list)
                .unwrap_or_default();

            match filter {
                2 => items.retain(|i| i.poster.is_none()),
                3 => items.retain(|i| {
                    i.extra
                        .guid
                        .as_deref()
                        .is_none_or(|g| g.starts_with("local://"))
                }),
                _ => {}
            }
            items.truncate(30);

            let mut posters = HashMap::new();
            for item in &items {
                if let Some(path) = &item.poster
                    && let Ok(bytes) = client.poster(path, 240).await
                {
                    posters.insert(item.id.clone(), bytes);
                }
            }

            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    crate::with_library(|c| {
                        app.set_lib_loading(false);
                        c.items = items;
                        c.posters = posters;
                        c.selected_idx = if c.items.is_empty() { None } else { Some(0) };
                        c.sync_items_ui(&app);
                    });
                    let weak2 = app.as_weak();
                    crate::with_library(|c| c.load_selected_detail(&app, weak2));
                }
            });
        });
    }

    pub fn sync_items_ui(&self, app: &AppWindow) {
        let rows: Vec<LibraryItemRow> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let badge = if item.poster.is_none() {
                    "No poster"
                } else if item
                    .extra
                    .guid
                    .as_deref()
                    .is_some_and(|g| g.starts_with("local://"))
                {
                    "Unmatched"
                } else {
                    ""
                };
                let decoded = self
                    .posters
                    .get(&item.id)
                    .and_then(|b| format::decode_slint_image(b));
                LibraryItemRow {
                    id: item.id.clone().into(),
                    title: item.title.clone().into(),
                    subtitle: item.subtitle.clone().unwrap_or_default().into(),
                    badge: badge.into(),
                    has_poster: decoded.is_some(),
                    poster: decoded.unwrap_or_default(),
                    tint: format::poster_tint(i),
                    selected: self.selected_idx == Some(i),
                }
            })
            .collect();
        app.set_lib_items(ModelRc::new(VecModel::from(rows)));
    }

    pub fn load_selected_detail(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(idx) = self.selected_idx else {
            app.set_lib_has_selected(false);
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            app.set_lib_has_selected(false);
            return;
        };
        self.apply_detail_ui(app, &item);

        let Some(client) = self.client() else {
            return;
        };
        let rating_key = item.id.clone();
        self.runtime.spawn(async move {
            if let Ok(Some(full)) = client.item(&rating_key).await {
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = ui_weak.upgrade() {
                        crate::with_library(|c| {
                            c.selected_detail = Some(full.clone());
                            c.apply_detail_ui(&app, &full);
                        });
                    }
                });
            }
        });
    }

    fn apply_detail_ui(&self, app: &AppWindow, item: &MediaItem) {
        app.set_lib_has_selected(true);
        app.set_lib_detail_title(item.title.clone().into());

        let mut meta_parts = Vec::new();
        if let Some(y) = item.extra.year {
            meta_parts.push(y.to_string());
        }
        if let Some(dur) = item.duration_ms {
            let mins = dur / 60_000;
            meta_parts.push(format!("{}h {}m", mins / 60, mins % 60));
        }
        if let Some(cr) = &item.extra.content_rating {
            meta_parts.push(cr.clone());
        }
        app.set_lib_detail_meta(meta_parts.join(" · ").into());

        let watched = item.extra.view_count.unwrap_or(0) > 0;
        app.set_lib_detail_is_watched(watched);
        app.set_lib_detail_watched(if watched { "Watched" } else { "Not watched" }.into());

        if let Some(f) = item.extra.files.first() {
            app.set_lib_detail_file(f.file_path.clone().into());
            app.set_lib_detail_size(
                f.size_bytes
                    .map(format::format_bytes)
                    .unwrap_or_else(|| "—".to_owned())
                    .into(),
            );
            let v = [f.video_resolution.as_deref(), f.video_codec.as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            app.set_lib_detail_video(if v.is_empty() { "—" } else { &v }.into());
            let a = [
                f.audio_codec.as_deref(),
                f.audio_channels.map(|c| format!("{c}ch")).as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
            app.set_lib_detail_audio(if a.is_empty() { "—" } else { &a }.into());
        } else {
            app.set_lib_detail_file("—".into());
            app.set_lib_detail_size("—".into());
            app.set_lib_detail_video("—".into());
            app.set_lib_detail_audio("—".into());
        }

        let decoded = self
            .posters
            .get(&item.id)
            .and_then(|b| format::decode_slint_image(b));
        app.set_lib_detail_has_poster(decoded.is_some());
        app.set_lib_detail_poster(decoded.unwrap_or_default());
    }

    pub fn scan_section(&self, idx: usize, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(sec) = self.sections.get(idx).cloned() else {
            return;
        };
        app.set_lib_action_status(format!("Scanning {}…", sec.title).into());
        self.runtime.spawn(async move {
            let _ = client.admin().scan(Some(&sec.key)).await;
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    let weak2 = app.as_weak();
                    crate::with_library(|c| c.load_sections_and_activities(&app, weak2));
                }
            });
        });
    }

    pub fn refresh_selected_metadata(&self, app: &AppWindow) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        app.set_lib_action_status("Refreshing metadata…".into());
        self.runtime.spawn(async move {
            let _ = client.admin().refresh_item(&item.id).await;
        });
    }

    pub fn toggle_selected_watched(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        let currently_watched = self
            .selected_detail
            .as_ref()
            .and_then(|d| d.extra.view_count)
            .unwrap_or(item.extra.view_count.unwrap_or(0))
            > 0;
        let next = !currently_watched;
        app.set_lib_action_status(if next { "Marked watched" } else { "Marked unwatched" }.into());

        self.runtime.spawn(async move {
            if client.scrobble(&item.id, next).await.is_ok() {
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = ui_weak.upgrade() {
                        let weak2 = app.as_weak();
                        crate::with_library(|c| c.load_selected_detail(&app, weak2));
                    }
                });
            }
        });
    }

    pub fn open_poster_picker(&self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        app.set_poster_options(ModelRc::new(VecModel::from(Vec::<PosterOptionRow>::new())));
        app.set_poster_picker_open(true);

        self.runtime.spawn(async move {
            let admin = client.admin();
            let choices = admin.posters(&item.id).await.unwrap_or_default();
            let mut rows = Vec::new();
            for ch in choices.into_iter().take(12) {
                let bytes = admin.artwork_thumbnail(&ch.key, false).await.ok();
                rows.push((ch, bytes));
            }
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    let ui_rows: Vec<PosterOptionRow> = rows
                        .into_iter()
                        .map(|(ch, bytes)| {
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
                    app.set_poster_options(ModelRc::new(VecModel::from(ui_rows)));
                }
            });
        });
    }

    pub fn pick_poster(&self, key: String, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        app.set_lib_action_status("Poster updated".into());
        self.runtime.spawn(async move {
            if client.admin().set_poster(&item.id, &key).await.is_ok() {
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = ui_weak.upgrade() {
                        let weak2 = app.as_weak();
                        crate::with_library(|c| c.load_items(&app, weak2));
                    }
                });
            }
        });
    }

    pub fn open_fix_match(&self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        let title = item.title.clone();
        let year = item.extra.year.map(|y| y.to_string()).unwrap_or_default();
        app.set_fix_match_title(title.clone().into());
        app.set_fix_match_year(year.clone().into());
        app.set_fix_match_candidates(ModelRc::new(VecModel::from(Vec::<MatchOptionRow>::new())));
        app.set_fix_match_open(true);
        self.search_match(title, year, ui_weak);
    }

    pub fn search_match(&self, title: String, year: String, ui_weak: Weak<AppWindow>) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        let year_num = year.trim().parse::<u32>().ok();
        self.runtime.spawn(async move {
            let candidates = client
                .admin()
                .matches(&item.id, Some(&title), year_num)
                .await
                .unwrap_or_default();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    let rows: Vec<MatchOptionRow> = candidates
                        .into_iter()
                        .map(|c| MatchOptionRow {
                            guid: c.guid.into(),
                            name: c.name.into(),
                            year: c.year.map(|y| y.to_string()).unwrap_or_default().into(),
                            score: c.score.map(|s| format!("{s}%")).unwrap_or_default().into(),
                            summary: c.summary.unwrap_or_default().into(),
                        })
                        .collect();
                    app.set_fix_match_candidates(ModelRc::new(VecModel::from(rows)));
                }
            });
        });
    }

    pub fn apply_match(&self, guid: String, name: String, year: String, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        let year_num = year.trim().parse::<u32>().ok();
        app.set_lib_action_status(format!("Matched to {name}").into());
        self.runtime.spawn(async move {
            if client.admin().fix_match(&item.id, &guid, &name, year_num).await.is_ok() {
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = ui_weak.upgrade() {
                        let weak2 = app.as_weak();
                        crate::with_library(|c| c.load_items(&app, weak2));
                    }
                });
            }
        });
    }
}
