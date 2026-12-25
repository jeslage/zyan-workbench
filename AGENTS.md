# AGENTS.md

Guidance for people and AI agents working on **zyan**, the band's desktop toolshop. Read this before changing code. [README.md](README.md) describes the product; this file describes how the code works and how to change it safely.

## What this is

A macOS (Apple Silicon) [Tauri](https://tauri.app) app: a Rust backend around the system WebView (WKWebView), with the UI in React. Right now it contains one tool, the **Video Style Generator**: it restyles a video into the band's soft, gooey, high-contrast look and exports an MP4. The intent is for this to grow into a single toolshop (social post generator, covers, and so on), so keep new work modular and keep what is shared (brand, UI, storage, i18n) separate from what belongs to one tool.

Brand reference: black soft "blob" type on periwinkle `#7B8CFF`; the app UI is dark gray (`#1c1c1f` stage, `#0d0d0f` panels) with the same periwinkle accent. There are no written brand guidelines in the repo yet.

## Commands

| Command | Does |
| --- | --- |
| `npm run desktop:dev` | Fetches the ffmpeg sidecar, then `tauri dev`: Vite with hot reload plus the Rust app (rebuilds on Rust changes) |
| `npm run desktop` | Same as `desktop:dev` |
| `npm run desktop:build` | Frontend build, release build, and an unsigned arm64 `.dmg` in `src-tauri/target/aarch64-apple-darwin/release/bundle/dmg/` |
| `npm run build` | `tsc -b` and `vite build` only |
| `npm run lint` | oxlint (some `react/...` warnings are pre-existing) |
| `cargo clippy` / `cargo check` (in `src-tauri/`) | Lint and type-check the Rust side, which `npm run build` does not cover |

Needs a Rust toolchain. `npm run ffmpeg` (run by the scripts above) copies the ffmpeg binary that `ffmpeg-static` installed into `src-tauri/binaries/`, where Tauri expects a sidecar.

There is no test suite. See "Verifying changes" below.

Plain `npm run dev` only serves the UI in a browser; there is no Rust side behind it, so file picking, exports and file storage will not work. Use `desktop:dev`.

## Architecture

```
src-tauri/   Rust backend and shell (Tauri)
  src/main.rs      window, dialogs, picking/dropping videos, command registration
  src/export.rs    the export job: ffmpeg pipes, GPU render loop, progress, cancel
  src/render.rs    the look, rendered natively with wgpu (export only); src/render.wgsl are its shaders
  src/ffmpeg.rs    sidecar path, probe, decoder/encoder command lines
  src/storage.rs   persisted JSON stores
  examples/parity.rs  compares render.rs with the WebGL renderer (see Verifying changes)
  capabilities/    which window may call which command
src/         the React UI and the WebGL effect
  effect/      renderer, shaders, params, styles registry, preset thumbnails
  ui/          panels, controls, dialogs, hooks
  i18n/        en.ts, de.ts, index.tsx
  native.ts    the only place that talks to the Rust side (invoke/listen)
  storage.ts   persisted JSON stores (in-memory copy, written through)
  parity-page.ts  dev-only page (parity.html) that dumps WebGL reference frames
scripts/     fetch-ffmpeg.mjs
build/       app icon source
```

### Two renderers, one look

The preview runs the WebGL renderer in the page (`src/effect/renderer.ts`, `ZyanRenderer`). The export runs a **native port of it** in Rust with wgpu (`src-tauri/src/render.rs`, `render.wgsl`). It is a port, not a redesign: same passes, same constants, same order, and it has to stay that way. **Any change to the look (shaders, params, styles, pass order) must be made in both places**, then checked with the parity example below. Never add a third implementation (an ffmpeg filter chain was tried first and did not match).

Why not run the WebGL code for the export too (it did, at first): WKWebView's WebGL readback dies after a few hundred frames at 1080p. `readPixels` (also via a PBO, an FBO, strips, or a 2D canvas) simply never returns once a few GB have moved between the GPU process and the page, whichever window or canvas type is used. An export of a minute froze at a fixed frame. It is not fixable from the page, so the export no longer uses a webview at all.

Details of the port that are easy to break:

- WebGL draws the quad upside down (ANGLE), WebGL textures keep their first row at the bottom. `render.rs` keeps that convention (flipped vertex shader, source rows flipped on upload, output flipped on readback) because it makes the rasteriser interpolate `uv` the same way. A plain top-left port differs at every grain-cell boundary row.
- The goo pass in the blob style is a vertical blur only. The preview's horizontal pass reads and writes the same texture, WebGL rejects the draw (the "feedback loop" in Known issues), so the look never had it. `render.rs` reproduces that on purpose. If you fix the preview, change `render.rs` in the same commit and regenerate the parity check; the look will change for everyone.
- Params arrive as the UI's JSON and are deserialised into `Params` (camelCase, missing fields default like `{ ...ZYAN_DEFAULTS, ...params }`). A new field in `params.ts` needs the same field and default in `render.rs`.

Export flow:

1. The UI calls `choose_export_path` (native Save dialog), then `start_export` with `{ inputPath, outputPath, params, height, fps }`. The source video is read from its path (from the picker or the drag-drop event), not uploaded.
2. `export.rs` probes the file, opens the GPU renderer, and starts two ffmpeg processes: one decodes frames to raw RGBA, one encodes the rendered frames (H.264, crf 18, yuv420p, AAC audio, `faststart`).
3. Three threads overlap: one reads decoded frames, the main export thread renders them (`Renderer::render`, top row first in and out), one writes them to the encoder. At 1080p the render takes about 15 ms per frame; the x264 encode is the bottleneck on grainy output (about 25 fps).
4. The file is written to `<output>.part` and renamed on success, so a failed or cancelled export never leaves a broken file. A cancel or quit kills both ffmpeg processes, which unwinds the threads. One export runs at a time. Progress arrives as `export:state` events.

Export frame times are derived from the frame number, never from wall-clock time, so the same input always produces the same file. Keep it that way: anything time-dependent must take its time from the arguments passed to `render()`.

### Styles (`src/effect/styles/`)

A style is one module exporting a `StyleDef` (`types.ts`): `defaults`, `controls` (grouped, in display order), `presets` and `create(gfx)`, which returns a runtime that owns its buffers and shaders and renders one frame. The renderer only provides shared passes (blur, contrast curve, final duotone/grain/compare). Styles today: `blob.ts`, `trails.ts`; `common.ts` holds the controls both share.

To add a style:

1. Add its id to `Style` in `src/effect/params.ts`. TypeScript then refuses to compile until it is registered.
2. Write `styles/<id>.ts` and register it in `styles/index.ts`.
3. Add strings (see i18n) for the style name, its controls and its presets.
4. Check parity (below).

`EffectParams` is one flat object for all styles; saved presets are merged over `ZYAN_DEFAULTS`, so adding a field is backwards compatible, but renaming or removing one breaks saved presets.

### Security

There is no HTTP server. The page reaches Rust only through Tauri commands, and each command has its own permission (`src-tauri/build.rs` lists them, `capabilities/` grants them), so the window only gets the commands it needs. When you add a command, add it to `COMMANDS` in `build.rs`, register it in `main.rs`, and grant it in `capabilities/default.json`. Validate every path coming from the UI in Rust (see `start_export` and `allow`).

Videos are played through the asset protocol, whose scope starts empty: a file is added only when the user picks or drops it (`allow` in `main.rs` checks it is an existing video file). The `<video>` has `crossOrigin="anonymous"`, which WebGL needs to read the frames of a cross-origin source.

### Storage

Use `src/storage.ts` (`readStore` / `writeStore`) for anything that must persist. Stores are JSON files in `~/Library/Application Support/zyan/data/` (same folder as the old Electron version), written by `src-tauri/src/storage.rs`. All stores are read once before the first render (`initStorage` in `main.tsx`) and served from memory; `writeStore` updates the copy and saves in the background, resolving to false if the write failed. Do **not** use `localStorage`: the webview origin differs between dev and the packaged app. To add a store, add it to `StoreName` and `NAMES` in `src/storage.ts` and to `file_name` in `storage.rs`.

### Internationalisation

All user-facing text lives in `src/i18n/en.ts` and `de.ts` and is read with `useT()`. The German dictionary is typed against the English keys, so a missing translation will not compile. Never hard-code visible strings. Naming conventions: `control.<group>.<key>.label|info`, `group.<group>`, `style.<id>`, `preset.<name>`, `export.*`, `presets.*`, `settings.*`. The default language follows the system language; the choice is stored in `settings.json`.

## Conventions

- TypeScript is strict: `erasableSyntaxOnly` (no enums, no constructor parameter properties), `verbatimModuleSyntax` (use `import type`). Rust: keep `cargo clippy` clean.
- No UI framework beyond [Base UI](https://base-ui.com) (`ScrollArea`, `Dialog`) plus hand-written CSS in `src/index.css`. Match the existing look: dark, rounded 14px cards, accent `#7b8cff`, subtle states (no loud outlines or underlines).
- Keep comments sparse and explain *why*, in the style of the surrounding code.
- Native range-input knobs can paint outside a scroll container; `.panel-scroll` has `clip-path: inset(0)` for that reason. Do not make the tab bar `position: sticky` inside the scrolling area again.
- The window has no title bar (`titleBarStyle: Overlay`). Draggable strips are elements with `data-tauri-drag-region` (`.drag` in `App.tsx`; WKWebView has no `-webkit-app-region`).

## Verifying changes

There are no automated tests, so verify by running things:

- **Always:** `npm run build`, `npm run lint`, and `cargo clippy` in `src-tauri/`.
- **Visual changes:** capture only the app window (`screencapture -l <window id>`, the id from `CGWindowListCopyWindowInfo` for the app's pid) and view the PNG. Do not take full-screen screenshots: they capture whatever else is on the user's screen.
- **Renderer, style or shader changes:** the WebGL and the Rust renderer must agree. Run `npm run dev`, open `http://localhost:5173/parity.html` in a WebGL2 browser (Chrome or Safari), download `golden.json`, then `cargo run --release --example parity -- golden.json [outdir]` in `src-tauri/`. It renders every built-in preset for 4 synthetic frames natively and prints max and mean absolute differences per frame (8-bit levels). Today the worst mean over everything is 0.0008 and no pixel is more than 4 off; anything above a mean of 0.01 means the two have drifted. When a change is meant to alter the look, first check that WebGL still matches its own previous output (compare two `golden.json` files) so you know the change is what you intended, then bring `render.rs` up to it.
- **Export changes:** export a short generated clip (`ffmpeg -f lavfi -i testsrc2=s=1280x720:r=30:d=4` plus a sine audio input) and a **long** one (a minute at 1080p: anything that moves a lot of data should be tried for length), check the results play and have audio, test a clip without audio, a non-video input and a relative output path, and test cancel (no leftover `.part` file, `pgrep ffmpeg` finds nothing). There is no UI-free way to start an export, so use the Export tab, or temporarily call `export::start_export` from a `setup` hook in `main.rs` and remove it again. Test the **packaged** build too (mount the `.dmg`).
- **Persistence:** save something, quit, relaunch, and check it is still there. Set `ZYAN_USER_DATA` to a scratch folder to avoid touching real data.

## Git

- Work on a feature branch, never directly on `main`.
- Commit and push only when asked. Write imperative, descriptive messages.
- Do not add `Co-Authored-By` trailers or other tool attribution to commits or PR descriptions.
- `dist/`, `src-tauri/target/`, `src-tauri/gen/` and `src-tauri/binaries/` are build output and gitignored.

## Packaging

`npm run desktop:build` produces an unsigned arm64 `.dmg` (about 20 MB; the Electron version was 141 MB). `ffmpeg-static` installs the ffmpeg binary for the machine you installed on, so builds are arm64 only. `scripts/fetch-ffmpeg.mjs` copies it to `src-tauri/binaries/ffmpeg-aarch64-apple-darwin`; Tauri bundles it (`externalBin`) next to the executable, and `ffmpeg.rs` finds it there. No signing or notarisation is set up.

## Known issues

- The renderer logs `GL_INVALID_OPERATION: glDrawArrays: Feedback loop formed between Framebuffer and active Texture` in the console. Output looks correct and matches between preview and export, but one pass reads a texture it is also drawing into: the blob style's goo pass. WebGL skips that draw, and the native export reproduces the skip (see "Two renderers, one look"), so fixing it changes the look and `render.rs` has to change with it.
- The shared `EffectParams` object grows with every style-specific setting. If many very different styles are added, move to per-style typed settings.

## Growing into a toolshop

Not built yet. Suggested direction when a second tool arrives:

- Give each tool its own folder (for example `src/tools/video-style/`, `src/tools/social-post/`) with its own UI, state and strings, and a small app shell that lists the tools. The current code is the first tool and still lives at the top level of `src/`; move it when the second tool is started, not before.
- Keep shared pieces shared and tool-agnostic: `src/ui` primitives (slider, colour picker, dialog), `src/i18n`, `src/storage.ts`, the colour palette and, once it exists, a brand kit module (colours, fonts, logo) that every tool reads instead of hard-coding values.
- Tools that render images (a post generator) should reuse the approach here: one implementation used for both preview and export, with deterministic output.
- Keep the Rust side small. Tool-specific work that needs a native binary or file access belongs behind a validated, per-window-permissioned command, not in the renderer.
