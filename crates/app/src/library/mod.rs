pub mod browse;
pub mod collections;
pub mod detail;
pub mod edit;
pub mod overview;
pub mod smart;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use browse::BrowseState;
use collections::CollectionsState;
use detail::{DetailState, open_item_detail, show_toast};
use edit::EditState;
use hub_core::HubConfig;
use plex::{FilterField, FilterGroup, FilterOp, FilterRule, LibrarySort, MatchMode, MediaItem, PlexClient, Section};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use smart::SmartBuilderState;
use tokio::runtime::Runtime;
use tracing::info;

use crate::{
    ActivityRow, AppWindow, LibraryItemRow, LibrarySectionRow, MatchOptionRow, PosterOptionRow, SectionChoice, format,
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

    // PR 1: SubBar, Overview, Browse state
    pub subtab: i32,  // 0: Movies, 1: TV Shows, 2: Collections
    pub segment: i32, // 0: Overview, 1: Browse, 2: Manage
    pub filtered_section_indices: Vec<usize>,
    pub selected_filtered_idx: usize,
    pub browse: BrowseState,
    pub overview_seq: u64,

    // PR 2-4: Collections, Detail, Edit, Smart Builder
    pub collections: CollectionsState,
    pub detail: DetailState,
    pub edit: EditState,
    pub smart: SmartBuilderState,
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
            subtab: 0,
            segment: 0,
            filtered_section_indices: Vec::new(),
            selected_filtered_idx: 0,
            browse: BrowseState::default(),
            overview_seq: 0,
            collections: CollectionsState::default(),
            detail: DetailState::default(),
            edit: EditState::default(),
            smart: SmartBuilderState::default(),
        }
    }

    pub fn client(&self) -> Option<PlexClient> {
        let cfg = self.hub_config.read().ok()?;
        let (url, token) = cfg.resolve_plex_credentials();
        PlexClient::new(&url?, &token?, &cfg.plex.client_id).ok()
    }

    pub fn active_section(&self) -> Option<&Section> {
        self.filtered_section_indices
            .get(self.selected_filtered_idx)
            .and_then(|&idx| self.sections.get(idx))
            .or_else(|| self.sections.get(self.active_section_idx))
    }

    pub fn load_sections_and_activities(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(client) = self.client() else {
            return;
        };
        app.set_lib_subtab(self.subtab);
        app.set_lib_segment(self.segment);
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
                        c.rebuild_filtered_sections(&app);
                        c.sync_sections_and_activities(&app, &activities);
                        c.load_active_view(&app, weak2);
                    });
                }
            });
        });
    }

    pub fn rebuild_filtered_sections(&mut self, app: &AppWindow) {
        let target_kind = if self.subtab == 1 { "show" } else { "movie" };
        self.filtered_section_indices = self
            .sections
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind == target_kind)
            .map(|(i, _)| i)
            .collect();

        let last_key = self
            .hub_config
            .read()
            .ok()
            .and_then(|c| c.last_library_section_key.clone());

        self.selected_filtered_idx = last_key
            .and_then(|key| {
                self.filtered_section_indices
                    .iter()
                    .position(|&i| self.sections[i].key == key)
            })
            .unwrap_or(0);

        if let Some(&sec_idx) = self.filtered_section_indices.get(self.selected_filtered_idx) {
            self.active_section_idx = sec_idx;
        }

        let choices: Vec<SectionChoice> = self
            .filtered_section_indices
            .iter()
            .map(|&i| SectionChoice {
                key: self.sections[i].key.clone().into(),
                title: self.sections[i].title.clone().into(),
            })
            .collect();
        app.set_lib_section_choices(ModelRc::new(VecModel::from(choices)));
        app.set_lib_selected_section_idx(self.selected_filtered_idx as i32);
    }

    pub fn load_active_view(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        if self.subtab == 2 {
            if let (Some(client), Some(sec)) = (self.client(), self.active_section().cloned()) {
                collections::load_collections(&self.runtime, client, sec.key, app, ui_weak);
            }
            return;
        }
        match self.segment {
            0 => {
                if let (Some(client), Some(sec)) = (self.client(), self.active_section().cloned()) {
                    self.overview_seq = self.overview_seq.wrapping_add(1);
                    let seq = self.overview_seq;
                    let is_tv = sec.kind == "show";
                    overview::load_overview(&self.runtime, client, sec.key, is_tv, seq, app, ui_weak);
                }
            }
            1 => {
                if let (Some(client), Some(sec)) = (self.client(), self.active_section().cloned()) {
                    self.browse.load_seq = self.browse.load_seq.wrapping_add(1);
                    let seq = self.browse.load_seq;
                    browse::load_browse(
                        &self.runtime,
                        client,
                        sec.key,
                        self.browse.letter.clone(),
                        self.browse.unwatched_only,
                        self.browse.sort,
                        self.browse.shuffle_seed,
                        0,
                        false,
                        seq,
                        app,
                        ui_weak,
                    );
                }
            }
            _ => self.load_items(app, ui_weak),
        }
    }

    pub fn set_subtab(&mut self, tab: i32, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        self.subtab = tab;
        self.overview_seq = self.overview_seq.wrapping_add(1);
        self.browse.load_seq = self.browse.load_seq.wrapping_add(1);
        self.collections.load_seq = self.collections.load_seq.wrapping_add(1);
        app.set_lib_detail_mode(0);
        if let Ok(mut cfg) = self.hub_config.write() {
            cfg.last_library_tab = Some(tab.clamp(0, 2) as u8);
            let _ = cfg.save();
        }
        self.rebuild_filtered_sections(app);
        self.browse.letter = None;
        self.load_active_view(app, ui_weak);
    }

    pub fn set_segment(&mut self, seg: i32, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        self.segment = seg;
        self.overview_seq = self.overview_seq.wrapping_add(1);
        self.browse.load_seq = self.browse.load_seq.wrapping_add(1);
        self.collections.load_seq = self.collections.load_seq.wrapping_add(1);
        app.set_lib_detail_mode(0);
        self.load_active_view(app, ui_weak);
    }

    pub fn cycle_section(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        if self.filtered_section_indices.len() <= 1 {
            return;
        }
        self.selected_filtered_idx = (self.selected_filtered_idx + 1) % self.filtered_section_indices.len();
        self.active_section_idx = self.filtered_section_indices[self.selected_filtered_idx];
        app.set_lib_selected_section_idx(self.selected_filtered_idx as i32);

        if let Some(sec) = self.active_section().cloned()
            && let Ok(mut cfg) = self.hub_config.write()
        {
            cfg.last_library_section_key = Some(sec.key);
            let _ = cfg.save();
        }
        self.load_active_view(app, ui_weak);
    }

    pub fn open_collection_by_id(&mut self, id: &str, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        if let (Some(client), Some(col)) = (
            self.client(),
            self.collections.collections.iter().find(|c| c.rating_key == id).cloned(),
        ) {
            self.collections.load_seq = self.collections.load_seq.wrapping_add(1);
            let seq = self.collections.load_seq;
            collections::open_collection(&self.runtime, client, col, seq, app, ui_weak);
        }
    }

    pub fn refresh_active_collection(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        if let (Some(client), Some(col)) = (self.client(), self.collections.active_collection.clone()) {
            self.collections.load_seq = self.collections.load_seq.wrapping_add(1);
            let seq = self.collections.load_seq;
            collections::open_collection(&self.runtime, client, col, seq, app, ui_weak);
        }
    }

    pub fn schedule_smart_preview(&mut self, ui_weak: Weak<AppWindow>) {
        self.smart.preview_seq = self.smart.preview_seq.wrapping_add(1);
        if let Some(client) = self.client() {
            smart::run_debounced_preview(
                &self.runtime,
                client,
                self.smart.section_key.clone(),
                self.smart.filter.clone(),
                self.smart.preview_seq,
                ui_weak,
            );
        }
    }

    pub fn det_toggle_watched(&self, _app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let (Some(client), Some(item)) = (self.client(), self.detail.active_item.clone()) else {
            return;
        };
        let next = item.extra.view_count.unwrap_or(0) == 0;
        let rt = self.runtime.clone();
        let id = item.id.clone();
        self.runtime.spawn(async move {
            info!(%id, next, "toggling watched state");
            let res = client.scrobble(&id, next).await;
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    match res {
                        Ok(()) => {
                            show_toast(
                                &rt,
                                &app,
                                app.as_weak(),
                                if next { "Marked watched" } else { "Marked unwatched" },
                                false,
                            );
                            open_item_detail(&rt, client, id, app.as_weak());
                        }
                        Err(e) => show_toast(&rt, &app, app.as_weak(), &e.to_string(), true),
                    }
                }
            });
        });
    }

    pub fn det_refresh_metadata(&self, _app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let (Some(client), Some(item)) = (self.client(), self.detail.active_item.clone()) else {
            return;
        };
        let rt = self.runtime.clone();
        let id = item.id.clone();
        self.runtime.spawn(async move {
            info!(%id, "refreshing metadata");
            let res = client.admin().refresh_item(&id).await;
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    match res {
                        Ok(()) => {
                            show_toast(&rt, &app, app.as_weak(), "Metadata refresh started", false);
                            open_item_detail(&rt, client, id, app.as_weak());
                        }
                        Err(e) => show_toast(&rt, &app, app.as_weak(), &e.to_string(), true),
                    }
                }
            });
        });
    }

    pub fn det_scan_show(&self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let (Some(client), Some(item), Some(sec)) = (
            self.client(),
            self.detail.active_item.clone(),
            self.active_section().cloned(),
        ) else {
            return;
        };
        let Some(path) = item.extra.locations.first().cloned() else {
            show_toast(&self.runtime, app, ui_weak, "Show folder path not available from Plex", true);
            return;
        };
        let rt = self.runtime.clone();
        self.runtime.spawn(async move {
            info!(section = %sec.key, %path, "scanning show folder");
            let res = client.admin().scan_path(&sec.key, &path).await;
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    match res {
                        Ok(()) => show_toast(&rt, &app, app.as_weak(), "Show folder scan started", false),
                        Err(e) => show_toast(&rt, &app, app.as_weak(), &e.to_string(), true),
                    }
                }
            });
        });
    }

    pub fn det_fix_match(&self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let Some(item) = self.detail.active_item.clone() else {
            return;
        };
        let title = item.title.clone();
        let year = item.extra.year.map(|y| y.to_string()).unwrap_or_default();
        app.set_fix_match_title(title.clone().into());
        app.set_fix_match_year(year.clone().into());
        app.set_fix_match_candidates(ModelRc::new(VecModel::from(Vec::<MatchOptionRow>::new())));
        app.set_fix_match_open(true);

        if let Some(client) = self.client() {
            let year_num = year.trim().parse::<u32>().ok();
            let id = item.id.clone();
            self.runtime.spawn(async move {
                let candidates = client.admin().matches(&id, Some(&title), year_num).await.unwrap_or_default();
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
    }

    pub fn set_smart_rule_field(&mut self, is_group: bool, idx: usize, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let rules = if is_group {
            self.smart.filter.nested.as_mut().map(|g| &mut g.rules)
        } else {
            Some(&mut self.smart.filter.rules)
        };
        if let Some(list) = rules
            && let Some(r) = list.get_mut(idx)
        {
            r.field = smart::cycle_field(r.field);
        }
        smart::sync_builder_ui(&self.smart, app);
        self.schedule_smart_preview(ui_weak);
    }

    pub fn set_smart_rule_op(&mut self, is_group: bool, idx: usize, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let rules = if is_group {
            self.smart.filter.nested.as_mut().map(|g| &mut g.rules)
        } else {
            Some(&mut self.smart.filter.rules)
        };
        if let Some(list) = rules
            && let Some(r) = list.get_mut(idx)
        {
            r.op = smart::cycle_op(r.op);
        }
        smart::sync_builder_ui(&self.smart, app);
        self.schedule_smart_preview(ui_weak);
    }

    pub fn update_smart_rule_value(&mut self, is_group: bool, idx: usize, val: String, ui_weak: Weak<AppWindow>) {
        let rules = if is_group {
            self.smart.filter.nested.as_mut().map(|g| &mut g.rules)
        } else {
            Some(&mut self.smart.filter.rules)
        };
        if let Some(list) = rules
            && let Some(r) = list.get_mut(idx)
        {
            r.value = val;
        }
        self.schedule_smart_preview(ui_weak);
    }

    pub fn add_smart_rule(&mut self, is_group: bool, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let rule = FilterRule {
            field: FilterField::Title,
            op: FilterOp::Contains,
            value: String::new(),
        };
        if is_group {
            let grp = self.smart.filter.nested.get_or_insert_with(|| FilterGroup {
                mode: MatchMode::Any,
                rules: Vec::new(),
            });
            grp.rules.push(rule);
        } else {
            self.smart.filter.rules.push(rule);
        }
        smart::sync_builder_ui(&self.smart, app);
        self.schedule_smart_preview(ui_weak);
    }

    pub fn remove_smart_rule(&mut self, is_group: bool, idx: usize, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        if is_group {
            if let Some(grp) = &mut self.smart.filter.nested
                && idx < grp.rules.len()
            {
                grp.rules.remove(idx);
            }
        } else if idx < self.smart.filter.rules.len() {
            self.smart.filter.rules.remove(idx);
        }
        smart::sync_builder_ui(&self.smart, app);
        self.schedule_smart_preview(ui_weak);
    }

    pub fn browse_shuffle(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        self.browse.shuffle_seed = self.browse.shuffle_seed.wrapping_add(1);
        self.load_active_view(app, ui_weak);
    }

    pub fn browse_toggle_unwatched(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        self.browse.unwatched_only = !self.browse.unwatched_only;
        app.set_br_unwatched(self.browse.unwatched_only);
        self.load_active_view(app, ui_weak);
    }

    pub fn browse_cycle_sort(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        self.browse.sort = match self.browse.sort {
            LibrarySort::Title => LibrarySort::Year,
            LibrarySort::Year => LibrarySort::DateAdded,
            LibrarySort::DateAdded => LibrarySort::Rating,
            LibrarySort::Rating => LibrarySort::Title,
        };
        app.set_br_sort_label(self.browse.sort.label().into());
        if self.browse.letter.is_some() {
            self.load_active_view(app, ui_weak);
        }
    }

    pub fn browse_select_letter(&mut self, ch: String, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        self.browse.letter = if ch.is_empty() { None } else { Some(ch) };
        self.load_active_view(app, ui_weak);
    }

    pub fn browse_load_more(&mut self, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        if let (Some(client), Some(sec)) = (self.client(), self.active_section().cloned()) {
            self.browse.load_seq = self.browse.load_seq.wrapping_add(1);
            let seq = self.browse.load_seq;
            let start = self.browse.items.len() as u32;
            browse::load_browse(
                &self.runtime,
                client,
                sec.key,
                self.browse.letter.clone(),
                self.browse.unwatched_only,
                self.browse.sort,
                self.browse.shuffle_seed,
                start,
                true,
                seq,
                app,
                ui_weak,
            );
        }
    }

    pub fn search_library(&self, query: String, app: &AppWindow, ui_weak: Weak<AppWindow>) {
        let q = query.trim().to_owned();
        if q.is_empty() {
            return;
        }
        let Some(client) = self.client() else {
            return;
        };
        app.set_br_loading(true);
        self.runtime.spawn(async move {
            let items = client.search(&q).await.unwrap_or_default();
            let mut posters = HashMap::new();
            for item in &items {
                if let Some(path) = &item.poster
                    && let Ok(bytes) = client.poster(path, 260).await
                {
                    posters.insert(item.id.clone(), bytes);
                }
            }
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = ui_weak.upgrade() {
                    crate::with_library(|c| {
                        app.set_br_loading(false);
                        app.set_lib_detail_mode(0);
                        c.segment = 1;
                        app.set_lib_segment(1);
                        c.browse.items = items;
                        c.browse.posters = posters;
                        c.browse.can_load_more = false;
                        browse::sync_browse_ui(&c.browse, &app);
                        app.set_br_headline(format!("Search: “{q}”").into());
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
            let capped: Vec<_> = choices.into_iter().take(24).collect();
            let sem = Arc::new(tokio::sync::Semaphore::new(8));
            let mut set = tokio::task::JoinSet::new();
            for (idx, ch) in capped.into_iter().enumerate() {
                let client = client.clone();
                let sem = sem.clone();
                set.spawn(async move {
                    let _permit = sem.acquire_owned().await.ok();
                    let thumb_url = ch.thumb.as_deref().unwrap_or(&ch.key);
                    let bytes = client.admin().artwork_thumbnail(thumb_url, false).await.ok();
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
