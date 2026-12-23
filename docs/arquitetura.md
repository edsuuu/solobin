# solobin: arquitetura

## Desenho

```
                    um processo, um executável
┌──────────────────────────────────────────────────────────────────┐
│  main.rs  →  cmd/{serve,run,build,check,new}                     │
│                                                                  │
│  http.rs (tokio + hyper)        pool.rs (núcleo, sem PHP)        │
│   aceita, limita, serve          fila limitada, supervisão,      │
│   public/, monta Request  ───►   reciclagem, vigia de tempo      │
│                                        │                         │
│                                        ▼                         │
│  php/ (borda FFI)   PhpThread: uma thread do sistema por worker  │
│   shim.c  ◄──────── sb_execute / sb_interrupt                    │
│   SAPI "solobin"    callbacks: escrever, ler corpo, cabeçalho,   │
│                     próxima requisição, tarefa                   │
│        │                                                         │
│        ▼                                                         │
│  libphp.a (PHP 8.5 ZTS, embed, estático)                         │
│        │                                                         │
│        ▼                                                         │
│  php/ do framework (Route, Request, Response, parallel) + app    │
│                                                                  │
│  bundle.rs: seção __solobin do executável ⇄ pasta de cache       │
└──────────────────────────────────────────────────────────────────┘
```

Três tipos de thread PHP, todos sobre o mesmo `pool.rs`:

- **Workers HTTP.** Sobem a aplicação uma vez e atendem requisições em laço.
- **Threads de tarefa.** Sobem sob demanda até `tasks.threads` e executam o que `parallel()` manda.
- **Workers de fundo.** Um script por thread, reiniciado quando termina.

O I/O de rede fica em 2 threads do tokio. PHP nunca roda em thread do tokio.

## O que é reaproveitado e o que é diferencial

| Peça | Origem | Versão | Papel |
|---|---|---|---|
| Interpretador e extensões | php.net | 8.5.14 | Compilado com `--enable-embed=static --enable-zts`. O conjunto padrão já traz PDO, SQLite e curl, ligados às bibliotecas do sistema |
| Build do PHP com bibliotecas estáticas | StaticPHP (`static-php-cli`) | 3.0.1 | `spc build:php-embed --enable-zts` gera o conjunto completo: openssl, sodium, pdo_mysql e o que o Laravel exige, com curl e sqlite estáticos |
| Injeção do pacote no executável | `libsui` (Deno) | 0.16.4 | Seção nova no Mach-O com assinatura ad hoc refeita; anexo no ELF; recurso no PE |
| Servidor HTTP | `hyper` + `hyper-util` + `tokio` | 1.13.1, 0.1.22, 1.55.0 | HTTP/1.1, limites e encerramento gracioso |
| Arquivos estáticos | `tower-http` `ServeDir` | 0.7.1 | Travessia de caminho, `Range`, `ETag` já testados |
| Função entre threads | `laravel/serializable-closure` | 2.2.0 | Serializa a closure para a thread de tarefa. Acha a closure pela linha e não distingue duas na mesma linha; `parallel()` confere antes e recusa |
| Sequência de reinício por requisição no modo worker | `frankenphp.c` (MIT) e `ext-php-rs` `embed/worker.rs` | v1.14.2, 0.17.4 | Estudados e portados com atribuição; não são dependência |

**FrankenPHP** já entrega PHP embutido, modo worker, pool de threads e binário único, com apoio da PHP Foundation. Quem só quer servir Laravel rápido hoje deve usar FrankenPHP com Octane, e o README diz isso. Não é base do solobin porque é uma biblioteca Go (cgo): embuti-la em um runtime Rust traria o runtime do Go junto, e gerar o binário de uma aplicação exige recompilar o servidor com `EMBED=... ./build-static.sh` (minutos, com toolchain ou Docker).

**Diferencial do solobin:**

1. Empacotar em segundos, sem compilador: o runtime pronto recebe a aplicação como seção do executável (medido: 30 MB em 135 ms).
2. Paralelismo no código do usuário com a forma do `Concurrency::run` do Laravel, em threads e não em processos.
3. Framework mínimo embutido: `Route::get` funciona sem `composer install`.
4. Limite de tempo por vigia em Rust, igual em macOS e Linux.
5. `.php` em `public/` nunca executa.

## Módulos

| Módulo | Responsabilidade | Depende de |
|---|---|---|
| `src/main.rs`, `src/cmd/*.rs` | Linha de comando. Cada subcomando em um arquivo | tudo abaixo |
| `src/config.rs` | `solobin.toml` → `Config` validada, com padrões, modo e diretivas do PHP | `serde`, `toml` |
| `src/dotenv.rs` | Lê o `.env` da pasta base e o põe no ambiente do processo antes de o PHP subir | biblioteca padrão |
| `src/environment.rs` | Antes de o PHP subir: `.env`, pasta de dados, variáveis do Laravel empacotado e ida para a raiz da aplicação | `bundle`, `dotenv` |
| `src/pool.rs` | **Núcleo.** Fila limitada, despacho, reciclagem, reinício com espera, thread presa com teto, prazo sem corrida, encerramento. Não conhece PHP nem HTTP | biblioteca padrão |
| `src/http.rs` | Aceitar conexão, limites, `public/`, traduzir HTTP ⇄ `Job`/`Outcome` | `hyper`, `tower-http`, `pool` |
| `src/tasks.rs` | Corretor de `parallel()`: recebe lotes de uma thread PHP e distribui às threads de tarefa | `pool` |
| `src/php/shim.c`, `shim.h` | SAPI própria, ciclo de requisição, funções nativas `solobin_*`. Todo `zend_try` mora aqui | `libphp.a` |
| `src/php/mod.rs` | Envelope seguro do shim: `Engine`, `PhpThread` e os dois `Runner` de script PHP, `Worker` e `Classic` | `shim.c`, `pool` |
| `src/php/request.rs` | `Job` → textos e variáveis de `$_SERVER` que o PHP lê | `pool` |
| `src/php/watchdog.rs` | Vigia de tempo: uma thread que interrompe a execução cujo prazo venceu | `shim.c` |
| `src/bundle.rs` | Formato do pacote, exclusões, injeção com `libsui`, extração atômica para o cache | `libsui`, `tar`, `flate2`, `sha2` |
| `src/target.rs` | Lê o cabeçalho do runtime que recebe o pacote: sistema, arquitetura, arquivo incompleto, pacote que já existe e folga no Mach-O | `libsui` |
| `php/` | Framework em PHP: `Route`, `Router`, `Request`, `Response`, ajudantes, laço do worker, `parallel()` | funções `solobin_*` |
| `templates/` | Esqueleto de `solobin new` | |
| `scripts/` | `php-minimo.sh` (tarball do php.net; conjunto padrão, com PDO, SQLite e curl do sistema) e `php-completo.sh` (StaticPHP; openssl, sodium, pdo_mysql, Laravel) | |

A interface `Runner` existe porque há duas implementações reais: a thread PHP e o falso dos testes do pool, que roda sem PHP em milissegundos.

## Contratos

### Shim C (`shim.h`)

```c
/* Marcas da máquina virtual do PHP; valem até sb_thread_detach da mesma thread. */
typedef struct {
  void *vm_interrupt, *timed_out;
} sb_thread;

/* Os textos apontados valem até a próxima chamada de sb_host_next_request ou o fim de sb_execute. */
typedef struct {
  const char *script; /* caminho absoluto */
  const char *method; /* NULL fora de um pedido HTTP */
  const char *uri, *query, *content_type, *cookie, *authorization;
  long content_length;
  const char *const *variables; /* pares nome, valor de $_SERVER */
  size_t n_variables;           /* número de pares */
  const char *const *argv;
  int argc; /* maior que zero só na linha de comando */
} sb_request;

/* Uma vez por processo, antes de qualquer thread. `name` é o PHP_SAPI; `dev` aparece em solobin_info().
 * 0 = ok. */
int sb_startup(const char *name, const char *ini_entries, int dev);
sb_thread sb_thread_attach(void);
void sb_thread_detach(void);
/* 0 a 255: código de saída do script; -1: a requisição não iniciou. Nenhum longjmp sai daqui. */
int sb_execute(const sb_request *request, void *host);
/* De qualquer thread. Quem chama garante que a thread ainda está no trabalho que venceu. */
void sb_interrupt(const sb_thread *thread);
/* Da própria thread, entre um trabalho e outro. */
void sb_clear_interrupt(void);

/* Implementados em Rust. Nunca propagam panic nem chamam o PHP de volta. */
size_t sb_host_write(void *host, const char *data, size_t length);
size_t sb_host_read_body(void *host, char *buffer, size_t length);
void sb_host_status(void *host, int status);
void sb_host_header(void *host, const char *line, size_t length);
int sb_host_next_request(void *host, sb_request *next); /* bloqueia; 0 = encerrar */
void sb_host_finish_request(void *host);
int sb_host_next_task(void *host, sb_task *next); /* bloqueia; 0 = encerrar; vale até sb_host_finish_task */
void sb_host_finish_task(void *host, const char *data, size_t length);
/* Bloqueia até todas terminarem e troca cada tarefa pela resposta. 0 = não há threads de tarefa aqui. */
int sb_host_parallel(void *host, sb_task *tasks, size_t count);
void sb_host_time_limit(void *host, long seconds); /* conta a partir de agora; 0 = sem prazo */
int sb_host_stopping(void *host);                   /* 1 = o servidor está encerrando */
void sb_host_log(const char *message);
```

`sb_task` é `{data, length, failure}`: a tarefa vai e a resposta volta no mesmo lugar. `failure`: 0 terminou, 1 passou do prazo, 2 sem thread livre, 3 `exit` ou erro fatal.

Funções nativas do módulo `solobin`: `solobin_handle_request(callable): bool`, `solobin_handle_task(callable): bool`, `solobin_parallel(array $payloads): array`, `solobin_stopping(): bool`, `solobin_info(): array`. O framework em PHP é o único cliente delas.

`sb_startup` recebe as diretivas já montadas, nesta ordem: `max_execution_time=0`, `variables_order=EGPCS`, `request_order=GP`, `post_max_size` e `upload_max_filesize` iguais a `max_body_mb`, `memory_limit`, e por último o que vier em `[php].ini`, que sobrescreve. O ambiente do processo entra em `$_SERVER` e `$_ENV` nos modos worker, clássico e `run`. No comando `run` a SAPI se apresenta como `cli`, para `artisan` e Symfony Console se reconhecerem em console (o Laravel decide por `PHP_SAPI === 'cli'`).

`sb_interrupt` marca a thread, não a requisição. Quem garante que a marca cai no trabalho certo é o pool, com `sb_clear_interrupt`: ver "Prazo vence no instante em que a requisição termina" em Falhas.

### Núcleo (`pool.rs`)

```rust
pub trait Runner: Send + 'static {
    /// Roda até a caixa de entrada fechar ou o script terminar.
    fn run(&mut self, inbox: &Inbox) -> Exit;          // Exit::{Closed, Recycle, Crashed(String)}
}
pub struct PoolConfig { pub threads: usize, pub queue: usize, pub max_jobs: u32, pub timeout: Duration, pub lazy: bool, pub max_stuck: usize }
// max_jobs 0 = sem reciclagem; max_stuck = teto de threads presas (workers)
pub struct Pool { /* ... */ }
impl Pool {
    pub fn start(cfg: PoolConfig, make: impl Fn() -> Box<dyn Runner> + Send + Sync + 'static) -> Pool;
    pub fn submit(&self, job: Job) -> Result<Ticket, Busy>;   // Ticket::wait() -> Outcome::{Done(Reply), TimedOut, Failed}
    pub fn shutdown(&self, grace: Duration);
    pub fn stats(&self) -> Stats;                              // threads, ocupadas, presas, inicializações
}
```

`Job` e `Reply` são bytes e metadados; o pool não interpreta. `http.rs` e `tasks.rs` dão o significado.

### API em PHP

```php
Route::get|post|put|patch|delete(string $uri, callable|array $action): RouteItem   // ->where(), ->middleware(), ->name()
Route::group(['prefix' => ..., 'middleware' => [...]], callable $routes): void
Request: method(), path(), query(), input(), json(), header(), cookie(), file(), body(), ip()
response(string $body = '', int $status = 200, array $headers = []), json(), redirect(), view(), abort()
parallel(array $tasks): array          // resultados na ordem das chaves
Solobin\stopping(): bool               // em um worker de fundo: o servidor está encerrando
env(), config(), storage_path(), e(), route()
```

Valor de retorno da rota: `string` vira HTML, `array` e `JsonSerializable` viram JSON, `Response` sai como está.

### `solobin.toml`

```toml
mode = "worker"            # "worker" (routes/) ou "classic" (public/index.php); se ausente: "classic" quando existe public/index.php

[server]
listen = "127.0.0.1:8000"
workers = 0                # 0 = núcleos
queue = 128
max_requests = 500         # 0 = sem reciclagem
request_timeout = 30       # s; aceita fração (0.5)
header_timeout = 10        # s
shutdown_timeout = 10      # s
max_body_mb = 8            # limite do HTTP; também vira post_max_size e upload_max_filesize

[php]
memory_limit = "128M"
ini = { "date.timezone" = "UTC" }   # aplicado por último; sobrescreve as diretivas derivadas

[tasks]
threads = 0                # 0 = núcleos; sobem sob demanda

[[worker]]
name = "fila"
script = "workers/fila.php"
threads = 1

[build]
exclude = ["docs"]         # arquivos e pastas a mais que ficam fora do executável
```

Chave desconhecida é erro, com o nome da chave.

### Pacote

Conteúdo da seção `__solobin`: `"SOLO1"` + SHA-256 (32 bytes) do `tar.gz` + tamanho (8 bytes) + `tar.gz`. A chave da pasta de cache é o SHA-256 dessa soma com o caminho do executável e o da pasta de dados, então iniciar não relê o pacote e cada instalação tem a sua cópia do código. As datas dentro do tar são fixas, para o mesmo projeto gerar o mesmo pacote; os arquivos extraídos ficam com a data da extração.

Fora do pacote por padrão: `.env*`, `auth.json`, `.git/`, `node_modules/`, `tests/`, `storage/`, `database/*.sqlite*`, `bootstrap/cache/*.php` (a pasta vai, vazia, porque o Laravel exige que exista e seja gravável) e o próprio binário de saída. `[build].exclude` acrescenta. O `build` termina listando o que ficou de fora por essas regras.

Três dessas exclusões existem porque são segredo ou dado local com nome previsível. `bootstrap/cache/config.php` guarda `APP_KEY` e senha do banco já resolvidos depois de um `artisan config:cache`, e ainda faria o Laravel ignorar o `.env` do servidor. `auth.json` é a credencial do Composer. `database/*.sqlite*` é o banco de desenvolvimento.

Ficam de fora também o que `[build].exclude` lista (caminhos a partir da raiz, sem `*`) e a pasta de dados de um executável que rodou dentro do projeto, em qualquer lugar e com qualquer nome: o runtime deixa nela o arquivo `.solobin-dados`. Sem ele, vale o nome `<executável>-dados` ao lado do executável. Se a marca está na raiz do projeto, o `build` recusa.

Link simbólico faz o `build` recusar, com uma exceção: `public/storage` apontando para `storage/app/public`, criado por `artisan storage:link`, fica de fora e o runtime serve `/storage/*` no lugar dele (ver Segurança).

O alvo é o do runtime que recebe o pacote: o próprio executável ou o arquivo de `--stub`. O `build` lê o cabeçalho (Mach-O, ELF ou PE, e a arquitetura) e imprime `gerado para macOS arm64`. Não há compilação cruzada: binário gerado no Mac não roda em Linux.

O framework em PHP viaja do mesmo jeito dentro do runtime (`include_bytes!` de um tar gerado no `build.rs`) e é extraído para `runtime-<sha>` no mesmo cache.

## Fluxos

**Requisição no modo worker.** `hyper` lê cabeçalhos e corpo (até `max_body`) → caminho existe em `public/` e não é `.php`: `ServeDir` responde → senão `pool.submit` → thread PHP parada em `solobin_handle_request` acorda, o shim refaz `$_SERVER`, `$_GET`, `$_POST`, `$_COOKIE`, `$_FILES` e a saída → o roteador em PHP acha a rota, roda middleware e ação → a saída passa por `sb_host_write` para um buffer → `sb_host_finish_request` devolve `Reply` → `hyper` responde. O vigia arma o prazo quando a thread pega o trabalho.

**Modo clássico.** Igual até o pool; a thread chama `sb_execute(public/index.php)` por requisição: `php_request_startup`, executa, `php_request_shutdown`. É o ciclo normal do PHP, com opcache.

**`parallel()`.** O PHP confere que cada closure é a única que começa na sua linha (contagem por `PhpToken`, guardada por arquivo e linha; mais de uma é exceção antes de despachar), que nenhuma outra começa na linha em que ela termina e que nada capturado é recurso, serializa cada função e chama `solobin_parallel` → o shim entrega os bytes a `tasks.rs` → threads de tarefa (paradas em `solobin_handle_task`) desserializam, executam e devolvem `serialize` do retorno ou da exceção → quem chamou acorda com todos os resultados. Chamado de dentro de uma tarefa, `parallel()` executa em série na própria thread.

**`build`.** `check` em todos os `.php` → tar.gz dos arquivos permitidos → `libsui` injeta no runtime (o próprio executável em execução, ou `--stub`) e refaz a assinatura ad hoc (só em Mach-O) → grava com modo 0755 → imprime tamanho, tempo, alvo e o que ficou de fora.

**Início do binário empacotado.** Acha a seção → lê o cabeçalho → `<cache>/<nome>-<chave>` (12 dígitos da soma do pacote com os caminhos do executável e dos dados) existe: usa (só um `rename` a cria, então ela está completa) → senão avisa no stderr, pega a trava da pasta do cache, apaga o `<pasta>.tmp-*` de uma extração interrompida, extrai para `<pasta>.tmp-<pid>` e renomeia → a raiz da aplicação é essa pasta; a pasta de dados é outra: `--data`, `SOLOBIN_DATA` ou `<pasta do executável>/<nome>-dados`, que não depende de onde o comando foi chamado.

**Ambiente e `.env`.** Antes de subir o PHP, em `serve`, `dev`, `run` e no binário empacotado, o runtime lê o `.env` da pasta base (raiz do projeto; pasta do executável quando empacotado) e põe cada variável no ambiente do processo, sem trocar a que já existe no ambiente real. O PHP enxerga tudo em `$_SERVER`, `$_ENV` e `getenv()`, no modo worker e no clássico. É por aí que o Laravel empacotado recebe `APP_KEY`: ele procuraria o `.env` na pasta extraída, onde o arquivo não existe. Mudou o `.env`, reinicie.

**Laravel empacotado.** Pacote com `artisan`: o runtime define `LARAVEL_STORAGE_PATH=<dados>` e cria o esqueleto de `storage/`. Se `DB_DATABASE` não veio do ambiente nem do `.env` e a conexão é sqlite (`DB_CONNECTION` ausente ou `sqlite`), define `DB_DATABASE=<dados>/database.sqlite`. A migração roda pelo próprio binário: `./loja run artisan migrate --force` executa o script a partir da raiz extraída, com o mesmo ambiente do servidor, e cria o arquivo do banco.

## Decisões

| Decisão | Escolha | Alternativa | Motivo |
|---|---|---|---|
| Origem do `libphp.a` | Tarball do php.net para o conjunto padrão, com PDO, SQLite e curl ligados às bibliotecas do sistema; StaticPHP 3.0.1 para o completo | Só StaticPHP; Homebrew; padrão sem banco nem curl | O padrão só precisa de `cc` e `make`. O revisor do plano compilou o 8.5.14 ZTS com `--enable-pdo --with-pdo-sqlite --with-sqlite3 --with-curl` em 3 min 18 s e rodou PDO sqlite e `curl_version()`; as dependências novas são `/usr/lib/libsqlite3.dylib` e `/usr/lib/libcurl.4.dylib`, que vêm no macOS. Assim a v1 acessa banco e faz chamada HTTPS mesmo se o completo não sair. StaticPHP resolve openssl, sodium e mysql estáticos em macOS, Linux e Windows, mas depende da API do GitHub (60 chamadas por hora sem token) e, no macOS, de `automake`, `re2c` e `bison` 3, que ele instala pelo Homebrew se deixarem |
| Versão do PHP | 8.5 | 8.6.1 (atual), 8.4 | 8.5 é o padrão do StaticPHP 3.0.1 e do FrankenPHP; 8.6 tem um mês e extensões ainda se ajustando |
| Ligação Rust ⇄ PHP | Shim em C próprio, API plana | `ext-php-rs` 0.17.4 com `embed` | Bailout do PHP é `longjmp`: atravessar quadro Rust é comportamento indefinido. No shim, todo `zend_try` fica em C. O protótipo precisou de 98 linhas de C |
| SAPI | Própria (`solobin`) | SAPI `embed` do PHP | A `embed` não tem requisição HTTP: sem `$_POST`, upload nem cabeçalhos |
| Superglobais no modo worker | Refazer a cada requisição, como o FrankenPHP | Passar a requisição como objeto e ignorar superglobais | Um caminho só para worker e clássico; upload, sessão e `php://input` do próprio PHP continuam valendo |
| Roteador | Em PHP | Em Rust, com tabela exportada | A tabela já fica na memória do worker; em Rust seriam duas implementações da mesma regra |
| Limite de tempo | Vigia em Rust que marca `timed_out` e `vm_interrupt` da thread alvo | `max_execution_time` do PHP | No macOS com ZTS o PHP usa `setitimer`, sinal do processo: `set_time_limit(1)` matou o processo com SIGALRM no protótipo. O vigia interrompeu um laço infinito em 505 ms e a thread seguiu viva. `set_time_limit` vira ajuste do prazo do vigia |
| Paralelismo | Pool próprio de threads de tarefa | `ext-parallel` (pecl) | O pool próprio controla o total de threads junto com os workers HTTP e reaproveita a supervisão. `ext-parallel` cria runtimes fora do controle do runtime e restringe o que a closure pode fazer |
| Função entre threads | `laravel/serializable-closure` embutida | Só nome de função mais argumentos | `parallel([fn () => ...])` é a forma que quem usa Laravel espera. Nome de classe e método também é aceito e não paga a serialização. A biblioteca acha a closure pela linha: duas na mesma linha voltam trocadas, sem erro (reproduzido com a 2.2.0). Por isso `parallel()` conta as closures da linha e recusa mais de uma |
| Pacote dentro do executável | Seção Mach-O / anexo ELF com `libsui` | Concatenar no fim do arquivo | Anexo simples roda, mas `codesign -v --strict` falha e não há como assinar depois. Com `libsui` a verificação estrita passa |
| Onde o código roda | Extraído para pasta de cache | Ler de dentro do executável por stream wrapper | Opcache, `__DIR__`, `realpath` e Laravel funcionam sem remendo. É o que o FrankenPHP faz |
| Pasta do código extraído | Uma por instalação e por `build` | Uma por `build`; `APP_CONFIG_CACHE` apontando para a pasta de dados | A aplicação também grava ali. Com a pasta dividida, o `artisan optimize` de produção punha a chave, as senhas e o banco dela em homologação. A variável só cobriria a configuração do Laravel, não o que os pacotes gravam em `bootstrap/cache` |
| Dados da aplicação | Pasta de dados separada do código extraído | Gravar na pasta extraída | Um `build` novo muda o hash e a pasta; dados gravados nela ficariam para trás |
| Banco SQLite do Laravel empacotado | `DB_DATABASE=<dados>/database.sqlite` quando a aplicação não definiu | Deixar o padrão do Laravel | O padrão é `database_path('database.sqlite')`, dentro da pasta extraída: o `build` seguinte muda o hash e o banco fica para trás |
| `.env` | Lido pelo runtime em Rust e posto no ambiente antes de o PHP subir, nos dois modos | Ler em PHP no framework | O framework próprio não roda no modo clássico: o Laravel subiria sem `APP_KEY`. Pelo ambiente, o `env()` do Laravel e o do solobin leem igual. Leitor próprio, pequeno (chave, aspas, comentário, `export`, `${VAR}`); valor em várias linhas é erro com o número da linha |
| Limites de corpo do PHP | `post_max_size` e `upload_max_filesize` derivados de `max_body_mb` | Padrões do PHP (8M e 2M) | Com os padrões, upload de 5 MB falha com `UPLOAD_ERR_INI_SIZE` e formulário maior que 8 MB chega com `$_POST` e `$_FILES` vazios, sem erro para o cliente |
| `public/storage` do Laravel | `/storage/*` servido de `<storage>/app/public`; o link fica fora do pacote | Recusar como qualquer link para fora | `artisan storage:link` é fluxo comum; sem isso os arquivos enviados dariam 404 e o `build` recusaria o projeto |
| Alvo do `build` | O do runtime usado; o `build` imprime | Compilação cruzada embutida | Não existe runtime de outro sistema antes da publicação. `--stub` aceita um runtime pronto e o formato sai do cabeçalho do arquivo |
| Arquivos estáticos | `tower-http` `ServeDir` | Código próprio | Travessia de caminho é erro clássico; a biblioteca já cobre |
| Recarregar em desenvolvimento | Reciclar o worker a cada requisição | Observar arquivos | Zero código e zero dependência; o custo é uma inicialização por requisição, só em `dev` |
| Resposta | Montada inteira em memória | Streaming | Simples e suficiente para API e página. Streaming entra com SSE |
| Argumentos da linha de comando | `lexopt` 0.3.2 | `clap` | Seis subcomandos e poucas opções |
| Licença | Apache-2.0 | MIT | Ferramenta, regra do programa. PHP (PHP-3.01), bibliotecas e código portado mantêm a deles em `licenses/` |

## Segurança

- **Execução.** Só `public/index.php` (clássico) ou as rotas (worker) executam. Caminho terminado em `.php` e arquivo oculto em `public/` devolvem 404.
- **Estáticos.** `ServeFile` restrito a `public/`, sem listagem de diretório, com `ETag`, `Cache-Control: no-cache` e sem `Last-Modified`: a data não diz qual versão do executável está no ar. Antes de servir, o caminho canônico é conferido: link simbólico que sai de `public/` dá 404. Exceção única, só em projeto com `artisan`: `/storage/*` é servido de `<storage>/app/public` com as mesmas regras (sem `.php`, sem arquivo oculto, caminho canônico dentro dessa pasta).
- **Entrada.** `header_timeout` contra cabeçalho lento, `max_body_mb` antes de tocar no PHP, fila limitada. Padrão de escuta `127.0.0.1`.
- **Segredos.** `.env*`, `auth.json`, `bootstrap/cache/*.php` e `database/*.sqlite*` ficam fora do pacote, e o `build` lista o que excluiu. O `.env` é lido pelo runtime da pasta do executável (da raiz do projeto em `serve`, `dev` e `run`); o ambiente real tem precedência. `expose_php=0`. Em `serve`, erro não mostra caminho nem pilha; vai para o log em stderr.
- **Extração.** Entrada do tar com caminho absoluto, `..` ou link simbólico é recusada. Pasta de cache 0700. Sem `HOME`, o cache usa a pasta do usuário pelo `getpwuid`; na falta, `/tmp/solobin-<uid>`, aceito só se pertencer ao usuário e for 0700. Com `HOME`, o cache é `~/Library/Caches/solobin` no macOS e `~/.cache/solobin` no Linux; `SOLOBIN_CACHE` troca. Cada `build` deixa uma pasta `<nome>-<chave>` por instalação; não há limpeza automática e o cache pode ser apagado com o binário parado. Os testes sempre definem `SOLOBIN_CACHE` em pasta temporária.
- **Entre threads.** `unserialize` só recebe bytes gerados no mesmo processo. Nada de `parallel()` vem da rede.
- **FFI.** Nenhum `longjmp` atravessa Rust: `sb_execute` e as funções nativas envolvem o que pode abortar. Todo callback `extern "C"` em Rust usa `catch_unwind`; panic vira falha da requisição.
- **Cadeia de suprimentos.** `Cargo.lock` no repositório; `spc` e tarball do PHP com SHA-256 fixo nos scripts; `serializable-closure` com versão e hash registrados.
- **Proxy.** `X-Forwarded-*` não é confiado na v1; `Request::ip()` é o par da conexão.

## Falhas

| Falha | Comportamento |
|---|---|
| Exceção, erro fatal, `exit`, memória ou recursão em uma requisição | 500 só nela. No modo worker o script do worker morre e a thread sobe a aplicação de novo |
| Aplicação não sobe (erro em `routes/`) | Reinício com espera de 100 ms até 5 s. Enquanto isso, 500; em `dev`, a página mostra o erro |
| Laço infinito | Vigia marca a thread no prazo; o PHP aborta na próxima instrução e a thread volta ao rodízio |
| Thread parada em chamada do sistema | Cliente recebe 504 no prazo. A thread sai do rodízio, o pool sobe uma substituta e aposenta a presa quando ela retornar. Thread não pode ser morta com segurança: nem o sistema nem o PHP permitem. Teto de presas igual a `workers`: no teto, a presa seguinte não ganha substituta e o log registra; sem thread no rodízio, a requisição recebe 503 na hora. O total de threads PHP de HTTP nunca passa de 2 × `workers` |
| Prazo vence no instante em que a requisição termina | O vigia só marca com o mutex do trabalho atual preso e se esse trabalho ainda for o vencido. A thread tira o trabalho do registro sob o mesmo mutex e só então zera `timed_out` e `vm_interrupt`, antes de voltar ao PHP. A marca nunca alcança a requisição seguinte nem o laço do worker |
| Upload ou formulário grande | Acima de `max_body_mb`: 413 antes do PHP. Abaixo: chega inteiro em `$_POST` e `$_FILES`, porque os limites do PHP seguem `max_body_mb` |
| Duas closures na mesma linha em `parallel()` | Exceção antes de despachar, pedindo uma função por linha ou `[Classe::class, 'metodo', ...args]`. Nunca resultado trocado |
| Fila cheia | 503 com `Retry-After: 1` |
| Cliente desconecta | O PHP termina a requisição; a resposta é descartada |
| SIGTERM ou SIGINT | Para de aceitar, espera as requisições até `shutdown_timeout`, avisa os workers de fundo por `stopping()`, sai com 0. Estourou o prazo: sai com 1 e diz o que ficou |
| Disco cheio ou sem permissão na extração | Mensagem com o caminho, saída 1, nenhuma pasta parcial |
| Duas instâncias extraindo o mesmo pacote | Cada uma extrai na sua pasta temporária; a segunda encontra o destino pronto e descarta a sua |
| Tarefa de `parallel()` falha ou passa do prazo | Exceção em quem chamou, com a mensagem original ou `TaskTimeout` |
| Worker de fundo termina ou falha | Reinício com espera crescente, registrado no log |
| `build` a partir de binário já empacotado | Recusado com mensagem: a `libsui` geraria segmento duplicado e o resultado não inicia (visto no protótipo) |

## Calibração do mundo real

Medido no protótipo descartável (macOS 27.2 ARM64, PHP 8.5.14 ZTS, Rust 1.97.1):

- `libphp.a` sem PDO nem curl: 42 MB; executável final: 8,6 MB; dependências dinâmicas: só `libSystem` e `libresolv`. O conjunto padrão acrescenta `libsqlite3` e `libcurl` do sistema e compilou em 3 min 18 s com a máquina dividida (medido pelo revisor do plano; tamanhos a medir na T1).
- Início do PHP: 2 a 7 ms. Memória do processo com o PHP no ar: 10,7 MB.
- 4 threads com a mesma carga de CPU: 245 ms contra 228 ms de uma thread (razão 1,08).
- Laço de worker por canais, sem HTTP: 284 mil requisições por segundo com 4 threads; o contador em memória chegou a 20.000 em cada uma.
- Threads PHP nascem com pilha de 8 MB (a thread padrão do Rust tem 2 MB e a principal do sistema tem 8).
- `max_requests = 500` como no Octane: vazamento em worker é a regra, não a exceção.
- A máquina é dividida com outros times: o critério de paralelismo compara tempos da mesma execução, não um valor absoluto.

## Página e direção visual

A única tela do produto além do terminal é a página de erro do modo `dev`. A página do projeto fica em `site/`, HTML e CSS sem build, sem pedido para fora e sem JavaScript obrigatório.

**Ideia.** O executável é uma peça de aço em três partes. A primeira dobra traz a vista explodida: o corpo do PHP, com rosca (as threads), o anel do servidor HTTP, com aberturas (as portas), e o parafuso vermelho da aplicação, que atravessa os dois. O botão ao lado de `solobin build` encaixa as três e os rótulos viram um só, `./loja`, com o tamanho do arquivo; o mesmo botão desmonta. Pelas aberturas do servidor se vê a aplicação dentro. Vermelho é sempre a aplicação ou a parte de que se fala: embaixo de cada título, três barras nas proporções do desenho mostram qual peça faz aquilo. O símbolo é a cabeça do parafuso vista de frente, com o sextavado.

Logo abaixo vem a sessão real do terminal em vídeo e, depois, um trecho por recurso com código e número medido. A tabela do que o PHP tem de ruim aparece inteira, com o estado de cada linha. A página de erro do `dev` usa os mesmos tokens.

**Desenho.** SVG no próprio HTML: as peças ficam uma vez em `<defs>` e servem ao desenho deitado e ao em pé (até 767 px). O movimento é CSS, em propriedades registradas com `@property`; o JavaScript só troca `data-estado`. Sem ele, as peças ficam separadas e a saída do `build` aparece. A haste da aplicação é desenhada no grupo do servidor, recortada no furo e nas aberturas, para entrar de verdade na peça.

**Tokens.**

```css
:root {
  --fundo: #14171A;        --superficie: #1D2227;     --borda: #3A434B;
  --texto: #E9EDF0;        /* 15,3:1 sobre --fundo */
  --texto-suave: #A3AEB7;  /* 8,0:1 */
  --destaque: #FF6B78;     /* texto e links, 6,5:1 */
  --vermelho: #C81E3A;     /* preenchimento; texto branco em cima, 5,7:1 */
  --aco: #98A4AD;          /* peças e barras; não leva texto */
  --ok: #7FD1AE;           --aviso: #F2C14E;
  --fonte: system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
  --mono: ui-monospace, "SF Mono", "Cascadia Mono", Menlo, Consolas, monospace;
  --t-1: 0.875rem; --t0: 1rem; --t1: 1.25rem; --t2: 1.75rem; --t3: 2.75rem;
  --e1: 4px; --e2: 8px; --e3: 16px; --e4: 24px; --e5: 48px; --e6: 96px;
  --raio: 6px;             --largura: 76rem;
  --mov: 240ms cubic-bezier(.2, .7, .2, 1);
}
@media (prefers-color-scheme: light) {
  :root { --fundo: #F1F3F5; --superficie: #FFFFFF; --borda: #C9CED3;
          --texto: #1A1D20; --texto-suave: #4A545C; --destaque: #B3152F; --vermelho: #B3152F;
          --ok: #0F6B4A; --aviso: #7A5300; --aco: #87939C; }
}
```

Contrastes calculados no planejamento; todos passam AA para texto. `--borda` é só decorativa. Foco visível com contorno de 2 px em `--destaque`. As barras de cada título se encostam com a rolagem. Com `prefers-reduced-motion: reduce`, tudo aparece parado e o botão encaixa as peças na hora. `scripts/conferir-pagina.mjs` confere o encaixe, o contraste e a rolagem horizontal. Tudo navegável por teclado; o vídeo tem controles e não toca sozinho com som.

## Etapas seguintes

- **Linux.** Mesmo código. `libsui` anexa ao ELF; StaticPHP gera `libphp.a` com musl, o que pede o alvo `*-linux-musl` do Rust. Conferido só pelo CI. O conjunto padrão em Linux liga dinamicamente a `libsqlite3` e `libcurl` (pacotes de desenvolvimento no CI), e o servidor de destino precisa ter as duas; o completo, estático, não precisa.
- **Windows.** StaticPHP com Visual Studio 2022, `libsui` em PE, vigia de tempo igual. Sinais viram `CTRL_C_EVENT`.
- **Android.** PHP compilado com o NDK, runtime como biblioteca `.so` dentro de um APK com casca em Kotlin. Projeto à parte.
