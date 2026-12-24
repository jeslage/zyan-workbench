import { randomUUID } from 'node:crypto'
import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { app, BrowserWindow, dialog, ipcMain, session, shell } from 'electron'
import { openPage } from './export-window.ts'
import { startServer, type ServerHandle } from '../server/index.ts'

// One data folder for the packaged app and for runs from source (the default would follow the package name).
app.setPath('userData', process.env.ZYAN_USER_DATA ?? join(app.getPath('appData'), 'zyan'))

const devUrl = process.env.ZYAN_DEV_URL
/** The persisted stores of src/storage.ts, as human-readable JSON files. */
const STORE_FILES: Record<string, string> = { presets: 'presets.json', settings: 'settings.json', recentColors: 'recent-colors.json' }
const storePath = (name: unknown) => (typeof name === 'string' && name in STORE_FILES ? join(app.getPath('userData'), 'data', STORE_FILES[name]) : null)
const token = randomUUID()
let server: ServerHandle | null = null

async function createWindow(port: number) {
  const win = new BrowserWindow({
    width: 1440,
    height: 900,
    minWidth: 960,
    minHeight: 600,
    backgroundColor: '#1c1c1f',
    title: 'zyan',
    // No title bar: the traffic lights float over the page, and the strip in index.css makes the top edge draggable.
    titleBarStyle: 'hidden',
    trafficLightPosition: { x: 14, y: 8 },
    webPreferences: { preload: join(app.getAppPath(), 'electron-dist', 'preload.cjs'), sandbox: true, contextIsolation: true },
  })
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:/.test(url)) void shell.openExternal(url)
    return { action: 'deny' }
  })
  if (!devUrl) return void win.loadURL(`http://127.0.0.1:${port}`)
  // `npm run desktop:dev` starts Vite alongside us; wait for it to come up.
  for (let i = 0; i < 60; i++) {
    try {
      return await win.loadURL(devUrl)
    } catch {
      await new Promise((r) => setTimeout(r, 500))
    }
  }
}

if (!app.requestSingleInstanceLock()) app.quit()
else {
  app.on('second-instance', () => {
    const win = BrowserWindow.getAllWindows().find((w) => !w.isDestroyed() && w.isVisible())
    if (win?.isMinimized()) win.restore()
    win?.focus()
  })

  app.whenReady().then(async () => {
    // Packaged builds get build/icon.icns from electron-builder; running from source needs the Dock icon set by hand.
    if (!app.isPackaged) app.dock?.setIcon(join(app.getAppPath(), 'build', 'icon.png'))
    // Only this app knows the token, so pages open in a browser can't talk to the local server.
    session.defaultSession.webRequest.onBeforeSendHeaders({ urls: ['<all_urls>'] }, (details, cb) => {
      const { hostname } = new URL(details.url)
      if (hostname === '127.0.0.1' || hostname === 'localhost') details.requestHeaders['X-Zyan-Token'] = token
      cb({ requestHeaders: details.requestHeaders })
    })

    const root = app.getAppPath()
    server = await startServer({
      distDir: join(root, 'dist'),
      renderPageJs: join(root, 'electron-dist', 'render-page.js'),
      token,
      port: Number(process.env.ZYAN_API_PORT) || 0,
      openPage,
    })

    ipcMain.on('storage:read', (e, name) => {
      const file = storePath(name)
      try {
        e.returnValue = file ? readFileSync(file, 'utf8') : null
      } catch {
        e.returnValue = null // not written yet
      }
    })
    ipcMain.on('storage:write', (e, name, text) => {
      const file = storePath(name)
      try {
        if (!file || typeof text !== 'string' || text.length > 5_000_000) throw new Error('rejected')
        mkdirSync(join(file, '..'), { recursive: true })
        writeFileSync(`${file}.tmp`, text) // write + rename so a crash can't leave a half-written file
        renameSync(`${file}.tmp`, file)
        e.returnValue = true
      } catch {
        e.returnValue = false
      }
    })
    ipcMain.handle('export:chooseDest', async (e, defaultName: unknown) => {
      const base = typeof defaultName === 'string' ? defaultName.replace(/\.[^.]+$/, '').replace(/[^\w.-]+/g, '_') : ''
      const opts = { defaultPath: join(app.getPath('downloads'), `${base || 'video'}-zyan.mp4`), filters: [{ name: 'MP4 video', extensions: ['mp4'] }] }
      const parent = BrowserWindow.fromWebContents(e.sender)
      const res = await (parent ? dialog.showSaveDialog(parent, opts) : dialog.showSaveDialog(opts))
      return res.canceled || !res.filePath ? null : res.filePath
    })
    ipcMain.handle('export:reveal', (_e, path: unknown) => {
      if (typeof path === 'string') shell.showItemInFolder(path)
    })

    await createWindow(server.port)
    app.on('activate', () => {
      if (BrowserWindow.getAllWindows().length === 0 && server) void createWindow(server.port)
    })
  })

  app.on('window-all-closed', () => app.quit())
  app.on('before-quit', () => server?.shutdown())
}
