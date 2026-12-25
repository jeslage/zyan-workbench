// Copies the ffmpeg binary that `ffmpeg-static` downloaded into src-tauri/binaries/, where Tauri expects a sidecar
// (`ffmpeg-<target triple>`). ffmpeg-static installs the binary for this machine, so builds are Apple Silicon only.
import { copyFileSync, existsSync, mkdirSync, statSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join } from 'node:path'

if (process.platform !== 'darwin' || process.arch !== 'arm64') {
  console.error('zyan builds on Apple Silicon Macs only')
  process.exit(1)
}
const src = createRequire(import.meta.url)('ffmpeg-static')
if (typeof src !== 'string' || !existsSync(src)) {
  console.error('ffmpeg-static did not install a binary; run `npm install` again')
  process.exit(1)
}
const dest = join('src-tauri', 'binaries', 'ffmpeg-aarch64-apple-darwin')
if (!existsSync(dest) || statSync(dest).size !== statSync(src).size) {
  mkdirSync('src-tauri/binaries', { recursive: true })
  copyFileSync(src, dest)
  console.log(`Copied ffmpeg to ${dest}`)
}
