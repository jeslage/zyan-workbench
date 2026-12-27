# zyan

The workbench for the band **zyan**: a desktop app (macOS, Apple Silicon) for making social media and video assets in our own visual style. Today it does one thing, the **Video Style Generator**. The plan is to grow it into one place for everything we need to publish: reels cut from our branding template, social posts, covers and so on.

## The look

Our visual identity comes from the zyan wordmark: soft, blobby, rounded black shapes on periwinkle (`#7B8CFF`). Everything that comes out of the tools should feel like that: blurred, high contrast, gooey. The built-in presets encode this look ("Zyan" is the reference), and the app's own interface uses the same periwinkle as its accent colour on dark gray.

> The written brand guidelines (colours, type, logo use, tone) are not captured in this repo yet. When they are, put them in `docs/brand.md` and link them here, so the tools and the people building them work from the same source.

## What it does today

### Video Style Generator

Drop in a video and restyle it so it looks like it belongs to the band.

- **Live preview** of the effect on your video, rendered on the GPU. Play, pause, seek, loop and mute, with sound (videos start muted). Space plays and pauses, the arrow keys jump 1 s (5 s with Shift).
- **Original / effect:** click and hold the preview to see your untouched video; let go to see the effect again.
- **Trim and crop:** set start and end points on the seek bar (`I` and `O`), and crop to a social format (9:16, 4:5, 1:1, 16:9) by choosing the format and then dragging the window over the picture: drag inside it to move it, drag an edge or corner to resize it (the shape stays that of the format), or scroll to zoom. Preview, looping and export all follow the trim and the crop. A 9:16 reel at 1080 comes out as 1080×1920.
- **Two styles**
  - **Blob**: the zyan look. Blur, then a contrast curve and soft threshold turn the picture into gooey shapes. Colours are kept; a second "goo" pass merges shapes; temporal smoothing and a slight wobble keep motion calm.
  - **Trails** (Spuren): a low-frame-rate look that leaves traces behind. New frames are folded into a trail buffer a few times a second, with controls for trail length, light or dark build-up, drift, zoom, smear and hue shift. The default setting reads as a cyanotype print.
- **Controls** for blur, threshold, edge softness, hardness, goo, contrast, midpoint, gamma, saturation, hue shift, colour keep, grain, motion and more. Each has a reset button and an (i) tooltip that explains it.
- **Duotone:** map either style to two or three colours with a colour picker.
- **Presets:** eleven built-in looks with live thumbnails (rendered from your video's first frame), plus your own: save, rename, delete. Saving under an existing name replaces that preset. Share a look as a file: the share button on one of your presets saves a `.zyan` file, and the folder button (or dropping the file on the window) imports one.
- **Export quality and encoder:** High, Balanced or Small file; the Hardware encoder (Apple's VideoToolbox) exports about 3 to 4 times faster than the default Software one, at somewhat different file sizes.
- **Batch export:** drop or add several videos, pick one output folder and export them all, one after another, with the current look, size, frame rate and quality; each video uses its own trim and crop. A video that fails is marked and the rest carry on. Every video you open joins a list; once there are two, it appears on the left with thumbnails. Click one to preview it (every video remembers its own trim and crop) and use the ✕ on a thumbnail to take it out.
- **Undo and redo** (⌘Z, ⇧⌘Z) for the look, the crop and the trim.
- **Recent files** on the start screen.
- **Save a frame:** "Save frame…" in the Export tab saves the frame under the playhead, with the look, crop and the export's size, as a PNG or JPEG.
- **Export to MP4:** choose 720p, 1080p or 1440p and the frame rate (or keep the source's). The app asks where to save the file, then renders it with the same renderer as the preview, so the file matches what you saw. Progress and cancel are shown in the Export tab. H.264 video, with the original audio kept.
- **English and German.** Switch in the settings (cog button).

### Where your data lives

Everything is stored locally in `~/Library/Application Support/zyan/data/` as plain JSON files you can back up or copy to a bandmate:

| File | Contents |
| --- | --- |
| `presets.json` | your saved presets |
| `settings.json` | language, compact controls, panel width, collapsed groups, encoder, recent files |
| `recent-colors.json` | recently picked colours |

Nothing is uploaded anywhere. Videos are read from where they are and never copied.

## Roadmap

The full list, with known gaps, is in [docs/roadmap.md](docs/roadmap.md). Ideas, not built yet:

- A small editor for cutting reels on our branding template (timeline, text and logo overlays)
- Templates made in After Effects, used as pre-rendered alpha clips (ProRes 4444 or PNG sequences) and Lottie files
- Social post, cover, story and banner templates
- A shared brand kit (colours, fonts, logo) that every tool uses

## Running it

Requires macOS 15 or newer on Apple Silicon and a recent Rust toolchain ([rustup](https://rustup.rs); the UI library needs Rust 1.100 or newer).

```sh
scripts/fetch-ffmpeg.sh                              # once: the ffmpeg binary the export uses
cargo run --release -p zyan                          # start the app
cargo run --release -p zyan -- path/to/clip.mp4      # start with a video loaded
scripts/bundle.sh                                    # release/zyan.app and an unsigned .dmg
```

The first build takes several minutes: it compiles ffmpeg and the UI library from source. Later builds are fast.

The `.dmg` is not code-signed. The first time, right-click the app and choose Open.

### Updates and releases

The packaged app looks for a newer release on GitHub a few seconds after launch (and every 6 hours). When there is one, the top right of the dashboard shows the version and an **Update** button: it downloads the release, checks it against its checksum, replaces the app and restarts it. A build started with `cargo run` opens the release page instead.

Releases are made by [release-please](https://github.com/googleapis/release-please): merge work into `main` with [Conventional Commit](https://www.conventionalcommits.org) messages (`feat: …`, `fix: …`), merge the "Release x.y.z" pull request it keeps open, and GitHub Actions builds `zyan-x.y.z-arm64.dmg`, the `.zip` the updater uses and `SHA256SUMS`, and attaches them to the release.

## For developers and agents

See [AGENTS.md](AGENTS.md) for the architecture, conventions and gotchas. It is the file to read before changing anything, whether you are a person or an AI agent.
