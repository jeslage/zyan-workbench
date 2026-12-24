import { existsSync } from 'node:fs'
import puppeteer, { type Browser } from 'puppeteer-core'

const CANDIDATES = [
  process.env.CHROME_PATH,
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Chromium.app/Contents/MacOS/Chromium',
  '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
  '/usr/bin/chromium-browser',
]

export const chromePath = () => CANDIDATES.find((p): p is string => !!p && existsSync(p))

let browser: Promise<Browser> | null = null

export function getBrowser(): Promise<Browser> {
  const executablePath = chromePath()
  if (!executablePath) return Promise.reject(new Error('Chrome not found (set CHROME_PATH)'))
  browser ??= puppeteer
    .launch({
      executablePath,
      headless: true,
      args: [
        '--ignore-gpu-blocklist', '--enable-unsafe-swiftshader', '--no-first-run', '--disable-background-timer-throttling',
        '--disable-dev-shm-usage', // containers ship a tiny /dev/shm
        // Docker's default seccomp profile blocks Chrome's sandbox. Chrome only ever loads our own render page
        // here (uploads are decoded by ffmpeg and reach it as raw pixels), so this is acceptable in the image.
        ...(process.env.CHROME_NO_SANDBOX ? ['--no-sandbox', '--disable-setuid-sandbox'] : []),
      ],
    })
    .then((b) => {
      b.on('disconnected', () => { browser = null })
      return b
    })
  return browser
}
