# zyan

A macOS desktop app that restyles videos into soft, gooey "zyan" blobs (or cyanotype-style trails). The preview and the export run the same WebGL renderer, so the file you save looks like what you see.

## Run

```sh
npm install
npm run desktop:dev   # Vite + Electron with hot reload
npm run desktop       # build the frontend and run the app
npm run desktop:build # unsigned arm64 .dmg in release/
```

Exporting asks where to save the MP4 and renders straight into that file; nothing is kept in an app library. The source video is read from where it is, not copied.

The app is called zyan. The `.dmg` is not code-signed. The first time, right-click the app and choose Open.

## How it works

- `src/` — React UI and the WebGL2 effect (`src/effect/`).
- `electron/` — the desktop shell. A hidden window runs `src/render-page.ts` to render export frames on the GPU.
- `server/` — a local-only Express server (127.0.0.1, token-protected) that decodes frames with ffmpeg, hands them to the hidden window, and encodes the result.

## Adding a style

Each look is one module in `src/effect/styles/` exporting a `StyleDef` (see `types.ts`): its defaults, its controls, its presets and a `create(gfx)` that returns the per-frame render function (plus its own buffers and shaders). `blob.ts` and `trails.ts` are the two examples.

1. Add the id to `Style` in `src/effect/params.ts` (TypeScript then asks for the registration).
2. Write `styles/<id>.ts` and register it in `styles/index.ts`.
3. Add `style.<id>`, `control.<group>.<key>.label|info` and `preset.<name>` strings to `src/i18n/en.ts` and `de.ts`.

