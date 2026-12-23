// Uso: node scripts/conferir-laminas.mjs <pasta temporária> [pasta para capturas]
// Rola a página no Chrome sem janela e falha se alguma lâmina passar por cima de um texto ou se as barras de
// parallel() saírem da proporção dos números ao lado delas.
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { openChrome } from './chrome.mjs'

const [, , work, shots] = process.argv
const page = new URL('../site/index.html', import.meta.url).href

// Roda na página: a caixa da lâmina já transformada contra o limite de baixo do texto do título.
async function measure() {
  const frame = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))
  const titles = [...document.querySelectorAll('.recurso h2')]
  const widths = titles.map(() => new Set())
  const hits = new Set()
  const bars = [...document.querySelectorAll('.barra')]
  const [slow, fast] = bars.map((bar) => parseFloat(bar.querySelector('b').textContent))
  const ratios = []
  for (let top = 0; top <= document.documentElement.scrollHeight - innerHeight; top += 40) {
    scrollTo({ top, behavior: 'instant' })
    await frame()
    const [long, short] = bars.map((bar) => bar.querySelector('span').getBoundingClientRect().width)
    if (short > 2) ratios.push(long / short)
    titles.forEach((title, index) => {
      const style = getComputedStyle(title, '::after')
      const [width, height] = [parseFloat(style.width), parseFloat(style.height)]
      const matrix = new DOMMatrix(style.transform)
      const corners = [[0, -height / 2], [width, -height / 2], [0, height / 2], [width, height / 2]]
      const highest = Math.min(...corners.map(([x, y]) => matrix.transformPoint(new DOMPoint(x, y)).y))
      const middle = title.clientHeight - height / 2
      const text = title.clientHeight - parseFloat(getComputedStyle(title).paddingBottom)
      widths[index].add(matrix.a.toFixed(2))
      if (middle + highest < text) hits.add(title.textContent)
    })
  }
  const drift = Math.max(...ratios.map((ratio) => Math.abs(ratio / (slow / fast) - 1)))
  const overflow = document.documentElement.scrollWidth > innerWidth
  return { titles: titles.length, moving: widths.filter((seen) => seen.size > 2).length, hits: [...hits],
    measured: ratios.length, drift, overflow }
}

const chrome = await openChrome(join(work, 'perfil-laminas'))
try {
  for (const [width, height] of [[375, 812], [768, 1024], [1440, 900]]) {
    for (const scheme of ['dark', 'light']) {
      await chrome.goto(page, { width, height, scheme })
      const result = await chrome.evaluate(`(${measure})()`)
      console.log(`${width} ${scheme}: ${result.titles} títulos, ${result.moving} animados, ${result.hits.length} cobertos, ` +
        `barras a até ${(result.drift * 100).toFixed(1)}% da proporção em ${result.measured} pontos`)
      if (!result.titles || result.moving !== result.titles) throw new Error('a animação das lâminas não foi exercida')
      if (result.hits.length) {
        console.error(`lâmina sobre o texto: ${result.hits.join('; ')}`)
        process.exitCode = 1
      }
      if (!result.measured || !(result.drift < 0.05) || result.overflow) {
        console.error('as barras de parallel() não seguem os números, ou a página rola na horizontal')
        process.exitCode = 1
      }
      if (!shots) continue
      for (const [name, share] of [['inicio', 0.93], ['meio', 0.8], ['fim', 0.3]]) {
        for (const id of ['rotas', 'worker', 'binario']) {
          await chrome.evaluate(`scrollTo({ top: document.getElementById('${id}').getBoundingClientRect().top + scrollY - innerHeight * ${share}, behavior: 'instant' }); new Promise((done) => setTimeout(done, 150, true))`)
          writeFileSync(join(shots, `${width}-${scheme}-${id}-${name}.png`), await chrome.screenshot())
        }
      }
    }
  }
} finally {
  await chrome.close()
}
