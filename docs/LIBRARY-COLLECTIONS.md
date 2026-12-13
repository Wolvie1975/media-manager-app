# Library and Collections: build spec

This spec adds tvdash's Library and Collection pages to media manager, together with metadata editing and smart collection management. It extends the existing Library tab. Read it alongside `docs/BUILD.md`.

The mockups are in `docs/concepts/library/`. They are the visual target. You can't see the screen, so match them through layout, spacing and the existing theme tokens in `crates/app/ui/theme.slint`, and use the acceptance checks at the end.

## Ground rules

- **View and manage only. This is not a player.** Don't add play, resume, trailers, extras playback, markers, a video surface, or anything that starts playback on a Plex client. "Continue watching" and "Up next" are labels that show progress. Clicking one opens the detail page.
- **No genre filters.** Don't add a Genres shelf, a genre picker or a genre browse. Genres stay visible as text on detail pages and can be edited in Edit details.
- Don't port tvdash's TV focus navigation, its six looks or its Metro styling. Use media manager's desktop theme: Ferry's colours, Inter and Space Grotesk, mouse and keyboard.
- Smart collections are rule-based. The app creates them, edits their filters and edits their details. It never adds or removes single titles by hand.
- Every write to Plex goes through `crates/plex/src/admin.rs`, is logged with `tracing`, and shows a toast on success or failure. Reload the affected item after the write. Don't update the UI optimistically.

## Navigation

The Library tab (`active-tab == 2` in `crates/app/ui/app.slint`) gets a sub bar:

- Left: tabs **Movies**, **TV Shows**, **Collections**.
- For Movies and TV Shows, a segment: **Overview**, **Browse**, **Manage**. **Manage** is today's `LibraryView` (filters, scan, refresh, poster picker, fix match), unchanged.
- Right: a search box that searches the current library with Plex `/hub/search` (or the existing `search` in `client.rs`). Results open the detail page.
- Detail pages (Movie, Show, Collection) open over the current page with a Back button that returns to the same scroll position, letter and shuffle.

When the server has more than one movie or show section, add a section dropdown beside the tabs. Remember the last section in config.

## Pages

### 1. Overview (`library-overview.png`)

These shelves are horizontal rows of poster cards. Each card shows the title and the year, or "S2 · E5" for an episode. Up to 12 cards a shelf, with left and right arrows.

| Shelf | Source (tvdash function) | Notes |
| --- | --- | --- |
| Continue watching | `show_on_deck` / `/library/sections/{id}/onDeck` | progress bar on the card, label only |
| Added this week | `added_since` (7 days) | |
| Recently released | `recently_released` | by `originallyAvailableAt` |
| Popular | Tautulli `get_home_stats` (`popular_movies` / `popular_tv`) | ranked list of 7 with a **7 days / 30 days** toggle; hide the shelf if Tautulli isn't configured |

There's no Genres shelf. For TV Shows, also show "Start watching": `unstarted_random_shows`, reshuffled weekly as in tvdash's `start_watching`.

### 2. Browse (`library-browse.png`)

- **All** (the default) shows **12 random titles**, not the whole library. A **Shuffle** button draws another 12. Use `section_count_filtered` for the total, then `section_item_at` with 12 random offsets (tvdash does this), or `sort=random&X-Plex-Container-Size=12`.
- The **A–Z bar** has `#`, A through Z, and a count under each letter (`section_letter_counts`, `/library/sections/{id}/firstCharacter`). Letters with no titles are dimmed and can't be clicked. Choosing a letter shows **every** title under it (`section_letter`), in pages of 60, loading more as you scroll.
- **Unwatched only** toggle (`unwatched=1`).
- **Sort**: Title, Year, Date added, Rating. It applies to letter views. All stays random.
- The grid has 6 columns. Watched titles show a check and unwatched shows show the count of episodes left.

### 3. Collections (`collections.png`)

- Grid of every collection in the section (`collections`), 6 columns: poster, title, item count, and a **SMART** badge when `smart == 1`.
- A **+ New smart collection** button opens the builder (page 10).

### 4. Collection (`collection.png`)

- Header: poster, title, **SMART** badge, a summary, and a **rule line** that says the filter in words, e.g. "Director is Ana Marsh · Year after 2015 · Unwatched". Build it from the collection's `content` URI.
- Progress: "X of Y watched" and **Up next** (`up_next_key` in tvdash's bridge) as a label that opens the item.
- Controls (port `rebuild_collection_items`): order **Collection / Release / A–Z**, **Hide watched**. Each item shows Watched or the time left.
- Actions: **Edit filters** (opens the builder with the collection loaded), **Edit details** (page 8, collection fields), **Change poster** (page 9), **Refresh**.

### 5. Movie (`movie.png`)

- Background art, poster, title, year, rating, runtime, studio, genres as text, summary, cast row (text and thumbnails).
- Action row: **Edit details**, **Fix match**, **Change poster**, **Change background**, **Refresh metadata**, **Mark watched / unwatched**.
- **File** panel: path, size, video and audio codecs, resolution, bitrate (from `MediaExtra.files` / `Media` / `Part`).
- **Details** panel: added date, last viewed, view count, guid and agent.
- **Extras** (`extras`): listed only, with title, kind and length. They can't be played.

### 6. Show (`show.png`)

- Same header and action row as Movie, plus **Scan show folder** (`scan_path` with the show's folder).
- A seasons list on the left (`show_seasons`) with "watched / total" for each season.
- The chosen season's episodes (`season_episodes`): number, title, air date, length, summary, and a watched toggle for each one (`scrobble` / `unscrobble`).
- **Mark season watched / unwatched** button.

### 7. Manage

This is the existing `LibraryView`. No change, apart from living under the new segment.

### 8. Edit details (`edit-details.png`)

This modal is for a movie, show or collection.

- Fields: Title, Sort title, Original title, Release date, Content rating, Studio, Summary, Tagline. Collections have Title, Sort title, Summary and Content rating only.
- Each field has a lock toggle. Editing a field locks it automatically. Show **LOCKED** on locked fields.
- Tag editors (chips with ×, plus an add box with suggestions from the section's existing tags): **Genres, Labels, Collections, Moods**. Each tag group has its own lock. Collections and moods apply to movies and shows only.
- **Save to Plex** sends one PUT with only the changed fields. **Cancel** throws the changes away.

Endpoint (verify against python-plexapi's `EditMixins` / `_edit`):

```
PUT /library/sections/{sectionId}/all?type={1 movie|2 show|18 collection}&id={ratingKey}
    &title.value=...&title.locked=1
    &genre[0].tag.tag=Drama&genre[1].tag.tag=Thriller&genre.locked=1
    &genre[].tag.tag-=Comedy            (remove)
    &label[0].tag.tag=..., &collection[0].tag.tag=..., &mood[0].tag.tag=...
```

### 9. Change poster / background, and Fix match (`poster-and-match.png`)

- **Change poster** has a Poster / Background switch, a 4-column grid of the agent's choices (`posters` / `backs`), plus **Upload from computer** (a file dialog for png/jpg) and **From a link** (a URL field). Selecting one and pressing Apply calls `set_poster` / `set_backdrop`.
  - Upload: `POST /library/metadata/{id}/posters` (or `/arts`) with the image bytes as the body.
  - Link: `POST /library/metadata/{id}/posters?url=<encoded>`.
  - The same dialog works for collections.
- **Fix match** has title and year fields, an agent dropdown, **Search**, then ranked candidates (poster, title, year, score). Apply calls `fix_match`. This reuses the existing `open_fix_match` / `search_match` / `apply_match` in `crates/app/src/library.rs` and opens it from the detail pages.

### 10. Smart collection builder (`smart-collection.png`)

The builder is used to create a smart collection, and to edit one from Edit filters.

- Name, library (fixed when editing), **Match All / Any**.
- Filter rows: field, operator, value, ×. Fields to support at first:
  - Title, Year, Decade, Director, Actor, Studio, Content rating, Label, Genre (as a rule only, not a browse filter), Resolution, Added at, Unwatched, Collection.
  - Shows also get Network and Show unwatched.
- Operators by field type:
  - Text: is, is not, contains, does not contain.
  - Number and date: is, is before or after, in the last N days.
  - Boolean: is true or false.
- **+ Add filter**, **+ Add group** (one nested group with its own All / Any is enough).
- Sort (Title, Year, Date added, Rating, Random), Order (Ascending / Descending), Limit (optional), **Show on Plex home** toggle.
- **Live count** and up to 8 preview posters. After a change, wait 400 ms and then run the same filter on `/library/sections/{id}/all?<filters>&X-Plex-Container-Size=8`, reading `totalSize`.
- **Create in Plex** or **Save filters**.

Endpoints (verify against python-plexapi `createSmartCollection` / `updateFilters`, and the Plex Web network tab):

```
create: POST /library/collections?type=1&title=<name>&smart=1&sectionId=<sid>
             &uri=server://<machineIdentifier>/com.plexapp.plugins.library/library/sections/<sid>/all?type=1&<filters>
update: PUT  /library/collections/<id>/items?uri=<same uri form>
home:   POST /hubs/sections/<sid>/manage?metadataItemId=<id>&promotedToOwnHome=1
```

Filter encoding follows Plex's `push=1`/`pop=1` and `or=1` grouping (see python-plexapi `_buildSearchFilters`). To edit, parse the collection's `content` URI back into rows. If a URI can't be parsed, show it read-only with a note and still allow Edit details.

## Where the code goes

### `crates/plex`

Port these from tvdash `crates/media/src/plex.rs` into `client.rs`. Keep the signatures where you can. They're read-only:

- `collections`, `collection_items`, `collection_entries`
- `section_letter`, `section_letter_counts`, `section_count_filtered`, `section_item_at`
- `unstarted_random_shows`, `items_by_keys`, `added_since`, `recently_released`, `show_on_deck`, `movie_detail`, `extras`
- `section_tags(kind)` for tag suggestions (`/library/sections/{id}/{genre|label|collection|mood}`)

Put the writes in `admin.rs`:

- `edit_fields(section, type, id, &FieldEdits)`, `edit_tags(section, type, id, tag_kind, add, remove, lock)`
- `upload_poster(id, bytes)`, `upload_art(id, bytes)`, `poster_from_url(id, url)`, `art_from_url(id, url)`
- `unscrobble(id)` (`scrobble` already exists)
- `create_smart_collection(section, title, &SmartFilter)`, `update_smart_filters(id, &SmartFilter)`, `promote_to_home(section, id, bool)`
- `filter_preview(section, &SmartFilter, limit) -> (total, Vec<MediaItem>)`

Put `SmartFilter` (rows, groups, sort, limit) and its encode/decode to a Plex URI in a new `crates/plex/src/smart.rs`, with unit tests for round trips. Add the needed fields (collection `smart`, `content`, `childCount`, field locks, tags, studio, tagline, originalTitle, contentRating) to `models.rs`.

Tautulli: add `home_stats(stat, days)` (port of tvdash's `tautulli.rs`) to wherever the Tautulli client lives today.

### `crates/hub-core`

- `library_state.rs` holds the current tab, segment, section, browse letter, shuffle seed, collection order and hide-watched setting. Persist section and tab in config.
- Port tvdash's bridge logic (`crates/app/src/bridge/library.rs`): shelf building, `rebuild_collection_items` ordering and status text, collection up next and watched count, and the weekly shuffle. These are pure functions with tests.

### `crates/app`

- UI: `ui/library/` with `subbar.slint`, `overview.slint`, `browse.slint`, `collections.slint`, `collection.slint`, `movie.slint`, `show.slint`, `edit_details.slint`, `poster_dialog.slint`, `smart_builder.slint`, plus shared `poster_card.slint` and `shelf.slint`. Move today's `library.slint` to be the Manage page.
- Rust: split `src/library.rs` into `src/library/{mod,overview,browse,collections,detail,edit,smart}.rs`. Poster images go through the existing poster cache.

## App icon

Jason chose option B, the library grid (`docs/concepts/icon/icon-options.png`). It has no play triangle, because the app isn't a player.

- `packaging/io.github.wolvie1975.MediaManager.svg` already holds the new icon in this PR, so the RPM picks it up with no change to `Cargo.toml`.
- Window icon: set `icon: @image-url("../../../docs/concepts/icon/app-icon-256.png");` on `AppWindow` in `crates/app/ui/app.slint`, or copy the PNG into `crates/app/ui/assets/` and point there.
- Windows exe icon: embed `docs/concepts/icon/app-icon.ico` (16, 32, 48 and 256 px) from `crates/app/build.rs` using `winresource` or `embed-resource`, under `#[cfg(windows)]` only. It mustn't affect the Fedora build.
- Source of truth is `docs/concepts/icon/app-icon.svg`. Regenerate the PNG and ICO from it if it changes.

## Suggested PRs

1. App icon (window and Windows exe), Plex reads and models, sub bar, Overview, Browse.
2. Collections grid, Collection page (read-only), Movie and Show pages with watched toggles.
3. Edit details (fields, tags, locks), Change poster and background (upload and URL), Fix match from the detail pages.
4. Smart collection builder: create, edit filters, live count, show on home.

Each PR targets `development`, builds on Windows (`cargo build`) and passes `cargo test` and `cargo clippy -- -D warnings`.

## Acceptance checks

- No play or resume control exists anywhere, and no request is sent to `/player/` or any client endpoint.
- No genre filter, shelf or picker exists.
- Browse "All" never loads more than 12 items, and Shuffle changes them. Choosing a letter loads every title for that letter, page by page. The counts match Plex.
- Overview shelves match Plex Web's for the same section. Popular switches between 7 and 30 days, and is hidden without Tautulli.
- Collection order and hide watched behave like tvdash's. "X of Y watched" is correct.
- Editing a title in Edit details shows up in Plex Web with a lock. Adding and removing a label works. A locked field survives Refresh metadata.
- Uploading a poster from a file and from a URL both change it in Plex Web, and the same works for backgrounds and collections.
- Creating a smart collection with two rules and one Any group produces the same items in Plex Web as the live count showed. Editing its filters updates it. Unit tests cover `SmartFilter` round trips for every operator.
- Every write shows a toast and reloads the item. Errors show Plex's message.

## Mockups

| Page | File |
| --- | --- |
| Overview | ![Overview](concepts/library/library-overview.png) |
| Browse | ![Browse](concepts/library/library-browse.png) |
| Collections | ![Collections](concepts/library/collections.png) |
| Collection | ![Collection](concepts/library/collection.png) |
| Movie | ![Movie](concepts/library/movie.png) |
| Show | ![Show](concepts/library/show.png) |
| Edit details | ![Edit details](concepts/library/edit-details.png) |
| Change poster and Fix match | ![Poster and match](concepts/library/poster-and-match.png) |
| Smart collection builder | ![Smart collection](concepts/library/smart-collection.png) |
