# Media manager: build spec

Plan as of 2026-12-12. "Media hub" in this document is the working name for this app. Live copy of the plan: https://claude.ai/artifact/VT4qYn7dLKMKf24amJFucj

## Summary

Media hub is one Rust + Slint desktop app that shows what Plex is doing, lets you manage the Plex library, and pulls new files from your server with Ferry's download engine. It is not a player: nothing in it plays video.

Decided so far (2026-12-12):

- **Desktop app**, like Ferry and tvdash, not a service on the Fedora box. Plex and Tautulli are reached over the network (LAN or Tailscale).
- **Connects to the Plex service** to report and manage: now playing, recently added, server up/down, library scans and metadata fixes.
- **Downloads** work the way Ferry does today: read-only SFTP/FTPS/FTP, allowed roots only, resumable `.part` files.
- **Fedora target, Windows dev, RPM on Fedora.** The app runs on the Fedora box. You build and try it on Windows while developing, and the RPM is built on Fedora. Code goes in Wolvie1975/media-manager-app. Planning only for now: no code until you approve this plan.

Concepts: see [Concepts](#concepts) below, and the editable canvas at https://claude.ai/artifact/LAvUXAxTv7v65pYh2NLT3P.

## What each repo gives us

Most of the hard parts already exist: Ferry's core does the downloading and tvdash's media crate already talks to Plex, including the admin calls needed for managing it.

| Repo | What it is | Reuse in Media hub |
| --- | --- | --- |
| media-downloader-app (Ferry 0.4.1) | Download-only SFTP/FTPS/FTP client, Rust + Slint. `ferry-core` has no UI: path guard, read-only `RemoteFs` trait, transfer engine with queue, resume, free-space check, keyring secrets, host-key trust, FileZilla import | **Use `ferry-core` as is**, as a dependency. Its `Command`/`Event` channel drives the Downloads panel. Reuse the remote-pane and queue Slint widgets as a starting point |
| tvdash 1.16 | TV dashboard and player, Rust + Slint. `tvdash-media` has `PlexClient` (library, sections, recently added, items), `PlexAdmin` (server info, CPU/memory, bandwidth, activities, scan, refresh, posters, stop a stream) and a small Tautulli client. plex.tv PIN sign-in and server discovery | **Lift the Plex and Tautulli clients** into a shared crate. Reuse PIN sign-in so there is no token to paste. Leave the player, mpv and browser code behind |
| my-dashboard (feature/personal-dashboard) | Axum server + web UI + Tauri, with `dash-core` sources for Plex sessions, history, posters and Tautulli | Small reference for session and history parsing and poster fetching. The dashboard keeps its own Plex card; no code moves out of it |
| smartclock 0.3 | Full-screen Slint desk clock (alarms, weather, news, assistant) | Nothing direct. Useful patterns: theme and layout scaling in Slint, Windows installer script, RPM packaging |

All three Slint apps use edition 2024, `tokio`, `tracing`, `thiserror`/`anyhow` and the same RPM/deb packaging, so Media hub can follow the same conventions.

## Architecture

One Cargo workspace with three crates under the app: Ferry's core for downloads, a new Plex crate lifted from tvdash, and a small hub core that joins them. The Slint app only talks to the hub core.

```
media-manager-app/
├── crates/
│   ├── ferry-core   ← reused unchanged (SFTP/FTPS/FTP, guard, transfer engine, keyring)
│   ├── plex         ← new: PlexClient + PlexAdmin + Tautulli, lifted from tvdash-media, own models
│   ├── hub-core     ← new: pollers, app state, "in Plex?" matching, scan-after-copy
│   └── app          ← new: Slint UI (Home, Get new content, Library, Settings)
└── packaging/       ← .desktop, icon, rpm/deb scripts (copied from Ferry)
```

| Part | Job | Talks to |
| --- | --- | --- |
| `plex` | Typed calls: `/identity`, `/status/sessions`, `/library/sections`, `/library/recentlyAdded`, `/activities`, `/statistics/resources`, scan, refresh, set poster, mark watched, stop stream. Tautulli `get_activity`, `get_history`, `get_home_stats` | Plex on Fedora (port 32400), Tautulli (8181), over LAN or Tailscale |
| `ferry-core` | Browse allowed roots, queue downloads, resume, check free space | Your SFTP server (media.lan) |
| `hub-core` | Polls Plex every 5 s for sessions and 30 s for health; reads recently added every few minutes; owns the state the UI shows; listens to Ferry `Event::Done` and asks Plex to scan just that folder | `plex`, `ferry-core` |
| `app` | Slint windows, same dark theme and `#f28c38` accent as Ferry | `hub-core` over channels |

Key behaviours:

1. **Plex status.** Up when `/identity` answers; the header shows uptime, Tautulli state and the SFTP site state.
2. **In Plex?** Remote folder names like `Orbitfall (2025)` are normalised and matched against library titles and years, so the server list can hide what you already have.
3. **Scan after copy.** Each download destination can be mapped to a Plex library. When a copy into it finishes, the app calls a partial scan for that path (`/library/sections/{id}/refresh?path=…`).
4. **Sign-in.** Plex uses tvdash's plex.tv PIN flow; tokens, the Tautulli key and SFTP passwords go in the system keyring, never the config file.
5. **Config** at `~/.config/media-manager/config.toml`: Plex URL, Tautulli URL, Ferry sites, and destination → library mappings.

## Download flow (kept from Ferry)

Media hub uses Ferry's download flow as it is: select, then press Copy. There is no drag and drop. Everything below already exists in `ferry-core` (`transfer.rs`) and Ferry's `queue_view.rs`; Media hub adds only the last step.

1. **Select.** Click files or folders in the server pane (Ctrl and Shift add more). The destination is the folder open on the right side, "This computer".
2. **Copy.** Press the arrow button, press Enter, or double-click a file. The app sends `Command::Copy { site, items, local_dir }` and the strip shows CHECKING. The site's last download folder is remembered.
3. **Expand folders.** The engine walks each selected folder over its own guarded connection and makes one job per file. It recreates the folder structure with safe names and skips symlinks, reporting progress as `Scanning`.
4. **Free-space check.** The bytes still needed for the whole batch (minus any `.part` already on disk) are compared with free space. If they don't fit, the whole batch is refused with `NotEnoughSpace` and nothing is queued.
5. **Queue.** Jobs run on 2 workers by default (1 to 4 in settings). Each worker keeps its own connection and reopens it when the site changes or after an error.
6. **File already there.** The default is Ask: a dialog offers Skip, Overwrite or Rename, with a box to apply that to the rest of the batch. Skip, Overwrite or Rename can also be set as the default.
7. **Download.** Data goes to `name.part`. A shorter `.part` resumes from where it stopped. If the server can't resume, the bytes already on disk are dropped from the stream rather than doubled.
8. **Progress.** Updates come at most every 100 ms with speed and time left, per file and for the whole queue.
9. **Finish.** The file is flushed and synced, given the server's modified time, then renamed from `.part` to its real name. The local pane refreshes.
10. **Problems.** Failed jobs move to a Failed list with Retry when the error is retryable. After a network error the app checks that the browsing connection still answers. Cancel and Cancel all work on queued, waiting and running jobs.
11. **New in Media hub: tell Plex.** When every job of a batch is done and its folder sits under a folder mapped to a Plex library, the app asks Plex to scan just that path, once per batch. The new title then shows in Recently added and the server list marks it "In library".

### Importing FileZilla sites

FileZilla import is in v1, and it comes with `ferry-core` (`filezilla.rs`), so it needs only a button and a review screen.

- **Where it looks.** FileZilla's `sitemanager.xml` in the usual places: `~/.config/filezilla`, `~/.filezilla` and the Flatpak folder on Fedora, and `%APPDATA%\FileZilla` on Windows. **Import from file…** also takes a File › Export from another computer.
- **What comes across.** Name, protocol (SFTP, FTPS, FTP), host, port, user, login type, key file, and a saved password if FileZilla stored it readably. Passwords go to the keyring, never the config file.
- **What doesn't.** Sites with no host or user, or another protocol, are listed as skipped with the reason. Passwords protected by a FileZilla master password can't be read, so the app asks for them on first connect.
- **After import.** Choose each site's allowed drives (for example Media 1, Media 2) and its default destination folder. Sites already in the app are not duplicated.
- **Windows to Fedora.** An export made on Windows imports fine on the Fedora box, but key file paths like `C:\Users\…` won't exist there, so the review screen flags them to repoint.
- **Command line.** `media-manager --import-filezilla [file] --dry-run` shows what would be imported, as `ferry-cli` does today.

## Features in version 1

Three screens match the concepts; anything that deletes or changes files on disk stays out of v1.

| Screen | v1 | Later |
| --- | --- | --- |
| Home | Plex up/down and uptime, Tautulli and SFTP state; now playing (title, user, device, direct play or transcode, progress); recently added for 7 days; Plex CPU, library free space, plays today; download queue | Stop a stream with a message; bandwidth chart; desktop notifications when something is added |
| Get new content | Ferry's remote browser with drive switcher, newest first, search, "Hide what Plex has"; select then copy into a mapped library; queue with resume and free-space check | Watch a remote folder and suggest new arrivals; per-site schedules |
| Library | Libraries with counts and a Scan button; Plex activity (scans, thumbnails); browse a library with filters for recently added, unwatched, missing poster, unmatched, duplicates; item detail with file info; refresh metadata, change poster, mark watched, fix match | Delete from library and disk (asks first); bulk actions; collections |
| Settings | Plex sign-in by PIN, Tautulli URL and key, Ferry sites (and FileZilla import), destination → library mappings, theme | Several Plex servers |

## Build plan

Five phases, each ending in something you can run and check on screen. Nothing starts until you approve the plan and the repo question below.

1. **Scaffold.** Workspace, `ferry-core` brought in as a git dependency on media-downloader-app pinned to a tag, theme copied from Ferry, empty Home window. Because you build on Windows, put Ferry's two Linux-only bits behind `cfg` (`libc::gettid`/`setpriority` in `drives.rs`, and the `/proc` mount scan).
2. **Plex crate.** Lift `PlexClient`, `PlexAdmin`, Tautulli and PIN sign-in out of `tvdash-media` with their own models; unit tests on saved JSON replies; a live test against your server behind `--ignored`.
3. **Home.** Pollers in `hub-core`, the status pills, Now playing, Recently added, stats strip.
4. **Get new content.** Ferry's server pane, "This computer" pane, Copy strip, exists dialog and queue moved over unchanged, FileZilla import with a review screen, then destination → library mapping, "In Plex?" matching, scan after copy.
5. **Library and packaging.** Library browser, filters, item actions; Settings; an RPM built on the Fedora box, following Ferry's `scripts/package.sh`.

Each phase is one branch and one pull request, so you can test before the next one starts.

## Open questions

- [x] **Where does the code live?** Wolvie1975/media-manager-app, with `ferry-core` as a git dependency on media-downloader-app.
- [x] **Which computer runs it?** The Fedora box, so downloads land straight in the Plex folders. Development builds run on Windows; the RPM is built on Fedora.
- [ ] **Does Ferry stay as its own app** once this app can download, or does this app replace it?
- [ ] **Is the SFTP server (media.lan) the same machine as Plex,** or a different one?
- [ ] **On Windows, which Plex URL and test folder** should the dev build use? Plex over Tailscale and a local scratch folder would work.

## Concepts

Mockups to build the Slint UI from. Dark theme with Ferry's `#f28c38` accent; Inter for text, Space Grotesk for headings. Posters are flat placeholders; the real app shows Plex artwork. Titles and numbers are sample data.

### Home

Plex, Tautulli and SFTP status in the header; now playing with direct play or transcode; recently added (tagged when it came in through this app); download queue.

![Home](concepts/home.png)

### Get new content

Ferry's server pane on the left with drive switcher and "In Plex?" column, the Copy button in the middle (select, then Copy, Enter or double-click; no drag and drop), "This computer" destinations mapped to Plex libraries on the right, and the queue.

![Get new content](concepts/get-new-content.png)

### Library

Libraries with Scan, Plex activity, filters (recently added, unwatched, missing poster, unmatched, duplicates) and an item panel with file details and manage actions.

![Library](concepts/library.png)

