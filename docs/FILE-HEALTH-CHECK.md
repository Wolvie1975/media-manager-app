# File health check: build spec

Status: **draft for Jason's review**. No code has been changed.

Sometimes a movie or episode just spins when you start it, with no error. This adds a **Check** button for that one title. It looks at the file and at what Plex is doing with it, and says what it finds in plain words. It never runs by itself, and it never changes, moves or deletes a file.

Read it alongside `docs/BUILD.md`. It is based on 0.2.4 (commit `537e98e`) and is meant to be built after `docs/FIXES-0.2.5.md`, which is on branch `claude/project-thread-p3a1yi`.

**Changed on 2026-12-22, after Jason's replies:**

- The whole-library check is gone. This is for one movie or show.
- The check also looks for reasons a healthy file might spin.
- It tests playing at home and away from home. Titles spin **mostly away**, so the away test comes first and gets built first.
- **Transcoder errors have been showing up**, so a conversion that fails outright is now the leading suspect. The check shows Plex's own error.
- Upload speed is about 600 to 800, taken as Mbps. That's far more than one stream needs, so it's an unlikely cause.

## What you get

- **Check** on a movie's page and on each episode row.
- **Check show** on a show's page. It runs the quick file tests on every episode of that show and lists the ones with a problem.

Each check gives two answers:

- **Away from home:** can Plex convert this title fast enough at a lower, remote-style quality? The app asks Plex to do a real conversion for up to 30 seconds and times it.
- **At home:** can Plex hand over the original file fast enough, and is the file healthy?

**Press Check while the title is spinning.** That's when it can tell you the most, because it can see the stream. It also works when nothing is playing, but then it can only test the file.

A spinning stream with no error has several possible causes, and a damaged file is only one of them:

| Cause | How Check looks for it | What it would say |
| --- | --- | --- |
| Plex's converter fails | Runs a real conversion and reads Plex's error | "Plex couldn't convert this: no space left in its conversion folder." |
| The player accepts the file but can't play it | Watches whether a direct play stream moves past 0:00 | "Plex is sending the original file, but the player isn't starting. Try a lower quality, so Plex converts it." |
| Plex is converting the video too slowly | Reads the live stream's conversion speed | "Plex is converting this for Living Room TV at 0.6x. It needs at least 1x to keep up." |
| Plex takes too long to start converting | Times the first piece of video in the away test | "Away from home, the first video took 14 seconds to arrive." |
| The stream is going through Plex Relay | Reads the live stream's connection | "This stream is going through Plex Relay, which is limited to 2 Mbps." |
| Something forces a conversion | Reads what Plex is converting: video, audio or subtitles | "Plex is converting the video. This stream has picture-based subtitles on, so try turning them off." |
| The disk is slow to answer, perhaps asleep | Times the first read | "The disk took 9 seconds to answer." |
| Plex can't read the file | Asks Plex, then asks it for the start of the file | "Plex can't open this file, but this app can. Check its permissions." |
| The file is missing, cut short or damaged | Tests the file directly | "The file stops at 1:12:04 of 2:01:30. Download it again." |
| The stream never got going | Looks for the stream in Plex | "Plex isn't showing a stream for this title." |
| Your upload speed, the internet connection or the device | Can't be tested from here | "Plex converts this fast enough and the file is healthy, so look at Plex Relay, the connection or the device." |

The last one is worked out by ruling the others out, so it is worded as a suggestion.

## What the away test can and can't show

Plex's API lets the app say a stream is for a remote connection (`location=wan`) and set a bitrate limit, so the app can ask for the same kind of conversion while you're at home.

- **It can show** what Plex decides to convert, how long the first video takes to arrive, and whether the conversion keeps ahead of playback.
- **It always asks for a conversion,** so it can pass on a title that sticks when the player asks for the original. Checking while it spins is the only way to see that.
- **It can't show** your real upload speed, the connection where you are, Plex Relay, or how your phone or TV behaves. A pass means "it's probably not the conversion", not "it will play away from home".
- **Away doesn't always mean converting.** Plex can send the original file to a remote device if the quality setting, the server's limit and the connection allow it. It converts when one of those is too low, or when the device can't play the format.

Three settings can cause spinning only when you're away. The app can't test them, so the result names them when the away test passes:

- **Plex Relay.** Plex falls back to it when a device can't connect to the server directly, and [limits it to 2 Mbps](https://support.plex.tv/articles/216766168-accessing-a-server-through-relay/).
- **Remote quality** in the Plex app on the device. If it's higher than the connection where you are can handle, the stream can't keep up.
- **Limit remote stream bitrate** and **Internet upload speed** under [Remote Access](https://support.plex.tv/articles/200289506-remote-access/) on the server.

## Can the app read the files?

Yes, going by `docs/BUILD.md`: Plex runs in Docker on the Fedora box, and the app runs on Fedora with downloads landing straight in the Plex folders. The app can open the files itself, without going through SFTP.

Plex reports paths as its container sees them, such as `/data/movies/…`. The folder mappings in Settings already hold both sides, so the app can turn that back into `/mnt/media/movies/…`. Without a mapping, the app can still run the Plex tests, but not the file tests. It says so and links to Settings.

## Decisions for you

Each has a default, which is what gets built unless you change it here.

- [ ] **A. Check show.** Default: include it. Drop it if one episode at a time is enough.
- [ ] **B. Reading the whole file.** Default: a separate **Check whole file** button in the result, not automatic. It takes longer and uses the processor, which could make a struggling stream worse. The quick tests can miss a small damaged spot.
- [ ] **C. The tool that reads the video.** Default: use `ffmpeg` and `ffprobe`, installed as a requirement of the RPM. Fedora's own `ffmpeg-free` has no built-in H.264 or HEVC decoder, so you need the RPM Fusion version for a complete check: `sudo dnf swap ffmpeg-free ffmpeg --allowerasing`, with RPM Fusion turned on.

- [ ] **D. Quality for the away test.** Default: 4 Mbps at 720p, with a choice of 2 Mbps (like Plex Relay) or 8 Mbps at 1080p. Best is whatever your device uses when you're away.
- [ ] **E. The away test while someone is watching.** Default: don't start it by itself, because it uses the server's processor. Show a **Run away test** button instead.

**The example to solve:** in December 2026 a lot of Christmas titles spun, including *A Charlie Brown Christmas* and *Bad Santa*, mostly away from home. Several failing together suggests something they share, such as the drive, the format, the subtitles or where they came from, rather than separate damaged files. That's a guess until they're checked. It's also why each result shows those details and can be copied, so two titles can be compared.

Jason's screenshot of *A Charlie Brown Christmas* shows it stuck at 0:00 with no error text, labelled **480p MPEG4** video and **AC3 stereo** audio. MPEG4 here is the older format used by DivX and Xvid files. Many players can't play it directly, so Plex has to convert it. At 480p that's light work, so a conversion that fails is more likely than one that's slow.

**Ruled out:** hardware acceleration. Forum reports describe the same kind of file failing with it on, but it was already off in Plex when this title failed.

**Working:** a newer movie played in the same phone app, so the trouble seems tied to certain files. It isn't known whether Plex had to convert that movie.

**Found on 2026-12-23, from Plex's log.** These are two different problems:

1. *A Charlie Brown Christmas* (XviD video and AC3 audio in an AVI) **never gets converted**. The phone app said it could play the file, Plex answered "Direct play OK" both at home and away, and the player then stuck at 0:00. Being away isn't the cause for this title. At a low quality setting, which makes Plex convert it, it played on the same phone. Jason has 738 AVI files, so others may do the same.
2. *Bad Santa* (H.264 and AAC in an MP4) **failed to convert** on 22 December in a stream limited to 1.5 Mbps, with `Unknown decoder 'aac'` and `Decoder not found`. After Plex's `Codecs` folder was reset it played on the phone, but the log shows no conversion since then, so it was most likely sent as it is. Converting has since worked for *A Charlie Brown Christmas*, but AAC audio hasn't been retested.

The file tests would probably have passed both titles, and a server-side test alone would have passed the first. That's why the check has to watch whether the stream really moves.

**Still unknown:** which device and quality setting is used away from home, and whether those streams go through Plex Relay.

## What Check does

### 1. The live stream

This goes first, so the file tests don't slow down the stream being looked at.

1. Look in `/status/sessions` for this title. For an episode, match the episode, not the show.
2. If it's there, read it every 3 seconds for 15 seconds, and show the device, the player state, and whether video, audio and subtitles are each played as they are or converted.
3. If Plex is converting, show the speed and whether the graphics hardware is used. Call it too slow only if the speed stays under 1.0 and Plex hasn't paused the conversion itself (`throttled`).
4. **Watch the position.** If Plex is sending the original file and the position hasn't moved in the 15 seconds, while the player says it's playing or buffering, report that the player accepted the file but isn't starting. Don't report it for a paused stream. If the disk or Plex was slow to deliver the file, report that instead.
5. Show whether the stream is local or remote, its bandwidth, and whether it goes through Plex Relay, when Plex reports them.
6. If it isn't there, say so, and suggest starting the title and pressing **Check again** while it spins.

**Verify live:** what Plex reports while a stream is spinning. The field names come from python-plexapi 4.18.3. No live server was used.

### 2. Away from home

1. **Ask what Plex would do.** Call `/video/:/transcode/universal/decision` with `location=wan`, the chosen `maxVideoBitrate` and `videoResolution`, `directPlay=0`, `directStream=1` and `protocol=hls`. This starts nothing. Show whether video, audio and subtitles would each be converted. If Plex refuses, show its reason.
2. **Do it for real.** Start the same request with `start.m3u8`, using its own session ID, and download the pieces as they appear. Throw them away; nothing is saved by the app. Stop after 60 seconds of video or 30 seconds of waiting, whichever comes first.
3. **Judge it.** Report the time to the first piece and the speed, which is seconds of video received per second of waiting, counted from the first piece.

   | Speed | Result |
   | --- | --- |
   | 1.3 or more | Keeps up. This is [Plex's own guide figure](https://support.plex.tv/articles/201575036-why-is-my-video-stream-buffering/) |
   | 1.0 to 1.3 | Borderline |
   | Under 1.0 | Too slow. It will stop and spin |
   | Nothing arrives in 30 seconds | Conversion didn't start. Matches spinning with no error |

   A first piece that takes more than 10 seconds is also reported as slow to start. That limit is a guess to adjust after trying it.
4. **Try without subtitles.** If it was too slow and picture-based subtitles were burned in, run it once more with `subtitles=none`. If that keeps up, the subtitles are the cause.
5. **If it fails, find out why.** See "Plex's transcoder error" below.
6. **Check for Relay.** Read `mappingState` and `mappingErrorMessage` from `/myplex/account` and show whether Plex thinks remote access is working. If it isn't, streams away from home probably use Relay. Only a live stream shows for certain, through `relayed` on its player. **Verify live.**
7. **Always stop it.** Tell Plex to stop that session when the test ends, fails, is cancelled or the app closes. Stop only the session this test started.

While it runs, the test uses the server's processor and may show on the Plex dashboard. It never reports playback progress, so nothing should be marked watched or added to Continue Watching.

**Verify live:** that `location=wan` gives the same decision as a real remote device, that the stop call works, and that watched state doesn't change. The request fields come from the published Plex API description, in `plex-api-client` 0.36.4. The stop call isn't in it, so it needs checking first. The app isn't your phone or TV, so Plex may choose differently for those.

#### Plex's transcoder error

Plex's apps often show only "Conversion failed", or just spin. Show the most specific of these:

1. The decision reply's `generalDecisionText` and `transcodeDecisionText`, and the body of any failed request.
2. `error` on the title's entry in `/transcode/sessions` while the test runs.
3. The server log. After a failure, download `/diagnostics/logs`, keep only the lines from the time of the test about converting, and match them to a cause:

| Log text | Say |
| --- | --- |
| `No space left on device` | The conversion folder is full. Free up space on its drive |
| `Permission denied` | Plex can't write to its conversion folder, or can't use the graphics hardware |
| `Unknown decoder`, `Decoder not found` | Plex is missing a decoder it needs, and names it. The file is probably fine. Make Plex download its decoders again: stop Plex, rename its `Codecs` folder, start Plex |
| `could not set executable bit`, `Decoder install failed`, `failed to extract zip` | Plex couldn't install a decoder. Check that its config folder allows running programs |
| `EAE timeout` | Plex's Dolby audio decoder isn't running. Titles with Dolby Digital Plus or TrueHD audio are affected |
| `No support for codec mpeg4`, `Failed setup for format vaapi` | The graphics hardware can't read this older format. Turn off hardware acceleration in Plex to compare, or replace the file with an H.264 version |
| Any other `vaapi`, `qsv` or `nvenc` error | The graphics hardware failed. Try with hardware acceleration off |
| `Invalid data found when processing input` | The file or a subtitle file is damaged. Look at the file tests |
| Anything else | Show the line as it is |

- The log file holds tokens and addresses. Keep it in memory, never save it, and remove tokens and IP addresses from anything shown or copied.
- Read the log as bytes. Jason's contains some that aren't text, which made a plain text search stop early.
- Look for the cause above the last line. The final message is often only "The transcoder process crashed", while the reason is a few lines earlier.
- If the log can't be read, say so and show what else is known.
- The rest are common ffmpeg and system messages. `Unknown decoder` was seen on Jason's server. The other decoder, `EAE` and `mpeg4` rows come from Plex forum reports. **Verify live** against the real error.
- **Is it this title or every title?** If the test fails, offer **Try another title**, which runs the same test on one you pick. If both fail, the server's converter is the problem, not the file.

### 3. At home: can Plex reach the file?

1. Request the item with `checkFiles=1` and read `exists` and `accessible` on each `Part`. If Plex leaves these out, treat them as unknown, not as a problem. **Verify live.**
2. Ask Plex for the first 1 MB of the file through the part's `key`, with a `Range` header, and time it. Stop reading after 1 MB even if Plex ignores the range.
3. Then read for up to 10 seconds and compare the speed with the file's bitrate. Under 1.5 times the bitrate is too slow for direct play. This doesn't start playback or mark anything watched.

### 4. At home: the file

1. **Find it.** Turn the Plex path into a local path. Check that it exists, is a regular file, isn't empty, and opens for reading.
2. **Time the disk.** Time the first 1 MB, before anything else touches the file. Over 3 seconds is reported as slow. A fast answer proves little, because the disk may have been woken already or the data may be in memory.
3. **Read the header** with `ffprobe`. It must open and contain a real video track. Cover art doesn't count.
4. **Read the end.** From 30 seconds before the stated end, find the last packet of any track. If it's more than 5 seconds early, the file is cut short. If the file states no length, skip this and say so.
5. **Decode samples.** Decode 5 seconds of video and audio at 5%, 50% and 90% of the video. No frames from a sample is damage, unless the video track ends before that point. Errors with frames still coming out is a warning.

**Check whole file** decodes everything instead of the samples. Decoder errors are "Damaged" when the output stops early, and a warning when it reaches the end.

**Check show** runs only this part, one episode at a time, without timing the disk.

### 5. What could make it hard to play

These are shown as notes, never as faults, because it depends on the device:

- MPEG-4 (DivX or Xvid), MPEG-2 or VC-1 video, or an AVI file. These are older formats. Many players need them converted, and some say they can play them and then stick. For these, never give a plain pass. Say "Plex can read this file, but your player may not be able to play it", and suggest a lower quality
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
- A healthy file whose audio ran 30 seconds past its video gave no frames at 90%. That's why the end test looks at every track, and the samples use the video track's own length.

## Build

### 1. Paths: `crates/hub-core/src/config.rs`

- Add `LibraryMapping::to_local_path(&self, plex_path: &str) -> Option<PathBuf>`, the reverse of `translate_path`. With no Plex prefix, both sides are the same path.
- Match whole folder names, so `/data/movies` doesn't match `/data/movies-4k`. Refuse paths containing `..`.
- Look only at mappings for the same library, and use the longest match.

### 2. Plex: `crates/plex`

- Add `exists` and `accessible` (both `Option<bool>`) and `key` to `Part` in `wire.rs` and to `MediaFileInfo`. Accept `true`, `1` and `"1"`.
- Add `item_with_file_check(rating_key)`, which adds `checkFiles=1`, and `read_part(key, limit)` for the reading test. It needs its own time limit, because the shared client stops every request after 20 seconds.
- Add `playback_status(rating_key)`, which reads `/status/sessions` and returns the player state, the decision for each track, and `speed`, `throttled` and the hardware fields from `TranscodeSession`. Also read `location` and `bandwidth` from `Session`, and whether the player is local or relayed. Keep it apart from `now_playing`, which reports any state except paused as playing and is used by Home.
- Add `remote_access_state()`, `transcode_sessions()` and `server_log_lines(since)`. The log comes as a zip, so this needs a small zip crate. Limit the download to 100 MB.
- Add `remote_decision(…)`, `start_remote_test(…)` and `stop_remote_test(session)` for the away test. Each run gets a new session ID.
- For **Check show**, list the episodes with `/library/metadata/{id}/allLeaves`, in pages of 500.
- Check **every** file of a title. The detail pages show only the first, but a title can have several versions or parts. If a stream is live, say which file it uses when Plex reports it.

### 3. The checker: new `crates/hub-core/src/health.rs`

- `check_title(target, cancel)` and `check_show(…)` send each finding over a channel as it arrives, so the panel fills in step by step.
- Keep the judgement in plain functions, so they can be tested without ffmpeg or Plex: `judge_file(probe, last_packet, samples)`, `judge_stream(samples_of_playback_status)` and `judge_remote(piece_times)`.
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
- **Check** opens a panel with three parts, **Playing now**, **Away from home** and **At home**, each filling in as its tests finish. The most likely cause goes at the top in one sentence, with what to try.
- If several things are wrong, a failed conversion comes first when the file is healthy. Otherwise a missing, unreadable or damaged file comes first, then a slow conversion, then a slow disk. If only the away test fails, say so: "This should play at home, but Plex can't convert it fast enough for away."
- If nothing is wrong, say what was tested: "The file passed the quick tests, and Plex converted it at 2.4x." Then name the three settings above. Don't say it will play.
- Always show the details that titles might share: folder and drive, date added, container, video, audio and subtitle formats, bitrate, and the time of the first read.
- **Copy result** copies it all as plain text, with the Plex token and server address left out, so two titles can be compared side by side.
- Buttons in the panel: **Check again**, **Check whole file**, **Copy result** and **Cancel**. Closing the panel cancels the check.
- **Check show** lists each episode with a problem, such as `S2 · E5`, with progress ("14 of 62"). Clicking one runs **Check** on it.
- One check runs at a time. Ignore results that come back for an earlier title.
- If ffmpeg isn't installed, run everything else and show the install command under **At home**.

### 6. Package

- Add `/usr/bin/ffmpeg` and `/usr/bin/ffprobe` to the RPM's requirements, so either Fedora's or RPM Fusion's version satisfies them. Check on the Fedora box that `cargo generate-rpm` accepts paths there.
- Add the RPM Fusion step to `releases/INSTALL_FEDORA.md`.

## Tests

- **Paths:** with and without a Plex prefix, a trailing slash, `movies` against `movies-4k`, nested mappings, and `..`.
- **`judge_file`:** every row in the damage table, long audio, no stated length, a missing decoder, and a zero exit code with errors.
- **`judge_stream`:** speed under 1.0, under 1.0 but throttled, one slow reading among fast ones, nothing converted, no stream, a direct play stream stuck at 0:00, the same but paused, and one that starts late.
- **`judge_remote`:** fast, borderline, slow, a late first piece, nothing arriving, a refusal, and a title too short to give 60 seconds.
- **Transcoder errors:** each row in the error table, the real *Bad Santa* lines, a log with bytes that aren't text, an unknown error, no log access, and a check that tokens and addresses are removed.
- **Away test:** a mock server that serves pieces slowly, quickly or never. Check that stop is called once, for the right session, after success, failure and cancel.
- **Real files:** make a short clip with ffmpeg during the test, then damage it as in the table above. Skip these with a clear message if ffmpeg isn't installed.
- **Plex:** a mock server with a title with two versions, `exists`/`accessible` present, false and absent, a server that ignores `Range`, and a live stream with and without a `TranscodeSession`.
- `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` must pass.

### Checks on your machine

Use copies, not your originals.

1. **The one that matters most:** next time something spins, open that title and press **Check** before stopping it. Do it for *A Charlie Brown Christmas* and *Bad Santa*, and compare the two results with a title that plays.
2. Compare the away test with the real thing: set a device to mobile data and the same quality, and play the same title. Plex should convert the same tracks.
3. After an away test, check that nothing is left on the Plex dashboard, and that the title's watched state and Continue Watching haven't changed.
4. Run **Check** on something that plays well, while it's playing. It should find no fault, and playback should stay smooth.
5. Play something with a low quality setting, so Plex has to convert it. Check should say so and show a speed.
6. In a test folder mapped to a test library, add a copy of a movie, scan it, then shorten the copy with `truncate`. It should say the file is cut short.
7. Remove read permission from the copy. It should say the file can't be opened.
8. Run **Check show** on a show with a few seasons.

## Delivery

Build it in two commits, so the part that matters most can be tried first:

1. **Playing now** and **Away from home**. These need no ffmpeg and no folder mappings.
2. **At home**, **Check show**, and the ffmpeg requirement.

One pull request into `development`, after 0.2.5 is merged, as version 0.2.6. Both change `client.rs`, `library/mod.rs` and `app.slint`, so building them at the same time would cause merge conflicts. This work doesn't need anything from 0.2.5, so it can go first if you prefer.

## Not in this work

- Checking a whole library
- Scheduled or automatic checks, including after a download
- Repairing, converting, deleting or downloading files again
- Predicting whether a certain TV or phone can play a file
- Testing your upload speed, or the network between Plex and the device
- Changing any Plex setting
- Fixing Plex's setup or its Docker container
- Files on the SFTP server
