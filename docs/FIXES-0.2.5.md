# Fixes for 0.2.5: build spec

Status: **draft for Jason's review**. No code has been changed.

This spec covers four bugs found in a review of 0.2.4 (commit `537e98e`). Read it alongside `docs/BUILD.md` and `docs/LIBRARY-COLLECTIONS.md`.

| # | Problem | What you see | Priority |
| --- | --- | --- | --- |
| 1 | Fix match uses the wrong item | Fix match on a movie or show page can rematch a different title, or do nothing | First: it writes wrong data to Plex |
| 2 | Smart collections | No live preview, wrong text rules, and saving some edits can wipe a collection's rules | Second: it can also lose data |
| 3 | "In Plex?" stops at 500 titles | Titles you own show as "Not in Plex" in bigger libraries | Third |
| 4 | VIA HUB badge | The badge rarely appears on things you downloaded with the app | Fourth |

**How these were checked.** They come from reading the code. The smart filter encoding was also run on its own, and compared with the source of python-plexapi 4.18.3. Nothing was run against a live Plex or SFTP server. Points marked **Verify live** need your server.

**Until this ships:** use Fix match only from the Manage tab, and don't press "Save filters" when the builder shows the "could not be parsed" note.

## Decisions for you

Each has a default, which is what gets built unless you change it here.

- [ ] **A. A smart collection the app can't read.** Default: open it read-only with Save disabled, as `LIBRARY-COLLECTIONS.md` already asks. Today, saving replaces its rules.
- [ ] **B. Smart collections already made with "contains" or "does not contain".** Default: leave them alone in Plex. After the fix, the app will show the rule Plex is really using ("is" or "is not"), and you can correct it and save.
- [ ] **C. A name Plex doesn't know in a rule, such as a misspelled director.** Default: block Save and say which name wasn't found.
- [ ] **D. While the "In Plex?" list is loading, or if loading fails.** Default: show "Checking…" or "Unknown" instead of "Not in Plex", and don't hide anything.

## 1. Fix match acts on the open title

### Cause

`det_fix_match` (`crates/app/src/library/mod.rs`) opens the dialog for the title on the detail page. The dialog's Search and Apply buttons then call `search_match` and `apply_match`, which use `selected_idx`, the row selected in the **Manage** tab. Manage selects its first row when it loads, so after visiting Manage, Apply rematches that row. If Manage was never opened, Apply does nothing.

### Change

1. Add `MatchTarget { rating_key: String, origin: MatchOrigin }` with `MatchOrigin::{Manage, Detail}`, and hold it in the controller as `match_target: Option<MatchTarget>`.
2. `open_fix_match` and `det_fix_match` both set the target, then share one function to open the dialog and search.
3. `search_match` and `apply_match` use only `match_target`, never `selected_idx`. With no target they do nothing except log a warning.
4. Ignore search results that come back for an older target or an older search. Use a sequence number, as `overview_seq` does.
5. Take the target when Apply is pressed, so changing selection afterwards can't redirect the write.
6. After success, reload the detail page (`Detail`) or the list (`Manage`), and show a toast. On failure, show Plex's message. Today "Matched to …" appears before Plex has answered, and errors are dropped.
7. Clear the target when the dialog closes. The `close` handler in `app.slint` needs a callback for this.

### Done when

- With title A selected in Manage and title B open, Search and Apply send only B's `ratingKey`.
- It works from a detail page when Manage has never been opened.
- Fix match from Manage still works.
- A failed match shows an error and no success message.

## 2. Smart collections

### 2a. The live preview never runs

**Cause.** `run_debounced_preview` (`crates/app/src/library/smart.rs`) calls `with_library` from a background thread. The controller is thread-local to the UI thread, so the call finds nothing, and the function always decides its request is out of date and stops.

**Change**

- After the 400 ms wait, check `preview_seq` on the UI thread through `slint::invoke_from_event_loop`, and start the request from there if it's still the latest.
- Check `preview_seq` again before showing results, so a slow old answer can't replace a newer one.
- `preview_seq` must keep increasing when the builder is reopened. Today it goes back to 0, so an old request could match a new session.
- Show "Counting…" while loading, and Plex's error if the request fails. Clear the last count and posters when the builder opens.
- If a limit is set, show the smaller of the limit and Plex's total. Changing the limit also refreshes the preview.

### 2b. Text rules are swapped, and some rules can't be read back

**Cause.** `encode_rule` and `decode_rule` (`crates/plex/src/smart.rs`) treat every field the same way, but Plex's operators depend on the field's type. For text, Plex's plain `=` means **contains**.

What the current code does with its own output:

| Rule | Sent to Plex | What Plex does with it | Read back by the app as |
| --- | --- | --- | --- |
| Title is Up | `title=Up` | contains | is |
| Title is not Up | `title!=Up` | does not contain | is not |
| Title contains Up | `title%3D=Up` | is | **can't be read** |
| Title does not contain Up | `title!%3D=Up` | is not | is not |
| Added in the last 30 days | `addedAt>>=-30d` | correct | **can't be read** |

**This can lose data.** When a rule can't be read, the builder opens with no rules. Pressing Save then sends an empty filter, and the collection becomes the whole library. "Title contains" is the default for every new rule, so this is easy to hit.

**Change**

Give each `FilterField` a type, and encode by type:

| Type | Fields | Operators offered | Encoding |
| --- | --- | --- | --- |
| Text | Title, Studio | is, is not, contains, does not contain | `f%3D=v`, `f!%3D=v`, `f=v`, `f!=v` |
| Number | Year, Decade | is, is not, is before, is after | `f=v`, `f!=v`, `f<<=v`, `f>>=v` |
| Date | Added at | is before, is after, in the last (days) | `f<<=v`, `f>>=v`, `f>>=-Nd` |
| Tag | Director, Actor, Content rating, Label, Genre, Resolution, Collection, Network | is, is not | `f=id`, `f!=id` |
| Yes/no | Unwatched, Show unwatched | is true, is false | `f=1`, `f=0` |

- `cycle_op` offers only the field's own operators. `cycle_field` resets the operator if the new field doesn't support it, and offers Network and Show unwatched only for TV libraries.
- `<<` and `>>` are what python-plexapi uses. The current code sends a single `<` or `>` for before and after. Keep reading the single forms, so existing collections still open.
- `decode_rule` reads every form in the table, plus `f!=1` for yes/no fields.
- Skip query parameters that aren't rules, such as `includeGuids`. Any other unknown field still makes the filter unreadable. Never drop a rule silently.
- A filter with more nesting than the builder can show is also unreadable. Don't flatten it.
- Don't allow Save with no rules or with an empty value.
- **Verify live:** the field names and types for TV libraries. python-plexapi takes them from the server, and TV fields can have a `show.` prefix, as `show.unwatchedLeaves` does.

### 2c. Tag rules send names, but Plex expects ids

**Cause.** "Director is Ana Marsh" is sent as `director=Ana%20Marsh`. python-plexapi looks up the name and sends Plex's id for it. **Verify live** what Plex does with a plain name; most likely the rule matches nothing.

**Change**

- Load the choices with `/library/sections/{id}/{field}?type={1|2}`, extending `section_tags`, and cache them for each library and field while the builder is open.
- The builder shows names. Convert names to ids, ignoring upper and lower case, before a preview or a save.
- When editing, convert ids back to names, both in the builder and in the rule line on the collection page. If an id is unknown, show the id and keep it unchanged on save.
- A value with several ids (`genre=12,34`) must survive an edit. Show it as names separated by commas.

### 2d. Settings that are ignored when saving

- **Show on Plex home** does nothing when creating. `create_smart_collection` should return the new collection's `ratingKey` from Plex's reply, then set visibility with it.
- **When editing,** the toggle isn't loaded from Plex, turning it off does nothing, and errors are dropped. Read the current state with `GET /hubs/sections/{sid}/manage?metadataItemId={id}`, and send a change only if the toggle changed:
  - Not yet a managed hub: `POST /hubs/sections/{sid}/manage` with `metadataItemId`.
  - Already managed: `PUT /hubs/sections/{sid}/manage/{identifier}`.
  - Both send `promotedToRecommended`, `promotedToOwnHome` and `promotedToSharedHome`. Keep the other two as they were.
- **Renaming while editing** is ignored. If the name changed, save it with `edit_fields` (type 18).
- If the collection saves but a later step fails, say so: "Collection saved, but it couldn't be shown on Plex home: …".

### Done when

- Changing a rule updates the count and posters within about a second, and fast typing never leaves an old result on screen.
- Every operator for every field type reads back as the same rule, in unit tests.
- An unreadable filter can't be saved over.
- **Verify live:** a collection with "Title contains", a director rule, "in the last 30 days" and one Any group shows the same titles in Plex Web as in the preview.
- Creating with "Show on Plex home" on puts it on Home. Turning it off removes it.

## 3. "In Plex?" covers the whole library

### Cause

`refresh_plex_index` (`crates/app/src/downloads.rs`) asks for items 0 to 500 of each library and never asks for more. It also:

- makes one request per show and one per season, which would get slow once every show is included
- runs only when the app starts, so new downloads and a new Plex sign-in aren't picked up
- skips errors, so titles from a failed request look like they're not in Plex

### Change

1. Move the loading into `hub-core` as `build_library_index(&PlexClient) -> Result<PlexLibraryIndex>`, so it can be tested without the UI.
2. Load each library in pages of 500 until `totalSize` is reached. If there's no total, stop at a page with fewer than 500 raw entries. Advance by the number of entries Plex sent, not the number left after filtering, and stop on an empty page.
3. For TV, load episodes in pages with `/library/sections/{id}/all?type=4`, using `grandparentRatingKey`, `parentIndex` and `index`. This replaces the requests per show and per season. Add `section_episodes` to `client.rs`.
4. Swap in the new index only when everything loaded. On an error, keep the old one and log it.
5. Track `Loading`, `Ready` and `Failed` for decision D. "Hide what Plex has" hides only confirmed matches.
6. Refresh the index:
   - at startup
   - after Plex sign-in or a change to the Plex settings
   - about 60 seconds after a scan that follows a download, combining several into one
   - when the refresh button in Get new content is pressed
7. Run one refresh at a time. If another is asked for meanwhile, run once more at the end.

### Done when

- A test with a mock server and 1,203 movies finds the first, the 501st and the last.
- A test where page 2 fails keeps the previous index.
- A show past position 500 has its seasons and episodes matched.
- A finished download changes to "In library" without restarting the app.

## 4. VIA HUB badge

### Cause

When a download finishes, the app stores the **file name**, such as `Orbitfall.2025.1080p.mkv`. Home compares it with the Plex **title**, `Orbitfall`, so they match only if the file has exactly that name. Also, only the last file to finish in each folder is stored.

### Change

1. Store every finished file, not just the last. Store its path relative to the mapped folder, such as `Salt & Signal (2024)/Season 01/S01E05.mkv`, because the show name may be only in the folder. Files outside a mapped folder aren't stored.
2. Add `is_via_hub(item, stored)` to `matcher.rs`, using `parse_remote_name`:
   - **Movie:** same title, and the same year when both have one. Try the file name, then its folder.
   - **Episode:** same show, season and episode. Take the show from the file name, or from the nearest folder that isn't a season folder.
   - **Show or season:** any stored episode of that show.
3. Add season and episode numbers to `MediaExtra`. Don't read them back out of the `S2 · E5` label.
4. Keep `recent_via_hub` as a list of text, so existing config files still load. Old file names work with the new matching.
5. Keep the newest 500 entries and skip duplicates. Home only shows the last 7 days.
6. Save the config once per finished folder, not once per file.

### Done when

- Tests cover a movie with release tags, two movies with the same title and different years, `S01E05.mkv` inside show folders, and an old config entry.
- Downloading a season badges all its episodes that appear on Home.
- A title that was already in Plex isn't badged.

## Tests

- Unit tests go in `crates/plex` and `crates/hub-core`. For HTTP tests, follow `client_reads_identity_and_sessions_over_http`, which already runs a local mock server.
- `crates/app` has no tests today. Keep the target choice for Fix match (section 1) as a plain function with a test, since it guards a write to Plex.
- `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` must pass. Clippy fails today on two existing warnings, `sort_by_key` in `library_state.rs` and too many arguments in `browse.rs`. Fix both here.

### Checks on your machine

Use a throwaway movie and a test collection, because these write to Plex.

1. Select one title in Manage, open another, and fix its match. Check both in Plex Web.
2. Create, reopen, rename and edit a smart collection, then compare it with Plex Web.
3. In Get new content, find a title you own that's late in the alphabet. It should say "In library".
4. Download a movie and one episode. Both should get the badge after Plex scans them.

## Delivery

One pull request into `development`, with one commit per section in the order above, so each can be reviewed or reverted alone. The version goes to 0.2.5 in `Cargo.toml`. You build the RPM on the Fedora box with `scripts/package.sh` after the checks above.

## Not in this work

- The Popular shelf and Tautulli
- Using more than one SFTP site
- The 30-title limit in Manage, and its missing poster and unmatched filters
- The README and automatic checks on GitHub
