// Runs the app from source. `electron .` would use the stock Electron.app, which macOS labels "Electron"
// in the Dock, so run a renamed copy of it instead (the packaged build is named by electron-builder).
import { execFileSync, spawn } from 'node:child_process'
import { existsSync, readFileSync, renameSync, rmSync, writeFileSync, copyFileSync } from 'node:fs'
import { join } from 'node:path'

const NAME = 'zyan'
const src = join('node_modules', 'electron', 'dist', 'Electron.app')
const dest = join('.dev', `${NAME}.app`)
const stamp = join('.dev', 'stamp')
const exe = join(process.platform === 'darwin' ? dest : '', 'Contents', 'MacOS', NAME)
const version = JSON.parse(readFileSync(join('node_modules', 'electron', 'package.json'), 'utf8')).version
const want = `${version}:${readFileSync('build/icon.icns').length}`

if (process.platform !== 'darwin') {
  console.error('The dev launcher is macOS only')
  process.exit(1)
}

if (!existsSync(exe) || !existsSync(stamp) || readFileSync(stamp, 'utf8') !== want) {
  rmSync('.dev', { recursive: true, force: true })
  execFileSync('mkdir', ['-p', '.dev'])
  execFileSync('cp', ['-cR', src, dest]) // -c: APFS clone, instant and takes no extra space
  const plist = join(dest, 'Contents', 'Info.plist')
  const set = (key, value) => execFileSync('plutil', ['-replace', key, '-string', value, plist])
  set('CFBundleName', NAME)
  set('CFBundleDisplayName', NAME)
  set('CFBundleExecutable', NAME)
  set('CFBundleIdentifier', 'com.convoyinteractive.zyan.dev')
  renameSync(join(dest, 'Contents', 'MacOS', 'Electron'), exe)
  copyFileSync('build/icon.icns', join(dest, 'Contents', 'Resources', 'electron.icns'))
  // editing the bundle invalidates its signature, and Apple Silicon only runs signed code
  execFileSync('codesign', ['--force', '--deep', '--sign', '-', dest], { stdio: 'ignore' })
  writeFileSync(stamp, want)
  console.log(`Created ${dest}`)
}

spawn(exe, ['.', ...process.argv.slice(2)], { stdio: 'inherit' }).on('exit', (code) => process.exit(code ?? 0))
