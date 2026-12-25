# zyan

The toolshop for the band **zyan**: a desktop app (macOS) for making social media and video assets in our own visual style. Today it does one thing, the **Video Style Generator**. The plan is to grow it into one place for everything we need to publish: social posts, covers, stories and so on.

## The look

Our visual identity comes from the zyan wordmark: soft, blobby, rounded black shapes on periwinkle (`#7B8CFF`). Everything that comes out of the tools should feel like that: blurred, high contrast, gooey. The built-in presets encode this look ("Zyan" is the reference), and the app's own interface uses the same periwinkle as its accent colour on dark gray.

> The written brand guidelines (colours, type, logo use, tone) are not captured in this repo yet. When they are, put them in `docs/brand.md` and link them here, so the tools and the people building them work from the same source.

## What it does today

### Video Style Generator

Drop in a video and restyle it so it looks like it belongs to the band.

- **Live preview** of the effect on your video, rendered on the GPU (WebGL2). Play, pause, seek, loop, mute (the controls bar also has Space and the arrow keys).
- **Before / after:** a split slider on the picture itself to compare against the original.
- **Two styles**
  - **Blob**: the zyan look. Blur, then a contrast curve and soft threshold turn the picture into gooey shapes. Colours are kept; a second "goo" pass merges shapes; temporal smoothing and a slight wobble keep motion calm.
  - **Trails** (Spuren): a low-frame-rate look that leaves traces behind. New frames are folded into a trail buffer a few times a second, with controls for trail length, light or dark build-up, drift, zoom, smear and hue shift. The default setting reads as a cyanotype print.
- **Controls** for blur, threshold, edge softness, hardness, goo, contrast, midpoint, gamma, saturation, hue shift, colour keep, grain, motion and more. Each has a reset button, a number field and an (i) popover that explains it.
- **Duotone:** map either style to two or three colours, with a full colour picker (hue, saturation, brightness, hex, eyedropper, recent colours).
- **Presets:** eleven built-in looks with live thumbnails (rendered from your video's current frame, or a sample scene), plus your own: save, overwrite, rename, delete. Settings can also be copied to the clipboard as JSON and pasted back, to share a look.
- **Export to MP4:** choose 720p, 1080p or 1440p and the frame rate (or keep the source's). The app asks where to save the file, then renders it with the exact same renderer as the preview, so the file matches what you saw. Progress and cancel are shown in the Export tab. H.264 video, with the original audio kept.
- **English and German.** Switch in the settings (cog button).

### Where your data lives

Everything is stored locally in `~/Library/Application Support/zyan/data/` as plain JSON files you can back up or copy to a bandmate:

| File | Contents |
| --- | --- |
| `presets.json` | your saved presets |
| `settings.json` | language |
| `recent-colors.json` | recent colours in the picker |

Nothing is uploaded anywhere. Videos are read from where they are and never copied.

## Roadmap

Not built yet, ideas only:

- Social post generator (text and image templates in the band style)
- Cover, story and banner templates
- A shared brand kit (colours, fonts, logo) that every tool uses

## Running it

Requires macOS on Apple Silicon, Node 22 or newer and a Rust toolchain ([rustup](https://rustup.rs)).

```sh
npm install
npm run desktop:dev    # hot reload while developing
npm run desktop        # build the frontend and run the app
npm run desktop:build  # unsigned .dmg in src-tauri/target/aarch64-apple-darwin/release/bundle/dmg/
```

The `.dmg` is not code-signed. The first time, right-click the app and choose Open.

Further checks: `npm run build` (type check and bundle) and `npm run lint`.

## For developers and agents

See [AGENTS.md](AGENTS.md) for the architecture, conventions and gotchas. It is the file to read before changing anything, whether you are a person or an AI agent.
