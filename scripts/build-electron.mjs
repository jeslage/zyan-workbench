// Bundles the desktop shell (main + preload), and the page the hidden export window runs.
import { build } from 'esbuild'

const node = { bundle: true, platform: 'node', format: 'cjs', target: 'node22', packages: 'external', logLevel: 'info' }

await Promise.all([
  build({ ...node, entryPoints: ['electron/main.ts'], outfile: 'electron-dist/main.cjs' }),
  build({ ...node, entryPoints: ['electron/preload.ts'], outfile: 'electron-dist/preload.cjs' }),
  build({ entryPoints: ['src/render-page.ts'], bundle: true, format: 'iife', target: 'chrome130', outfile: 'electron-dist/render-page.js', logLevel: 'info' }),
])
