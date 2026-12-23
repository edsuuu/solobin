// Uso (por scripts/gravar-demo.sh): node gravar.mjs <canivete> <pasta temporária>
// Manda cada linha do vídeo a um bash de verdade, guarda o que ele devolveu e desenha os passos no Chrome sem janela.
import { execFileSync, spawn } from 'node:child_process'
import { copyFileSync, cpSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { openChrome } from './chrome.mjs'

const [, , binary, work] = process.argv
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const media = join(root, 'site/midia')
const PORT = 4239
const url = `http://127.0.0.1:${PORT}`
const servers = new Set()
mkdirSync(join(work, 'bin'))
mkdirSync(join(work, 'quadros'))
mkdirSync(media, { recursive: true })
symlinkSync(binary, join(work, 'bin/canivete'))
const env = { PATH: `${join(work, 'bin')}:/usr/bin:/bin`, HOME: work }

// Nada gravado pode mostrar a pasta temporária nem a pasta pessoal.
const clean = (text) => text.replaceAll(work, '~').replaceAll('/private/tmp', '~').trimEnd()
const run = (command, cwd) => clean(execFileSync('sh', ['-c', `${command} 2>&1`], { cwd, env, encoding: 'utf8' }))

const answers = () => fetch(url).then(() => true, () => false)

async function until(condition, what) {
  for (let tries = 0; tries < 300; tries++) {
    if (await condition()) return
    await sleep(100)
  }
  throw new Error(`${what} não aconteceu em 30 s`)
}

async function serve(command, args, cwd) {
  if (await answers()) throw new Error(`a porta ${PORT} já está ocupada`)
  const server = spawn(command, args, { cwd, env, stdio: 'ignore' })
  servers.add(server)
  await until(() => server.exitCode !== null || answers(), 'o início do servidor')
  if (server.exitCode !== null) throw new Error(`o servidor terminou com ${server.exitCode}`)

  return async () => {
    const exited = new Promise((done) => server.once('exit', done))
    server.kill('SIGTERM')
    await exited
    servers.delete(server)
  }
}

const steps = []

async function session() {
  if (await answers()) throw new Error(`a porta ${PORT} já está ocupada`)
  const shell = spawn('/bin/bash', ['--noprofile', '--norc'], { cwd: work, env, stdio: ['pipe', 'pipe', 'inherit'] })
  const exited = new Promise((done) => shell.once('exit', done))
  let received = ''
  let folder = '~'
  shell.stdout.setEncoding('utf8').on('data', (chunk) => { received += chunk })
  shell.stdin.write('exec 2>&1\n')

  // O que vai para o bash e o que aparece no vídeo é a mesma variável. A marca diz o código de saída e a pasta.
  const type = async (command, { serves = false } = {}) => {
    const mark = /\n@@(\d+) (.*)@@\n/
    received = ''
    shell.stdin.write(`${command}\nprintf '\\n@@%s %s@@\\n' "$?" "$PWD"\n`)
    await until(() => shell.exitCode !== null || mark.test(received), `o fim de "${command}"`)
    if (serves) {
      await until(answers, `a resposta de "${command}"`)
      await sleep(200)
    }
    const [, status, next] = received.match(mark) ?? [null, 'nenhum', '']
    if (status !== '0') throw new Error(`"${command}" saiu com ${status}:\n${received}`)
    steps.push({ folder, command, output: clean(received.replace(mark, '')) })
    folder = clean(next)
  }

  try {
    await type('canivete new loja')
    await type('cd loja')
    await type(`canivete dev --port ${PORT} &`, { serves: true })
    await type(`curl -s ${url}/`)
    await type('kill %1; wait')
    await type('canivete build')
    await type('mkdir ~/vazia && cp loja ~/vazia && cd ~/vazia && ls')
    await type(`env -i CANIVETE_CACHE=~/cache ./loja --port ${PORT} &`, { serves: true })
    await type(`curl -s ${url}/ola/Canivete | grep h1`)
  } finally {
    // Fora do vídeo, que já acabou.
    shell.stdin.end('kill $(jobs -p); wait\n')
    await exited
  }
}

const TERMINAL = `<!doctype html><meta charset="utf-8"><style>
@font-face { font-family: Lilex; src: url(file://${join(root, 'site/fontes/lilex-bold.woff2')}); font-weight: 700; }
body { margin: 0; width: 960px; height: 640px; overflow: hidden; background: #14171A; color: #E9EDF0;
  font: 19px/29px Menlo, monospace; display: flex; flex-direction: column; }
header { padding: 12px 24px; border-bottom: 4px solid #C81E3A; font: 700 18px Lilex, monospace; }
main { height: 551px; margin: 12px 0; padding: 0 24px; display: flex; flex-direction: column; justify-content: flex-end; overflow: hidden; }
pre { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; font: inherit; }
b { font-family: Lilex, monospace; color: #FF6B78; } i { font-style: normal; color: #A3AEB7; }
</style><header>terminal</header><main><pre></pre></main>`

async function video(chrome) {
  writeFileSync(join(work, 'terminal.html'), TERMINAL)
  await chrome.goto(`file://${work}/terminal.html`, { width: 960, height: 640 })
  const escape = (text) => text.replace(/[&<>]/g, (c) => `&#${c.charCodeAt(0)};`)
  const frames = []
  let shown = ''
  const frame = async (html, seconds) => {
    await chrome.evaluate(`document.querySelector('pre').innerHTML = ${JSON.stringify(html)}`)
    const file = join(work, `quadros/${String(frames.length).padStart(4, '0')}.png`)
    writeFileSync(file, await chrome.screenshot())
    frames.push({ file, seconds })
  }
  for (const { folder, command, output } of steps) {
    const prompt = `${shown}<i>${folder}</i> <b>$</b> `
    for (let end = 3; end < command.length; end += 3) await frame(prompt + escape(command.slice(0, end)), 0.06)
    await frame(prompt + escape(command), 0.4)
    shown = `${prompt}${escape(command)}\n${output ? `<i>${escape(output)}</i>\n` : ''}`
    await frame(shown, output ? 1.4 : 0.3)
  }
  await frame(shown, 3)
  copyFileSync(frames.at(-1).file, join(media, 'terminal.png'))
  const list = [...frames, frames.at(-1)].map(({ file, seconds }) => `file '${file}'\nduration ${seconds}`)
  writeFileSync(join(work, 'quadros.txt'), list.join('\n'))
  execFileSync('ffmpeg', ['-loglevel', 'error', '-y', '-f', 'concat', '-safe', '0', '-i', join(work, 'quadros.txt'),
    '-vf', 'fps=15,format=yuv420p', '-c:v', 'libx264', '-preset', 'slow', '-crf', '28', '-movflags', '+faststart',
    '-map_metadata', '-1', join(media, 'terminal.mp4')])
}

async function pages(chrome) {
  const demo = join(work, 'demo')
  cpSync(join(root, 'examples/demo'), demo, { recursive: true, filter: (from) => !/\/(storage|\.env)$/.test(from) })
  run('canivete build -o ../demo-bin', demo)
  const executable = join(work, 'demo-bin')
  const shot = async (args, path, file, height) => {
    const stop = await serve(executable, [...args, '--port', `${PORT}`], work)
    if (path === '/') {
      for (const texto of ['Conferir o estoque de parafusos', 'Ligar para o fornecedor na sexta']) {
        await fetch(`${url}/notas`, { method: 'POST', body: new URLSearchParams({ texto }), redirect: 'manual' })
      }
    }
    await chrome.goto(`${url}${path}`, { width: 960, height })
    writeFileSync(join(media, file), await chrome.screenshot())
    await stop()
  }
  await shot([], '/', 'app.png', 540)
  await shot(['dev'], '/erro', 'erro-dev.png', 640)
}

let chrome
try {
  await session()
  chrome = await openChrome(join(work, 'chrome'))
  await video(chrome)
  await pages(chrome)
  console.log('Mídias em site/midia: terminal.mp4, terminal.png, app.png, erro-dev.png')
} finally {
  await chrome?.close()
  servers.forEach((server) => server.kill('SIGKILL'))
}
