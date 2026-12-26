# Validação (QA)

## Página com o título gravado na peça (25/12/2026)

Só a página e o design system mudaram; o produto não foi compilado de novo. macOS arm64, um navegador por vez.

| Comando | Resultado |
|---|---|
| `cd qa && npx playwright test --workers=1` | 309 passaram, em Chromium, Firefox e WebKit |
| `WIDE_FONT=1 npx playwright test --project=chromium --workers=1` (Verdana no lugar da fonte do sistema) | 103 passaram |
| `sh scripts/conferir-repo.sh` (com o binário de `release` que já existia) | `aprovado` |

A primeira dobra foi aberta e olhada em 320, 375, 768, 1024, 1440 e 1920 px; a página inteira, em 375, 768, 1440 e 1920 px. As imagens estão em `docs/evidencias/design/` (`fold`, `joining`, `joined`, `page` e `design-system`). A dobra também foi vista em cinza e em cinza invertido, com 360 px de largura.

Correções da revisão, conferidas na mesma rodada de 309:

| Defeito | Antes | Agora |
|---|---|---|
| Vão entre os algarismos de 32.164, no pior par | -0,005 em no Chromium, encostados | o teste exige mais de 0,01 em nos três navegadores, e acusa se o espaço antigo voltar |
| Opção ou variável partida em comando (`-c`, `$PATH`) | partia em 1440 e em 375 px | não parte em nenhuma das 17 larguras; o teste acusa |
| Link vermelho no pior pixel da chapa, no claro | 4,50:1 | 4,73:1 nos três navegadores, em densidade 1 e 2 |

Passaram depois, na execução [51794172267](https://github.com/edsuuu/solobin/actions/runs/51794172267): o job `pagina` no Linux do GitHub, com 309 testes, e `tests/fundo.rs`, que lê um trecho da página. A página publicada responde 200 e é igual à da `main`, mas não foi aberta em navegador depois do envio. Não testado: leitor de tela, aparelho de verdade e os scripts de gravação depois da troca de `site/midia` por `site/media`.

## Troca de nome para solobin (23/12/2026)

Conferida no mesmo Mac arm64, dividido com outras compilações. Os dois PHP foram recompilados porque a pasta do projeto mudou de lugar. A revisão achou o nome antigo nos executáveis do PHP completo, que tinha sido aproveitado; a tabela é da rodada depois da correção, menos `medir.sh`, `gravar-demo.sh` e o tempo do empacotamento, que são da anterior.

| Comando | Resultado |
|---|---|
| `scripts/php-minimo.sh` | saiu 0; `php-config` aponta para a pasta atual |
| `scripts/php-completo.sh` | saiu 0 em 836 s |
| `scripts/prova.sh todos release` (PHP padrão) | saiu 0, 130 testes; avisa que o do Laravel ficou de fora |
| `PHP_ROOT=.php/completo scripts/prova.sh todos release` | saiu 0, 131 testes, com o do Laravel |
| `strings -a` nos quatro binários de `target` e em um projeto novo empacotado com o completo, procurando o nome antigo | 0 ocorrências |
| `solobin run scripts/conferir-completo.php` (binário completo) | cinco linhas `ok` |
| `scripts/medir.sh` | 36.982 requisições por segundo, 20.000 sem falha |
| `scripts/gravar-demo.sh` | saiu 0; `terminal.mp4` de 25 s e as três imagens refeitos e olhados |
| `scripts/conferir-repo.sh --midia` | `aprovado` |
| `examples/demo` empacotado três vezes | 13,5 MB em 61, 56 e 56 ms |

A página foi aberta no Chrome sem janela em 375, 768 e 1440 px, claro e escuro, antes, durante e depois de encaixar as peças. Sem rolagem horizontal; menor contraste nos textos em HTML de 5,67 no escuro e 5,86 no claro. Abaixo de 640 px o código não quebra linha: só o bloco de "Começar" passa da largura em 375 px, e rola dentro da própria caixa. O botão recebe foco pelo Tab, com contorno visível, e responde ao Enter. Com movimento reduzido, encaixa na hora. As imagens estão em `docs/evidencias/design/`.

Passaram depois da troca: o CI em Linux e macOS, com o Firefox do Playwright ([51794172267](https://github.com/edsuuu/solobin/actions/runs/51794172267)), e a publicação da página ([51794172303](https://github.com/edsuuu/solobin/actions/runs/51794172303)). Não testado: leitor de tela e Safari.

## Rodada anterior

Terceira rodada, feita do zero em 23/12/2026 sobre o commit `c5a90df`, antes da troca de nome. Os comandos aparecem com o nome atual. macOS 27 ARM64, Rust 1.97.1, Mac de 8 núcleos dividido com outras compilações (carga entre 5 e 36).

**Resultado:** os 17 critérios passaram; o 17 (Linux), no CI. Os 8 bugs da rodada anterior estão corrigidos. Há 2 bugs novos, pequenos, e 3 observações sobre a página; nada impede o fluxo do README.

### Como foi feito

- Clone do repositório local em pasta temporária vazia, sem PHP nem binário aproveitado de antes, e README seguido na ordem.
- O `git clone` do README aponta para o GitHub, onde o repositório ainda não estava. Em 26/12/2026 ele funcionou sem credencial, no commit `351ddd7`; os passos seguintes não foram refeitos a partir dele.
- Portas 4230 a 4239, e `SOLOBIN_CACHE` na pasta temporária. Uma exceção: para conferir a porta padrão, o executável ficou cerca de 1 s na 8000, que estava livre, mas fica fora da faixa combinada para esta máquina.
- Trabalho pesado na fila do programa, com `CARGO_BUILD_JOBS=2`; os tempos incluem a espera na fila.

### README do zero

| Passo | Resultado |
|---|---|
| `scripts/prova.sh release` (baixa e compila PHP e runtime) | saiu 0 em 420 s |
| `export PATH=...; solobin version` | `solobin 0.1.0`, `PHP 8.5.14 ZTS`, com `curl` e `pdo_sqlite` |
| `solobin new loja && cd loja`, `serve`, `curl` | 200 `olá`; Ctrl+C sai com 0 |
| `solobin dev`, `solobin check` | `olá`; `3 arquivo(s) sem erro de sintaxe` |
| `solobin build` | `loja`, 13,5 MB em 43 ms, `gerado para macOS arm64`; `codesign -v --strict` saiu 0 |
| `./loja` na porta padrão | 200 `olá` em `127.0.0.1:8000` |
| `loja` copiado para pasta vazia, `env -i SOLOBIN_CACHE=... ./loja --port 4237` | 200 `olá`, avisa que está extraindo, cria `loja-dados`, sai com 0 no SIGTERM |
| `scripts/php-completo.sh` | saiu 0 em 773 s |
| `PHP_ROOT=.php/completo scripts/prova.sh release` | saiu 0 em 57 s |
| `solobin run scripts/conferir-completo.php` (binário completo) | cinco linhas `ok`, saída 0 |

### Critérios de aceite

`scripts/prova.sh todos` rodou os testes de todos os critérios com os dois conjuntos de PHP. Os números de teste abaixo são do PHP padrão.

| # | Critério | Estado | Evidência |
|---|---|---|---|
| 1 | Build do runtime | passou | `scripts/php-minimo.sh && cargo build --release` saiu 0; `target/release/solobin version` mostra `PHP 8.5.14 ZTS`, `pdo_sqlite` e `curl`; `solobin run banco.php` (cria, grava, lê e chama `curl_version()`) imprimiu `parafuso` e `8.7.1`, saída 0 |
| 2 | Projeto novo roda | passou | `new`, `serve --port 4230`, `curl -si`: 200 `olá` |
| 3 | Rotas | passou | `rotas`: 6 testes; à mão, `{id}`, `{slug?}`, `where`, grupo com middleware (403 sem a chave, 200 com ela) e controller certos, JSON com `application/json`, `/nada` 404, `DELETE /` 405 com `allow: GET, HEAD` |
| 4 | Requisição e resposta | passou | `sapi`: 23 testes; à mão, upload de 20.971.520 bytes com `max_body_mb = 50` e SHA-256 igual ao da origem; query, formulário, JSON, cookie e cabeçalho certos |
| 5 | Worker persistente | passou | `worker`: 5 testes; `scripts/medir.sh` duas vezes: 34.802 e 32.164 requisições por segundo, 20.000 sem falha (piso 5.000) |
| 6 | Falha contida | passou | `falhas`: 6 testes, e `pool.rs` nos 32 de unidade; à mão, exceção, função inexistente, `exit`, memória e recursão deram 500, laço deu 504 em 5,01 s (limite 5 s), e a requisição seguinte a cada uma deu 200 com o mesmo PID. Com `parallel()` a resposta é outra: ver o bug 1 |
| 7 | Fila cheia | passou | `fila`: 2 testes; à mão, 2 workers, fila 2 e 10 pedidos lentos: 4 com 200, 6 com 503 e `Retry-After: 1` |
| 8 | Paralelismo real | passou | `paralelo`: 11 testes; à mão, 4 tarefas levaram 0,90, 1,18 e 1,19 vez o tempo de uma; chaves na ordem; exceção relançada com a mensagem; recurso capturado, duas closures na mesma linha e `array_map` recusados com o motivo |
| 9 | Worker de fundo e encerramento | passou | `fundo`: 6 testes; à mão, o worker que falha voltou com espera de 0,1 s até 5 s; no SIGTERM o pedido em andamento terminou com 200, `stopping()` passou a `true` e o processo saiu com 0 em 0,7 s |
| 10 | Binário único | passou | `pacote`: 17 testes, com `--stub` em ELF; `examples/demo` empacotado em 76 ms, 13,5 MB; à mão, `env -i` em pasta vazia respondeu igual ao `serve`. O ELF não foi executado |
| 11 | Check | passou | `app/Q.php:3: syntax error, unexpected token "{"`; `check` e `build` saíram 1 e nenhum executável apareceu |
| 12 | Segredos e arquivos | passou | `pacote` e `estatico` (4 testes); à mão, a marca posta em `.env`, `.env.production`, `auth.json`, `config.php`, `database.sqlite` e `storage/` não apareceu no código extraído, e tudo foi listado como fora; `.env` ao lado do binário lido, ambiente real venceu; `/.env`, `/../solobin.toml`, `/%2e%2e/solobin.toml`, `/shell.php`, `/shell.PHP`, `/shell.php/x` e `/.oculto` deram 404 |
| 13 | Limites de entrada | passou | `limites`: 2 testes; à mão, 51 MB com limite de 50 deu 413 em 3 ms, e cabeçalho lento fechou em 2,00 s (limite 2 s) |
| 14 | Modo de desenvolvimento | passou | `dev`: 4 testes; à mão, `olá` virou `alterado` sem reiniciar; o `dev` mostra mensagem, arquivo e linha, e o `serve` só `Erro interno` |
| 15 | Laravel no modo clássico | passou | `PHP_ROOT=.php/completo scripts/prova.sh todos` inclui o teste `laravel`; roteiro à mão abaixo |
| 16 | Documentação | passou | o README levou ao binário rodando sem passo faltando, com o clone da pasta local (o `git clone` do GitHub foi conferido depois, à parte); traz tudo o que o critério pede, e existe `README.en.md` |
| 17 | Linux | passou, no CI | `scripts/prova.sh todos` saiu 0 em Ubuntu 24.04 x86_64 no primeiro push ([51323495250](https://github.com/edsuuu/solobin/actions/runs/51323495250)) e na `main` de hoje ([51794172267](https://github.com/edsuuu/solobin/actions/runs/51794172267)) |

#### Laravel à mão

`composer create-project laravel/laravel`, com banco no caminho padrão e sessão no banco.

| Passo | No projeto | No executável, com `env -i` |
|---|---|---|
| Página inicial | 200 | 200 |
| `run artisan migrate --force` | ok | ok, sem PHP no `PATH` |
| Gravar e ler no SQLite | `["projeto"]` | `["exe"]` |
| Sessão por cookie | 1, 2 | 1, 2 |
| Arquivo do disco `public` em `/storage/a.txt` | 200 | 200 |
| `/.env` | 404 | 404 |

Executável de 49,3 MB, gerado em 1,8 s. Depois do segundo `build` e da troca do executável, a rota respondeu `v2`, e a nota, a sessão (3) e o arquivo continuaram lá. Com `config:cache` feito antes do `build`, a chave do projeto não apareceu no código extraído.

### Suíte inteira e conferência do repositório

| Comando | Resultado |
|---|---|
| `scripts/prova.sh todos` (PHP padrão) | saiu 0, 130 testes; avisa que o do Laravel ficou de fora |
| `PHP_ROOT=.php/completo scripts/prova.sh todos` | saiu 0, 131 testes, nenhum ignorado |
| `scripts/gravar-demo.sh` | saiu 0; `app.png` e `erro-dev.png` idênticos, byte a byte, aos do repositório |
| `scripts/conferir-repo.sh --midia` | `aprovado` |

### Medições

| O quê | Agora | Na página |
|---|---|---|
| Requisições por segundo (`ab -k -c 32 -n 20000`) | 34.802 e 32.164 | 46.877 |
| `build` do exemplo | 13,5 MB, 76 ms | 13,5 MB, 60 ms |
| Duas contagens de primos, em série e com `parallel()` (cinco medianas de 7) | 157 a 173 ms contra 84 a 94 ms | 227 ms contra 137 ms |
| Primeira resposta do binário do Laravel, cache vazio | 1,44 s | não cita |

### Página

Aberta no Chrome sem janela em 375, 768 e 1440 px, claro e escuro: sem rolagem horizontal, as duas imagens carregam e o vídeo toca. A primeira dobra trazia o desenho anterior e o vídeo do terminal. O menor contraste calculado nos textos visíveis de HTML foi 5,82 no escuro e 5,93 no claro; o SVG ficou fora da conta. Leitor de tela não foi conferido.

### Bugs para o dev

Os dois foram corrigidos depois da validação: `TaskTimeout` não tratado agora responde 504 (teste `endless_task_times_out_before_the_request_and_frees_the_thread`), e o README explica a reserva do prazo e que `/healthz` é do runtime.

#### 1. Estouro de prazo dentro de `parallel()` responde 500, antes do prazo

- Passos: `request_timeout = 3` e uma rota que chama `parallel()` com quatro tarefas de CPU de 2,8 s cada.
- Esperado: 200, porque 2,8 s cabem no prazo; acima dele, 504, como diz o README ("o cliente recebe 504 antes").
- Obtido: 500 `Erro interno` em 2,71 s, nas três tentativas; com tarefas de 3,5 s, o mesmo 500 em 2,71 s. Com 2,5 s, 200.
- `docs/decisoes.md` explica a reserva de um décimo do tempo, até 1 s, para a aplicação poder tratar o `TaskTimeout`. O README não fala da reserva, e a exceção não tratada sai como 500. No log, o motivo aparece como `Maximum execution time of 0 seconds exceeded`.

#### 2. Rota `/healthz` do projeto é ignorada sem aviso

- Passos: em projeto novo, `Route::get('/healthz', fn () => 'minha rota');`, `solobin serve` e `curl /healthz`.
- Esperado: `minha rota`, ou o README avisar que o caminho é reservado.
- Obtido: `{"threads":8,"busy":0,"stuck":0,"boots":8}`. A reserva só está em `docs/decisoes.md`.

#### Observações sobre a página

Resolvidas: a página mostra a menor das medidas repetidas (32.164), o aviso do Linux virou um link para os limites, e `laravel.png` foi apagada.

- `46.877` requisições por segundo não se repetiu em duas rodadas de QA (32 a 35 mil).
- A primeira dobra diz "A execução em Linux não foi testada". O padrão de design do programa pede esse tipo de aviso no README, com um link curto na página.
- `site/midia/laravel.png` continua sem uso na página: decidir se entra ou sai.

#### Bugs da rodada anterior

| Bug | Conferido agora |
|---|---|
| `prova.sh todos` falhava no PHP padrão | sai 0 e avisa do teste do Laravel |
| Projeto novo não ignorava o próprio binário | `git status --untracked-files=all` não lista `loja` nem `loja-dados` |
| Função de `routes/web.php` não existe em `parallel()` | o README explica; o caso não foi refeito |
| Recusa por extensão mandava olhar o `check` | termina em `faltam extensões no PHP deste solobin` |
| O vídeo mostrava comandos que não rodavam | cada linha é a que vai ao `bash`; regravado sem erro |
| Primeira execução muda | avisa `extraindo a aplicação em ...` |
| Extração interrompida deixava lixo | a sobra `.tmp-*` some na execução seguinte |
| Barras de `parallel()` fora da proporção | até 0,1% da proporção em toda a rolagem |

### Mídias

| Arquivo | O que mostra | Na página |
|---|---|---|
| `site/midia/terminal.mp4`, `terminal.png` | `new`, `dev`, `build` e o binário rodando em pasta vazia, 25 s | sim |
| `site/midia/app.png` | `examples/demo` empacotado, com duas notas inventadas | sim |
| `site/midia/erro-dev.png` | página de erro do modo `dev` | sim |

As mídias do repositório foram mantidas: a regravação desta rodada deu as mesmas imagens, e no último quadro do terminal só mudaram o tempo do `build` e o nome da pasta de cache. O vídeo não é captura de tela: os comandos e as saídas são de um `bash` real, mas a imagem é desenhada no Chrome sem janela, o ritmo da digitação é do script e a pasta temporária aparece como `~`.

### Não testado

- macOS Intel e Windows; execução de um binário feito com `--stub`.
- `scp` para outra máquina.
- Laravel com MySQL, Vite ou trabalho na fila.
- Gatekeeper com binário baixado da internet.

### Aguarda o dono

- Certificado Apple para assinar e notarizar.
- Máquina Windows e aparelho Android para as etapas seguintes.
