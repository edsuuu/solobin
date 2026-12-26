# solobin: plano de implementação

> Para quem executa: leia antes `docs/objetivo.md` e `docs/arquitetura.md`; este plano parte deles e não repete os contratos. Teste primeiro, tarefa por tarefa.

**Objetivo:** um executável `solobin` que serve aplicação PHP com rotas no estilo do Laravel, worker persistente, `parallel()` em threads e empacotamento em arquivo único, conferido no macOS ARM64.

**Stack:** Rust 1.97.1 (edição 2024). PHP 8.5.14 ZTS com SAPI embed estática. Crates: `tokio` 1.55.0, `hyper` 1.13.1, `hyper-util` 0.1.22, `http-body-util` 0.1.5, `tower-http` 0.7.1, `tower` 0.5.3, `libsui` 0.16.4, `tar` 0.4.47, `flate2` 1.1.11, `sha2` 0.10.9 (a mesma da `libsui`), `serde` 1.0.230, `toml` 1.2.3, `lexopt` 0.3.2, `libc` 0.2.192; build: `cc` 1.15.0. StaticPHP 3.0.1. `laravel/serializable-closure` 2.2.0. Teste de compatibilidade: `laravel/laravel` 13.

**Skills:** `ponytail`, `clean-code`, `clean-architecture`, `system-design`, `style-edsu`, `rust-best-practices`; `laravel-best-practices` no framework em PHP; `front-end-design-system` na página.

## Regras globais

- Toda compilação e suíte passa por `scripts/prova.sh`, que aplica `CARGO_BUILD_JOBS=2`, `CARGO_TARGET_DIR=target/<nome do PHP_ROOT>`, um arquivo de teste por vez e `--test-threads=1`. Nesta máquina, sempre com `VEZ="python3 ../programa/bin/vez pesado 3"`.
- Portas fixas por arquivo de teste, todas em `127.0.0.1`: `e2e` 4230, `rotas` 4231, `sapi` 4232, `worker` e `dev` 4233, `falhas` 4234, `fila`, `limites` e `estatico` 4235, `paralelo` e `fundo` 4236, `pacote` 4237, `laravel` 4238, QA e gravação 4239. O padrão do produto continua 8000. `SOLOBIN_TEST_PORT=<porta>` troca a porta do arquivo que estiver rodando; só a T5 usa, com 4239, que fica livre até a T8 começar.
- O servidor de teste (`tests/comum/mod.rs`) falha se a porta já estiver ocupada antes de iniciar o processo ou se o processo filho terminar. Um teste nunca passa falando com o servidor de outro.
- Todo processo iniciado por teste recebe `SOLOBIN_CACHE` em pasta temporária, inclusive os iniciados com `env -i`. Nenhum teste grava na pasta pessoal do dono. O Composer do teste do Laravel recebe `COMPOSER_HOME` e `COMPOSER_CACHE_DIR` temporários.
- Temporários só em `mktemp -d /private/tmp/solobin-XXXXXX`. `.php/` e `target/` ficam fora do Git.
- Nenhuma dependência além das da stack. Versões exatas no `Cargo.toml` (`=x.y.z`) e `Cargo.lock` no repositório.
- Código e identificadores em inglês; mensagens ao usuário, README e documentação em português.
- Nenhum `longjmp` atravessa Rust e nenhum panic atravessa C (ver Segurança na arquitetura).
- Simplificação consciente leva comentário `ponytail:` com o teto e a saída.
- Commits pequenos, só com os arquivos da tarefa (`git commit -- <arquivos>`). Sem push.
- O que não foi executado é escrito como não testado.

## Fluxo

T1 fio completo → T2 SAPI → T3 framework → T4 pool e HTTP → T6 paralelismo → T7 empacotador e Laravel → T8 repositório e página → T9 QA. A T5 (PHP completo) corre ao lado, de T1 até T7.

A cadeia principal é em série de propósito: as tarefas dividem a mesma pasta de trabalho e o mesmo binário, e duas tarefas mexendo em Rust ou C ao mesmo tempo testariam o código pela metade uma da outra. A T5 é a única paralela: só escreve `scripts/php-completo.sh`, `scripts/ferramentas-locais.sh`, `licenses/PHP.txt`, `licenses/spc/` e `docs/php.md`, compila em `target/completo`, separado de `target/minimo`, e testa na porta 4239. Se a compilação dela falhar em arquivo de outra tarefa, ela espera e repete; não edita.

A v1 não depende da T5 para banco nem para HTTPS: o PHP padrão da T1 já traz PDO, SQLite e curl. A T5 acrescenta openssl, sodium, pdo_mysql e o que o Laravel exige. Se ela não sair, só o critério 15 fica como não testado.

## Foco de revisão

Entradas que o objetivo implica e que quebram na mão de quem usa. Cada uma tem teste na tarefa dona.

1. Requisição B enxerga `$_POST`, `$_FILES`, cabeçalho ou cookie da requisição A no mesmo worker (T2).
2. `set_time_limit()` chamado pela aplicação derruba o processo no macOS (T2).
3. Laço infinito em um worker deixa o servidor com um worker a menos para sempre (T4).
4. `parallel()` dentro de `parallel()` trava por falta de thread livre (T6).
5. `build` novo faz a aplicação perder o banco SQLite e os uploads, inclusive com o banco no caminho padrão do Laravel (T7).
6. `parallel()` com duas closures na mesma linha devolve o resultado de uma no lugar da outra, sem erro (T6).
7. Segredo de `bootstrap/cache/config.php`, `auth.json` ou do banco de desenvolvimento vai dentro do executável distribuído (T7).
8. Prazo que vence junto com o fim da requisição A aborta a requisição B (T2 e T4).
9. Upload maior que 2 MB falha, ou formulário grande chega vazio, porque o PHP não segue `max_body_mb` (T2 e T4).
10. Banco parado sem timeout faz o número de threads crescer até faltar memória (T4).
11. Binário gerado no Mac é enviado a um servidor Linux e não inicia (T7 avisa no `build`, T8 no README e na página).

---

## T1. Fio de ponta a ponta

**Papel:** dev-back · **Modelo:** opus · **Effort:** high · **Depende:** nada

**Arquivos (criar):** `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `build.rs`, `.gitignore`, `scripts/php-minimo.sh`, `scripts/prova.sh`, `src/main.rs`, `src/cmd/{serve,run,build,new}.rs`, `src/config.rs`, `src/pool.rs`, `src/http.rs`, `src/bundle.rs`, `src/php/{shim.c,shim.h,mod.rs}`, `php/{boot.php,Route.php,worker.php}`, `templates/novo/{solobin.toml,routes/web.php,public/robots.txt}`, `tests/e2e.rs`, `tests/comum/mod.rs`.

**Resultado:** `solobin new ola`, `solobin serve --port N`, `solobin run arquivo.php`, `solobin build` e `solobin version` funcionam no caminho mais fino. Uma rota `Route::get('/', fn () => 'olá')` responde por HTTP a partir do projeto e a partir do binário empacotado, iniciado sozinho em pasta vazia com `env -i SOLOBIN_CACHE=<temporário>`. O PHP padrão já abre SQLite por PDO e faz chamada por curl.

- `scripts/php-minimo.sh`: baixa `php-8.5.14.tar.xz` de php.net, confere SHA-256 `1aa2b57cb65747377cb76c54c21780b6fb5b1906af431f8e2812e5ab3435e17e`, roda `./configure --prefix=$PWD/.php/minimo --disable-all --enable-embed=static --enable-zts --disable-cgi --disable-phpdbg --without-pear --enable-mbstring --disable-mbregex --enable-ctype --enable-tokenizer --enable-session --enable-filter --enable-phar --enable-pdo --with-pdo-sqlite --with-sqlite3 --with-curl`, `make -j2`, `make install`. No macOS, com `SQLITE_CFLAGS=" " SQLITE_LIBS=-lsqlite3 CURL_CFLAGS=" " CURL_LIBS=-lcurl`, que ligam ao SQLite e ao curl do sistema (`/usr/lib/libsqlite3.dylib` e `/usr/lib/libcurl.4.dylib`), sem instalar nada. No Linux, o `configure` acha as duas pelo `pkg-config`; faltando `libsqlite3-dev` ou `libcurl4-openssl-dev`, o script para dizendo o pacote que falta e não instala. Não refaz se a versão instalada confere. O revisor do plano compilou esse conjunto em 3 min 18 s com a máquina dividida; sem PDO e curl foram 129 s no planejamento.
- `build.rs`: compila `shim.c` com `cc` e os includes de `$PHP_ROOT/bin/php-config --includes` (padrão `.php/minimo`), liga `libphp.a` estático e as bibliotecas de `--libs`; gera o tar de `php/` e de `templates/` para `include_bytes!`.
- `shim.c` parte do protótipo validado em `docs/prototipo/` (resultados em `docs/decisoes.md`; a T1 apaga a pasta quando o código real cobrir o mesmo). O PHP sobe com `max_execution_time=0`. Contrato inicial: `sb_startup`, `sb_thread_attach`, `sb_execute`, `solobin_handle_request`. Já entrega ao PHP método, URI, query, cabeçalhos em `$_SERVER` e corpo em `php://input`; já devolve status, cabeçalhos e corpo.
- `pool.rs` nasce com N threads fixas, fila limitada e reinício da thread quando o `Runner` termina. `http.rs` nasce com `hyper`, corpo em memória e resposta montada. `bundle.rs` nasce com injeção por `libsui`, extração para o cache e recusa de reempacotar binário que já tem pacote.
- `scripts/prova.sh <teste...|todos>`: garante `.php/minimo` quando `PHP_ROOT` não foi dado, roda `cargo test --test <t> -- --test-threads=1` para cada um, sob `$VEZ` quando definida, e repassa `SOLOBIN_TEST_PORT`. O nome `release` compila `target/<php>/release/solobin`, que `medir.sh` e `gravar-demo.sh` usam.
- `tests/comum/mod.rs`: confere que a porta está livre (falha se alguém já responde nela), sobe o servidor com `SOLOBIN_CACHE` em pasta temporária, espera ficar pronto e falha se o filho terminar antes ou durante o teste, cliente HTTP/1.1 por `TcpStream`, derruba o processo e apaga o cache temporário no fim. A porta vem de `SOLOBIN_TEST_PORT` quando definida.

**Testes exigidos (`tests/e2e.rs`):** projeto novo responde 200 com o corpo da rota; binário empacotado copiado para pasta vazia e iniciado com `env -i SOLOBIN_CACHE=<temporário>` responde igual; `codesign -v --strict` passa no binário gerado; `solobin run` imprime a saída de um script; `solobin run` em um script que cria tabela, grava e lê em SQLite por PDO e chama `curl_version()` sai com 0; `solobin version` mostra `PHP 8.5.`, `ZTS`, `pdo_sqlite` e `curl`; reempacotar um binário empacotado falha com mensagem; subir o servidor de teste em porta ocupada falha, não passa.

**Prova:** `VEZ="python3 ../programa/bin/vez pesado 3" scripts/prova.sh e2e`

---

## T2. SAPI completa: superglobais, ambiente, modo clássico, falha contida e vigia

**Papel:** dev-back · **Modelo:** opus · **Effort:** high · **Depende:** T1

**Arquivos:** `src/php/shim.c`, `src/php/shim.h`, `src/php/mod.rs`, `src/php/request.rs` (criar), `src/config.rs`, `tests/sapi.rs`, `tests/apps/sapi/**`.

**Resultado:** o contrato de `shim.h` da arquitetura inteiro, menos `sb_host_parallel`.

- Requisição: `$_SERVER` completo (`REQUEST_METHOD`, `REQUEST_URI`, `QUERY_STRING`, `HTTP_*`, `REMOTE_ADDR`, `SERVER_*`, `CONTENT_*`), `$_GET`, `$_POST`, `$_COOKIE`, `$_FILES` com upload multipart, `php://input`. Resposta: status, cabeçalhos repetidos (`Set-Cookie`), `header_remove`, `headers_sent`.
- Ambiente: `config.rs` lê o `.env` da pasta base (raiz do projeto; pasta do executável quando empacotado) e põe cada variável no ambiente do processo antes de `sb_startup`, sem trocar a que já existe no ambiente real. Leitor próprio, sem crate: `CHAVE=valor`, aspas simples e duplas, comentário, `export`, `${VAR}`; valor em várias linhas é erro com o número da linha (`ponytail:` no código). O shim importa o ambiente para `$_SERVER` e `$_ENV` nos modos worker, clássico e `run` (`variables_order=EGPCS`). É o que faz o Laravel empacotado receber `APP_KEY`.
- Limites de corpo: `sb_startup` recebe `post_max_size` e `upload_max_filesize` iguais a `max_body_mb` (8 por padrão); o que vier em `[php].ini` é aplicado depois e sobrescreve.
- Modo clássico: `sb_execute` com `php_request_startup`, script e `php_request_shutdown` por requisição.
- Modo worker: reinício por requisição dentro de `solobin_handle_request` (saída, cabeçalhos, superglobais, uploads temporários, sessão), portado de `frankenphp_worker_request_shutdown` e `_startup` do `frankenphp.c` v1.14.2, com atribuição no arquivo.
- Falha contida: exceção, erro fatal, `exit`, memória e recursão viram código de retorno; a thread aceita a execução seguinte.
- Vigia: `sb_thread_attach` devolve os ponteiros; `sb_interrupt` marca `timed_out` e `vm_interrupt`. `sb_clear_interrupt` zera as duas marcas da própria thread; o shim a chama ao receber e ao terminar cada trabalho, antes de qualquer instrução PHP do trabalho seguinte ou do laço do worker, de modo que uma marca atrasada da requisição A nunca alcança a B. `set_time_limit` e `ini_set('max_execution_time')` deixam de armar sinal do processo e passam a ajustar o prazo informado ao host; o PHP sobe com `max_execution_time=0`.
- `solobin run`: `argv` (também em `$_SERVER['argv']`), `STDIN`, saída direta e código de saída do script. Nesse comando a SAPI se apresenta como `cli`, para `artisan` e Symfony Console se reconhecerem em console.
- Threads PHP com pilha de 8 MB; `ts_free_thread` na saída.

**Testes exigidos (`tests/sapi.rs`, nos dois modos):** cada item do critério 4, com o upload de 5 MB no padrão de `max_body_mb`; 200 requisições alternando A (POST, upload, cookie) e B (GET sem nada) no mesmo worker, e B nunca vê dado de A; variável do `.env` aparece em `$_ENV`, `$_SERVER` e `getenv()`, e a do ambiente real vence a do arquivo; `set_time_limit(1)` e `ini_set('max_execution_time', '1')` com laço infinito não matam o processo, e o laço é interrompido quando o host chama `sb_interrupt`; `sb_interrupt` chamado depois do fim de um trabalho não aborta o trabalho seguinte nem o laço do worker (200 repetições); as cinco falhas do critério 6 retornam erro e a execução seguinte funciona; `solobin run` devolve o código de `exit(3)` e mostra `PHP_SAPI === 'cli'`. Teste de unidade do leitor de `.env`.

**Prova:** `VEZ="python3 ../programa/bin/vez pesado 3" scripts/prova.sh e2e sapi`

---

## T3. Framework em PHP no estilo do Laravel e `check`

**Papel:** dev-back · **Modelo:** sonnet · **Effort:** medium · **Depende:** T2

**Arquivos:** `php/**` (`Route.php`, `Router.php`, `RouteItem.php`, `Request.php`, `Response.php`, `helpers.php`, `ErrorPage.php`, `boot.php`, `worker.php`), `templates/novo/**`, `src/cmd/check.rs`, `src/main.rs`, `tests/rotas.rs`, `tests/apps/rotas/**`.

**Resultado:** a API em PHP da arquitetura, menos `parallel()`, e o subcomando `check`.

- Roteador: verbos, `{param}`, `{param?}`, `where`, `name`, `Route::group` com `prefix` e `middleware`, ação por closure ou `[Classe::class, 'metodo']`, injeção de `Request` e dos parâmetros por nome com conversão para o tipo declarado, 404 e 405 com `Allow`.
- `Request` lê as superglobais padrão; `Response` e ajudantes `response`, `json`, `redirect`, `view` (PHP puro em `views/`, com `e()` para escapar), `abort`, `env`, `config`, `storage_path`.
- `env()` só lê `$_ENV` e `$_SERVER`: quem carrega o `.env` é o runtime (T2). Não existe `Env.php`.
- Avisos e notices viram `ErrorException`. `ErrorPage` mostra mensagem, arquivo, linha e trecho quando `solobin_info()['dev']`; fora disso, 500 genérico. Usa os tokens visuais da arquitetura.
- `vendor/autoload.php` do projeto é carregado quando existe; classes em `app/` por PSR-4 `App\`.
- `templates/novo/`: `routes/web.php`, `app/Http/Controllers/`, `views/`, `public/`, `solobin.toml`, `.env.example`, `.gitignore`, todos com `declare(strict_types=1)`.
- `solobin check`: compila cada `.php` do projeto com `opcache_compile_file`, um arquivo por execução, e mostra arquivo e linha. Sai diferente de 0 se algum falhar.

**Testes exigidos (`tests/rotas.rs`):** cada item do critério 3; parâmetro `int` com valor não numérico dá 404; middleware roda na ordem e pode encerrar a requisição; `view` escapa HTML; aviso do PHP vira 500; `env('X')` devolve o valor do `.env`; projeto criado por `solobin new` passa pelos mesmos pedidos; `solobin check` com erro de sintaxe em um arquivo sai diferente de 0 com arquivo e linha, e sai 0 no projeto novo.

**Prova:** `VEZ="python3 ../programa/bin/vez pesado 3" scripts/prova.sh e2e rotas`

---

## T4. Pool supervisionado, HTTP com limites e configuração

**Papel:** dev-back · **Modelo:** sonnet · **Effort:** high · **Depende:** T3

**Arquivos:** `src/pool.rs`, `src/http.rs`, `src/config.rs`, `src/cmd/serve.rs`, `src/main.rs` (apelido `dev`), `scripts/medir.sh`, `tests/{worker,falhas,fila,limites,estatico,dev}.rs`, `tests/apps/nucleo/**`.

**Resultado:**

- `pool.rs` conforme o contrato: `max_jobs` com reciclagem (0 = sem reciclagem), reinício com espera de 100 ms a 5 s quando a inicialização falha, prazo por trabalho com `TimedOut`, thread presa fora do rodízio com substituta e aposentadoria quando retorna, criação sob demanda (`lazy`), `shutdown(grace)`, `stats()`. Testes de unidade com `Runner` falso, sem PHP.
- Teto de threads presas: `max_stuck`, igual a `workers`. No teto, a presa seguinte não ganha substituta e o log registra uma vez; sem thread no rodízio, `submit` devolve `Busy` na hora (503). O total de threads PHP de HTTP nunca passa de 2 × `workers`.
- Vigia sem corrida: o trabalho atual de cada thread fica em um registro com mutex. O vigia chama `sb_interrupt` com o mutex preso e só se o trabalho registrado ainda for o que venceu. A thread tira o trabalho do registro sob o mesmo mutex e só então zera as marcas (`sb_clear_interrupt`, da T2).
- `http.rs`: `header_timeout`, `max_body_mb` com 413 antes do pool, 503 com `Retry-After` na fila cheia, 504 no prazo, `ServeDir` em `public/` sem `.php`, sem arquivo oculto, sem listagem e com o caminho canônico conferido dentro de `public/`, `GET /healthz` com `stats()` (caminho reservado, documentado), encerramento gracioso em SIGTERM e SIGINT.
- `config.rs`: `solobin.toml` inteiro da arquitetura, padrões, chave desconhecida como erro, opções de linha de comando por cima, detecção do modo. `max_requests = 0` desliga a reciclagem. `request_timeout` aceita fração de segundo, o que também deixa os testes de prazo curtos.
- `solobin dev`: `serve` com reciclagem a cada requisição, `opcache.validate_timestamps=1`, erros visíveis. Mudança no `.env` pede reinício; a mensagem de início diz isso.
- `scripts/medir.sh`: sobe o binário de `release` na 4233, roda `ab -k -c 32 -n 20000`, imprime requisições por segundo e falha abaixo de 5.000.

**Testes exigidos:** critérios 5 (o primeiro caso com `max_requests = 0`), 6, 7, 13 e 14, mais a parte de arquivos do 12, cada um no arquivo de teste com o nome correspondente; link simbólico em `public/` apontando para fora dá 404. `limites`: com `max_body_mb = 50`, upload multipart de 20 MB chega inteiro em `$_FILES` com a soma conferida, e corpo de 51 MB dá 413. `falhas`: com `request_timeout = 0.2`, 200 rodadas de uma requisição que termina a poucos milissegundos do prazo, cada uma seguida de uma requisição simples que precisa dar 200, e o número de workers não muda. `pool.rs`: thread presa não reduz a capacidade até o teto; com `threads = 4` e todo trabalho preso, o total de threads para em 8, os envios seguintes dão `Busy` e, quando as presas retornam, o pool volta a 4; inicialização que sempre falha não gira em laço quente (no máximo 6 tentativas em 1 s).

**Prova:** `VEZ="python3 ../programa/bin/vez pesado 3" sh -c 'scripts/prova.sh worker falhas fila limites estatico dev release && scripts/medir.sh'`

---

## T5. PHP completo com StaticPHP

**Papel:** dev-back · **Modelo:** sonnet · **Effort:** high · **Depende:** T1

**Arquivos:** `scripts/php-completo.sh`, `scripts/ferramentas-locais.sh`, `licenses/PHP.txt`, `licenses/spc/**`, `docs/php.md`.

**Resultado:** `scripts/php-completo.sh` gera `.php/completo` no mesmo formato de `.php/minimo`, e o runtime liga contra ele com `PHP_ROOT=.php/completo`. É o conjunto para openssl, sodium, pdo_mysql e Laravel; banco SQLite e curl já existem no padrão da T1.

- Baixa `spc-macos-aarch64.tar.gz` (ou o de Linux) da release 3.0.1 e confere o SHA-256 (macOS ARM64: `a69cdcfa0386dcc95e1899a9dcc35af5cb50ee520fc522f36886214efbdf4a47`; o binário extraído tem `eb24b6d8c0ba19bf1722ed425ebff9fca3b1b2c5f3b9c7265120c49b25543fcc`). Tudo dentro de `.php/spc/`. O planejamento já deixou ali o `spc` e `downloads/` com as 10 fontes desse conjunto de extensões, então o build não precisa da API do GitHub.
- **Nada instalado no sistema.** O `spc doctor` exige `automake`, `re2c` e `bison` 3 e, sem interação, instala os três pelo Homebrew sem perguntar (aconteceu no planejamento e foi desfeito). Por isso `scripts/ferramentas-locais.sh` compila `automake` 1.20, `bison` 3.8.2 e `re2c` 4.6 das fontes oficiais, com SHA-256 fixo, em `.php/tools`, e cria ali um `brew` falso que recusa `install`. O `spc` só roda com `.php/tools/bin` na frente do `PATH`. Se mesmo assim o `spc` pedir instalação, o script para com código 75 e a tarefa registra o que falta como dependente do dono.
- `spc build:php-embed "bcmath,ctype,curl,dom,fileinfo,filter,mbstring,openssl,pdo,pdo_mysql,pdo_sqlite,phar,posix,session,simplexml,sockets,sodium,sqlite3,tokenizer,xml,xmlreader,xmlwriter,zlib" --enable-zts --dl-with-php=8.5`.
- Fora do cache, o `spc` consulta a API do GitHub (cerca de 20 chamadas para este conjunto). Sem `GITHUB_TOKEN` o limite é de 60 por hora por IP, dividido com os outros times. O script usa `GITHUB_TOKEN` se o dono tiver definido, nunca lê o token do `gh`, e na falha por limite diz a hora em que o limite volta e sai com código 75.
- `SPC_CONCURRENCY=2` (ou o equivalente da 3.0.1) e tudo sob `$VEZ`.
- Porta própria: a prova roda com `SOLOBIN_TEST_PORT=4239`. As tarefas da cadeia principal usam 4230 a 4238 enquanto a T5 está em andamento.
- `licenses/PHP.txt` e `licenses/spc/`: licença do PHP e saída de `spc dump-license`. `docs/php.md`: extensões de cada conjunto (padrão e completo), de onde vem cada biblioteca (sistema ou estática), como acrescentar uma extensão, tempo de build medido.

**Testes exigidos:** `PHP_ROOT=.php/completo` passa `e2e` na porta 4239; `solobin version` lista `openssl`, `sodium`, `pdo_mysql`, `curl` e `pdo_sqlite`; um script faz `openssl_encrypt`, `sodium_crypto_secretbox`, abre SQLite em memória por PDO, roda `curl_version()` e acha `mysql` em `PDO::getAvailableDrivers()`.

**Prova:** `VEZ="python3 ../programa/bin/vez pesado 3" sh -c 'scripts/php-completo.sh && SOLOBIN_TEST_PORT=4239 PHP_ROOT=.php/completo scripts/prova.sh e2e'`

---

## T6. Paralelismo real e workers de fundo

**Papel:** dev-back · **Modelo:** opus · **Effort:** high · **Depende:** T4

**Arquivos:** `src/tasks.rs` (criar), `src/php/{shim.c,shim.h,mod.rs}`, `src/cmd/serve.rs`, `src/config.rs`, `php/{Parallel.php,task_worker.php,background.php,Request.php,helpers.php,boot.php}`, `php/vendor/serializable-closure/**`, `licenses/serializable-closure.txt`, `tests/{paralelo,fundo}.rs`, `tests/apps/paralelo/**`.

**Resultado:**

- `parallel(array $tasks): array`: aceita closure e `[Classe::class, 'metodo', ...args]`; serializa com `laravel/serializable-closure` 2.2.0 embutida (fonte copiada com licença e hash registrados); `solobin_parallel` entrega o lote a `tasks.rs`; threads de tarefa sobem sob demanda até `tasks.threads`, carregam o autoload da aplicação e ficam em `solobin_handle_task`; resultados na ordem das chaves.
- **Uma closure por linha.** A biblioteca acha a closure pelo número da linha: com duas na mesma linha ela serializa a primeira para as duas, sem erro (reproduzido com a 2.2.0: `[fn () => R::v(), fn () => R::e()]` devolveu `["vendas","vendas"]`, e `array_map(fn ($id) => fn () => work($id), $ids)` deu `ArgumentCountError`, porque ela pega a função de fora). Antes de serializar, `parallel()` conta com `token_get_all` as closures (`fn` e `function` anônima) que começam na linha de `ReflectionFunction::getStartLine()`. Mais de uma: `Solobin\ParallelError` com "ponha cada função em sua linha ou use [Classe::class, 'metodo', ...args]", o arquivo e a linha. A contagem fica guardada por arquivo e linha na memória do worker. O contador de referência foi rodado no planejamento e está descrito em `docs/decisoes.md`.
- Exceção na tarefa volta como exceção da mesma classe quando serializável, senão `Solobin\TaskFailed` com classe e mensagem originais. Prazo: o restante do prazo da requisição; estouro vira `Solobin\TaskTimeout`.
- `parallel()` chamado dentro de uma tarefa roda em série na própria thread.
- Captura não serializável (recurso, PDO, closure de arquivo `eval`) falha antes de despachar, com mensagem que cita a variável.
- Workers de fundo: `[[worker]]` do `solobin.toml`, um `Runner` por thread, reinício com espera crescente, `Solobin\stopping()`, interrupção pelo vigia depois de `shutdown_timeout`.

**Testes exigidos:** critérios 8 e 9; 50 chamadas simultâneas de `parallel()` vindas de 4 workers HTTP terminam sem travar com `tasks.threads = 2`; `parallel()` aninhado termina; tarefa em laço infinito devolve `TaskTimeout` e a thread de tarefa volta a aceitar trabalho. Uma closure por linha, sempre conferindo o valor e nunca só a ausência de erro: duas `fn` na mesma linha e duas `function` na mesma linha lançam `ParallelError`; `array_map(fn ($id) => fn () => work($id), $ids)` em uma linha lança `ParallelError`; o mesmo `array_map` com a closure de dentro em outra linha devolve os valores certos, um por `$id`; o exemplo do `objetivo.md` devolve `vendas` e `estoque` nos lugares certos; a segunda chamada do mesmo ponto do código não refaz a contagem.

**Prova:** `VEZ="python3 ../programa/bin/vez pesado 3" scripts/prova.sh paralelo fundo worker falhas`

---

## T7. Empacotador completo e Laravel no modo clássico

**Papel:** dev-back · **Modelo:** opus · **Effort:** xhigh · **Depende:** T5, T6

**Arquivos:** `src/bundle.rs`, `src/cmd/{build,run,licenses}.rs`, `src/http.rs`, `src/config.rs`, `src/main.rs`, `tests/{pacote,laravel}.rs`, `tests/apps/pacote/**`, `docs/laravel.md`. Correção de SAPI que o Laravel revelar entra em `src/php/` com teste em `tests/sapi.rs`.

**Resultado:**

- Formato do pacote da arquitetura: cabeçalho `SOLO1`, `solobin.json`, recusa de entrada de tar perigosa, extração atômica. A pasta de cache sai de uma função pura (`SOLOBIN_CACHE`, `HOME`, `getpwuid`, `/tmp/solobin-<uid>` conferido), testada por unidade.
- Exclusões padrão: `.env*`, `auth.json`, `.git/`, `node_modules/`, `tests/`, `storage/`, `database/*.sqlite*`, `bootstrap/cache/*.php` (a pasta vai, vazia: o Laravel exige que exista e seja gravável) e o binário de saída, mais `[build].exclude`. O `build` termina listando o que ficou de fora por essas regras.
- Alvo: o `build` lê o cabeçalho do runtime usado (o próprio executável ou `--stub`) e imprime `gerado para macOS arm64`, `Linux x86_64` e assim por diante. `--stub` com ELF usa o anexo ELF da `libsui`, sem `codesign`.
- Pasta de dados: `--data`, `SOLOBIN_DATA` ou `<pasta do executável>/<nome>-dados`, sem depender da pasta de onde o comando foi chamado; se não puder gravar, erro pedindo `--data`. `storage_path()` aponta para ela.
- Laravel empacotado (pacote com `artisan`): o `.env` ao lado do executável já chega pelo ambiente (T2). O runtime define `LARAVEL_STORAGE_PATH=<dados>` e cria o esqueleto de `storage/` na primeira execução. Se `DB_DATABASE` não veio do ambiente nem do `.env` e a conexão é sqlite (`DB_CONNECTION` ausente ou `sqlite`), define `DB_DATABASE=<dados>/database.sqlite`. Assim o banco no caminho padrão do Laravel fica na pasta de dados e sobrevive a um `build` novo.
- `run` no binário empacotado: `./loja run artisan migrate --force` executa o script a partir da raiz extraída, com o mesmo ambiente do servidor. É o caminho documentado para migrar em servidor sem PHP. `./loja run artisan key:generate --show` imprime a chave para colar no `.env`.
- `public/storage`: em projeto com `artisan`, `GET /storage/<caminho>` é servido de `<storage>/app/public` (o `storage/` do projeto em `serve`, a pasta de dados no pacote) com as mesmas regras de `public/`: sem `.php`, sem oculto, caminho canônico dentro da pasta. No `build`, o link `public/storage` que aponta para `storage/app/public` fica de fora e aparece na lista; qualquer outro link para fora continua recusado.
- `solobin build`: roda o `check` (T3) e recusa erro, confere se as extensões pedidas no `composer.json` existem no runtime e, faltando, diz qual falta e manda usar `scripts/php-completo.sh`; aceita `-o` e `--stub`; imprime tamanho, tempo, alvo e exclusões.
- `solobin licenses`: imprime `NOTICE` e `licenses/` embutidos. Binário empacotado responde ao mesmo subcomando.
- `tests/laravel.rs`: cria `laravel/laravel` 13 com o Composer em pasta temporária, deixa o banco no caminho padrão (sem `DB_DATABASE`), acrescenta uma rota que grava e lê e outra que usa a sessão, e segue o critério 15: em `serve`, migra com `solobin run artisan migrate --force`; empacotado, copia só o binário para pasta vazia, escreve ali um `.env` com `APP_KEY` gerada pelo teste, migra com `./loja run artisan migrate --force`, grava, altera o código, faz o segundo `build`, troca o binário e lê o que tinha gravado. Roda `artisan config:cache` antes do `build` e confere que o valor do `.env` do servidor é o que a aplicação enxerga. Exige `PHP_ROOT=.php/completo` e o `composer` da máquina; sem um deles o teste falha dizendo o que falta, não passa em silêncio. Se a T5 não entregou `.php/completo`, o critério 15 fica como não testado na entrega e na validação.
- `docs/laravel.md`: `.env` ao lado do executável, migração pelo binário, onde ficam banco, sessão e uploads, `/storage`, o que não é suportado (modo worker, filas) e que mudar o `.env` pede reinício.

**Testes exigidos:** critérios 10, 11 (o `build` recusa erro de sintaxe), 12 e 15. Segredos: o mesmo valor marcado em `.env`, `auth.json`, `bootstrap/cache/config.php` e `database/database.sqlite` não aparece em nenhum arquivo do conteúdo extraído, e os quatro aparecem na lista de exclusões do `build`. `--stub` com um ELF mínimo montado pelo teste produz arquivo que começa com `\x7fELF`, contém o pacote `SOLO1` com o SHA certo e faz o `build` imprimir `Linux`; o teste não executa esse arquivo. Duas instâncias iniciando juntas com o cache vazio sobem as duas; cache apagado com o binário parado é refeito; pacote com link simbólico para fora é recusado no `build`, menos `public/storage`; `/storage/arquivo.txt` responde em `serve` e no pacote, e `/storage/x.php` dá 404; segundo `build` com código alterado mantém o arquivo gravado na pasta de dados. Unidade da escolha do cache: com `SOLOBIN_CACHE`, com `HOME`, sem `HOME` (pasta do `getpwuid` injetada) e sem os dois.

**Prova:** `VEZ="python3 ../programa/bin/vez pesado 3" sh -c 'scripts/prova.sh pacote e2e sapi estatico && if [ -d .php/completo ]; then PHP_ROOT=.php/completo scripts/prova.sh laravel sapi; else echo "critério 15 NÃO TESTADO: falta .php/completo (T5)"; fi'`

---

## T8. Repositório, comunidade, CI, exemplo e página

**Papel:** dev-front · **Modelo:** sonnet · **Effort:** medium · **Depende:** T7

**Arquivos:** `README.md`, `README.en.md`, `LICENSE` (Apache-2.0), `NOTICE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `.github/ISSUE_TEMPLATE/{bug.yml,ideia.yml,config.yml}`, `.github/pull_request_template.md`, `.github/workflows/ci.yml`, `docs/primeiras-tarefas.md`, `examples/demo/**`, `site/{index.html,estilo.css}`, `site/midia/**`, `scripts/{gravar-demo.sh,conferir-repo.sh}`.

**Resultado:**

- `README.md`: instalação a partir do fonte, primeiro projeto até o binário, referência curta da API e do `solobin.toml`, tabela do que o PHP tem de ruim com o estado de cada linha, comparação honesta com FrankenPHP e com o `micro.sfx` do StaticPHP, limites conhecidos, o que foi e o que não foi testado. `README.en.md` curto.
- O README e a página dizem, junto do exemplo `build` → `scp` → `./loja`: o servidor precisa ter o mesmo sistema e a mesma arquitetura de quem gerou o binário; para Linux, o `build` roda em Linux (ou no CI) ou recebe `--stub`; a execução em Linux não foi testada.
- O README diz qual script de PHP usar: `scripts/php-minimo.sh` é o padrão (API, SQLite, chamadas HTTPS por curl) e `scripts/php-completo.sh` é para Laravel, openssl, sodium e MySQL. Traz as extensões de cada conjunto, as bibliotecas do sistema que o padrão usa (`libsqlite3` e `libcurl`; no Linux o servidor precisa ter as duas) e, se a T5 não saiu, que Laravel não foi testado.
- Limites no README: uma closure por linha em `parallel()`, com o exemplo que falha e as duas saídas; onde fica o cache (`~/Library/Caches/solobin`, `~/.cache/solobin`, `SOLOBIN_CACHE`), que cada `build` deixa uma pasta e que ele pode ser apagado com o binário parado; o que o `build` deixa de fora; `max_body_mb` vale também para o PHP.
- Comunidade: sem e-mail do dono em nenhum arquivo; contato de segurança e de conduta pelo relato privado do GitHub. `docs/primeiras-tarefas.md` com pelo menos 8 tarefas pequenas tiradas de "Fora da v1" e dos comentários `ponytail:` (entre elas, limpeza de versões antigas do cache).
- CI: `macos-15` e `ubuntu-24.04` (com `libsqlite3-dev` e `libcurl4-openssl-dev`); cache de `.php/`; `scripts/php-minimo.sh` e `scripts/prova.sh todos`; job separado com `scripts/php-completo.sh` usando o token do próprio Actions. Não roda nesta máquina: conferido só quanto à sintaxe.
- `examples/demo/`: uma rota por recurso (parâmetros, JSON, SQLite por PDO, `parallel()`, worker de fundo com batimento, erro de propósito).
- `site/`: direção visual e tokens da arquitetura, uma lâmina por recurso, tabela do PHP, AA, teclado, `prefers-reduced-motion`, sem requisição externa. Conferido em 375, 768 e 1440 px.
- `scripts/gravar-demo.sh`: roda o binário de `release` na porta 4239, com `SOLOBIN_CACHE` temporário, sob `vez tela 1` e gera `site/midia/terminal.mp4` (sessão real `new` → `dev` → `build` → binário, gravada com `script` e convertida quadro a quadro com Chrome headless e `ffmpeg`), `site/midia/app.png` e `site/midia/erro-dev.png` (Chrome headless nas páginas servidas pelo binário). Não captura a tela do dono.
- `scripts/conferir-repo.sh [--midia]`: arquivos de comunidade presentes, `ci.yml` válido (`ruby -ryaml`), nenhum endereço de e-mail, nenhum `src` ou `href` externo em recurso da página, todo arquivo local referenciado existe, o README e a página trazem o aviso de mesmo sistema e arquitetura e o limite de uma closure por linha, `examples/demo` passa no `solobin check` e responde; com `--midia`, as três mídias existem e o vídeo tem mais de 5 s (`ffprobe`).

**Prova:** `VEZ="python3 ../programa/bin/vez pesado 3" sh -c 'scripts/prova.sh release && python3 ../programa/bin/vez tela 1 scripts/gravar-demo.sh && scripts/conferir-repo.sh --midia'`

---

## T9. QA com prints e vídeo reais

**Papel:** qa · **Modelo:** sonnet · **Effort:** high · **Depende:** T8

**Arquivos:** `docs/validacao.md`, `site/midia/**`.

**Resultado:** o QA segue o `README.md` em pasta temporária vazia, sem ler o código, até o binário rodar. Confere os 17 critérios de `docs/objetivo.md` com o comando executado agora e marca passou, falhou ou não testado. Repete à mão os cinco cenários que reprovaram o plano: duas closures na mesma linha em `parallel()`, `config:cache` seguido de `build` (procura o segredo no pacote), banco no caminho padrão depois do segundo `build`, upload de 20 MB e a mensagem de alvo do `build`. Regrava as mídias com `scripts/gravar-demo.sh` sobre o produto final, confere que mostram o produto real e acrescenta `site/midia/laravel.png` se o critério 15 passou. Registra tamanho do binário, tempo de `build`, requisições por segundo e a razão do `parallel()`. Bug vai relatado com passos, esperado e obtido; não é consertado aqui. Critério 17 e o que depender do dono ficam como "aguarda o dono", com o motivo.

**Prova:** `VEZ="python3 ../programa/bin/vez pesado 3" sh -c 'scripts/prova.sh todos release && scripts/medir.sh && python3 ../programa/bin/vez tela 1 scripts/gravar-demo.sh && scripts/conferir-repo.sh --midia && test -s docs/validacao.md'`

---

## Riscos

1. O build completo pelo StaticPHP não foi executado no planejamento: o `doctor` passou e as fontes baixaram, mas o `doctor` instala ferramentas pelo Homebrew, o que a regra da máquina proíbe. A T5 contorna com ferramentas compiladas em `.php/tools`. Se não der, falta `.php/completo` e o critério 15 fica não testado. A v1 continua com banco SQLite e HTTPS por curl, que vêm do PHP padrão.
2. O PHP padrão com PDO, SQLite e curl do sistema foi compilado e ligado pelo revisor do plano, não no planejamento. A T1 repete e prova com teste. No Linux esse conjunto liga dinamicamente a `libsqlite3` e `libcurl`: o servidor de destino precisa ter as duas, e isso só o CI confere.
3. O reinício por requisição no modo worker é a parte mais delicada do shim. Mitigação: portar a sequência do FrankenPHP e testar vazamento entre requisições por superglobal.
4. Laravel no modo clássico pode revelar lacunas da SAPI (sessão, cookies cifrados, `php://input`, `artisan` pelo `run` com a SAPI se apresentando como `cli`). Fica na T7, depois da SAPI completa. A T7 ficou grande; por isso o `check` foi para a T3 e o `.env` para a T2.
5. A conferência de uma closure por linha depende de `getStartLine()` apontar a linha do `fn` ou `function`. Closure com atributo em linha anterior pode contar zero: nesse caso o caminho é o da biblioteca, sem a proteção. Registrado como limite; o teste cobre os casos comuns.
6. Linux não é conferível aqui (Docker parado). O alvo musl do StaticPHP pode exigir ajuste de ligação que só o CI mostra. O teste de `--stub` com ELF confere o arquivo gerado, não a execução.
7. Estado que vaza entre requisições no modo worker é limite do PHP: o solobin documenta e recicla, não detecta.
8. A máquina é dividida com 14 times: medições absolutas variam. Os critérios usam piso folgado (5.000 req/s) ou razão na mesma execução.
9. `libsui` puxa a crate `image` (ícone de PE); aumenta o tempo de compilação, não o risco.

## Depende do dono

- Só se a T5 não conseguir compilar as ferramentas em `.php/tools`: `brew install automake re2c bison`, que o StaticPHP exige no macOS.
- `GITHUB_TOKEN` (somente leitura pública) no ambiente, só se o StaticPHP precisar baixar algo além do que já está em `.php/spc/downloads/`.
- Um runtime de Linux para baixar e usar no `--stub`: o CI de Linux já roda ([51794172267](https://github.com/edsuuu/solobin/actions/runs/51794172267)), mas não guarda o que compila, e não há release.
- Conta e certificado Apple para assinar e notarizar; sem isso o binário baixado da internet é barrado pelo Gatekeeper.
- Máquina Windows e aparelho Android para as etapas 2 e 3.
