# File health check: build spec

Status: **draft for Jason's review**. No code has been changed.

Sometimes a movie or episode just spins when you start it, with no error. This adds a **Check** button for that one title. It looks at the file and at what Plex is doing with it, and says what it finds in plain words. It never runs by itself, and it never changes, moves or deletes a file.

Read it alongside `docs/BUILD.md`. It is based on 0.2.4 (commit `537e98e`) and is meant to be built after `docs/FIXES-0.2.5.md`, which is on branch `claude/project-thread-p3a1yi`.

**Changed on 2026-12-22, after Jason's reply:** the whole-library check is gone, and the check now also looks for reasons a healthy file might spin.

## What you get

- **Check** on a movie's page and on each episode row.
- **Check show** on a show's page. It runs the quick file tests on every episode of that show and lists the ones with a problem.

**Press Check while the title is spinning.** That's when it can tell you the most, because it can see the stream. It also works when nothing is playing, but then it can only test the file.

A spinning stream with no error has several possible causes, and a damaged file is only one of them:

| Cause | How Check looks for it | What it would say |
| --- | --- | --- |
| Plex is converting the video too slowly | Reads the live stream's conversion speed | "Plex is converting this for Living Room TV at 0.6x. It needs at least 1x to keep up." |
| Something forces a conversion | Reads what Plex is converting: video, audio or subtitles | "Plex is converting the video. This stream has picture-based subtitles on, so try turning them off." |
| The disk is slow to answer, perhaps asleep | Times the first read | "The disk took 9 seconds to answer." |
| Plex can't read the file | Asks Plex, then asks it for the first 1 MB | "Plex can't open this file, but this app can. Check its permissions." |
| The file is missing, cut short or damaged | Tests the file directly | "The file stops at 1:12:04 of 2:01:30. Download it again." |
| The stream never got going | Looks for the stream in Plex | "Plex isn't showing a stream for this title." |
| The device or its network | Can't be seen from here | "The file is healthy and Plex isn't struggling. Try another device." |

The last one is worked out by ruling the others out, so it is worded as a suggestion.

## Can the app read the files?

Yes, going by `docs/BUILD.md`: Plex runs in Docker on the Fedora box, and the app runs on Fedora with downloads landing straight in the Plex folders. The app can open the files itself, without going through SFTP.

Plex reports paths as its container sees them, such as `/data/movies/…`. The folder mappings in Settings already hold both sides, so the app can turn that back into `/mnt/media/movies/…`. Without a mapping, the app can still run the Plex tests, but not the file tests. It says so and links to Settings.

## Decisions for you

Each has a default, which is what gets built unless you change it here.

- [ ] **A. Check show.** Default: include it. Drop it if one episode at a time is enough.
- [ ] **B. Reading the whole file.** Default: a separate **Check whole file** button in the result, not automatic. It takes longer and uses the processor, which could make a struggling stream worse. The quick tests can miss a small damaged spot.
- [ ] **C. The tool that reads the video.** Default: use `ffmpeg` and `ffprobe`, installed as a requirement of the RPM. Fedora's own `ffmpeg-free` has no built-in H.264 or HEVC decoder, so you need the RPM Fusion version for a complete check: `sudo dnf swap ffmpeg-free ffmpeg --allowerasing`, with RPM Fusion turned on.

**The example to solve:** in December 2026 a lot of Christmas titles spun, including *A Charlie Brown Christmas* and *Bad Santa*. Several failing together suggests something they share, such as the drive, the format, the subtitles or where they came from, rather than separate damaged files. That's a guess until they're checked. It's also why each result shows those details and can be copied, so two titles can be compared.

**Still unknown:** whether it spins on every device, and whether the same title plays on a second try. The same title failing everywhere points to the file. Working on a second try points to the disk or the conversion.

## What Check does

### 1. The live stream

This goes first, so the file tests don't slow down the stream being looked at.

1. Look in `/status/sessions` for this title. For an episode, match the episode, not the show.
2. If it's there, read it every 3 seconds for 15 seconds, and show the device, the player state, and whether video, audio and subtitles are each played as they are or converted.
3. If Plex is converting, show the speed and whether the graphics hardware is used. Call it too slow only if the speed stays under 1.0 and Plex hasn't paused the conversion itself (`throttled`).
4. If it isn't there, say so, and suggest starting the title and pressing **Check again** while it spins.

**Verify live:** what Plex reports while a stream is spinning. The field names come from python-plexapi 4.18.3. No live server was used.

### 2. Can Plex reach the file?

1. Request the item with `checkFiles=1` and read `exists` and `accessible` on each `Part`. If Plex leaves these out, treat them as unknown, not as a problem. **Verify live.**
2. Ask Plex for the first 1 MB of the file through the part's `key`, with a `Range` header, and time it. Stop reading after 1 MB even if Plex ignores the range. This doesn't start playback or mark anything watched.

### 3. The file

1. **Find it.** Turn the Plex path into a local path. Check that it exists, is a regular file, isn't empty, and opens for reading.
2. **Time the disk.** Time the first 1 MB, before anything else touches the file. Over 3 seconds is reported as slow. A fast answer proves little, because the disk may have been woken already or the data may be in memory.
3. **Read the header** with `ffprobe`. It must open and contain a real video track. Cover art doesn't count.
4. **Read the end.** From 30 seconds before the stated end, find the last packet of any track. If it's more than 5 seconds early, the file is cut short. If the file states no length, skip this and say so.
5. **Decode samples.** Decode 5 seconds of video and audio at 5%, 50% and 90% of the video. No frames from a sample is damage, unless the video track ends before that point. Errors with frames still coming out is a warning.

**Check whole file** decodes everything instead of the samples. Decoder errors are "Damaged" when the output stops early, and a warning when it reaches the end.

**Check show** runs only this part, one episode at a time, without timing the disk.

### 4. What could make it hard to play

These are shown as notes, never as faults, because it depends on the device:

- HEVC, AV1, 10-bit, HDR or Dolby Vision video, with the resolution and bitrate
- DTS or TrueHD audio
- picture-based subtitles (PGS or VOBSUB), which often make Plex convert the whole video
- an MP4 with its index at the end, which can be slower to start

### Why the file needs several tests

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

- Add `exists` and `accessible` (both `Option<bool>`) and `key` to `Part` in `wire.rs` and to `MediaFileInfo`. Accept `true`, `1` and `"1"`.
- Add `item_with_file_check(rating_key)`, which adds `checkFiles=1`, and `read_part_start(key)` for the 1 MB test.
- Add `playback_status(rating_key)`, which reads `/status/sessions` and returns the player state, the decision for each track, and `speed`, `throttled` and the hardware fields from `TranscodeSession`. Keep it apart from `now_playing`, which reports any state except paused as playing and is used by Home.
- For **Check show**, list the episodes with `/library/metadata/{id}/allLeaves`, in pages of 500.
- Check **every** file of a title. The detail pages show only the first, but a title can have several versions or parts. If a stream is live, say which file it uses when Plex reports it.

### 3. The checker: new `crates/hub-core/src/health.rs`

- `check_title(target, cancel)` and `check_show(…)` send each finding over a channel as it arrives, so the panel fills in step by step.
- Keep the judgement in plain functions, so they can be tested without ffmpeg or Plex: `judge_file(probe, last_packet, samples)` and `judge_stream(samples_of_playback_status)`.
- Find the MP4 index by reading the order of the top-level boxes: `moov` after `mdat` means it's at the end.
- Commands, where `P` is the local path and `T` a time in seconds:

  ```text
  ffprobe -v error -show_entries format=duration,bit_rate:stream=index,codec_type,codec_name,duration,width,height,pix_fmt,color_transfer:stream_disposition=attached_pic -of json file:P
  ffprobe -v error -read_intervals T% -show_entries packet=stream_index,pts_time,duration_time -of json file:P
  ffmpeg -nostdin -v error -ss T -i file:P -t 5 -map 0:V:0 -map 0:a? -f null -progress pipe:1 -
  ```

- **Check whole file** drops `-ss` and `-t`. The capital `V` skips cover art.
- Pass arguments as a list, never through a shell. `file:` keeps odd file names from being read as options or web addresses.
- Add tokio's `process` feature. Start each command with `kill_on_drop(true)`, and read its output as it runs, keeping only the last 4 KB of error text.
- Time limits: 60 seconds for each quick command. For the whole file, stop if progress doesn't move for 60 seconds. A timeout is "Not fully checked".
- Check one file at a time, with ffmpeg run through `nice -n 19`, so playback and downloads come first.
- Note the size and modified time before and after. If they changed, report "Not fully checked: the file changed during the check".
- MKV often gives no length for the video track. Then, if the 90% sample has no frames, try again at 75% before calling it damage.
- If ffmpeg has no decoder for a format, skip the decoding and report "Not fully checked: this ffmpeg can't decode HEVC". Never call that damage.

### 4. A drive that isn't connected

If a file is missing, look at its mapped folder first. If that is missing, unreadable or empty, say "`/mnt/media/movies` isn't available. Is the drive connected?" instead of calling the file missing. **Check show** stops there.

### 5. Screen: `crates/app`

- New `src/library/health.rs` and `ui/library/health.slint`.
- **Check** opens a panel with three parts, **Stream**, **Plex** and **File**, each filling in as its tests finish. The most likely cause goes at the top in one sentence, with what to try.
- If several things are wrong, a missing, unreadable or damaged file comes first, then a slow conversion, then a slow disk.
- If nothing is wrong, say what was tested: "The file passed the quick tests and Plex can read it." Don't say it will play.
- Always show the details that titles might share: folder and drive, date added, container, video, audio and subtitle formats, bitrate, and the time of the first read.
- **Copy result** copies it all as plain text, with the Plex token and server address left out, so two titles can be compared side by side.
- Buttons in the panel: **Check again**, **Check whole file**, **Copy result** and **Cancel**. Closing the panel cancels the check.
- **Check show** lists each episode with a problem, such as `S2 · E5`, with progress ("14 of 62"). Clicking one runs **Check** on it.
- One check runs at a time. Ignore results that come back for an earlier title.
- If ffmpeg isn't installed, run everything else and show the install command under **File**.

### 6. Package

- Add `/usr/bin/ffmpeg` and `/usr/bin/ffprobe` to the RPM's requirements, so either Fedora's or RPM Fusion's version satisfies them. Check on the Fedora box that `cargo generate-rpm` accepts paths there.
- Add the RPM Fusion step to `releases/INSTALL_FEDORA.md`.

## Tests

- **Paths:** with and without a Plex prefix, a trailing slash, `movies` against `movies-4k`, nested mappings, and `..`.
- **`judge_file`:** every row in the damage table, long audio, no stated length, a missing decoder, and a zero exit code with errors.
- **`judge_stream`:** speed under 1.0, under 1.0 but throttled, one slow reading among fast ones, nothing converted, and no stream.
- **Real files:** make a short clip with ffmpeg during the test, then damage it as in the table above. Skip these with a clear message if ffmpeg isn't installed.
- **Plex:** a mock server with a title with two versions, `exists`/`accessible` present, false and absent, a server that ignores `Range`, and a live stream with and without a `TranscodeSession`.
- `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` must pass.

### Checks on your machine

Use copies, not your originals.

1. **The one that matters most:** next time something spins, open that title and press **Check** before stopping it. Do it for *A Charlie Brown Christmas* and *Bad Santa*, and compare the two results with a title that plays.
2. Run **Check** on something that plays well, while it's playing. It should find no fault, and playback should stay smooth.
3. Play something with a low quality setting, so Plex has to convert it. Check should say so and show a speed.
4. In a test folder mapped to a test library, add a copy of a movie, scan it, then shorten the copy with `truncate`. It should say the file is cut short.
5. Remove read permission from the copy. It should say the file can't be opened.
6. Run **Check show** on a show with a few seasons.

## Delivery

One pull request into `development`, after 0.2.5 is merged, as version 0.2.6. Both change `client.rs`, `library/mod.rs` and `app.slint`, so building them at the same time would cause merge conflicts. This work doesn't need anything from 0.2.5, so it can go first if you prefer.

## Not in this work

- Checking a whole library
- Scheduled or automatic checks, including after a download
- Repairing, converting, deleting or downloading files again
- Predicting whether a certain TV or phone can play a file
- Testing the network between Plex and the device
- Reading Plex's own log files
- Files on the SFTP server
