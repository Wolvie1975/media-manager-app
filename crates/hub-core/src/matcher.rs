use std::collections::{HashMap, HashSet};

use plex::{EpisodeInfo, MediaItem, MediaKind};

/// Result of checking a remote file or folder name against the Plex library index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InPlexStatus {
    InLibrary,
    NotInPlex,
}

/// Parsed representation of a media file or folder name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedName {
    pub title: String,
    pub year: Option<u32>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

/// Fast in-memory index of movies, TV shows, seasons, and episodes in Plex.
#[derive(Debug, Clone, Default)]
pub struct PlexLibraryIndex {
    /// `(normalized_title, year)` for movies. `year = None` also indexed for yearless matches.
    movies: HashSet<(String, Option<u32>)>,
    /// `normalized_show_title` -> show ratingKey.
    shows: HashMap<String, String>,
    /// `(show_rating_key, season_number)` present in Plex.
    seasons: HashSet<(String, u32)>,
    /// `(show_rating_key, season_number, episode_number)` present in Plex.
    episodes: HashSet<(String, u32, u32)>,
}

impl PlexLibraryIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.movies.is_empty() && self.shows.is_empty()
    }

    /// Add a movie or show `MediaItem` to the index.
    pub fn insert_item(&mut self, item: &MediaItem) {
        let norm = normalize_title(&item.title);
        if norm.is_empty() {
            return;
        }
        match item.kind {
            MediaKind::Movie => {
                self.movies.insert((norm.clone(), item.extra.year));
                self.movies.insert((norm, None));
            }
            MediaKind::Series => {
                self.shows.insert(norm, item.id.clone());
            }
            MediaKind::Episode | MediaKind::Other => {}
        }
    }

    /// Register a season for a show `rating_key`.
    pub fn insert_season(&mut self, show_key: &str, season_index: u32) {
        self.seasons.insert((show_key.to_owned(), season_index));
    }

    /// Register episodes for a show `rating_key`.
    pub fn insert_episodes(&mut self, show_key: &str, episodes: &[EpisodeInfo]) {
        for ep in episodes {
            self.seasons.insert((show_key.to_owned(), ep.season_index));
            self.episodes.insert((show_key.to_owned(), ep.season_index, ep.index));
        }
    }

    /// Check whether a remote entry name (and optional parent folder context, e.g. a show folder
    /// when browsing inside `Show (2024)/Season 01/`) is already in Plex.
    pub fn check(&self, remote_name: &str, parent_context: Option<&str>) -> InPlexStatus {
        let parsed = parse_remote_name(remote_name);
        if parsed.title.is_empty() && parent_context.is_none() {
            return InPlexStatus::NotInPlex;
        }

        // 1. Episode-level match (e.g. `Show.S01E05.mkv` or `S01E05.mkv` inside `Show (2024)`).
        if let (Some(season), Some(episode)) = (parsed.season, parsed.episode) {
            if let Some(show_key) = self.find_show_key(&parsed.title, parent_context) {
                return if self.episodes.contains(&(show_key, season, episode)) {
                    InPlexStatus::InLibrary
                } else {
                    InPlexStatus::NotInPlex
                };
            }
            return InPlexStatus::NotInPlex;
        }

        // 2. Season-level match (e.g. `Season 01` inside `Show (2024)`, or `Show.S01`).
        if let Some(season) = parsed.season {
            if let Some(show_key) = self.find_show_key(&parsed.title, parent_context) {
                return if self.seasons.contains(&(show_key, season)) {
                    InPlexStatus::InLibrary
                } else {
                    InPlexStatus::NotInPlex
                };
            }
            return InPlexStatus::NotInPlex;
        }

        // 3. Movie match (prefer exact year if present, otherwise yearless).
        if self.movies.contains(&(parsed.title.clone(), parsed.year))
            || (parsed.year.is_none() && self.movies.contains(&(parsed.title.clone(), None)))
        {
            return InPlexStatus::InLibrary;
        }

        // 4. Show-level match (e.g. `Salt & Signal (2024)`).
        if self.shows.contains_key(&parsed.title) {
            return InPlexStatus::InLibrary;
        }

        InPlexStatus::NotInPlex
    }

    fn find_show_key(&self, parsed_title: &str, parent_context: Option<&str>) -> Option<String> {
        if !parsed_title.is_empty()
            && let Some(key) = self.shows.get(parsed_title)
        {
            return Some(key.clone());
        }
        if let Some(parent) = parent_context {
            let parent_parsed = parse_remote_name(parent);
            if let Some(key) = self.shows.get(&parent_parsed.title) {
                return Some(key.clone());
            }
        }
        None
    }
}

/// Parse a remote file or folder name into a normalized title, optional year, and optional season/episode.
pub fn parse_remote_name(raw: &str) -> ParsedName {
    // Strip file extension if it looks like a media file.
    let stem = strip_media_ext(raw.trim());

    // Replace separators with spaces for tokenization.
    let spaced: String = stem
        .chars()
        .map(|c| match c {
            '.' | '_' | '/' | '\\' => ' ',
            _ => c,
        })
        .collect();

    let mut tokens: Vec<&str> = spaced.split_whitespace().collect();
    let mut season = None;
    let mut episode = None;
    let mut year = None;

    // Scan for SxxExx, Sxx, Season XX, or 1x05, and stop title before release tags / year / Sxx.
    let mut title_end = tokens.len();
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        let lower = tok.to_ascii_lowercase();

        if let Some((s, e)) = parse_sxx_exx(&lower) {
            season = Some(s);
            episode = Some(e);
            title_end = title_end.min(i);
            break;
        }
        if let Some(s) = parse_sxx_only(&lower) {
            season = Some(s);
            title_end = title_end.min(i);
            break;
        }
        if lower == "season"
            && let Some(next) = tokens.get(i + 1)
            && let Ok(s) = next.trim_matches(|c: char| !c.is_ascii_digit()).parse::<u32>()
        {
            season = Some(s);
            title_end = title_end.min(i);
            break;
        }
        if let Some(y) = parse_year(tok)
            && i > 0
        {
            year = Some(y);
            title_end = title_end.min(i);
            // Keep scanning in case SxxExx follows the year (e.g. `Show.2024.S01E02`).
            i += 1;
            continue;
        }
        if is_release_tag(&lower) && i > 0 {
            title_end = title_end.min(i);
            break;
        }
        i += 1;
    }

    tokens.truncate(title_end);
    let title = normalize_title(&tokens.join(" "));

    ParsedName { title, year, season, episode }
}

/// Normalize a media title for comparison (lowercase, `&` -> `and`, alphanumeric + spaces).
pub fn normalize_title(raw: &str) -> String {
    let replaced = raw.replace('&', " and ");
    let mut out = String::with_capacity(replaced.len());
    let mut prev_space = true;
    for ch in replaced.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_space = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == ':' || ch == '.') && !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_owned()
}

fn strip_media_ext(name: &str) -> &str {
    const EXTS: &[&str] = &[".mkv", ".mp4", ".avi", ".mov", ".m4v", ".ts", ".webm", ".srt", ".ass"];
    let lower = name.to_ascii_lowercase();
    for ext in EXTS {
        if lower.ends_with(ext) {
            return &name[..name.len() - ext.len()];
        }
    }
    name
}

fn parse_year(tok: &str) -> Option<u32> {
    let clean = tok.trim_matches(|c| c == '(' || c == ')' || c == '[' || c == ']');
    if clean.len() == 4
        && let Ok(y) = clean.parse::<u32>()
        && (1900..=2099).contains(&y)
    {
        return Some(y);
    }
    None
}

fn parse_sxx_exx(lower: &str) -> Option<(u32, u32)> {
    // s01e05 or s1e5
    if let Some(rest) = lower.strip_prefix('s')
        && let Some((s_str, e_str)) = rest.split_once('e')
        && !s_str.is_empty()
        && !e_str.is_empty()
        && s_str.chars().all(|c| c.is_ascii_digit())
    {
        let e_digits: String = e_str.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let (Ok(s), Ok(e)) = (s_str.parse::<u32>(), e_digits.parse::<u32>()) {
            return Some((s, e));
        }
    }
    // 1x05
    if let Some((s_str, e_str)) = lower.split_once('x')
        && !s_str.is_empty()
        && !e_str.is_empty()
        && s_str.chars().all(|c| c.is_ascii_digit())
        && e_str.chars().all(|c| c.is_ascii_digit())
        && let (Ok(s), Ok(e)) = (s_str.parse::<u32>(), e_str.parse::<u32>())
    {
        return Some((s, e));
    }
    None
}

fn parse_sxx_only(lower: &str) -> Option<u32> {
    if let Some(rest) = lower.strip_prefix('s')
        && (1..=2).contains(&rest.len())
        && rest.chars().all(|c| c.is_ascii_digit())
    {
        return rest.parse::<u32>().ok();
    }
    None
}

fn is_release_tag(lower: &str) -> bool {
    matches!(
        lower,
        "2160p"
            | "1080p"
            | "720p"
            | "480p"
            | "4k"
            | "uhd"
            | "hdr"
            | "hdr10"
            | "dv"
            | "bluray"
            | "blu-ray"
            | "bdrip"
            | "brrip"
            | "web-dl"
            | "webdl"
            | "webrip"
            | "hdtv"
            | "remux"
            | "x264"
            | "x265"
            | "h264"
            | "h265"
            | "hevc"
            | "av1"
            | "aac"
            | "ac3"
            | "dts"
    )
}
