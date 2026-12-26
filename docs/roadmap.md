# zyan roadmap

What is built, what is open, and what has not been checked yet. Updated 26 December 2026.

## Built

- Look controls (Blob and Trails), presets with thumbnails, preset files (`.zyan`), copy/paste of settings
- Preview with sound (audio is the clock), loop, original/effect toggle, frame stepping
- Trim and crop to 9:16, 4:5, 1:1, 16:9
- Export to MP4 with quality (High, Balanced, Small file) and encoder (Software, Hardware), still frames as PNG/JPEG
- Batch export with a video list beside the preview
- Undo and redo, recent files, resizable panel, English and German
- Packaging: `scripts/bundle.sh` builds an unsigned `.app` and `.dmg`

## Next: bigger features (plan first)

| Feature | What it is | Needs |
| --- | --- | --- |
| Audio-reactive settings | Blur, goo, zoom or hue shift follow the music's loudness or beat, in preview and export | Audio analysis on the decoded audio |
| Keyframes | Animate any slider over time | A small timeline strip under the seek bar |
| Text and logo overlay | A title or logo in the band's style on the picture | The brand font and logo |
| Several clips on a timeline | Cut, reorder and trim clips into one reel | The biggest step: the real editor |
| Brand template and After Effects layers | Template as JSON (title, logo, end card slots), alpha clips (ProRes 4444, PNG sequences) and Lottie layers | One or two real reel examples to design around |
| Per-video trim and crop in a batch | Each video keeps its own trim and crop window | A per-clip edit store |

## Next: smaller features

- "Open With" from Finder and a macOS Open Recent menu (needs app menus and Info.plist document types)
- Compare two presets side by side on the same frame
- Light preview mode (480p) for slow Macs
- Thumbnail tooltip when hovering the seek bar

## Distribution

- Code signing and notarisation (removes the right-click-to-open step; needs an Apple Developer account)
- Auto-update from GitHub releases
- Pull request from `feature/gpui` into `main` (`feature/tauri`, the old Tauri version, exists only locally)

## Known gaps

- The colour picker has no eyedropper
- No audio-latency compensation in the preview (about 10 to 20 ms)
- Audio output only works on devices whose default format is f32 (the Mac's built-in output is)
- Scrubbing a long, high-bitrate clip can take up to half a second per seek (a frame cache would fix it)
- Placeholder text in inputs does not follow a live language change
- Hardware encoding at High quality is slightly softer than Software at High
- A batch ignores per-clip trims

## Not verified yet

By ear:

- Sound and picture sync; the audio clock

By clicking (my automation loses the window to other apps):

- Crop mode: dragging the window, scroll-to-zoom direction, format chips
- Preset card hover buttons (share, rename, delete)
- Undo/redo shortcuts and buttons
- Batch: folder dialog, Cancel button, remove (✕) on cards and in the Batch card
- Recent files: clicking an entry
- Tooltips at the new narrower width
- Presets: applying, saving and deleting with the mouse

With real footage:

- A phone video from the band (the test clips are generated patterns; see `~/Desktop/zyan-test-clips/README.txt`)
