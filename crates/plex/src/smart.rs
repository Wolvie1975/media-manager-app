use std::fmt::Write as _;

/// Top-level or nested group combinator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchMode {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterField {
    Title,
    Year,
    Decade,
    Director,
    Actor,
    Studio,
    ContentRating,
    Label,
    Genre,
    Resolution,
    AddedAt,
    Unwatched,
    Collection,
    Network,
    ShowUnwatched,
}

impl FilterField {
    pub fn plex_key(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Year => "year",
            Self::Decade => "decade",
            Self::Director => "director",
            Self::Actor => "actor",
            Self::Studio => "studio",
            Self::ContentRating => "contentRating",
            Self::Label => "label",
            Self::Genre => "genre",
            Self::Resolution => "resolution",
            Self::AddedAt => "addedAt",
            Self::Unwatched => "unwatched",
            Self::Collection => "collection",
            Self::Network => "network",
            Self::ShowUnwatched => "show.unwatchedLeaves",
        }
    }

    pub fn from_plex_key(key: &str) -> Option<Self> {
        match key {
            "title" => Some(Self::Title),
            "year" => Some(Self::Year),
            "decade" => Some(Self::Decade),
            "director" => Some(Self::Director),
            "actor" => Some(Self::Actor),
            "studio" => Some(Self::Studio),
            "contentRating" => Some(Self::ContentRating),
            "label" => Some(Self::Label),
            "genre" => Some(Self::Genre),
            "resolution" => Some(Self::Resolution),
            "addedAt" => Some(Self::AddedAt),
            "unwatched" => Some(Self::Unwatched),
            "collection" => Some(Self::Collection),
            "network" => Some(Self::Network),
            "show.unwatchedLeaves" => Some(Self::ShowUnwatched),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Year => "Year",
            Self::Decade => "Decade",
            Self::Director => "Director",
            Self::Actor => "Actor",
            Self::Studio => "Studio",
            Self::ContentRating => "Content rating",
            Self::Label => "Label",
            Self::Genre => "Genre",
            Self::Resolution => "Resolution",
            Self::AddedAt => "Added at",
            Self::Unwatched => "Unwatched",
            Self::Collection => "Collection",
            Self::Network => "Network",
            Self::ShowUnwatched => "Show unwatched",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterOp {
    Is,
    IsNot,
    Contains,
    NotContains,
    Before,
    After,
    InLastDays,
    IsTrue,
    IsFalse,
}

impl FilterOp {
    pub fn label(self) -> &'static str {
        match self {
            Self::Is => "is",
            Self::IsNot => "is not",
            Self::Contains => "contains",
            Self::NotContains => "does not contain",
            Self::Before => "is before",
            Self::After => "is after",
            Self::InLastDays => "in the last (days)",
            Self::IsTrue => "is true",
            Self::IsFalse => "is false",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterRule {
    pub field: FilterField,
    pub op: FilterOp,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FilterGroup {
    pub mode: MatchMode,
    pub rules: Vec<FilterRule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SmartSort {
    #[default]
    Title,
    Year,
    DateAdded,
    Rating,
    Random,
}

impl SmartSort {
    pub fn plex_key(self) -> &'static str {
        match self {
            Self::Title => "titleSort",
            Self::Year => "year",
            Self::DateAdded => "addedAt",
            Self::Rating => "rating",
            Self::Random => "random",
        }
    }

    pub fn from_plex_key(k: &str) -> Self {
        match k {
            "year" => Self::Year,
            "addedAt" => Self::DateAdded,
            "rating" => Self::Rating,
            "random" => Self::Random,
            _ => Self::Title,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Year => "Year",
            Self::DateAdded => "Date added",
            Self::Rating => "Rating",
            Self::Random => "Random",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SmartFilter {
    pub lib_type: u32, // 1 = movie, 2 = show
    pub mode: MatchMode,
    pub rules: Vec<FilterRule>,
    pub nested: Option<FilterGroup>,
    pub sort: SmartSort,
    pub descending: bool,
    pub limit: Option<u32>,
}

impl SmartFilter {
    /// Encode filter rules + sort + limit as query pairs for `/library/sections/{id}/all`.
    pub fn to_query_string(&self) -> String {
        let mut parts = Vec::new();
        parts.push(format!("type={}", self.lib_type.max(1)));

        let has_group = self.nested.as_ref().is_some_and(|g| !g.rules.is_empty());
        let need_push = !self.rules.is_empty() || has_group;

        if need_push {
            parts.push("push=1".to_owned());
            for (idx, r) in self.rules.iter().enumerate() {
                if idx > 0 && self.mode == MatchMode::Any {
                    parts.push("or=1".to_owned());
                }
                parts.push(encode_rule(r));
            }
            if let Some(group) = &self.nested
                && !group.rules.is_empty()
            {
                if !self.rules.is_empty() && self.mode == MatchMode::Any {
                    parts.push("or=1".to_owned());
                }
                parts.push("push=1".to_owned());
                for (idx, r) in group.rules.iter().enumerate() {
                    if idx > 0 && group.mode == MatchMode::Any {
                        parts.push("or=1".to_owned());
                    }
                    parts.push(encode_rule(r));
                }
                parts.push("pop=1".to_owned());
            }
            parts.push("pop=1".to_owned());
        }

        let sort_dir = if self.descending { ":desc" } else { "" };
        if self.sort == SmartSort::Random {
            parts.push("sort=random".to_owned());
        } else {
            parts.push(format!("sort={}{sort_dir}", self.sort.plex_key()));
        }
        if let Some(lim) = self.limit
            && lim > 0
        {
            parts.push(format!("limit={lim}"));
        }

        parts.join("&")
    }

    /// Encode as a full `server://{machineId}/com.plexapp.plugins.library/library/sections/{sid}/all?...` URI.
    pub fn to_plex_uri(&self, machine_id: &str, section_key: &str) -> String {
        format!(
            "server://{machine_id}/com.plexapp.plugins.library/library/sections/{section_key}/all?{}",
            self.to_query_string()
        )
    }

    /// Parse a Plex `content` URI back into a [`SmartFilter`]. Returns `None` if it cannot be represented.
    pub fn from_plex_uri(uri: &str) -> Option<Self> {
        let (_, query) = uri.split_once('?')?;
        let mut out = SmartFilter { lib_type: 1, ..Default::default() };

        let mut depth = 0i32;
        let mut pending_or_top = false;
        let mut pending_or_nested = false;
        let mut nested = FilterGroup::default();
        let mut has_nested = false;

        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
            let k = url_decode(raw_k);
            let v = url_decode(raw_v);

            match k.as_str() {
                "type" => {
                    if let Ok(t) = v.parse::<u32>() {
                        out.lib_type = t;
                    }
                }
                "push" => depth += 1,
                "pop" => depth = (depth - 1).max(0),
                "or" => {
                    if depth <= 1 {
                        pending_or_top = true;
                        out.mode = MatchMode::Any;
                    } else {
                        pending_or_nested = true;
                        nested.mode = MatchMode::Any;
                    }
                }
                "sort" => {
                    if let Some((base, dir)) = v.split_once(':') {
                        out.sort = SmartSort::from_plex_key(base);
                        out.descending = dir == "desc";
                    } else {
                        out.sort = SmartSort::from_plex_key(&v);
                        out.descending = false;
                    }
                }
                "limit" => {
                    out.limit = v.parse::<u32>().ok();
                }
                _ => {
                    let rule = decode_rule(&k, &v)?;
                    if depth <= 1 {
                        let _ = pending_or_top;
                        pending_or_top = false;
                        out.rules.push(rule);
                    } else {
                        let _ = pending_or_nested;
                        pending_or_nested = false;
                        has_nested = true;
                        nested.rules.push(rule);
                    }
                }
            }
        }

        if has_nested {
            out.nested = Some(nested);
        }
        Some(out)
    }

    /// Build a human-readable rule summary like `"Director is Ana Marsh · Year after 2015 · Unwatched"`.
    pub fn to_human_line(&self) -> String {
        let mut parts: Vec<String> = self.rules.iter().map(rule_to_human).collect();
        if let Some(group) = &self.nested
            && !group.rules.is_empty()
        {
            let joiner = if group.mode == MatchMode::Any { " or " } else { " and " };
            let inner: Vec<String> = group.rules.iter().map(rule_to_human).collect();
            parts.push(format!("({})", inner.join(joiner)));
        }
        let joiner = if self.mode == MatchMode::Any { " or " } else { " · " };
        parts.join(joiner)
    }
}

fn rule_to_human(r: &FilterRule) -> String {
    match r.op {
        FilterOp::IsTrue => r.field.label().to_owned(),
        FilterOp::IsFalse => format!("Not {}", r.field.label().to_lowercase()),
        FilterOp::InLastDays => format!("{} in last {} days", r.field.label(), r.value),
        _ => format!("{} {} {}", r.field.label(), r.op.label(), r.value),
    }
}

fn encode_rule(r: &FilterRule) -> String {
    let key = r.field.plex_key();
    let val = url_encode(&r.value);
    match r.op {
        FilterOp::Is => format!("{key}={val}"),
        FilterOp::IsNot => format!("{key}!={val}"),
        FilterOp::Contains => format!("{key}%3D={val}"),
        FilterOp::NotContains => format!("{key}!%3D={val}"),
        FilterOp::Before => format!("{key}<={val}"),
        FilterOp::After => format!("{key}>={val}"),
        FilterOp::InLastDays => format!("{key}>>=-{}d", r.value.trim()),
        FilterOp::IsTrue => format!("{key}=1"),
        FilterOp::IsFalse => format!("{key}=0"),
    }
}

fn decode_rule(key_with_op: &str, val: &str) -> Option<FilterRule> {
    let (field_str, op, clean_val) = if let Some(f) = key_with_op.strip_suffix("!=") {
        (f, FilterOp::IsNot, val.to_owned())
    } else if let Some(f) = key_with_op.strip_suffix("==") {
        (f, FilterOp::Contains, val.to_owned())
    } else if let Some(f) = key_with_op.strip_suffix('!') {
        (f, FilterOp::IsNot, val.to_owned())
    } else if let Some(f) = key_with_op.strip_suffix('<') {
        (f, FilterOp::Before, val.to_owned())
    } else if let Some(f) = key_with_op.strip_suffix('>') {
        if let Some(days) = val.strip_prefix('-').and_then(|s| s.strip_suffix('d')) {
            (f, FilterOp::InLastDays, days.to_owned())
        } else {
            (f, FilterOp::After, val.to_owned())
        }
    } else if let Some(days) = val.strip_prefix('-').and_then(|s| s.strip_suffix('d')) {
        (key_with_op, FilterOp::InLastDays, days.to_owned())
    } else {
        let field = FilterField::from_plex_key(key_with_op)?;
        let op = match field {
            FilterField::Unwatched | FilterField::ShowUnwatched => {
                if val == "0" {
                    FilterOp::IsFalse
                } else {
                    FilterOp::IsTrue
                }
            }
            _ => FilterOp::Is,
        };
        return Some(FilterRule {
            field,
            op,
            value: val.to_owned(),
        });
    };

    let field = FilterField::from_plex_key(field_str)?;
    Some(FilterRule {
        field,
        op,
        value: clean_val,
    })
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

pub fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
