// Chrome sem janela controlado pelo protocolo de depuração em um pipe, sem abrir porta.
import { spawn } from 'node:child_process'

const CHROME = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'

export async function openChrome(profile) {
  const chrome = spawn(CHROME, ['--headless=new', '--remote-debugging-pipe', `--user-data-dir=${profile}`,
    '--no-first-run', '--hide-scrollbars', '--use-mock-keychain', 'about:blank'],
  { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] })
  const waiting = new Map()
  let buffer = ''
  let last = 0
  chrome.stdio[4].setEncoding('utf8').on('data', (chunk) => {
    const messages = (buffer + chunk).split('\0')
    buffer = messages.pop()
    for (const message of messages.map((text) => JSON.parse(text))) {
      waiting.get(message.id)?.(message)
      waiting.delete(message.id)
    }
  })
  const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
    const id = ++last
    waiting.set(id, ({ result, error }) => error ? reject(new Error(`${method}: ${error.message}`)) : resolve(result))
    chrome.stdio[3].write(`${JSON.stringify({ id, method, params, sessionId })}\0`)
  })
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' })
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true })
  const page = (method, params) => send(method, params, sessionId)
  await page('Page.enable')

  return {
    page,
    async evaluate(expression) {
      const { result } = await page('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })
      return result.value
    },
    async goto(url, { width, height, scheme = 'dark', motion = 'no-preference' }) {
      await page('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: width < 768 })
      await page('Emulation.setEmulatedMedia', { features: [
        { name: 'prefers-color-scheme', value: scheme }, { name: 'prefers-reduced-motion', value: motion }] })
      await page('Page.navigate', { url })
      // ponytail: espera fixa depois do load; trocar por Page.loadEventFired se uma captura sair pela metade.
      await new Promise((resolve) => setTimeout(resolve, 900))
      await this.evaluate('document.fonts.ready.then(() => true)')
    },
    async screenshot(params = {}) {
      return Buffer.from((await page('Page.captureScreenshot', { format: 'png', ...params })).data, 'base64')
    },
    async close() {
      const exited = new Promise((resolve) => chrome.once('exit', resolve))
      await send('Browser.close').catch(() => chrome.kill())
      await exited
    },
  }
}
