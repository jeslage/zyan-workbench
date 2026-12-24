import { BrowserWindow } from 'electron'
import type { PageHandle } from '../server/index.ts'

/** Renders the export page in a hidden window, which runs on the GPU just like the preview does. */
export function openPage(url: string): PageHandle {
  const win = new BrowserWindow({
    show: false,
    width: 1280,
    height: 720,
    webPreferences: { backgroundThrottling: false, sandbox: true, contextIsolation: true },
  })
  let timer: ReturnType<typeof setInterval> | undefined
  const started = Date.now()
  const done = new Promise<string | undefined>((resolve) => {
    win.on('closed', () => resolve(undefined))
    win.webContents.on('render-process-gone', (_e, d) => resolve(`The export window crashed (${d.reason})`))
    win.webContents.on('did-fail-load', (_e, _code, desc) => resolve(`Could not load the export page: ${desc}`))
    timer = setInterval(async () => {
      if (win.isDestroyed()) return
      try {
        const s = (await win.webContents.executeJavaScript('({ ready: !!window.__zyan, done: window.__zyan?.done, error: window.__zyan?.error })')) as { ready: boolean; done?: boolean; error?: string }
        if (s.error) resolve(s.error)
        else if (s.done) resolve(undefined)
        else if (!s.ready && Date.now() - started > 20_000) resolve('The export page did not start')
      } catch {
        /* page still loading */
      }
    }, 300)
  })
  void win.loadURL(url)
  return {
    done,
    close: () => {
      clearInterval(timer)
      if (!win.isDestroyed()) win.destroy()
    },
  }
}
