# AGENTS.md

Guidance for people and AI agents working on **zyan**, the band's desktop workbench. Read this before changing code. [README.md](README.md) describes the product; this file describes how the code works and how to change it safely.

## What this is

A macOS (Apple Silicon) desktop app written entirely in Rust: a [GPUI](https://www.gpui.rs) UI (Zed's framework, through the `gpui-kit` component library) around an engine that renders with wgpu and decodes with ffmpeg. There is no webview and no JavaScript. Right now it contains one tool, the **Video Style Generator**: it restyles a video into the band's soft, gooey, high-contrast look and exports an MP4. The intent is for this to grow into a single workbench (a reel editor on the brand template, social posts, covers), so keep new work modular and keep what is shared (brand, UI, storage, i18n, decoding, rendering) separate from what belongs to one tool.

Brand reference: black soft "blob" type on periwinkle `#7B8CFF`; the app UI is dark gray (`#1c1c1f` stage, `#0d0d0f` panels) with the same periwinkle accent (`crates/app/src/theme.rs`). There are no written brand guidelines in the repo yet.

History: the app started as Electron, became Tauri plus React with a WebGL preview and a native export port, and was then rewritten in GPUI. The Tauri version is on branch `feature/tauri` (commit `222ddc8`). The old "two renderers must stay in sync" rule, the WebGL renderer and the parity tooling are gone: there is one renderer now.

## Commands

| Command | Does |
| --- | --- |
| `scripts/fetch-ffmpeg.sh` | Downloads the pinned ffmpeg binary into `binaries/` (checksum-verified). Needed for export and the preset thumbnails |
| `cargo run --release -p zyan [-- clip.mp4]` | Runs the app, optionally with a video loaded |
| `cargo test -p zyan-engine` | Unit tests for the crop and trim maths |
| `cargo clippy --workspace --all-targets` | Lint; keep it clean (one harmless linker warning about QTKit comes from the static ffmpeg) |
| `cargo run --release -p zyan-engine --example export -- in.mp4 /abs/out.mp4 [short side] [params.json] [edit.json]` | Headless export, for testing without the UI |
| `scripts/bundle.sh` | `release/zyan.app` and an unsigned, ad-hoc signed `.dmg` with ffmpeg inside |

Needs Rust 1.100+ and macOS 15+. The first build compiles ffmpeg (static, LGPL, via `ffmpeg-next`'s `build` feature, about 3 minutes per profile) and GPUI (about 3 minutes); expect a command run in the foreground to time out, so use background runs.

There is no UI test suite, only unit tests for the crop and trim maths. See "Verifying changes" below.

## Architecture

```
crates/engine/   no UI code; everything the tools share
  src/render.rs, render.wgsl   the look, rendered with wgpu (preview and export)
  src/decoder.rs     seekable in-process video decoder (ffmpeg libraries), crops in the preview
  src/edit.rs        trim range and crop (format, centre, zoom): the one model preview and export read
  src/audio.rs       audio decoder (stereo f32 at a given rate)
  src/ffmpeg.rs      the ffmpeg binary: path, probe, decoder/encoder command lines, still frames
  src/export.rs      the export job: ffmpeg pipes, render loop, progress, cancel, quality and encoder (x264 crf, or VideoToolbox)
  src/still.rs       one frame as a PNG/JPEG: runs 1.5 s of lead-in through the look so trails and smoothing match the preview
  src/styles.rs      per-style controls, defaults and built-in presets
  src/presetfile.rs  look presets as `.zyan` files: write, and read (also bare settings JSON and presets.json lists), values clamped to the sliders' ranges
  src/storage.rs     persisted JSON stores
  examples/export.rs headless export CLI
crates/app/      the GPUI app (binary `zyan`)
  src/main.rs        window, key bindings
  src/app.rs         the `Zyan` view: state, loading, params, stage, tabs, export tab
  src/app/controls.rs   the Controls tab
  src/app/presets.rs    the Presets tab (saved presets, thumbnails)
  src/app/transport.rs  transport bar, shortcuts
  src/app/history.rs    undo/redo: a generic step stack (unit-tested) and the snapshot of look + edit
  src/app/batch.rs      the batch queue, running it item by item, the queue section of the Export tab
  src/app/crop.rs       trim points, the crop mode (window over the whole frame) and its toolbar
  src/app/still.rs      saving the frame under the playhead as an image, the export quality choice
  src/player.rs      playback worker thread (decoder + renderer, own clock)
  src/audio.rs       audio output (cpal) and the playback clock
  src/i18n.rs, strings.in, lookups.in   all user-facing text
  src/icons.rs       bundled icons (assets/icons) and the asset source
  src/theme.rs       colours
scripts/         fetch-ffmpeg.sh, bundle.sh
assets/          app icon
```

### One renderer

`crates/engine/src/render.rs` (`Renderer`) is the only implementation of the look; `render.wgsl` holds the shaders. The preview and the export both call `Renderer::render(rgba, w, h, params, time, media_time)`. Never add a second implementation (an ffmpeg filter chain was tried first and did not match).

Details that are easy to break:

- The look carries two quirks from the WebGL days that are part of the look now, so changing them changes what the band's saved presets look like: the quad is drawn upside down with source rows flipped on upload and the output flipped on readback, and the blob style's goo pass is a vertical blur only (the horizontal pass never ran in the old preview). Change them only on purpose, and tell the band.
- `Params` is one flat struct for all styles, camelCase JSON, `#[serde(default)]`. Saved presets are merged over the defaults, so adding a field is backwards compatible, but renaming or removing one breaks saved presets. `Params::get`/`set` address numeric fields by name; sliders are bound that way.
- Frame times for the export derive from the frame number, never from wall-clock time, so the same input always produces the same file. Anything time-dependent must take its time from the arguments passed to `render()`. The preview passes the frame's media time.
- The trails style keeps history between frames. Call `reset_history()` after a seek, a settings change on a paused frame, or a new source.

Why the export doesn't just reuse the preview path: the export decodes and encodes through the ffmpeg binary (it has x264 and AAC, which the linked LGPL build lacks), at the source's own resolution. The preview decodes in-process at 720p.

### Styles

Styles are an enum (`Style`) in `render.rs`, with controls, defaults and built-in presets in `styles.rs`. To add a style: add the variant, its passes in `render.rs`/`render.wgsl`, its controls and presets in `styles.rs`, and strings (see i18n) for its name, controls and presets. The compiler then points at every match that needs the new case.

### Preview playback

`player.rs` runs one worker thread that owns the video decoder, the audio output and a **second** `Renderer` (the UI thread has its own, used only for the preset thumbnails). The UI sends `Command`s (open, play, pause, seek, params, loop, original, mute) and receives `Event`s (loaded, frame as a ready `RenderImage`, playing, error) on an async channel. Seeks and param changes are coalesced, so a slider drag only renders the latest value.

The clock: with sound, the audio device's position is the clock and the picture follows it (`audio.rs`: a cpal output stream fed by an audio decode thread; the stream is built and kept on that thread because it isn't `Send`). Without sound, or after the soundtrack ends, the wall clock takes over. A frame the decoder couldn't deliver in time is skipped, not shown late. The picture is drawn at 720p and shown scaled.

`Decoder::seek` is frame-exact: it seeks to the previous keyframe and decodes forward. Seek time therefore depends on GOP length and bitrate (about half a second on a 40 Mbps long-GOP clip), which is why scrubbing relies on coalescing. ffmpeg's container-level seek takes microseconds, not stream ticks. The decoder applies the display-matrix rotation, so phone videos come out upright; the export gets that from the ffmpeg binary's autorotate.

### Undo, batch, recent files

- **Undo/redo** (`app/history.rs`): call `self.checkpoint(continuous)` *before* mutating the look, crop or trim. Discrete changes (preset, reset, paste, style switch, typed value, trim, crop format) always make a step; continuous ones (slider drags, colour picker, crop drag/zoom) join the previous step if they follow within 500 ms. History is cleared when a video is opened; it holds `Params` and `Edit` only.
- **Hardware encoding**: `Encoder::Hardware` runs `h264_videotoolbox` with `-q:v` 80/60/45 for High/Balanced/Small (calibrated to land near the x264 tiers' PSNR). A failure is reported as `HARDWARE_FAILED` and the UI says to switch to Software; there is no silent fallback.
- **Batch** (`app/batch.rs`): the queue is a list of videos; `Exports` still runs one job at a time, so a batch is a loop: `run_next` starts the next waiting item, and `watch_export`'s polling calls `on_export_finished`, which records the result and continues. The look, size, frame rate and quality are the current ones; each item carries its own `Edit` (trim and crop). Cancel stops the running export and the batch; unfinished items go back to waiting.
- **Video list**: every video that gets opened is added to the queue (in `on_event(Loaded)`); with more than one queued video, `video_list` (in `batch.rs`) shows a card per video beside the stage (thumbnails decoded one at a time by `load_queue_thumbs`); `picture_size` subtracts its width. Each `BatchItem` owns that video's `Edit`: `push_edit` writes `self.edit` through to the current video's item, and `Loaded` reads it back (the player resets its own edit on open, so `Loaded` re-sends it). A video added later starts with the current crop format, centred, unzoomed and untrimmed.
- **Recent files**: `recentFiles` in settings.json (8 paths, newest first, missing files dropped); shown under the drop card.

### Trim and crop

`edit.rs` holds `Edit { crop, trim }` and the maths (`Crop::rect` for the window on a frame of any size, `output_size` for the exported size, `Edit::range` for a valid trim). In the crop mode the window is moved and resized on the preview itself: `Crop::dragged` (unit-tested) turns a pointer drag of the body, an edge or a corner into a new centre and zoom, keeping the format's shape and the opposite side in place; there is no zoom slider. The crop is applied **before** the look, in both paths: the preview decoder scales the frame so the window is at most 720 tall and cuts it out; the export runs ffmpeg `crop` then `scale`, and `-ss`/`-t` on both the video and the audio input. The look's time is `trim start + frame/fps`, so a trimmed export matches the same stretch in the preview. Crop windows are in the upright picture (rotation applied), as fractions of the frame, with even pixel sizes for the 4:2:0 encoder. The player plays, loops and restarts within the trim; while the crop is being adjusted it sends the whole untouched frame.

### Export flow

1. The Export tab asks for a destination (`cx.prompt_for_new_path`), then calls `Exports::start` with `ExportOptions { input_path, output_path, params, edit, short_side, fps }`. `short_side` is the pixels on the output's shorter edge (so a 9:16 reel at 1080 is 1080x1920). The source is read from its path, not copied.
2. `export.rs` probes the file, opens a renderer and starts two ffmpeg processes: one decodes frames to raw RGBA, one encodes the rendered frames (H.264, crf 18, yuv420p, AAC audio, `faststart`).
3. Three threads overlap: reader, render, writer. At 1080p the render takes about 15 ms per frame; the x264 encode is the bottleneck on grainy output (about 25 fps).
4. The file is written to `<output>.part` and renamed on success, so a failed or cancelled export never leaves a broken file. A cancel or quit kills both ffmpeg processes. One export runs at a time. The UI polls the state every 200 ms (`watch_export`).

### Storage

`engine/src/storage.rs`: JSON files in `~/Library/Application Support/zyan/data/` (same folder as the Electron and Tauri versions), through `read(Store)` / `write(Store, text)` (5 MB cap, written via a temp file and rename). `ZYAN_USER_DATA` points it elsewhere, which is what you want for testing. To add a store, add it to `Store` and `file_name`. `recent-colors.json` holds the colour picker's recent colours.

### Internationalisation

All user-facing text lives in `crates/app/src/strings.in` as `Key => ("English", "Deutsch")`; the `strings!` macro in `i18n.rs` generates the `Key` enum, so a missing translation does not compile. `lookups.in` maps control keys, groups and built-in preset names to keys. Never hard-code visible strings. Placeholders look like `{name}` and are filled with `i18n::fill`. The default language follows the system language; the choice is stored in `settings.json`. Placeholders inside text inputs are fixed when the input is created, so they only follow a language change after a restart.

### UI notes (GPUI)

- Components come from `gpui_kit` (re-exporting `gpui-component`): `Slider`, `ColorPicker`, `Input`, dialogs, tooltips. `.when()` needs `use gpui_kit::prelude::FluentBuilder as _`; `.tooltip(...)` needs a stateful div (give it an `.id`).
- Icons: gpui-kit embeds only a small default set. Add other Lucide SVGs to `crates/app/assets/icons/` and list them in `icons.rs`; use `icons::icon(name)` (the kit's `Icon`, so it takes the surrounding text colour; a bare `svg()` does not).
- Pictures are shown as `RenderImage` in BGRA; `bgra_image` converts. Hand old images back with `window.drop_image` or memory grows.
- `Slider::set_value` emits no event, so syncing sliders from state doesn't loop.
- Keyboard shortcuts bind in context `Zyan && !Input` so text fields keep the space bar (⌘Z and ⇧⌘Z undo and redo, Space, arrows for 1 s, Shift+arrows for 5 s, `,` and `.` for single frames, `I` and `O` for the trim, Esc leaves the crop mode).
- A tooltip is built once when the pointer arrives, so a button whose meaning changes (play/pause, mute) passes a `LiveTip` that looks its text up each time it is drawn. The panel width is draggable (332 to 520 px) and saved in settings.json; dialogs take their colours from the theme override in `main.rs`.
- GPUI's snapshots churn; `gpui-kit` pins one. Upgrade deliberately.

## Conventions

- Rust: keep `cargo clippy --workspace --all-targets` clean. Keep comments sparse and explain *why*, in the style of the surrounding code.
- Match the existing look: dark, rounded cards, accent `#7b8cff`, subtle states (no loud outlines or underlines). Use the tokens in `theme.rs` (colours, `R_SM/R_MD/R_LG` radii) instead of literals; text colours must keep a 4.5 contrast ratio on the panel. Icons are SVGs, never text glyphs.
- Keep the engine free of UI code, and keep tool-specific code out of the shared pieces.

## Verifying changes

There are no automated tests, so verify by running things:

- **Always:** `cargo clippy --workspace --all-targets`.
- **Visual changes:** capture only the app window (`screencapture -l <window id>`, the id from `CGWindowListCopyWindowInfo` with `.optionOnScreenOnly`) and view the PNG. Do not take full-screen screenshots: they capture whatever else is on the user's screen. The app must be frontmost.
- **Driving the UI:** System Events `click at` does not reach GPUI controls. Post real mouse events (a small Swift `CGEvent` helper) at screen points: window origin from `osascript ... position of window 1`, screenshot pixels / 2 = points. These land on whatever window is under the cursor, so check the app is frontmost in the same command, and never automate against a window you can't see. Activation is flaky; a missed click usually means the window wasn't key.
- **Renderer, style or shader changes:** there is no golden image check any more. Render a short clip through the headless export example before and after, and compare frames. When a change is meant to alter the look, say so.
- **Export changes:** export a short generated clip (`ffmpeg -f lavfi -i testsrc2=s=1280x720:r=30:d=4` plus a sine audio input) and a **long** one (a minute at 1080p: anything that moves a lot of data should be tried for length), check the results play and have audio, test a clip without audio, a non-video input and a relative output path, and test cancel (no leftover `.part` file, `pgrep ffmpeg` finds nothing). Test the **packaged** build too (mount the `.dmg`).
- **Trim and crop changes:** the maths has unit tests (`cargo test -p zyan-engine`). Export a clip with the headless example and an `edit.json` (`{"crop":{"format":"reel"},"trim":[5,9]}`), check duration, size and audio, and compare a frame with the same moment of an untrimmed export (`ffmpeg ... -lavfi psnr`).
- **Stills:** `cargo run --release -p zyan-engine --example still -- in.mp4 out.png <seconds> [short side] [params.json] [edit.json]`; compare with a frame of an export at the same time (`ffmpeg ... -lavfi psnr`, about 38 dB).
- **Preset files:** `cargo test -p zyan-engine` covers writing and reading them. Importing renames a preset whose name is taken ("Name 2") and skips files that aren't presets; a `.zyan` file dropped on the window imports, anything else is taken as a video.
- **Batch and undo:** the stack logic has unit tests (`cargo test -p zyan`). For a batch, queue real files including one that isn't a video, a portrait phone clip and one without audio; the bad one must be marked failed while the others finish, and a cancel must leave no `.part` file and no ffmpeg process. Hardware vs software: export the same clip both ways and compare time, size and PSNR.
- **Playback changes:** play a clip with audio and one without, seek while playing, let it loop, try a portrait phone video and a clip whose audio is shorter than its picture.
- **Persistence:** save something, quit, relaunch, and check it is still there. Set `ZYAN_USER_DATA` to a scratch folder to avoid touching real data.

## Git

- Work on a feature branch, never directly on `main`.
- Commit and push only when asked. Write imperative, descriptive messages with a Conventional Commit prefix (`feat:`, `fix:`, `docs:`, `refactor:`, `chore:`; `feat!:` for a breaking change): release-please reads them to pick the version and write the changelog. Squash-merged PRs need a conventional title.
- Do not add `Co-Authored-By` trailers or other tool attribution to commits or PR descriptions.
- `target/`, `binaries/` and `release/` are build output and gitignored.

## Releasing and updates

- `.github/workflows/release.yml`: on every push to `main`, release-please keeps a "Release x.y.z" PR open (bumps both crates and `CHANGELOG.md`; `Cargo.lock` follows at the next build; config in `release-please-config.json`, current version in `.release-please-manifest.json`). Merging it tags `vX.Y.Z` and creates the GitHub Release; the `build` job in the same workflow (tags made by `GITHUB_TOKEN` don't start other workflows) runs clippy and tests, `scripts/bundle.sh`, and uploads the `.dmg`, the `.zip` and `SHA256SUMS`. `.github/workflows/ci.yml` runs clippy and tests on PRs. The repo setting "Allow GitHub Actions to create pull requests" must be on.
- `crates/app/src/update.rs`: `check()` asks the GitHub API (via system `curl`) for the latest release and offers it only when it is newer, not a draft or prerelease, and its zip and `SHA256SUMS` are attached. `install()` downloads the zip, verifies the SHA-256, unpacks it with `ditto`, checks `codesign --verify`, then starts a detached `sh` script that waits for this process to exit, swaps `zyan.app` (keeping the old one until the move worked) and opens the new one. If the swap fails it restores the old app and leaves `update/failed` next to `data/`, which the next start shows as a failed update with a manual download link.
- The UI is in `shell.rs` (`UpdateState`, `update_banner`, top right of the dashboard). An export in progress blocks the update; a build not running from a `.app` can't replace itself and opens the release page. `ZYAN_UPDATE_URL` points the check at another release JSON (for testing with a local server). A version can be skipped (`skippedVersion` in settings.json); the manual check in the settings ignores that.

## Packaging

`scripts/bundle.sh` builds `release/zyan.app` (executable, the ffmpeg binary next to it as `Contents/MacOS/ffmpeg`, icon, `Info.plist`), signs it ad hoc and wraps it in a `.dmg` (about 43 MB). `ffmpeg.rs` finds the binary next to the executable. Builds are Apple Silicon only. There is no Developer ID signing or notarisation, so the first launch needs right-click, Open. The bundled ffmpeg is a GPL build (x264); if the app is ever distributed outside the band, check the licence obligations.

## Known issues and gaps

- No audio-latency compensation in the preview (about 10 to 20 ms).
- The audio output only supports devices whose default format is f32 (the Mac's built-in output is); others play without sound.
- Exports use the ffmpeg binary, previews the linked libraries; HEVC with alpha doesn't decode in the linked build (use ProRes 4444 or PNG sequences for templates).
- The colour picker has no eyedropper (the old React one had one).
- Seeking in long-GOP, high-bitrate clips takes up to about half a second.

## Growing into a workbench

Direction when the next tool arrives (the reel editor first):

- Engine pieces: a timeline model, a compositor on the existing wgpu renderer, the decoder and audio already in place. Brand templates are JSON data (slots for text, logo, clips); After Effects templates enter as pre-rendered alpha clips (ProRes 4444 or PNG sequences) and Lottie layers, not as `.aep` files, which nothing outside After Effects can render.
- Give each tool its own module in the app crate with its own state and strings, and a small shell that lists the tools. The video style tool still lives at the top of `app.rs`; move it when the second tool starts, not before.
- Keep shared pieces tool-agnostic: theme, i18n, storage, decoding, rendering and, once it exists, a brand kit module (colours, fonts, logo) that every tool reads instead of hard-coding values.
- Keep one implementation of any look, used for both preview and export, with deterministic output.
