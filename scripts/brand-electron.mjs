// `electron .` runs the stock Electron.app, so in dev the Dock shows "Electron" and its icon.
// Give that copy our name and icon (the packaged build gets them from electron-builder instead).
import { execFileSync } from 'node:child_process'
import { copyFileSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

const app = join('node_modules', 'electron', 'dist', 'Electron.app')
const plist = join(app, 'Contents', 'Info.plist')
const icon = join(app, 'Contents', 'Resources', 'electron.icns')
const NAME = 'zyan'

const read = (key) => {
  try {
    return execFileSync('plutil', ['-extract', key, 'raw', plist], { encoding: 'utf8' }).trim()
  } catch {
    return ''
  }
}
const sameIcon = () => readFileSync(icon).equals(readFileSync('build/icon.icns'))

if (process.platform === 'darwin' && (read('CFBundleName') !== NAME || read('CFBundleDisplayName') !== NAME || !sameIcon())) {
  for (const key of ['CFBundleName', 'CFBundleDisplayName']) execFileSync('plutil', ['-replace', key, '-string', NAME, plist])
  copyFileSync('build/icon.icns', icon)
  // editing the bundle invalidates its signature; Apple Silicon only runs signed code, so re-sign ad hoc
  execFileSync('codesign', ['--force', '--deep', '--sign', '-', app], { stdio: 'ignore' })
  console.log(`Electron.app is now branded as ${NAME}`)
}
