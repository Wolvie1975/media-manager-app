use std::sync::Arc;
use std::time::Duration;

use plex::{FilterField, FilterOp, FilterRule, MatchMode, PlexClient, SmartFilter, SmartSort};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use tokio::runtime::Runtime;
use tracing::info;

use crate::library::detail::show_toast;
use crate::library::overview::to_poster_card;
use crate::{AppWindow, PosterCardData, SmartRuleRow};

const FIELDS: [FilterField; 15] = [
    FilterField::Title,
    FilterField::Year,
    FilterField::Decade,
    FilterField::Director,
    FilterField::Actor,
    FilterField::Studio,
    FilterField::ContentRating,
    FilterField::Label,
    FilterField::Genre,
    FilterField::Resolution,
    FilterField::AddedAt,
    FilterField::Unwatched,
    FilterField::Collection,
    FilterField::Network,
    FilterField::ShowUnwatched,
];

const OPS: [FilterOp; 9] = [
    FilterOp::Is,
    FilterOp::IsNot,
    FilterOp::Contains,
    FilterOp::NotContains,
    FilterOp::Before,
    FilterOp::After,
    FilterOp::InLastDays,
    FilterOp::IsTrue,
    FilterOp::IsFalse,
];

#[derive(Default)]
pub struct SmartBuilderState {
    pub edit_collection_key: Option<String>,
    pub section_key: String,
    pub filter: SmartFilter,
    pub preview_seq: u64,
}

pub fn open_new(section_key: String, is_tv: bool, app: &AppWindow, ui_weak: Weak<AppWindow>) {
    let filter = SmartFilter {
        lib_type: if is_tv { 2 } else { 1 },
        rules: vec![FilterRule {
            field: FilterField::Unwatched,
            op: FilterOp::IsTrue,
            value: String::new(),
        }],
        ..Default::default()
    };
    let state = SmartBuilderState {
        edit_collection_key: None,
        section_key,
        filter,
        preview_seq: 0,
    };
    app.set_sb_is_edit(false);
    app.set_sb_name("".into());
    app.set_sb_limit_text("".into());
    app.set_sb_show_on_home(false);
    app.set_sb_unparseable_note("".into());
    sync_builder_ui(&state, app);
    app.set_sb_open(true);
    crate::with_library(|c| {
        c.smart = state;
        c.schedule_smart_preview(ui_weak);
    });
}

pub fn open_edit(
    col_key: String,
    title: String,
    section_key: String,
    is_tv: bool,
    content_uri: Option<&str>,
    app: &AppWindow,
    ui_weak: Weak<AppWindow>,
) {
    let parsed = content_uri.and_then(SmartFilter::from_plex_uri);
    let unparseable = content_uri.is_some() && parsed.is_none();
    let filter = parsed.unwrap_or_else(|| SmartFilter {
        lib_type: if is_tv { 2 } else { 1 },
        ..Default::default()
    });
    let state = SmartBuilderState {
        edit_collection_key: Some(col_key),
        section_key,
        filter,
        preview_seq: 0,
    };
    app.set_sb_is_edit(true);
    app.set_sb_name(title.into());
    app.set_sb_limit_text(
        state
            .filter
            .limit
            .map(|l| l.to_string())
            .unwrap_or_default()
            .into(),
    );
    app.set_sb_unparseable_note(if unparseable {
        "This smart collection's existing filter URI could not be parsed automatically; saving will replace it."
            .into()
    } else {
        "".into()
    });
    sync_builder_ui(&state, app);
    app.set_sb_open(true);
    crate::with_library(|c| {
        c.smart = state;
        c.schedule_smart_preview(ui_weak);
    });
}

pub fn sync_builder_ui(state: &SmartBuilderState, app: &AppWindow) {
    app.set_sb_match_any(state.filter.mode == MatchMode::Any);
    app.set_sb_sort_label(state.filter.sort.label().into());
    app.set_sb_sort_desc(state.filter.descending);

    let rules: Vec<SmartRuleRow> = state
        .filter
        .rules
        .iter()
        .map(|r| SmartRuleRow {
            field_label: r.field.label().into(),
            op_label: r.op.label().into(),
            value: r.value.clone().into(),
            is_group: false,
        })
        .collect();
    app.set_sb_rules(ModelRc::new(VecModel::from(rules)));

    if let Some(grp) = &state.filter.nested {
        app.set_sb_has_group(true);
        app.set_sb_group_any(grp.mode == MatchMode::Any);
        let gr: Vec<SmartRuleRow> = grp
            .rules
            .iter()
            .map(|r| SmartRuleRow {
                field_label: r.field.label().into(),
                op_label: r.op.label().into(),
                value: r.value.clone().into(),
                is_group: true,
            })
            .collect();
        app.set_sb_group_rules(ModelRc::new(VecModel::from(gr)));
    } else {
        app.set_sb_has_group(false);
        app.set_sb_group_rules(ModelRc::new(VecModel::from(Vec::<SmartRuleRow>::new())));
    }
}

pub fn cycle_field(f: FilterField) -> FilterField {
    let pos = FIELDS.iter().position(|&x| x == f).unwrap_or(0);
    FIELDS[(pos + 1) % FIELDS.len()]
}

pub fn cycle_op(op: FilterOp) -> FilterOp {
    let pos = OPS.iter().position(|&x| x == op).unwrap_or(0);
    OPS[(pos + 1) % OPS.len()]
}

pub fn cycle_sort(s: SmartSort) -> SmartSort {
    match s {
        SmartSort::Title => SmartSort::Year,
        SmartSort::Year => SmartSort::DateAdded,
        SmartSort::DateAdded => SmartSort::Rating,
        SmartSort::Rating => SmartSort::Random,
        SmartSort::Random => SmartSort::Title,
    }
}

pub fn run_debounced_preview(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    section_key: String,
    filter: SmartFilter,
    seq: u64,
    ui_weak: Weak<AppWindow>,
) {
    runtime.spawn(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let still_latest = {
            let mut ok = false;
            crate::with_library(|c| ok = c.smart.preview_seq == seq);
            ok
        };
        if !still_latest {
            return;
        }
        let Ok((total, items)) = client.admin().filter_preview(&section_key, &filter, 8).await else {
            return;
        };
        let mut posters = std::collections::HashMap::new();
        for item in &items {
            if let Some(p) = &item.poster
                && let Ok(bytes) = client.poster(p, 160).await
            {
                posters.insert(item.id.clone(), bytes);
            }
        }
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                app.set_sb_preview_count(total as i32);
                let cards: Vec<PosterCardData> = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| to_poster_card(item, &posters, i))
                    .collect();
                app.set_sb_preview_items(ModelRc::new(VecModel::from(cards)));
            }
        });
    });
}

pub fn save_smart_collection(
    runtime: &Arc<Runtime>,
    client: PlexClient,
    app: &AppWindow,
    ui_weak: Weak<AppWindow>,
) {
    let name: String = app.get_sb_name().into();
    let limit_str: String = app.get_sb_limit_text().into();
    let show_home = app.get_sb_show_on_home();

    let mut edit_key = None;
    let mut section_key = String::new();
    let mut filter = SmartFilter::default();

    crate::with_library(|c| {
        c.smart.filter.limit = limit_str.trim().parse::<u32>().ok().filter(|&n| n > 0);
        edit_key = c.smart.edit_collection_key.clone();
        section_key = c.smart.section_key.clone();
        filter = c.smart.filter.clone();
    });

    if name.trim().is_empty() && edit_key.is_none() {
        show_toast(runtime, app, ui_weak, "Collection name is required", true);
        return;
    }

    app.set_sb_open(false);
    let rt = runtime.clone();
    runtime.spawn(async move {
        let res: plex::Result<()> = async {
            let id = client.identity().await?;
            let admin = client.admin();
            if let Some(ckey) = &edit_key {
                info!(%ckey, "updating smart collection filters");
                admin
                    .update_smart_filters(ckey, &section_key, &id.machine_identifier, &filter)
                    .await?;
                if show_home {
                    let _ = admin.promote_to_home(&section_key, ckey, true).await;
                }
            } else {
                info!(title = %name, "creating smart collection");
                admin
                    .create_smart_collection(&section_key, &id.machine_identifier, name.trim(), &filter)
                    .await?;
            }
            Ok(())
        }
        .await;

        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ui_weak.upgrade() {
                match res {
                    Ok(()) => {
                        show_toast(&rt, &app, app.as_weak(), "Smart collection saved in Plex", false);
                        let w2 = app.as_weak();
                        crate::with_library(|c| c.load_active_view(&app, w2));
                    }
                    Err(e) => {
                        show_toast(&rt, &app, app.as_weak(), &e.to_string(), true);
                    }
                }
            }
        });
    });
}
