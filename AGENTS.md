# AGENTS.md

Guidance for people and AI agents working on **zyan**, the band's desktop toolshop. Read this before changing code. [README.md](README.md) describes the product; this file describes how the code works and how to change it safely.

## What this is

A macOS (Apple Silicon) Electron app. Right now it contains one tool, the **Video Style Generator**: it restyles a video into the band's soft, gooey, high-contrast look and exports an MP4. The intent is for this to grow into a single toolshop (social post generator, covers, and so on), so keep new work modular and keep what is shared (brand, UI, storage, i18n) separate from what belongs to one tool.

Brand reference: black soft "blob" type on periwinkle `#7B8CFF`; the app UI is dark gray (`#1c1c1f` stage, `#0d0d0f` panels) with the same periwinkle accent. There are no written brand guidelines in the repo yet.

## Commands

| Command | Does |
| --- | --- |
| `npm run desktop:dev` | Vite + Electron with hot reload (UI served from `localhost:5173`, API on `8789`) |
| `npm run desktop` | Type-check, build the frontend, run the app from source |
| `npm run desktop:build` | Same, then package an unsigned arm64 `.dmg` into `release/` |
| `npm run build` | `tsc -b` and `vite build` only |
| `npm run lint` | oxlint (some `react/...` warnings are pre-existing) |
| `npx tsc -p tsconfig.server.json --noEmit` | Type-check `server/` and `electron/`, which `npm run build` does not cover |

There is no test suite. See "Verifying changes" below.

Do not start the app with plain `electron .`: macOS then labels it "Electron" in the Dock. `scripts/electron.mjs` runs a renamed copy at `.dev/zyan.app` (gitignored). Plain `npm run dev` only serves the UI; there is no API behind it, so exports and file storage will not work.

## Architecture

```
electron/    desktop shell (main process, preload, hidden export window)
server/      local Express API: decode with ffmpeg, encode with ffmpeg
src/         the React UI and the WebGL effect (also bundled for the export window)
  effect/      renderer, shaders, params, styles registry, preset thumbnails
  ui/          panels, controls, dialogs, hooks
  i18n/        en.ts, de.ts, index.tsx
  storage.ts   persisted JSON stores
scripts/     build-electron.mjs (esbuild bundles), electron.mjs (dev launcher)
build/       app icon
```

### One renderer for preview and export

`src/effect/renderer.ts` (`ZyanRenderer`) is the only implementation of the look. The live preview uses it directly; the export runs the **same code** in a hidden Electron window. Never add a second implementation (an ffmpeg filter chain was tried first and did not match).

Export flow:

1. The UI asks the main process for a destination (native Save dialog) and sends `POST /api/render` with `{ inputPath, outputPath, params, height, fps }`. The source video is read from its path (`webUtils.getPathForFile`), not uploaded.
2. `server/gl-render.ts` starts two ffmpeg processes: one decodes frames to raw RGBA, one encodes the rendered frames (H.264, crf 18, yuv420p, AAC audio, `faststart`).
3. A hidden `BrowserWindow` (`electron/export-window.ts`) loads `src/render-page.ts`. It pulls frames from `/api/jobs/:id/frame`, renders them with `renderRaw`, reads the pixels back and posts them to `/api/jobs/:id/out`.
4. The file is written to `<output>.part` and renamed on success, so a failed or cancelled export never leaves a broken file. One export runs at a time.

`src/render-page.ts` is bundled separately by `scripts/build-electron.mjs` into `electron-dist/render-page.js`. After changing the renderer, styles or params, rebuild (`npm run desktop` does this).

Export frame times are derived from the frame number, never from wall-clock time, so the same input always produces the same file. Keep it that way: anything time-dependent must take its time from the arguments passed to `render()`.

### Styles (`src/effect/styles/`)

A style is one module exporting a `StyleDef` (`types.ts`): `defaults`, `controls` (grouped, in display order), `presets` and `create(gfx)`, which returns a runtime that owns its buffers and shaders and renders one frame. The renderer only provides shared passes (blur, contrast curve, final duotone/grain/compare). Styles today: `blob.ts`, `trails.ts`; `common.ts` holds the controls both share.

To add a style:

1. Add its id to `Style` in `src/effect/params.ts`. TypeScript then refuses to compile until it is registered.
2. Write `styles/<id>.ts` and register it in `styles/index.ts`.
3. Add strings (see i18n) for the style name, its controls and its presets.
4. Check parity (below).

`EffectParams` is one flat object for all styles; saved presets are merged over `ZYAN_DEFAULTS`, so adding a field is backwards compatible, but renaming or removing one breaks saved presets.

### Security of the local server

The Express server listens on `127.0.0.1` on a random port and requires an `X-Zyan-Token` header on every `/api` request. The main process injects the token for its own windows (`webRequest.onBeforeSendHeaders`), so other pages in a browser cannot drive it. Keep the token check when adding routes, and validate any path coming from the UI. The renderer has no Node access (`contextIsolation`, `sandbox`); everything it may do goes through `electron/preload.ts`.

### Storage

Use `src/storage.ts` (`readStore` / `writeStore`) for anything that must persist. Stores are JSON files in `~/Library/Application Support/zyan/data/`, handled by the main process. Do **not** use `localStorage`: the UI is served from `http://127.0.0.1:<random port>`, so browser storage is keyed to an origin that changes on every launch and silently loses data. To add a store, add it to `StoreName` in `src/storage.ts` and to `STORE_FILES` in `electron/main.ts`.

### Internationalisation

All user-facing text lives in `src/i18n/en.ts` and `de.ts` and is read with `useT()`. The German dictionary is typed against the English keys, so a missing translation will not compile. Never hard-code visible strings. Naming conventions: `control.<group>.<key>.label|info`, `group.<group>`, `style.<id>`, `preset.<name>`, `export.*`, `presets.*`, `settings.*`. The default language follows the system language; the choice is stored in `settings.json`.

## Conventions

- TypeScript is strict: `erasableSyntaxOnly` (no enums, no constructor parameter properties), `verbatimModuleSyntax` (use `import type`). Files in `server/` and `electron/` import with explicit `.ts` extensions and are bundled by esbuild.
- No UI framework beyond [Base UI](https://base-ui.com) (`ScrollArea`, `Dialog`) plus hand-written CSS in `src/index.css`. Match the existing look: dark, rounded 14px cards, accent `#7b8cff`, subtle states (no loud outlines or underlines).
- Keep comments sparse and explain *why*, in the style of the surrounding code.
- Native range-input knobs can paint outside a scroll container; `.panel-scroll` has `clip-path: inset(0)` for that reason. Do not make the tab bar `position: sticky` inside the scrolling area again.
- The window has no title bar (`titleBarStyle: 'hidden'`). Draggable strips are CSS (`-webkit-app-region: drag`, see `.stage::before` and `.app::before`).

## Verifying changes

There are no automated tests, so verify by running things:

- **Always:** `npm run build`, `npm run lint`, and the server/electron type-check from the table above.
- **Visual changes:** capture the app window with a small temporary Electron script (hidden `BrowserWindow`, `webContents.capturePage()`), view the PNG, and delete the script afterwards. Do not take full-screen screenshots: they capture whatever else is on the user's screen.
- **Renderer, style or shader changes:** prove the output did not change by rendering every preset for a few synthetic frames with the old code (`git archive HEAD`) and the new code and comparing hashes of the pixels. The refactor to the styles registry was verified this way (all presets identical).
- **Export changes:** run an export of a short generated clip (`ffmpeg-static` can make one with `testsrc2`), check the result plays, and test cancel (no leftover `.part` file or ffmpeg process).
- **Persistence:** save something, quit, relaunch, and check it is still there. Set `ZYAN_USER_DATA` to a scratch folder to avoid touching real data.

## Git

- Work on a feature branch, never directly on `main`.
- Commit and push only when asked. Write imperative, descriptive messages.
- Do not add `Co-Authored-By` trailers or other tool attribution to commits or PR descriptions.
- `dist/`, `electron-dist/`, `release/` and `.dev/` are build output and gitignored.

## Packaging

`npm run desktop:build` produces an unsigned arm64 `.dmg` (`release/`). `ffmpeg-static` installs the ffmpeg binary for the machine you installed on, so builds are arm64 only. The binary is unpacked from the asar archive (`asarUnpack`) and `server/gl-render.ts` rewrites its path to `app.asar.unpacked`; keep both in sync. No signing or notarisation is set up.

## Known issues

- The renderer logs `GL_INVALID_OPERATION: glDrawArrays: Feedback loop formed between Framebuffer and active Texture` in the console. Output looks correct and matches between preview and export, but one pass reads a texture it is also drawing into. Not yet investigated; fixing it must keep the parity check green.
- The shared `EffectParams` object grows with every style-specific setting. If many very different styles are added, move to per-style typed settings.

## Growing into a toolshop

Not built yet. Suggested direction when a second tool arrives:

- Give each tool its own folder (for example `src/tools/video-style/`, `src/tools/social-post/`) with its own UI, state and strings, and a small app shell that lists the tools. The current code is the first tool and still lives at the top level of `src/`; move it when the second tool is started, not before.
- Keep shared pieces shared and tool-agnostic: `src/ui` primitives (slider, colour picker, dialog), `src/i18n`, `src/storage.ts`, the colour palette and, once it exists, a brand kit module (colours, fonts, logo) that every tool reads instead of hard-coding values.
- Tools that render images (a post generator) should reuse the approach here: one implementation used for both preview and export, with deterministic output.
- Keep the local server small. Tool-specific work that needs a native binary or file access belongs behind a validated route or an IPC call, not in the renderer.
