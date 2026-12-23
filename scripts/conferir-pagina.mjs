// Uso: node scripts/conferir-pagina.mjs <pasta temporária> [pasta para capturas]
// Abre a página no Chrome sem janela e falha se o build não encaixar as três peças, se as barras de parallel()
// saírem da proporção dos números ao lado delas, se um texto ficar abaixo de AA ou se houver rolagem horizontal.
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { openChrome } from './chrome.mjs'

const [, , work, shots] = process.argv
const page = new URL('../site/index.html', import.meta.url).href

// Roda na página. Na vista explodida, o PHP termina em 390, o servidor vai de 548 a 738 e a aplicação começa em 1036.
function assembly() {
  const style = getComputedStyle(document.querySelector('.montagem'))
  const [php, http, app] = ['--php', '--http', '--app'].map((name) => parseFloat(style.getPropertyValue(name)))
  const visible = (selector) => getComputedStyle(document.querySelector(selector)).opacity
  return { gaps: [548 + http - 390 - php, 1036 + app - 738 - http].map(Math.round).join(),
    labels: visible('.rotulos'), single: visible('.unico'), output: document.querySelector('.saida').textContent }
}

async function bars() {
  const frame = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))
  const all = [...document.querySelectorAll('.barra')]
  const [slow, fast] = all.map((bar) => parseFloat(bar.querySelector('b').textContent))
  const ratios = []
  for (let top = 0; top <= document.documentElement.scrollHeight - innerHeight; top += 40) {
    scrollTo({ top, behavior: 'instant' })
    await frame()
    const [long, short] = all.map((bar) => bar.querySelector('span').getBoundingClientRect().width)
    if (short > 2) ratios.push(long / short)
  }
  scrollTo({ top: 0, behavior: 'instant' })
  await frame()
  return { measured: ratios.length, drift: Math.max(...ratios.map((ratio) => Math.abs(ratio / (slow / fast) - 1))),
    overflow: document.documentElement.scrollWidth > innerWidth }
}

// Só textos em HTML; os do desenho são rótulos repetidos embaixo dele.
function contrast() {
  const channels = (color) => color.match(/[\d.]+/g).map(Number)
  const light = (color) => {
    const [red, green, blue] = channels(color).map((value) => value / 255)
      .map((value) => value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4)
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue
  }
  const background = (element) => {
    const color = element ? getComputedStyle(element).backgroundColor : 'rgb(255, 255, 255)'
    return (channels(color)[3] ?? 1) === 0 ? background(element.parentElement) : color
  }
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
  let worst = { ratio: 21 }
  while (walker.nextNode()) {
    const element = walker.currentNode.parentElement
    if (!walker.currentNode.data.trim() || element.closest('svg, script, video')) continue
    const [one, other] = [light(getComputedStyle(element).color), light(background(element))]
    const ratio = (Math.max(one, other) + 0.05) / (Math.min(one, other) + 0.05)
    if (ratio < worst.ratio) worst = { ratio, text: walker.currentNode.data.trim().slice(0, 40) }
  }
  return worst
}

const chrome = await openChrome(join(work, 'perfil-pagina'))
const run = (measure) => chrome.evaluate(`(${measure})()`)
const press = () => chrome.evaluate(`document.querySelector('.comando button').click()`)
const shoot = async (name, params) => shots && writeFileSync(join(shots, `${name}.png`), await chrome.screenshot(params))
const check = (passed, message) => {
  if (passed) return
  console.error(message)
  process.exitCode = 1
}
try {
  for (const [width, height] of [[375, 812], [768, 1024], [1440, 900]]) {
    for (const scheme of ['dark', 'light']) {
      const name = `${width}-${scheme}`
      await chrome.goto(page, { width, height, scheme })
      await sleep(800)
      const apart = await run(assembly)
      check(apart.gaps === '158,298', `${name}: as peças não começam separadas: ${apart.gaps}`)
      check(apart.labels === '1' && apart.single === '0' && !apart.output, `${name}: rótulos errados antes do build`)
      await shoot(`dobra-${name}`)
      await press()
      await sleep(450)
      await shoot(`encaixe-${name}`)
      await sleep(900)
      const joined = await run(assembly)
      check(joined.gaps === '0,0', `${name}: sobrou vão depois do build: ${joined.gaps}`)
      check(joined.labels === '0' && joined.single === '1' && joined.output, `${name}: rótulos errados depois do build`)
      await shoot(`montada-${name}`)
      await press()
      await sleep(1000)
      const { measured, drift, overflow } = await run(bars)
      check(measured && drift < 0.05, `${name}: as barras de parallel() não seguem os números`)
      check(!overflow, `${name}: a página rola na horizontal`)
      const { ratio, text } = await run(contrast)
      check(ratio >= 4.5, `${name}: contraste de ${ratio.toFixed(2)} em "${text}"`)
      if (shots) {
        // Parada: a captura da página inteira não rola, e as barras ficariam no começo da animação.
        await chrome.goto(page, { width, height, scheme, motion: 'reduce' })
        await chrome.evaluate(`Promise.all([...document.images].map((image) => { image.loading = 'eager'; return image.decode() })).then(() => true)`)
        const full = await chrome.evaluate('document.documentElement.scrollHeight')
        await shoot(`pagina-${name}`, { captureBeyondViewport: true, clip: { x: 0, y: 0, width, height: full, scale: 1 } })
      }
      console.log(`${name}: peças encaixam, barras a até ${(drift * 100).toFixed(1)}% da proporção em ${measured} pontos, ` +
        `menor contraste ${ratio.toFixed(2)}`)
    }
  }
  await chrome.goto(page, { width: 1440, height: 900, motion: 'reduce' })
  await press()
  const still = await run(assembly)
  check(still.gaps === '0,0' && still.single === '1', 'com movimento reduzido, o build não encaixa as peças na hora')
} finally {
  await chrome.close()
}
