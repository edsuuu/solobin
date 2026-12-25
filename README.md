# solobin

Runtime de PHP em Rust, com rotas no estilo do Laravel, `parallel()` em threads e um comando que gera um executável único com o PHP, o servidor HTTP e a aplicação dentro.

![Página do solobin: três peças de aço soltas no mesmo eixo, o PHP com o título gravado, o servidor HTTP e a aplicação em vermelho](docs/evidencias/design/fold-1440-light.jpg)

![As três peças rosqueadas em uma só, com ./loja e 13,5 MB gravados](docs/evidencias/design/joined-1440-light.jpg)

```sh
solobin new loja && cd loja
solobin dev                  # http://127.0.0.1:8000, relê o código a cada requisição
solobin build                # gera ./loja, um arquivo só
scp loja servidor:           # o servidor não precisa ter PHP
./loja                       # rode no servidor
```

**O servidor precisa ter o mesmo sistema e a mesma arquitetura de quem gerou o binário.** O `build` diz o alvo (`gerado para macOS arm64`). Gerado no Mac, o arquivo não inicia em Linux (`Exec format error`). Para Linux, rode o `build` em Linux (na própria máquina ou no CI) ou passe `--stub` com um runtime de Linux.

[English](README.en.md)

## Instalação

Por enquanto, a partir do código. Testado em macOS arm64 e em Ubuntu 24.04 x86_64.

Precisa de Rust 1.97.1, de `cc` e `make` (no macOS, as Command Line Tools; no Ubuntu, também `pkg-config`, `libsqlite3-dev` e `libcurl4-openssl-dev`) e de acesso à internet na primeira vez, para baixar o PHP de php.net e as crates.

```sh
git clone https://github.com/edsuuu/solobin
cd solobin
scripts/prova.sh release                                  # compila o PHP (alguns minutos) e o runtime
export PATH="$PWD/target/minimo/release:$PATH"
solobin version
```

### Qual script de PHP usar

| | `scripts/php-minimo.sh` (padrão) | `scripts/php-completo.sh` |
|---|---|---|
| Para | API, SQLite, chamadas HTTPS por curl | Laravel, openssl, sodium, MySQL |
| Extensões | `ctype`, `curl`, `filter`, `mbstring` (sem `mbregex`), `pdo`, `pdo_sqlite`, `phar`, `session`, `sqlite3`, `tokenizer` e as que todo PHP traz | as do padrão, mais `bcmath`, `dom`, `fileinfo`, `libxml`, `openssl`, `pdo_mysql`, `posix`, `simplexml`, `sockets`, `sodium`, `xml`, `xmlreader`, `xmlwriter`, `zlib` |
| Bibliotecas | usa a `libsqlite3` e a `libcurl` do sistema | compiladas junto |
| Precisa de | `cc`, `make` | `cc`, `make`, `autoconf`, `cmake` |
| Sistema | macOS arm64 e Linux x86_64 | só macOS arm64 |

Com o padrão, o servidor de destino precisa ter `libsqlite3` e `libcurl` (no macOS já vêm; no Linux, instale). Para o completo:

```sh
scripts/php-completo.sh
PHP_ROOT=.php/completo scripts/prova.sh release          # binário em target/completo/release
```

Detalhes e licenças em [docs/php.md](docs/php.md).

## Do projeto ao binário

```sh
solobin new loja
cd loja
solobin serve --port 8000      # em outro terminal: curl http://127.0.0.1:8000/  responde "olá"
```

Pare com Ctrl+C e gere o executável:

```sh
solobin build                  # gera ./loja
./loja                         # serve a aplicação em 127.0.0.1:8000
```

O executável cria a pasta `loja-dados` ao lado dele para o que a aplicação grava. `--data <pasta>` ou `SOLOBIN_DATA` trocam o lugar. O `.env` é lido da pasta do executável.

Há um exemplo com todos os recursos em [examples/demo](examples/demo).

## API

```php
<?php
declare(strict_types=1);

use Solobin\Request;
use Solobin\Route;

Route::get('/', fn () => view('inicio', ['nome' => 'mundo']));

Route::get('/pedidos/{id}', fn (Request $request, int $id) => ['id' => $id]);

Route::post('/relatorio', function (Request $request) {
    [$vendas, $estoque] = parallel([
        fn () => Relatorio::vendas($request->input('mes')),
        fn () => Relatorio::estoque(),
    ]);

    return compact('vendas', 'estoque');
});
```

| | |
|---|---|
| Rotas | `Route::get/post/put/patch/delete`, `{param}`, `{param?}`, `->where()`, `->name()`, `->middleware()`, `Route::group(['prefix' => ..., 'middleware' => [...]], ...)`, closure ou `[Classe::class, 'metodo']` |
| `Request` | `method`, `path`, `query`, `input`, `json`, `header`, `cookie`, `file`, `body`, `ip` |
| Respostas | texto vira HTML, array vira JSON; `response`, `json`, `redirect`, `view` (PHP puro em `views/`, escape com `e()`), `abort` |
| Outros | `env`, `config`, `storage_path`, `route`, `parallel`, `Solobin\stopping()` |

`storage_path()` aponta para `storage/` no projeto (criada por `serve` e `dev`) e para a pasta de dados no executável.

Classes em `app/` carregam como `App\`, e o `vendor/autoload.php` do projeto é usado quando existe.

Comandos: `new`, `serve`, `dev`, `run`, `check`, `build`, `version`, `licenses`.

### solobin.toml

Tudo é opcional. Chave desconhecida é erro.

```toml
mode = "worker"            # "worker" (routes/) ou "classic" (public/index.php)

[server]
listen = "127.0.0.1:8000"
workers = 0                # 0 = um por núcleo
queue = 128                # fila cheia responde 503
max_requests = 500         # recicla o worker; 0 = nunca
request_timeout = 30       # segundos
header_timeout = 10
shutdown_timeout = 10
max_body_mb = 8            # vale também para post_max_size e upload_max_filesize do PHP

[php]
memory_limit = "128M"
ini = { "date.timezone" = "UTC" }

[tasks]
threads = 0                # threads do parallel()

[[worker]]                 # script de fundo, mantido vivo
name = "fila"
script = "workers/fila.php"
threads = 1

[build]
exclude = ["docs"]         # caminhos a mais fora do executável
```

Laravel roda no modo clássico: veja [docs/laravel.md](docs/laravel.md).

## O que o PHP tem de ruim

| Problema | O que o solobin faz | Estado | Limite que fica |
|---|---|---|---|
| Publicar exige PHP, extensões, servidor web e FPM | Um executável com tudo | resolve | Mesmo sistema e arquitetura; no PHP padrão, `libsqlite3` e `libcurl` no servidor |
| Cada requisição sobe a aplicação do zero | Worker persistente | resolve | Estado estático ou global passa entre requisições; `max_requests` atenua |
| Código não roda em paralelo | `parallel()` em threads | resolve | Argumentos e retorno são copiados; uma closure por linha |
| Trabalho de fundo pede Supervisor, cron ou systemd | `[[worker]]` | resolve | Sem fila persistente nem agendador |
| Limite de tempo não é confiável | Vigia de relógio de parede | resolve | Chamada presa no sistema só é interrompida quando volta; o cliente recebe 504 antes |
| Erro só aparece em produção | `check`, e o `build` recusa erro de sintaxe | atenua | Sem verificador de tipos |
| Configuração espalhada | Um `solobin.toml` | resolve | Diretivas do `php.ini` vão em `[php].ini` |
| Qualquer `.php` na pasta pública executa | `public/` nunca entrega nem roda `.php` | resolve | |
| Extensão exige `pecl` e compilador | Dois conjuntos fixos; o `build` recusa o que falta | atenua | Sem extensão dinâmica |
| Uma requisição esperando I/O ocupa uma thread | Pool, fila limitada e 503 | atenua | Sem I/O assíncrono, WebSocket, SSE ou streaming |
| Biblioteca padrão inconsistente, conversão implícita | Projeto novo com `strict_types` | não resolve | É a linguagem |
| O fonte vai junto na entrega | Vai compactado no binário | não resolve | Não é proteção de código |
| JIT | Não ligado | não resolve | Indisponível em PHP com threads no macOS ARM64 |

## Comparação

- **FrankenPHP** já entrega PHP embutido, modo worker e binário único, é maduro e tem apoio da PHP Foundation. **Quem só quer servir Laravel rápido hoje deve usar FrankenPHP com Octane.** O solobin tem outra aposta: empacotar sem compilador, em menos de um segundo no exemplo, e ter rotas e `parallel()` sem instalar pacote. Gerar um binário com a aplicação no FrankenPHP recompila o servidor.
- **`micro.sfx` do StaticPHP** junta um PHP de linha de comando e um `.phar` em um arquivo. É ótimo para ferramentas de terminal, mas não traz servidor HTTP, workers nem paralelismo.

## Limites conhecidos

### Uma closure por linha em `parallel()`

A biblioteca que leva a função para outra thread a encontra pelo número da linha. Isto lança `Solobin\ParallelError`:

```php
parallel([fn () => Relatorio::vendas(), fn () => Relatorio::estoque()]);
parallel(array_map(fn ($id) => fn () => Pedido::total($id), $ids));
```

As duas saídas: uma função em cada linha, ou a forma sem closure.

```php
parallel([
    fn () => Relatorio::vendas(),
    fn () => Relatorio::estoque(),
]);
parallel([[Relatorio::class, 'vendas', $mes], [Relatorio::class, 'estoque']]);
```

A tarefa não carrega `routes/web.php`. Função declarada ali dá `Call to undefined function` dentro de `parallel()`: ponha o código em uma classe de `app/`, ou declare a função em um arquivo que o Composer carregue (`autoload.files`).

Na tarefa, nada é compartilhado: `use (&$total)` altera só a cópia, `$_GET`, `$_POST` e a sessão ficam vazios, e conexão ou arquivo aberto não atravessam. `parallel()` não existe em `solobin run` nem no modo clássico.

O prazo das tarefas é o que resta de `request_timeout` menos um décimo, até 1 s, para a aplicação poder tratar `Solobin\TaskTimeout`. Sem tratamento, o cliente recebe 504.

### Cache

A primeira execução depois de cada `build` extrai o código antes de abrir a porta e avisa no stderr (`extraindo a aplicação em ...`). No projeto novo é imediato; no Laravel foram cerca de 3 s, com a conexão recusada até lá.

O executável extrai o código em `~/Library/Caches/solobin` (macOS) ou `~/.cache/solobin` (Linux). `SOLOBIN_CACHE` troca a pasta, e precisa ser um caminho absoluto. Cada `build` deixa uma pasta por instalação e nada é limpo sozinho, fora a extração interrompida da própria versão; pode apagar com o binário parado.

### O que o build deixa de fora

`.env*`, `auth.json`, `.git/`, `node_modules/`, `tests/`, `storage/`, `database/*.sqlite*`, `bootstrap/cache/*.php`, a pasta de dados, o próprio binário e o que estiver em `[build].exclude`. O `build` lista o que excluiu. Link simbólico faz o `build` recusar, menos `public/storage`.

### Outros

- HTTP/1.1, sem TLS: ponha um proxy na frente.
- `/healthz` é do runtime e responde o estado das threads. Uma rota do projeto com esse caminho não é chamada.
- O corpo da requisição e a resposta ficam inteiros na memória.
- Renomear ou mover o executável muda a pasta de dados padrão.
- Retomar um download de `public/` depois de trocar o executável pode misturar as duas versões (`If-Range` é ignorado pela biblioteca).
- O binário não é assinado com certificado Apple: baixado da internet, o Gatekeeper barra.

## O que foi e o que não foi testado

| | |
|---|---|
| Testado em macOS arm64 | a suíte com o PHP padrão (sem o teste do Laravel, que pede o completo), o empacotamento, o exemplo, e Laravel 13 com SQLite no modo clássico com o PHP completo |
| Testado em Ubuntu 24.04 x86_64 | a suíte com o PHP padrão, no CI, com o executável gerado e rodado ali mesmo |
| Não testado | outras distribuições, Linux arm64, macOS Intel, `--stub` rodando de verdade, Laravel com MySQL, Vite ou fila |
| Fora da v1 | Windows, Android, TLS, HTTP/2, streaming, fila persistente |

## Participar

[Guia de contribuição](CONTRIBUTING.md), [design system da página](docs/design-system.html), [primeiras tarefas](docs/primeiras-tarefas.md), [código de conduta](CODE_OF_CONDUCT.md) e [segurança](SECURITY.md).

## Licença

[Apache-2.0](LICENSE). O executável leva código de terceiros com as licenças deles, inclusive o que vem dentro do fonte do PHP (PCRE2, Lexbor, uriparser, xxHash e outros): veja [NOTICE](NOTICE) e [licenses/](licenses), ou rode `solobin licenses`. Quem recebe o seu binário vê o mesmo com `./loja licenses`. A fonte da página é a Lilex, sob [SIL OFL](site/fonts/OFL.txt).
