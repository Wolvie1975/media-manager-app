# File health check: build spec

Status: **draft for Jason's review**. No code has been changed.

Some files won't play, and nothing in the app says which ones or why. This adds a button that checks the files when you press it. It never runs by itself, and it never changes, moves or deletes a file.

Read it alongside `docs/BUILD.md`. It is based on 0.2.4 (commit `537e98e`) and is meant to be built after `docs/FIXES-0.2.5.md`, which is on branch `claude/project-thread-p3a1yi`.

## What you get

- **Check files**, next to **Scan** on each library in Library › Manage. It runs a quick check on every file in that library and lists only the ones with a problem.
- **Check file**, on a movie's page and on each episode row. It reads that whole file from start to finish, for when you already know which one won't play.

Each problem is shown in plain words:

| Result | What it means | Usual fix |
| --- | --- | --- |
| Missing | Plex lists the file, but it isn't on disk | Scan the library, or download it again |
| Can't be opened | The file is there, but this app or Plex isn't allowed to read it | Fix the file's permissions |
| Not a working video | It's empty, or its header is damaged | Download it again |
| Cut short | It ends before its stated length | Download it again |
| Damaged | Part of it can't be read or decoded | Download it again |
| Warning | It decodes, but with errors, so it may glitch | Play it and see |
| Not fully checked | The check couldn't finish, and the reason is shown | Depends on the reason |

**What it can't tell you.** A healthy file can still fail on one TV or phone that doesn't support its format, or when Plex can't convert it fast enough. Those files pass. The single-file result therefore also shows the video and audio format, so you can compare it with what the device supports.

## Can the app read the files?

Yes, going by `docs/BUILD.md`: Plex runs in Docker on the Fedora box, and the app runs on Fedora with downloads landing straight in the Plex folders. The app can open the files itself, without going through Plex or SFTP.

Plex reports paths as its container sees them, such as `/data/movies/…`. The folder mappings in Settings already hold both sides, so the app can turn that back into `/mnt/media/movies/…`. **A library folder without a mapping can't be checked.** The app says so and links to Settings.

## Decisions for you

Each has a default, which is what gets built unless you change it here.

- [ ] **A. How deep each button goes.** Default: quick for a whole library, full for one file. The quick check can miss a small damaged spot in the middle of a file. A full check of a whole library would read every byte of it.
- [ ] **B. The tool that reads the video.** Default: use `ffmpeg` and `ffprobe`, installed as a requirement of the RPM. Fedora's own `ffmpeg-free` has no built-in H.264 or HEVC decoder, so you need the RPM Fusion version for a complete check: `sudo dnf swap ffmpeg-free ffmpeg --allowerasing`, with RPM Fusion turned on.
- [ ] **C. Keeping results.** Default: the last list stays until you close the app. It isn't saved to disk.
- [ ] **D. Fixing from the list.** Default: the list only reports, and each row opens the title. No delete or download-again button.

**One thing that would help:** next time a file won't play, note the message, the device, and whether other devices play it. If the file is fine elsewhere, the cause is probably the format, which this check won't flag.

## How a file is checked

### Quick check

Stop at the first problem.

1. **Find it.** Turn the Plex path into a local path. Check that it exists, is a regular file, isn't empty, and opens for reading.
2. **Ask Plex.** Request the item with `checkFiles=1` and read `exists` and `accessible` on each `Part`. This catches a file you can read but the Plex container can't. If Plex leaves these out, treat them as unknown, not as a problem. **Verify live.**
3. **Read the header** with `ffprobe`. It must open and contain a real video track. Cover art doesn't count.
4. **Read the end.** From 30 seconds before the stated end, find the last packet of any track. If it's more than 5 seconds early, the file is cut short. If the file states no length, skip this step and report "Not fully checked".
5. **Decode samples.** Decode 5 seconds of video and audio at 5%, 50% and 90% of the video. No frames from a sample is damage, unless the video track ends before that point. Errors with frames still coming out is a warning.

### Full check

Steps 1 to 4, then decode the whole file instead of the samples. Decoder errors are reported as "Damaged" when the output stops early, and as "Warning" when it reaches the end.

### Why it needs all of these

These were tried with ffmpeg 6.1.1 on a 2-minute H.264 test video, damaged on purpose. Your real files weren't tested.

| Damage | Header | Last packet | Samples | Full decode |
| --- | --- | --- | --- | --- |
| Empty, or not a video | **caught** | | | |
| First 1 MB blanked (MKV) | **caught** | | | |
| Cut at 60%, MP4 with its index at the end | **caught** | | | |
| Cut at 60%, MKV or streaming MP4 | missed | **caught** | **caught** | **caught** |
| Last 2% missing, MKV or streaming MP4 | missed | short by 2.5 s of 120 s | missed | not run |
| 4 MB blanked in the middle (MKV) | missed | not run | **caught**, because a sample landed on it | **caught** |
| 8 KB overwritten at 30% | missed | missed (MKV) | missed | **caught** |

- The last packet was 2.5 seconds early on the 2-minute clip with 2% missing. On a 2-hour film, 2% is over 2 minutes, well past the 5-second limit.
- **ffmpeg's exit code can't be trusted.** It was 0 for every damaged file whose header could be read, even on a full decode. The app must look at the frames, the time reached and the error text.
- A healthy file whose audio ran 30 seconds past its video gave no frames at 90%. That's why step 4 looks at every track, and step 5 uses the video track's own length.

## Build

### 1. Paths: `crates/hub-core/src/config.rs`

- Add `LibraryMapping::to_local_path(&self, plex_path: &str) -> Option<PathBuf>`, the reverse of `translate_path`. With no Plex prefix, both sides are the same path.
- Match whole folder names, so `/data/movies` doesn't match `/data/movies-4k`. Refuse paths containing `..`.
- Look only at mappings for the same library, and use the longest match.

### 2. Plex: `crates/plex`

- Add `exists` and `accessible` (both `Option<bool>`) to `Part` in `wire.rs` and to `MediaFileInfo`. Accept `true`, `1` and `"1"`.
- Add `item_with_file_check(rating_key)`, which adds `checkFiles=1`.
- List a library in pages of 500: `type=1` for movies, `type=4` for episodes. `FIXES-0.2.5.md` section 3 adds this paging and `section_episodes`, so reuse them.
- Check **every** file of a title. The detail pages show only the first, but a title can have several versions or parts.

### 3. The checker: new `crates/hub-core/src/health.rs`

- `check_file(target, depth, cancel) -> FileHealth`, and `check_library(…)`, which sends progress over a channel.
- Keep the judgement in a plain function: `judge(probe, last_packet, samples) -> Verdict`. It can then be tested without ffmpeg.
- Commands, where `P` is the local path and `T` a time in seconds:

  ```text
  ffprobe -v error -show_entries format=duration:stream=index,codec_type,codec_name,duration:stream_disposition=attached_pic -of json file:P
  ffprobe -v error -read_intervals T% -show_entries packet=stream_index,pts_time,duration_time -of json file:P
  ffmpeg -nostdin -v error -ss T -i file:P -t 5 -map 0:V:0 -map 0:a? -f null -progress pipe:1 -
  ```

- The full check drops `-ss` and `-t`. The capital `V` skips cover art.
- Pass arguments as a list, never through a shell. `file:` keeps odd file names from being read as options or web addresses.
- Add tokio's `process` feature. Start each command with `kill_on_drop(true)`, and read its output as it runs, keeping only the last 4 KB of error text.
- Time limits: 60 seconds for each quick command. For a full check, stop if progress doesn't move for 60 seconds. A timeout is "Not fully checked".
- Check one file at a time, with ffmpeg run through `nice -n 19`, so playback and downloads come first.
- Note the size and modified time before and after. If they changed, report "Not fully checked: the file changed during the check".
- MKV often gives no length for the video track. Then, if the 90% sample has no frames, try again at 75% before calling it damage.
- If ffmpeg has no decoder for a format, run steps 1 to 4 and report "Not fully checked: this ffmpeg can't decode HEVC". Never call that damage.

### 4. A drive that isn't connected

Before checking a library, test each mapped folder. If one is missing, unreadable or empty, stop and say "`/mnt/media/movies` isn't available. Is the drive connected?" Otherwise every file would be reported missing. Test it again before reporting any file as missing.

### 5. Screen: `crates/app`

- New `src/library/health.rs` and `ui/library/health.slint`.
- **Check files** opens a panel with the progress ("212 of 1,480"), the current title, the problems found so far and **Cancel**. Closing the panel doesn't stop the check. The library's button shows "Checking" and reopens the panel.
- Each problem row shows the title, with `S2 · E5` for episodes, then the result, one line of explanation and the local path. Clicking a row opens the title.
- At the end, show "1,480 files checked, 3 problems", with separate counts for warnings and files not fully checked. Only say "No problems found" if every file was fully checked. After a cancel, say how many were checked.
- **Check file** shows its result in the same panel, with the video and audio format. It goes on `movie.slint` and on each episode row in `show.slint`.
- One check runs at a time. While one is running, the other check buttons are disabled.
- If ffmpeg isn't installed, the panel says so and shows the install command.

### 6. Package

- Add `/usr/bin/ffmpeg` and `/usr/bin/ffprobe` to the RPM's requirements, so either Fedora's or RPM Fusion's version satisfies them. Check on the Fedora box that `cargo generate-rpm` accepts paths there.
- Add the RPM Fusion step to `releases/INSTALL_FEDORA.md`.

## Tests

- **Paths:** with and without a Plex prefix, a trailing slash, `movies` against `movies-4k`, nested mappings, and `..`.
- **`judge`:** every row in the results table, long audio, no stated length, a missing decoder, and a zero exit code with errors.
- **Real files:** make a short clip with ffmpeg during the test, then damage it as in the table above. Skip these with a clear message if ffmpeg isn't installed.
- **Plex:** a mock server with more than 500 items, a title with two versions, and `exists`/`accessible` present, false and absent.
- `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` must pass.

### Checks on your machine

Use copies, not your originals.

1. Run **Check file** on something that plays. It should pass.
2. In a test folder mapped to a test library, add a copy of a movie, scan it, then shorten the copy with `truncate`. It should say "Cut short".
3. Remove read permission from the copy. It should say "Can't be opened".
4. Run **Check files** on your smallest library while something is playing. Playback should stay smooth. Note how long it takes, because the time for your library hasn't been measured.
5. Run it on a file that has failed for you, if you still have one. This is the test that matters most.

## Delivery

One pull request into `development`, after 0.2.5 is merged, as version 0.2.6. Both change `client.rs`, `library/mod.rs` and `app.slint`, so building them at the same time would cause merge conflicts. If you want this one first, the paging from section 3 of the fixes moves here.

## Not in this work

- Scheduled or automatic checks, including after a download
- Repairing, converting, deleting or downloading files again
- Predicting whether a certain TV or phone can play a file
- Files on the SFTP server
