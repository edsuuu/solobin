// A página de site/ e o design system em seis larguras, nos dois temas, com e sem movimento, nos três navegadores.
// PRINTS=<pasta> grava os prints, só no Chromium. WIDE_FONT=1 troca a fonte do sistema por Verdana.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test, type Locator, type Page } from '@playwright/test';

const root = join(import.meta.dirname, '..');
const site = 'http://solobin.test/site/index.html';
const system = 'http://solobin.test/docs/design-system.html';
const sizes = [[320, 568], [375, 812], [768, 1024], [1024, 768], [1440, 900], [1920, 1080]];
// Entre um desenho e outro: celular deitado, janela dividida e os dois lados de cada limite do CSS.
const betweenSizes = [[640, 900], [641, 900], [667, 375], [844, 390], [899, 700], [900, 700], [932, 430], [1180, 820], [1199, 800], [1200, 800], [1280, 720]];
const uprightLimit = 900;
const joinTime = 900;

type Theme = 'light' | 'dark';
type Motion = 'no-preference' | 'reduce';

let problems: string[];

test.beforeEach(async ({ page, context }) => {
    problems = [];
    page.on('pageerror', (error) => problems.push(`erro na página: ${error.message}`));
    page.on('console', (message) => message.type() === 'error' && problems.push(`erro no console: ${message.text()}`));

    // Os arquivos saem direto do disco: sem servidor, sem porta e sem rede.
    await context.route(/^https?:/, (route) => {
        const { hostname, pathname } = new URL(route.request().url());

        if (hostname !== 'solobin.test') {
            problems.push(`pedido para fora: ${hostname}`);

            return route.abort();
        }

        if (process.env.WIDE_FONT && pathname.endsWith('styles.css')) {
            const css = readFileSync(join(root, pathname), 'utf8').replace('--sans: system-ui', '--sans: Verdana, system-ui').replace('--mono: ui-monospace', '--mono: "DejaVu Sans Mono", Menlo, ui-monospace');

            return route.fulfill({ contentType: 'text/css', body: css });
        }

        return route.fulfill({ path: join(root, pathname) });
    });
});

test.afterEach(() => expect(problems).toEqual([]));

async function open(page: Page, url: string, [width, height]: number[], colorScheme: Theme = 'light', reducedMotion: Motion = 'reduce') {
    await page.setViewportSize({ width, height });
    await page.emulateMedia({ colorScheme, reducedMotion });
    await page.goto(url);
    await page.evaluate(() => document.fonts.ready.then(() => undefined));
}

async function print(page: Page, browserName: string, name: string, fullPage = false) {
    if (!process.env.PRINTS || browserName !== 'chromium') {
        return;
    }

    // O escovado é fixo na janela; na foto da página inteira ele precisa cobrir o documento.
    const brush = fullPage ? await page.addStyleTag({ content: 'body { position: relative } body::before { position: absolute }' }) : null;
    await page.screenshot({ path: join(process.env.PRINTS, `${name}.jpg`), type: 'jpeg', quality: 82, fullPage });
    await brush?.evaluate((node) => (node as Element).remove());
}

// Roda dentro da página e devolve o que está errado nela.
async function inspect(isReduced: boolean) {
    const found = new Set<string>();
    const describe = (node: Element) => `${node.tagName.toLowerCase()} "${(node.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 40)}"`;
    const animations = document.getAnimations();

    if (isReduced && animations.length) {
        found.add(`movimento com prefers-reduced-motion: ${animations.length} animações`);
    }

    animations.forEach((animation) => animation.finish());

    for (const image of document.images) {
        image.loading = 'eager';
        await image.decode().catch(() => found.add(`imagem quebrada: ${image.currentSrc}`));
    }

    if (![...document.fonts].some(({ family, status }) => family.includes('Lilex') && status === 'loaded')) {
        found.add('fonte não carregou: Lilex');
    }

    if (document.documentElement.scrollWidth > document.documentElement.clientWidth) {
        found.add(`rolagem lateral: ${document.documentElement.scrollWidth} px`);
    }

    const ancestors = (node: Element | null): Element[] => (node ? [node, ...ancestors(node.parentElement)] : []);
    const isShown = (node: Element) => !node.closest('.skip, thead') && node.checkVisibility({ visibilityProperty: true, opacityProperty: true });

    type Line = { owner: Element, text: Node, left: number, top: number, right: number, bottom: number };
    const lines: Line[] = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);

    while (walker.nextNode()) {
        const text = walker.currentNode as Text;
        const owner = text.parentElement!;

        if (!text.data.trim() || !isShown(owner) || owner.closest('script, video')) {
            continue;
        }

        const holder = ancestors(owner).find((each) => getComputedStyle(each).display !== 'inline')!.getBoundingClientRect();
        const range = document.createRange();
        range.selectNodeContents(text);
        const rects = [...range.getClientRects()].filter(({ width, height }) => width >= 1 && height >= 1);

        // Endereço comprido pode quebrar em qualquer letra; palavra comum, opção (-c) e variável ($PATH), não.
        for (const { 0: word, index } of rects.length > 1 ? text.data.matchAll(/(?<!\S)(?:[\p{L}\p{N}]{2,20}(?!\S)|--?\w+)|\$\w+/gu) : []) {
            range.setStart(text, index);
            range.setEnd(text, index + word.length);

            if (new Set([...range.getClientRects()].filter(({ width }) => width >= 1).map(({ top }) => Math.round(top))).size > 1) {
                found.add(`palavra partida: ${word}`);
            }
        }

        for (const { left, top, right, bottom } of rects) {
            if (left < -1 || right > innerWidth + 1) {
                found.add(`texto fora da tela: ${describe(owner)}`);
            }

            // No WebKit, o espaço do fim da linha de código fica pendurado para fora da caixa.
            const hanging = owner.closest('pre') ? 10 : 1;

            if (left < holder.left - 1 || right > holder.right + hanging) {
                found.add(`texto vaza da caixa: ${describe(owner)}`);
            }

            // O retângulo da linha inclui a folga da fonte: só conta letra em cima de letra.
            const slack = (bottom - top) / 4;
            lines.push({ owner, text, left, top: top + slack, right, bottom: bottom - slack });
        }
    }

    lines.sort((first, second) => first.top - second.top).forEach((line, position) => {
        for (const other of lines.slice(position + 1)) {
            if (other.top >= line.bottom) {
                break;
            }

            if (other.text !== line.text && other.left < line.right - 1 && line.left < other.right - 1) {
                found.add(`texto sobreposto: ${describe(line.owner)} e ${describe(other.owner)}`);
            }
        }
    });

    // Vão entre a tinta de um algarismo e a do seguinte: abaixo de 1% da letra eles se encostam.
    // A tinta é lida no pixel, com a letra em 400 px: o measureText do WebKit devolve a largura inteira.
    for (const number of document.querySelectorAll('.number')) {
        const { font, fontSize, letterSpacing } = getComputedStyle(number);
        const size = 400;
        const spacing = parseFloat(letterSpacing) / parseFloat(fontSize) * size;
        const context = Object.assign(document.createElement('canvas'), { width: size, height: size }).getContext('2d', { willReadFrequently: true })!;
        context.font = font.replace(fontSize, `${size}px`);
        const glyphs = [...number.textContent!].map((letter) => {
            context.clearRect(0, 0, size, size);
            context.fillText(letter, 0, size * 0.8);
            const { data } = context.getImageData(0, 0, size, size);
            const columns = Array.from({ length: size }, (_, x) => x).filter((x) => Array.from({ length: size }, (_, y) => data[(y * size + x) * 4 + 3]).some((alpha) => alpha > 0));

            return { letter, width: context.measureText(letter).width, left: columns[0], right: columns.at(-1)! + 1 };
        });

        glyphs.slice(1).forEach(({ letter, left }, index) => {
            const previous = glyphs[index];
            const gap = previous.width + spacing - previous.right + left;

            if (gap < size / 100) {
                found.add(`algarismos encostados: ${previous.letter} e ${letter}, vão de ${(gap / size).toFixed(3)} em`);
            }
        });
    }

    const targets: Element[] = [];

    for (const control of document.querySelectorAll('a[href], button, video')) {
        if (!isShown(control)) {
            continue;
        }

        targets.push(control);
        const { width, height } = control.getBoundingClientRect();
        // Link no meio de uma frase tem a altura da linha: é a exceção "inline" da WCAG 2.5.8.
        const isInSentence = getComputedStyle(control).display === 'inline';
        const minimum = innerWidth <= 640 ? 44 : 24;

        if (!isInSentence && (width < 24 || height < minimum - 0.01)) {
            found.add(`alvo menor que ${minimum} px: ${describe(control)} ${Math.round(width)}x${Math.round(height)}`);
        }
    }

    for (const target of [...targets, ...new Set(lines.map(({ owner }) => owner))]) {
        target.scrollIntoView({ block: 'center', behavior: 'instant' });
        const { left, top, right, bottom } = target.getClientRects()[0];
        const above = document.elementFromPoint((left + right) / 2, (top + bottom) / 2);

        if (!above || !(target.contains(above) || above.contains(target))) {
            found.add(`coberto: ${describe(target)} por ${above ? describe(above) : 'nada'}`);
        }
    }

    scrollTo({ top: 0, behavior: 'instant' });

    const luminance = (color: string) => {
        const [red, green, blue] = color.match(/[\d.]+/g)!.slice(0, 3).map((value) => Number(value) / 255).map((value) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4));

        return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    };

    // Em cima de peça o fundo é um degradê: esses textos são medidos no pixel, em outro teste.
    for (const owner of new Set(lines.map((line) => line.owner))) {
        if (owner.closest('.engraved, .rods dd')) {
            continue;
        }

        const paper = ancestors(owner).map((each) => getComputedStyle(each).backgroundColor).find((each) => each !== 'rgba(0, 0, 0, 0)')!;
        const [low, high] = [luminance(getComputedStyle(owner).color), luminance(paper)].sort((first, second) => first - second);
        const ratio = (high + 0.05) / (low + 0.05);

        if (ratio < 4.5) {
            found.add(`contraste ${ratio.toFixed(2)}: ${describe(owner)}`);
        }
    }

    return [...found];
}

// Menor contraste entre a cor do texto e cada pixel que fica atrás dele.
async function pixelContrast(page: Page, target: Locator) {
    await target.evaluate((node) => node.scrollIntoView({ block: 'center', behavior: 'instant' }));
    const { ink, box } = await target.evaluate((node) => {
        const range = document.createRange();
        range.selectNodeContents(node);
        const { x, y, width, height } = range.getBoundingClientRect();

        return { ink: getComputedStyle(node).color, box: { x, y, width, height } };
    });
    const hidden = await page.addStyleTag({ content: '.engraved, .engraved *, .rods b, .intro *, .command * { color: transparent !important; text-shadow: none !important; text-decoration-color: transparent !important; }' });
    const picture = (await page.screenshot({ clip: box })).toString('base64');
    await hidden.evaluate((node) => (node as Element).remove());

    return page.evaluate(async ({ picture, ink }) => {
        const image = new Image();
        image.src = `data:image/png;base64,${picture}`;
        await image.decode();
        const canvas = Object.assign(document.createElement('canvas'), { width: image.width, height: image.height });
        const context = canvas.getContext('2d')!;
        context.drawImage(image, 0, 0);
        const { data } = context.getImageData(0, 0, image.width, image.height);
        const luminance = (channels: number[]) => {
            const [red, green, blue] = channels.map((value) => value / 255).map((value) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4));

            return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
        };
        const text = luminance(ink.match(/[\d.]+/g)!.slice(0, 3).map(Number));
        let worst = 21;

        for (let index = 0; index < data.length; index += 4) {
            const paper = luminance([data[index], data[index + 1], data[index + 2]]);
            worst = Math.min(worst, (Math.max(text, paper) + 0.05) / (Math.min(text, paper) + 0.05));
        }

        return worst;
    }, { picture, ink });
}

// Vãos entre as peças, na medida do desenho: o PHP termina em 338, o anel vai de 446 a 678 e o parafuso começa em 1016.
const gaps = (page: Page) => page.locator('.stage').evaluate((stage) => {
    const [php, http, app] = ['--php', '--http', '--app'].map((name) => Number(getComputedStyle(stage).getPropertyValue(name)));

    return [446 + http - 338 - php, 1016 + app - 678 - http].map(Math.round);
});

for (const [name, url] of [['page', site], ['design-system', system]]) {
    for (const size of sizes) {
        for (const theme of ['light', 'dark'] as const) {
            for (const motion of ['no-preference', 'reduce'] as const) {
                test(`${name}, ${size[0]} px, ${theme}, movimento ${motion}`, async ({ page, browserName }) => {
                    await open(page, url, size, theme, motion);
                    expect(await page.evaluate(inspect, motion === 'reduce')).toEqual([]);

                    if (motion === 'reduce') {
                        name === 'page' && await print(page, browserName, `fold-${size[0]}-${theme}`);
                        await print(page, browserName, `${name}-${size[0]}-${theme}`, true);
                    }
                });
            }
        }
    }

    for (const size of betweenSizes) {
        test(`${name}, entre um desenho e outro, em ${size.join('x')}`, async ({ page }) => {
            await open(page, url, size);
            expect(await page.evaluate(inspect, true)).toEqual([]);
        });
    }
}

for (const size of [...sizes, ...betweenSizes]) {
    test(`as peças mandam na dobra em ${size.join('x')}`, async ({ page, browserName }) => {
        await open(page, site, size);
        const [width, height] = size;
        const isUpright = width < uprightLimit;
        const button = page.locator('.opening button');
        const fold = await page.evaluate(() => {
            const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect().toJSON();

            return { stage: box('.stage'), button: box('.opening button'),
                letters: [...document.querySelectorAll('h1, h2, h3')].map((node) => parseFloat(getComputedStyle(node).fontSize)) };
        });

        expect(fold.letters[0]).toBe(18);
        expect(Math.max(...fold.letters)).toBe(28);
        expect(fold.stage.width).toBe(isUpright ? Math.min(width, 576) : width);
        height >= 560 && expect(fold.button.bottom).toBeLessThanOrEqual(height);
        height >= 560 && expect(fold.stage.height).toBeGreaterThan(height * (isUpright ? 0.6 : 0.5));

        // O que está gravado cabe no corpo da peça, entre os três sulcos e o chanfro, solta e montada.
        const [start, end] = [99, 304];
        const inside = (shift: number, selector: string) => page.locator(selector).evaluate((node, [first, last, vertical]) => {
            const range = document.createRange();
            range.selectNodeContents(node);
            const text = range.getBoundingClientRect();
            const stage = node.parentElement!.getBoundingClientRect();
            const unit = (vertical ? stage.height : stage.width) / 1200;
            // Em pé, o retângulo da linha tem 3 px de folga acima e abaixo da letra.
            const slack = vertical ? 3 : 0;

            return vertical ? [text.top + slack - stage.top - first * unit, last * unit - text.bottom + slack + stage.top] : [text.left - stage.left - (first - 26) * unit, last * unit - text.right + stage.left];
        }, [start + shift, end + shift, isUpright ? 1 : 0]);

        for (const selector of ['.stage h1', '.name.php']) {
            for (const margin of await inside(0, selector)) {
                expect(margin, selector).toBeGreaterThan(0);
            }
        }

        await button.click();
        await expect(button).toHaveText('Desmontar');
        expect(await gaps(page)).toEqual([0, 0]);

        for (const selector of ['.stage h1', '.file']) {
            for (const margin of await inside(223, selector)) {
                expect(margin, selector).toBeGreaterThan(0);
            }
        }

        if (sizes.includes(size)) {
            await print(page, browserName, `joined-${width}-light`);
        }
    });
}

for (const size of [[320, 568], [375, 812], [900, 700], [1440, 900]]) {
    for (const theme of ['light', 'dark'] as const) {
        test(`contraste no pixel do que está gravado, em ${size[0]} px, ${theme}`, async ({ page }) => {
            await open(page, site, size, theme);

            for (const selector of ['.stage h1', '.name.php', '.name.http', '.name.app', '.single .engraved', '.rods dd:nth-of-type(1) b', '.rods dd:nth-of-type(2) b', '.lede + p', '.intro a']) {
                expect.soft(await pixelContrast(page, page.locator(selector)), selector).toBeGreaterThanOrEqual(4.5);
            }

            await page.locator('.opening button').click();
            await expect(page.locator('.opening button')).toHaveText('Desmontar');

            for (const selector of ['.stage h1', '.file']) {
                expect.soft(await pixelContrast(page, page.locator(selector)), selector).toBeGreaterThanOrEqual(4.5);
            }
        });
    }
}

test('montar pelo teclado: o anel entra primeiro, o parafuso fecha e o arquivo aparece gravado', async ({ page, browserName }) => {
    await open(page, site, [1440, 900], 'light', 'no-preference');
    const button = page.locator('.opening button');
    const output = page.locator('.opening .output');
    expect(await gaps(page)).toEqual([108, 338]);
    await expect(output).toHaveText('');
    await expect(page.locator('.file')).toHaveCSS('opacity', '0');

    await button.focus();
    await page.keyboard.press('Enter');
    await expect(button).toHaveText('Montando');
    await page.keyboard.press('Enter');

    // O tempo é posto à mão: assim a ordem não depende da máquina.
    const freeze = (time: number) => page.locator('.stage').evaluate((stage, now) => stage.getAnimations({ subtree: true }).forEach((animation) => {
        animation.pause();
        // Transição pausada depois do fim some de getAnimations e nunca termina.
        animation.currentTime = Math.min(now, Number(animation.effect!.getComputedTiming().endTime) - 1);
    }), time);
    await freeze(joinTime / 2);
    const [ring, bolt] = await gaps(page);
    expect(ring).toBe(0);
    expect(bolt).toBeGreaterThan(200);
    await print(page, browserName, 'joining-1440-light');
    await page.locator('.stage').evaluate((stage) => stage.getAnimations({ subtree: true }).forEach((animation) => animation.finish()));

    await expect(button).toHaveText('Desmontar');
    await expect(button).toBeFocused();
    expect(await gaps(page)).toEqual([0, 0]);
    await expect(output).toContainText('13.5 MB em 61 ms');
    await expect(page.locator('.file')).toHaveCSS('opacity', '1');
    await expect(page.locator('.name.http')).toHaveCSS('opacity', '0');

    await page.keyboard.press('Enter');
    await expect(button).toHaveText('Montar');
    expect(await gaps(page)).toEqual([108, 338]);
    await expect(output).toHaveText('');
});

test('a montagem dura 900 ms e, com movimento reduzido, é na hora', async ({ page }) => {
    await open(page, site, [1440, 900], 'light', 'no-preference');
    const longest = await page.locator('.opening button').evaluate((button) => {
        (button as HTMLButtonElement).click();

        return Math.max(...document.querySelector('.stage')!.getAnimations({ subtree: true }).map((animation) => Number(animation.effect!.getComputedTiming().endTime)));
    });
    expect(longest).toBe(joinTime);

    await open(page, site, [1440, 900], 'light', 'reduce');
    expect(await page.locator('.opening button').evaluate((button) => {
        (button as HTMLButtonElement).click();

        return document.querySelector('.stage')!.getAnimations({ subtree: true }).length;
    })).toBe(0);
    expect(await gaps(page)).toEqual([0, 0]);
});

test('no celular o botão acompanha as peças e sai junto com elas', async ({ page }) => {
    await open(page, site, [320, 568]);
    const button = page.locator('.opening button');
    await expect(button).toBeInViewport({ ratio: 1 });
    await page.locator('.name.app').evaluate((node) => node.scrollIntoView({ block: 'center', behavior: 'instant' }));
    await expect(button).toBeInViewport({ ratio: 1 });
    await page.locator('#rotas').evaluate((node) => node.scrollIntoView({ block: 'start', behavior: 'instant' }));
    await expect(button).not.toBeInViewport();
});

test('as barras de parallel() seguem os números', async ({ page }) => {
    await open(page, site, [1440, 900]);
    const [slow, fast] = await page.locator('.rods dd').evaluateAll((bars) => bars.map((bar) => ({ width: bar.getBoundingClientRect().width, time: parseFloat(bar.textContent!) })));
    expect(fast.width / slow.width).toBeCloseTo(fast.time / slow.time, 3);
});

test('copia o comando de instalação e, sem permissão, deixa o texto selecionado', async ({ page }) => {
    await page.addInitScript(() => Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (text: string) => { (window as any).copied = text; } } }));
    await open(page, site, [1440, 900]);
    const command = 'git clone https://github.com/edsuuu/solobin && cd solobin && scripts/prova.sh release';
    await page.getByRole('button', { name: 'Copiar' }).click();
    await expect(page.locator('#copied')).toHaveText('Copiado. Cole no terminal.');
    expect(await page.evaluate(() => (window as any).copied)).toBe(command);

    await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', { value: { writeText: () => Promise.reject(new Error('negado')) } }));
    await page.getByRole('button', { name: 'Copiar' }).click();
    await expect(page.locator('#copied')).toContainText('está selecionado');
    expect(await page.evaluate(() => getSelection()!.toString())).toBe(command);
});

test('foco visível em todo link e botão, e o atalho leva ao conteúdo', async ({ page }) => {
    await open(page, site, [1440, 900]);
    const controls = page.locator('a[href]:not(video a), button');
    const count = await controls.count();

    for (let index = 0; index < count; index++) {
        const control = controls.nth(index);
        // O Tab do WebKit no macOS pula link; o foco vindo do teclado é o mesmo.
        await page.keyboard.press('Shift');
        await control.focus();
        await expect(control).toHaveCSS('outline-style', 'solid');
        await expect(control).toHaveCSS('outline-width', '2px');
    }

    await page.locator('.skip').focus();
    await expect(page.locator('.skip')).toBeInViewport({ ratio: 1 });
    await page.keyboard.press('Enter');
    await expect(page.locator('main')).toBeFocused();
});

test.describe('sem JavaScript', () => {
    test.use({ javaScriptEnabled: false });

    test('o conteúdo aparece inteiro e nenhum botão morto', async ({ page }) => {
        await page.goto(site);
        await expect(page.locator('button').filter({ visible: true })).toHaveCount(0);
        await expect(page.locator('.opening .output')).toContainText('13.5 MB em 61 ms');
        await expect(page.locator('h1')).toBeVisible();
        await expect(page.locator('.single .engraved')).toContainText('13,5 MB');
    });
});

test('o desenho das peças é o mesmo na página e no design system, e os links de dentro existem', async ({ page }) => {
    const [first, second] = ['site/index.html', 'docs/design-system.html'].map((path) => readFileSync(join(root, path), 'utf8').match(/<!--pieces-->[\s\S]*<!--\/pieces-->/)![0]);
    expect(first).toBe(second);
    await open(page, site, [1440, 900]);
    expect(await page.locator('a[href^="#"]').evaluateAll((links) => links.map((link) => link.getAttribute('href')!).filter((target) => !document.querySelector(target)))).toEqual([]);
});
