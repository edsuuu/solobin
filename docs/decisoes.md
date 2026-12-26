# solobin: decisões tomadas sem consulta

> **Nota de 26/12/2026.** Cada entrada vale para a data dela. O que elas dizem não ter rodado por falta de publicação já rodou: CI em Linux e macOS ([51794172267](https://github.com/edsuuu/solobin/actions/runs/51794172267)) e a página ([51794172303](https://github.com/edsuuu/solobin/actions/runs/51794172303)). O estado atual está em [validacao.md](validacao.md).

Registro do planejamento de 22/12/2026. Os motivos técnicos estão em `arquitetura.md`.

## Produto

- "Experiência de Laravel" foi lido como duas coisas: um framework mínimo embutido com os nomes do Laravel (`Route`, `Request`, middleware, controllers) e a capacidade de rodar um Laravel comum no modo clássico. Blade, Eloquent, Artisan e modo worker para Laravel ficam fora da v1.
- "Workers" foi lido como worker HTTP persistente e worker de fundo supervisionado. Fila persistente e agendador ficam fora.
- "Paralelismo real" é `parallel()` em threads do sistema, sem memória compartilhada. O limite (cópia por `serialize`, função que captura recurso não cruza) vai escrito no README.
- "Qualquer plataforma": a v1 é conferida no macOS ARM64. Linux fica escrito e a cargo do CI. Windows e Android são etapas, com o que cada uma exige.
- O `.env` não entra no binário. Segredo embutido em arquivo distribuível é erro de segurança, mesmo sendo cômodo. O mesmo vale para `auth.json`, `bootstrap/cache/*.php` e `database/*.sqlite*` (acrescentados na revisão).
- Quem só quer servir Laravel rápido hoje é mandado ao FrankenPHP com Octane. O README diz no que o solobin é diferente e no que não é.
- Licença Apache-2.0 (ferramenta, regra do programa).
- A cadeia de tarefas é em série, com uma única tarefa paralela, porque as tarefas dividem a mesma pasta e o mesmo binário.

## Verificado no planejamento

Protótipo descartável rodado em pasta temporária, macOS 27.2 ARM64, Rust 1.97.1, Command Line Tools. Os quatro arquivos dele estão em `docs/prototipo/` como referência para a T1.

- Versões conferidas em 22/12/2026: PHP 8.5.14 e 8.6.1 (17/12), StaticPHP 3.0.1 (13/12), FrankenPHP 1.14.2 (17/12), `libsui` 0.16.4, `hyper` 1.13.1, `tokio` 1.55.0, `tower-http` 0.7.1, `toml` 1.2.3, `ext-php-rs` 0.17.4, `laravel/framework` 13.49.0, `laravel/serializable-closure` 2.2.0.
- **PHP ZTS embed estático compila aqui.** Tarball de php.net (SHA-256 conferido com o publicado), `./configure --disable-all --enable-embed=static --enable-zts ...` e `make -j2`: 129 s, `libphp.a` de 42 MB.
- **Liga em Rust e roda.** Shim em C de 98 linhas mais 140 linhas de Rust, sem crate externa. Executável de 8,6 MB que depende só de `libSystem` e `libresolv`. Início do PHP em 2 a 7 ms. Opcache ativo.
- **Paralelismo real.** `./target/release/proto`: uma thread com o laço de CPU, 228 ms; quatro threads com a mesma carga cada, 245 ms. Razão 1,08.
- **Worker persistente.** Quatro threads em `while (solobin_handle(...))`, 80.000 chamadas em 282 ms (284 mil por segundo, sem HTTP). O contador em memória de cada thread chegou a 20.000 com o mesmo instante de inicialização.
- **Falha contida.** Função inexistente, exceção não tratada, `exit(3)`, estouro de memória e recursão sem fim retornaram erro; a execução seguinte na mesma thread funcionou.
- **`set_time_limit` mata o processo no macOS com ZTS.** `set_time_limit(1)` com laço infinito e com `sleep(3)`: o processo inteiro saiu com código 142 (SIGALRM). `php -i` mostra `Zend Max Execution Timers => disabled`; o `configure` só os liga em Linux e FreeBSD.
- **Vigia funciona.** Outra thread marcou `EG(timed_out)` e `EG(vm_interrupt)` da thread em laço: abortou em 505 ms com "Maximum execution time exceeded" e a thread executou o código seguinte. `set_time_limit` trocado por função inofensiva não armou sinal.
- **JIT indisponível** nesse build (`JIT => Not Available`).
- **Anexo simples no fim do Mach-O roda, mas não serve.** O binário com dados concatenados executou com `env -i`, e `codesign -v --strict` falhou antes e depois de reassinar.
- **`libsui` resolve.** 30 MB injetados em 135 ms; `codesign -v --strict` passou; o binário leu o conteúdo com `env -i`. Injetar de novo em binário já injetado gera `duplicate segment name '__SUI'` e o resultado não inicia.
- **StaticPHP 3.0.1 roda aqui e lista o que precisamos.** `spc build:php-embed` aceita `--enable-zts`; `dev:info` mostra `ext-openssl`, `ext-pdo_sqlite` e `ext-parallel`. O `spc doctor` baixa as próprias ferramentas para a pasta dele, sem instalar no sistema.
- **StaticPHP depende da API do GitHub.** Na primeira tentativa o `spc doctor` falhou ao baixar o `pkg-config` dele: `curl` código 56 em `api.github.com/repos/static-php/hosted/releases`, com 60 de 60 chamadas usadas no IP. O token do `gh` do dono não foi usado. Depois que o limite voltou (21:16), o `doctor` passou e `spc download --for-extensions=<conjunto da T5> --with-php=8.5 --without-suggests` baixou as 10 fontes em 25 s, gastando 19 chamadas. As fontes e o `spc` ficaram em `.php/spc/` (fora do Git) para a T5.
- **Erro meu, já desfeito: o `spc doctor -n` instalou três pacotes pelo Homebrew.** Em modo sem interação ele aplica as correções sozinho, apesar de a ajuda dizer `--auto-fix` desligado por padrão: rodou `brew install` de `re2c` 4.6, `automake` 1.20 e `bison` 3.8.2 às 21:16. Isso fere a regra de não instalar programa no sistema. Conferi pelos recibos do Homebrew que os três foram instalados por esse comando e que nada dependia deles, removi com `brew uninstall automake re2c bison` e conferi a volta ao estado anterior (`automake` e `re2c` ausentes, `bison` 2.3 do sistema). Nada mais mudou em `/opt/homebrew`. Consequência no plano: a T5 compila essas ferramentas em `.php/tools` e roda o `spc` com um `brew` falso que recusa instalar.
- `frankenphp.c` v1.14.2 (MIT) tem `frankenphp_worker_request_shutdown`, `frankenphp_worker_request_startup`, `frankenphp_reset_super_globals` e `frankenphp_reset_session_state`: é a referência da T2.
- Contrastes dos tokens calculados (WCAG): todos os pares de texto acima de 4,5:1.

## Não testado no planejamento

- Build completo pelo StaticPHP (openssl, curl, sqlite) e ligação do Rust contra ele. Só `doctor` e `download` rodaram.
- `spc doctor` com `automake`, `re2c` e `bison` vindos de `.php/tools` em vez do Homebrew.
- Reinício de superglobais por requisição no modo worker; o protótipo só passou uma string.
- Servidor HTTP: nenhum número com `hyper` na frente. O piso de 5.000 requisições por segundo é estimativa folgada.
- `laravel/serializable-closure` rodando em thread de tarefa.
- Laravel no modo clássico.
- Linux, em qualquer forma (Docker parado). Windows e Android.
- Chrome headless e `ffmpeg` para gerar o vídeo a partir da sessão gravada.

## Skills

- Para o código: `rust-best-practices`, `clean-architecture`, `system-design`, `clean-code`, `style-edsu`, `ponytail`; `laravel-best-practices` para o PHP; `front-end-design-system` para a página. Todas já instaladas. Nenhuma skill nova instalada.

## Revisão do plano (22/12/2026, segunda rodada)

O plano foi reprovado com 12 pontos: 5 que bloqueiam e 7 menores. Conferi cada um. Os 12 procedem e foram corrigidos em `objetivo.md`, `arquitetura.md` e `plano.md`. O plano continua com 9 tarefas.

### O que foi conferido e como

- **Closures na mesma linha (bloqueia).** Reproduzido com `laravel/serializable-closure` 2.2.0 e PHP 8.4.20, usando a cópia de outro projeto só para leitura: `[fn () => R::v(), fn () => R::e()]` em uma linha devolveu `["vendas","vendas"]`; duas `function` na mesma linha devolveram `[1,1]`; `array_map(fn ($id) => fn () => work($id), $ids)` deu `ArgumentCountError`. Uma por linha devolveu `["vendas","estoque"]`, e o `array_map` com a closure de dentro em outra linha devolveu `[10,20]`. O contador proposto (`token_get_all`, `T_FN` mais `T_FUNCTION` seguido de `(` ou `&`, guardado por arquivo e linha) foi escrito e rodado nos mesmos casos: contou 2 nos três que falham e 1 nos que acertam. Entrou na T6.
- **Laravel empacotado (bloqueia).** Conferido no `laravel/framework` 13.49.0 de outro projeto, só leitura: `config/database.php` usa `env('DB_DATABASE', database_path('database.sqlite'))`; `Env.php` lê pelos adaptadores padrão (`$_SERVER` e `$_ENV`); `storagePath()` lê `LARAVEL_STORAGE_PATH` de `$_ENV` e `$_SERVER`; `runningInConsole()` decide por `PHP_SAPI === 'cli'`; `migrate --force` cria o arquivo SQLite que falta com `touch`. O `.env` passou a ser lido pelo runtime em Rust, o banco padrão vai para a pasta de dados e a migração roda por `./loja run artisan migrate --force`.
- **Segredos no pacote (bloqueia).** Conferido pela leitura da lista de exclusões e pelo caminho `bootstrap/cache/config.php` no `Application.php` do Laravel. Exclusões acrescentadas, lista impressa no `build` e teste estendido.
- **PHP padrão sem banco nem curl (bloqueia).** Conferido que o SDK das Command Line Tools tem `sqlite3.h`, `curl/curl.h`, `libsqlite3.tbd` e `libcurl.4.tbd`. A compilação de 3 min 18 s e a execução de PDO sqlite e `curl_version()` são medição do revisor: não repeti, para não gastar a máquina dividida com o que a T1 já tem de provar com teste.
- **Mac para Linux (bloqueia).** Conferido pela leitura: o `objetivo.md` mostrava `scp loja servidor:` sem dizer que o alvo é o da máquina do `build`. Aviso junto do exemplo, alvo impresso pelo `build` e teste de `--stub` com ELF.
- **Menores.** Porta da T5, `max_requests = 0`, `max_body_mb` ligado ao PHP, `public/storage`, teto de threads presas, corrida do vigia e cache nos testes: conferidos pela leitura dos três documentos. Todos procedem. Sobre o cache, o problema era maior que o apontado: o framework também é extraído para o cache em `serve`, então todo teste gravaria na pasta pessoal, não só os iniciados com `env -i`. A regra virou "todo processo de teste recebe `SOLOBIN_CACHE` temporário".

### Onde a correção ficou diferente da sugerida

- **Vigia.** Além de zerar as marcas ao iniciar o trabalho, o shim zera ao terminar, antes de voltar ao PHP. Só zerar no início deixaria a marca atrasada abortar o laço do worker entre uma requisição e outra, que é a segunda metade do problema descrito.
- **Teste da corrida.** `request_timeout` passou a aceitar fração de segundo. Com prazo inteiro, 200 rodadas perto do prazo levariam mais de três minutos.
- **`.env` em Rust.** Leitor próprio em vez de crate nova: a regra do plano é não acrescentar dependência. Aceita `${VAR}`, porque o `.env.example` de projetos Laravel desta máquina usa (`MAIL_FROM_NAME="${APP_NAME}"`, `VITE_APP_NAME="${APP_NAME}"`). Valor em várias linhas é erro claro, marcado com `ponytail:`. O `Env.php` do framework foi removido do plano: `env()` só lê o ambiente.
- **`artisan` pelo `run`.** O revisor pediu o comando; para ele funcionar a SAPI precisa se apresentar como `cli` nesse comando, senão o Laravel não se reconhece em console. Entrou na T2.
- **`public/storage`.** Das duas saídas oferecidas (tratar ou deixar fora da v1), ficou tratar: é pouco código no `http.rs` e o objetivo promete Laravel empacotado.
- **PHP padrão no Linux.** Aceito com os pacotes de desenvolvimento no CI, com a consequência escrita: nesse sistema o conjunto padrão liga dinamicamente a `libsqlite3` e `libcurl`, e o servidor de destino precisa ter as duas.
- **Limpeza do cache.** Só documentada, como o revisor pediu. Limpeza automática de versões antigas ficou em "Fora da v1" e nas primeiras tarefas: apagar pasta de outra versão que pode estar em execução é risco que não vale a v1.
- **Divisão das tarefas.** A T7 cresceu com Laravel, exclusões e `--stub`. Para caber em 9 tarefas, o `check` foi para a T3, o `.env` e os limites de corpo para a T2, e a T7 subiu para effort `xhigh`.

### Rejeitados

Nenhum.

### Não testado nesta rodada

- Compilar o PHP padrão com PDO, SQLite e curl e ligar o Rust contra ele (medido pelo revisor, não repetido).
- O leitor de `.env` em Rust e a importação do ambiente para `$_ENV` nos dois modos.
- `artisan` rodando pelo `solobin run` com a SAPI se apresentando como `cli`.
- A `libsui` anexando o pacote a um ELF mínimo montado em teste.
- O contador de closures dentro do PHP 8.5 ZTS embutido; rodou no PHP 8.4 do sistema.
- Closure com atributo na linha anterior ao `fn`: `getStartLine()` pode apontar outra linha e a contagem dar zero.

## T1: fio de ponta a ponta (22/12/2026)

Medido em `target/minimo/release`, com a máquina dividida: `libphp.a` de 44 MB, projeto novo empacotado em 11,8 MB e 55 ms, `ab -k -c 32 -n 20000` na rota inicial com 54.866 requisições por segundo sem falha, memória do processo estável em 31 MB depois de 60.000 envios de 100 KB. O binário acrescenta `libcurl`, `libsqlite3` e `libiconv` do sistema às dependências.

### Onde o código ficou diferente do plano

- **Sem `rust-toolchain.toml`.** Fixar `1.97.1` faria o `rustup` baixar outra toolchain para a pasta pessoal: aqui a 1.97.1 está instalada como `stable`. A versão mínima está em `rust-version`, no `Cargo.toml`, e o Cargo recusa uma mais antiga.
- **`Pool::submit(job, on_done)` no lugar de `Ticket::wait()`.** O `http.rs` é assíncrono; esperar um `Ticket` prenderia uma thread por requisição. Com a função de retorno, quem envia escolhe o canal e o pool continua só com a biblioteca padrão. Descartar o trabalho sem `finish` descarta a função, e quem espera descobre a falha.
- **`sb_host_status` e `sb_host_header` no lugar de `sb_host_send_headers`.** Uma chamada por cabeçalho dispensa montar um vetor em C.
- **`sb_execute` devolve o código de saída do script** (0 a 255) ou -1 quando a requisição não inicia. O `run` precisa do código.
- **`version` e `run` usam o mesmo caminho.** A lista de extensões sai de `php/version.php`, sem função em C para isso.
- **Corpo limitado a 8 MB fixos**, com 413, igual ao `post_max_size` padrão do PHP. O limite configurável é da T4.
- **Exclusões de segredo já no primeiro `build`** (`.env*`, `auth.json`, banco e cache de configuração). Falta listar o que ficou de fora, que é da T7. Link simbólico é recusado sempre; a exceção de `public/storage` também é da T7.
- **`docs/prototipo/` continua.** O vigia e a troca de `set_time_limit` ainda só existem lá; a T2 apaga a pasta.
- **Commits sem coautoria**, como pede a skill `style-edsu`.

### Achados para as próximas tarefas

- Aplicação que guarda `php://input` aberto entre requisições derrubava o processo: o fluxo aponta para o corpo, que é liberado. O shim fecha esses fluxos com `zend_list_close`. `php_stream_close` não serve: tira a referência que é da variável do PHP e a leitura seguinte usa memória liberada. O teste `request_and_response_reach_the_other_side` falha com a versão errada.
- `SIGG(reset) = 0` em cada thread impede o PHP de trocar os tratadores de SIGTERM e SIGINT do processo. A T4 depende disso para o encerramento gracioso.
- O limite de pilha do PHP só é medido na thread que o iniciou. O shim chama `zend_call_stack_init` em cada thread. A recursão sem fim ainda não foi testada (T2).
- 413 com o cliente ainda enviando: a conexão fecha com o corpo pela metade e o cliente que só lê depois de enviar tudo pode receber `ECONNRESET` no lugar da resposta. O teste confere o 413 pelo tamanho anunciado. A T4 decide se lê e descarta o resto.
- O executável se declara para macOS 11, mas o PHP é compilado para a versão da máquina. Rodar em macOS mais antigo não foi testado.

## T5: PHP completo (22/12/2026)

`scripts/php-completo.sh` compilou o PHP 8.5.14 ZTS com o StaticPHP 3.0.1 em 804 s (15 min no total). O `e2e` passa contra ele, e `scripts/conferir-completo.php` confere openssl, sodium, SQLite, o driver `mysql` e o curl. O executável só depende de bibliotecas e frameworks do próprio macOS.

### Onde ficou diferente do plano

- **Sem `scripts/ferramentas-locais.sh`.** `automake`, `bison` e `re2c` só são exigidos pelo `spc doctor`, que não é chamado (`SPC_SKIP_DOCTOR_CHECK=1`). O pacote do PHP traz os arquivos gerados e a compilação termina sem os três. No lugar do `brew` falso, o Homebrew fica fora do `PATH`, e só `autoconf` e `cmake` entram por link em `.php/tools/bin`.
- **O script baixa as fontes, não o `spc`.** Cada arquivo tem endereço com versão e SHA-256 no script e é entregue ao `spc` por `--dl-custom-url=nome:file://...`. Assim as versões ficam travadas e conferidas, e a API do GitHub não é consultada: saem o limite por hora, o `GITHUB_TOKEN` e o código 75 por limite. O `spc` roda com um proxy inexistente, então uma biblioteca fora da lista faz a compilação falhar em vez de baixar sem conferência.
- **libxml2 vem de `download.gnome.org`**, o pacote oficial com SHA-256 publicado, e não do arquivo gerado pelo GitHub a partir da etiqueta.
- **`bin/php-config` é gerado pelo script** a partir de `spc spc-config`. O `php-config` que o StaticPHP instala não lista a `liblzma` e aponta para a pasta de compilação.
- **Só macOS arm64.** No Linux o StaticPHP compila para musl, o que pede a toolchain dele (instalada pelo `spc doctor`, no sistema) e o alvo musl do Rust. O script sai com 75. A T8 deve rodar o job do PHP completo só em macOS, sem token.

### Para o dono saber

- A GNU libiconv (LGPL) entra estática no executável do conjunto completo, como a `libmbfl` e a `libbcmath` do próprio PHP. Ver `docs/php.md`.

## T2: SAPI completa (22/12/2026)

Medido em `target/minimo/release`, 8 workers, `ab -k -c 32`, máquina dividida: 62 a 92 mil requisições por segundo na rota que devolve um texto, 4 a 5 mil com upload de 50 KB. Memória do processo estável depois de 300.000 requisições em cada modo (sessão, `$_GET` com cookie e rota simples). A suíte `sapi` também passou contra `.php/completo`.

### Onde o código ficou diferente do plano

- **O vigia já funciona, em `src/php/watchdog.rs`.** `set_time_limit`, `ini_set('max_execution_time')` e `max_execution_time` em `[php].ini` chegam ao host por `sb_host_time_limit`, e uma thread única interrompe quem passou do prazo. Sem isso, entre a T2 e a T4 um `set_time_limit(1)` não faria nada, e o `run` nunca teria prazo. O cliente recebe 500; o 504, o prazo por requisição do servidor e a thread substituta continuam na T4.
- **O prazo é trocado no tratador da diretiva, não na função `set_time_limit`.** Um lugar só cobre as três entradas. `max_input_time` também armaria o alarme do processo, então fica sempre em -1: o corpo já chegou inteiro quando o PHP começa.
- **O vigia insiste a cada segundo** até a execução terminar, porque uma função de encerramento também pode entrar em laço depois do primeiro aviso.
- **O prazo de um pedido não passa para o seguinte.** As outras diretivas trocadas com `ini_set` continuam valendo no worker, como todo estado global.
- **`solobin run` ignora `max_execution_time` de `[php].ini`**, como o `php` da linha de comando. Vale o que o script pedir.
- **`src/dotenv.rs` separado de `config.rs`.** Segue as regras do `vlucas/phpdotenv`, para o `env()` do Laravel e o do solobin lerem igual: `#` começa comentário mesmo sem espaço antes, valor com espaço exige aspas, `${NOME}` sem valor fica como está. Linha inválida impede o início e mostra o número dela.
- **Antecipado da T4: `mode`, `max_body_mb`, `[php].memory_limit` e `[php].ini`.** São necessários para testar os dois modos e os limites. O 413 já segue `max_body_mb`. Sem `mode`, a existência de `public/index.php` pede o clássico, porque o Laravel também tem `routes/web.php`.
- **`request_order=GP`**, como no `php.ini` de produção: cookie não entra em `$_REQUEST`.
- **`exit` no modo clássico responde normalmente.** É o fim comum de um script PHP. No worker ele encerraria o laço e continua dando 500, como diz o critério 6.
- **Erro fatal depois de a saída começar dá 500 nos dois modos.** O FPM responderia 200 com o corpo pela metade; aqui a resposta ainda está na memória. No worker, `php/worker.php` passou a segurar a saída com `ob_start`.
- **Só cabeçalho com letras, dígitos e hífen no nome chega ao `$_SERVER`.** `X_Dono`, `X.Dono` e `X-Dono` viram a mesma variável, porque o PHP troca `.` por `_` ao registrá-la, e um cliente passaria por cima do cabeçalho posto pelo proxy. É a regra padrão do Nginx.
- **`scripts/prova.sh` roda os testes de unidade junto de cada arquivo de teste.** O teste da marca atrasada (200 rodadas) precisa chamar `sb_interrupt` por dentro e fica em `src/php/mod.rs`.
- **`solobin_info()` devolve `version` e `dev`.** `dev` vem de `Engine::start` e hoje é sempre falso; o comando `dev` da T4 passa verdadeiro.
- **`docs/prototipo/` apagada.** O código real cobre tudo que ela provava.

### Achados para as próximas tarefas

- Quem chama `sb_interrupt` precisa garantir que a thread ainda está no trabalho vencido. O vigia faz isso tirando a thread da lista, sob a trava, antes de `sb_clear_interrupt`. Se a T4 usar outro registro, a ordem é a mesma.
- Para o prazo do servidor, basta a T4 chamar `watchdog::arm` ao receber o trabalho. A mensagem do PHP mostra o valor de `max_execution_time`; sem essa diretiva, ela diria "0 seconds".
- A sessão é gravada e solta antes da resposta. Depois dela, o pedido seguinte do mesmo cliente esperaria um worker parado.
- `$_ENV` e `$_SERVER` são refeitos a cada pedido. Um leitor de `.env` próprio, chamado na subida da aplicação, perde o que escreveu neles; o `.env` lido pelo runtime não tem esse problema.
- `session.auto_start` só vale na subida do worker, não em cada pedido.
- Recursão sem fim com pilha nativa (`array_map` chamando a si mesma) para no limite de pilha, com exceção. O registro do erro sai com 25 mil linhas de pilha; a T3 pode cortar ao escrever o `ErrorPage`.

## T3: framework e `check` (23/12/2026)

- **Resposta sem status próprio.** Texto e array devolvidos pela rota não mexem no status: vale o que a aplicação definiu com `http_response_code()`. `response()`, `json()`, `view()` e `redirect()` definem o seu.
- **`abort()`, 404, 405 e JSON inválido viram `Response` dentro da cadeia de middleware.** O middleware de fora sempre recebe uma resposta, como no Laravel. O 404 de rota inexistente não passa por middleware.
- **JSON declarado e inválido dá 400.** O Laravel entrega a entrada vazia; aqui o dado não some calado.
- **Depreciação fica no log.** Avisos e notices viram `ErrorException`; `E_DEPRECATED` e `E_USER_DEPRECATED` não, para uma biblioteca antiga não derrubar a aplicação.
- **`route()` entrou nos ajudantes.** Sem ele, `->name()` não teria uso.
- **Os ajudantes são declarados antes do `vendor/autoload.php`.** Os do `illuminate/support` só se declaram quando o nome está livre, então valem os do solobin onde o nome se repete: `env()` e `e()`. O `e()` daqui não conhece `Htmlable` nem enum.
- **`data_get()` não é ajudante global.** É `Solobin\data_get`, que só lê arrays. A versão global tomava o lugar da do Laravel e quebrava as coleções: `pluck`, `where` e `sortBy` sobre objetos.
- **Avisos do próprio PHP saem pelo `sapi_error` do SAPI.** Sem ele, cabeçalho com quebra de linha, `header()` depois da saída e multipart hostil derrubavam o processo. No framework, quebra de linha em cabeçalho vira `ErrorException` e resposta 500.
- **`Set-Cookie` da resposta se soma aos cookies do PHP.** `Response::send()` substitui os outros cabeçalhos de mesmo nome, mas não esse: apagaria o cookie da sessão e os de `setcookie()`. Na própria `Response`, chamar `header()` de novo com o mesmo nome troca o valor; para mais de um cookie, passe uma lista.
- **`check` não entra em `vendor/`, `node_modules/` nem em pasta oculta** e não segue link simbólico. Um processo compila um arquivo por execução do PHP, com `opcache.enable_cli=1`. Erro de sintaxe sai como `arquivo:linha`; erro fatal de compilação sai no texto do próprio PHP, com o arquivo e a linha.
- **A página de erro mostra caminhos relativos ao projeto** e, quando o erro nasce no framework, aponta a linha da aplicação que o chamou. Evidências em `docs/evidencias/design/`.

### Limites conhecidos

- Sem proteção CSRF, sem sessão no estilo do Laravel (use a sessão do PHP) e sem `_method` em formulário HTML: rota `put`, `patch` e `delete` só atende quem envia o verbo de verdade.
- `OPTIONS` recebe 405, sem tratamento de CORS embutido.
- Controller e middleware são criados com `new`, sem container: o construtor não recebe dependências.
- `storage_path()` aponta para `storage/` do projeto. No executável empacotado essa pasta fica no cache e um `build` novo não leva o que foi gravado: a pasta de dados é da T7.
- A página de erro do modo `dev` ainda não aparece pela linha de comando: o comando `dev` é da T4, assim como mostrar o erro de quando `routes/web.php` não sobe.

## T4: pool supervisionado, HTTP com limites, configuração e `dev` (23/12/2026)

`scripts/prova.sh worker falhas fila limites estatico dev release && scripts/medir.sh` passou no PHP mínimo. `medir.sh`: 15.945 requisições por segundo sem falha, com a máquina dividida. O número é menor que o da T1 e o da T2 por causa da carga (média de 14 a 50 em 8 núcleos): alternando na mesma condição o binário do commit anterior e o novo, as três últimas rodadas deram 17 a 22 mil e 20 a 23 mil.

### Onde o código ficou diferente do plano

- **`submit(job, on_done)` entrega um `Outcome`** (`Done`, `TimedOut`, `Busy` ou `Failed`), no lugar de `Ticket::wait()`, pelo motivo registrado na T1. `Exit` não ganhou `Recycle`: a caixa de entrada para de entregar e o pool decide se recicla, aposenta ou encerra.
- **`request_timeout` é o teto de um pedido.** `set_time_limit()` e `max_execution_time` podem encurtar o prazo, não esticar. Script longo vai para `solobin run` ou para um worker de fundo, ou pede `request_timeout` maior. `0` desliga.
- **O prazo conta de quando a thread pega o pedido**, e o pedido que passa um prazo inteiro na fila sem ser pego também recebe 504. Sem isso, uma aplicação travada na subida deixaria o cliente esperando para sempre. O total pode chegar perto do dobro do prazo.
- **Presa é quem não devolve o pedido 200 ms depois da interrupção.** Laço em PHP volta antes e não ganha substituta.
- **Pedido na fila recebe 503** se as últimas threads do rodízio ficarem presas.
- **Aplicação que não sobe responde 500 na hora**, sem esperar a próxima tentativa (de 100 ms a 5 s).
- **`dev` só sobe a aplicação quando o pedido chega.** Reciclar depois de cada requisição e subir em seguida serviria o código de quando a anterior terminou.
- **Erro no `dev`:** exceção e erro de sintaxe, também na subida, mostram a página de erro. Erro fatal que o PHP não deixa capturar (memória, função declarada duas vezes) mostra o texto do próprio PHP, com arquivo e linha.
- **Depreciação continua só no log, também no `dev`.** Com `display_errors=1`, o tratador que devolvia `false` deixaria o PHP escrever o aviso dentro de um JSON.
- **413 lê e descarta o resto do corpo** (pendência da T1), até o maior entre 64 MB e o dobro de `max_body_mb`, e desiste depois de 2 s de silêncio. Sem isso o navegador recebe conexão cortada no lugar da resposta. Com `Expect: 100-continue` nada é lido.
- **`ServeFile`, não `ServeDir`.** O caminho é resolvido e conferido no `http.rs` e o `tower-http` entrega exatamente aquele arquivo: não há dois decodificadores para discordar. Só `GET` e `HEAD` entregam arquivo; outros verbos vão para a aplicação. Caminho terminado em `.php` dá 404 com qualquer verbo, inclusive `/index.php` no modo clássico. A crate `tower` não foi necessária.
- **Falha ao escrever no log ou na saída é ignorada.** O Rust ignora `SIGPIPE`, e em `solobin serve 2>&1 | tee log` com o `tee` encerrado o `eprintln!` entrava em panic: matava o supervisor do pool, cortava a resposta do 504 e, na subida, derrubava o servidor. O log passa por `log::line`, o lint `print_stderr` barra o `eprintln!`, e a saída da aplicação enquanto sobe não vira mais "conexão abortada" no PHP. Em `run`, o `stdout` fechado continua encerrando o script.
- **`/healthz` é reservado** e responde `{"threads","busy","stuck","boots"}`, com 503 quando nenhuma thread pode atender. Quem alcança a porta alcança o caminho.
- **`[tasks]` e `[[worker]]` já são lidos**, para o arquivo da arquitetura não dar erro de chave desconhecida. Só passam a valer na T6; até lá, `[[worker]]` gera um aviso ao iniciar.
- **Encerramento:** o segundo Ctrl+C não apressa a saída, que acontece no máximo em `shutdown_timeout`.

### Limites conhecidos

- Corpo enviado devagar não tem prazo e não há teto de conexões abertas. Nenhum dos dois ocupa thread do PHP. Em rede aberta, use um proxy na frente.
- Laço sem fim na subida da aplicação (`routes/web.php`) não é interrompido: os pedidos recebem 504 e o encerramento sai com 1.
- Quando `request_timeout` interrompe um script, o PHP registra "Maximum execution time of 0 seconds exceeded", porque a mensagem dele usa `max_execution_time`. A linha do 504 sai antes e diz o motivo.
- Não testado nesta tarefa: Linux e o PHP completo (`.php/completo`).

## T6: `parallel()` e workers de fundo (23/12/2026)

`scripts/prova.sh paralelo fundo worker falhas` passou no PHP mínimo, e os outros arquivos de teste também. Em `release`, com a máquina dividida: uma tarefa de CPU em 131 a 140 ms e quatro em 147 a 197 ms (razão de 1,05 a 1,50); 40.000 pedidos com `parallel()` de uma tarefa, 2,8 a 3,8 mil por segundo, sem falha e com a memória do processo estável em 42 MB; rota inicial, 26.979 requisições por segundo no `medir.sh`.

### Defeito antigo achado aqui

- **`solobin build` escrevia por cima do código do executável no macOS.** A `libsui` acrescenta 152 bytes ao cabeçalho Mach-O e a folga era de 56: os primeiros 96 bytes de código eram trocados desde a T1. Só não aparecia porque a função que estava ali não rodava; com a T6 outra ficou no lugar e o executável empacotado caía com SIGILL. O `codesign -v --strict` não percebe, porque a assinatura é refeita depois. O `build.rs` agora pede `-headerpad` e um teste do `e2e` confere que o cabeçalho termina antes do código. Um arquivo de `--stub` (T7) para macOS precisa da mesma folga.

### Onde o código ficou diferente do plano

- **A regra de uma função por linha vale também para a linha em que a função termina, para métodos e para closures capturadas.** Desligando a conferência, a 2.2.0 trocou os valores, calada, em mais três casos: segunda função começando onde a primeira termina (`["segunda","segunda"]`), método `public` escrito em uma linha só (o método inteiro virou a tarefa) e duas closures da mesma linha capturadas por uma tarefa (`"aa"` no lugar de `"ab"`). Todos dão `ParallelError`. O custo é recusar uma função que termina na mesma linha em que uma função de dentro dela começa; a mensagem diz o que fazer.
- **Recurso é procurado antes de serializar**, dentro de arrays e objetos: `serialize()` troca um recurso por `0` sem avisar. Vale para o que a tarefa captura e para o que ela devolve. Em classe com `__serialize()` ou `__sleep()`, vale o que ela escolhe serializar: quem deixa o recurso para trás passa.
- **Closure guardada em objeto é conferida em todas as propriedades**, mesmo nas que `__serialize()` ou `__sleep()` descartam, e também dentro de `SerializableClosure`. A primeira entrega parava nesses objetos e a tarefa recebia `"aa"` no lugar de `"ab"`. Só o retorno de `__serialize()` não basta: a classe pode serializar a closure sozinha e devolver um texto. O custo é recusar um objeto que descartaria uma closure ambígua.
- **`Request` guarda os dados do pedido em vez de ler as superglobais a cada chamada.** O exemplo do `objetivo.md` usa `$request` dentro da tarefa, e na outra thread `$_POST` é vazio: o valor viria nulo, sem erro.
- **O prazo da tarefa é o do pedido menos um décimo do que resta, até 1 s.** Com o mesmo prazo, o cliente receberia o 504 antes de a aplicação ver o `TaskTimeout`. `set_time_limit()` de quem chama também conta.
- **`Job` ganhou `deadline`**, no lugar de um segundo mecanismo de prazo em `tasks.rs`: a interrupção, a thread presa e a substituta são as mesmas dos workers HTTP.
- **Todas as tarefas terminam antes de a exceção sair.** É lançada a da primeira que falhou, na ordem das chaves.
- **`exit` ou erro fatal na tarefa vira `TaskFailed`**, e o motivo fica no log. Os argumentos não entram na pilha das exceções das threads de tarefa, porque closures ali impediriam a cópia.
- **Threads de tarefa reciclam com `max_requests`**, como os workers, e no `dev` a cada tarefa, para reler as classes.
- **Reinício do worker de fundo:** espera de 100 ms a 5 s. Quem ficou de pé mais de 5 s recomeça de 100 ms. `max_execution_time` de `[php].ini` não vale para ele.
- **No SIGTERM, `stopping()` passa a `true` na hora**, sem esperar os pedidos em andamento. Depois de `shutdown_timeout` o script é interrompido, ainda tem 200 ms para as funções de encerramento e o processo sai com 1.
- **No modo clássico o worker de fundo roda sem o framework**, que tomaria os nomes dos ajudantes do Laravel. Ele usa `solobin_stopping()`, e não há `parallel()`.
- **A `serializable-closure` que a aplicação instalou pelo Composer vence a embutida.** Só a 2.2.0 foi testada.

### Limites conhecidos

- A tarefa roda com o `vendor/autoload.php` e as classes de `app/`, e nada mais: função ou classe declarada em `routes/web.php` não existe lá.
- Nada volta por referência: `use (&$total)` altera a cópia da tarefa. `$_GET`, `$_POST` e a sessão ficam vazios na tarefa, `echo` vai para o log e `header()` não chega à resposta.
- A closure perde o `strict_types` do arquivo de origem, porque a biblioteca a recompila sozinha.
- Editar um arquivo com `solobin serve` no ar pode fazer a tarefa usar o texto novo com a linha antiga. Use `dev` ou reinicie.
- `__serialize()` ou `__sleep()` de um objeto que cruza threads roda duas vezes: uma na conferência e outra ao serializar.
- Classe que chama `serialize()` por conta própria e devolve o texto responde pelos recursos que pôs nele: de fora só se vê o texto.
- `parallel()` não existe em `solobin run`.
- Sem `request_timeout` nem `set_time_limit()`, uma tarefa em laço sem fim prende quem chamou.
- `stopping()` só é confiável em worker de fundo: em um pedido ou tarefa continua `false` até o pool fechar.
- Não testado: Linux, o PHP completo e o modo clássico com Laravel de verdade.

## T7: empacotador e Laravel (23/12/2026)

`tests/pacote.rs` (13 testes) passou no PHP mínimo e `tests/laravel.rs` no completo, com um `laravel/laravel` 13.11.0 de verdade (framework 13.49.0) no projeto e no executável. Dez proteções foram desligadas, uma de cada vez, e os testes acusaram as dez. À mão, com o runtime de depuração e a máquina dividida: `build` do Laravel em 2,0 s, 50,5 MB, `codesign -v --strict` sem erro; 4.000 pedidos em 16 conexões sem falha, a 360 a 370 por segundo, com o processo entre 54 e 65 MB. O número vale como prova de estabilidade, não de desempenho.

### Onde o código ficou diferente do plano

- **Sem `solobin.json` dentro do pacote e sem o marcador `.completo`.** Nada lia o primeiro. O segundo não acrescenta: só um `rename` cria a pasta final, então ela existe inteira ou não existe.
- **Todo link simbólico faz o `build` recusar**, também o que aponta para dentro do projeto; a exceção é `public/storage`. Seguir link pede cuidado com ciclo e com link que dá outro nome a um segredo. A mensagem indica `[build].exclude`.
- **`[build].exclude` aceita caminhos, não padrões com `*`.** `*`, `..` e caminho absoluto dão erro ao ler o `solobin.toml`, para ninguém achar que excluiu o que não excluiu.
- **Nomes de segredo são comparados sem diferenciar maiúsculas**, porque no macOS `.ENV` funciona como `.env`.
- **A pasta de dados dentro do projeto fica fora do pacote.** Quem testa o executável ali mesmo levaria banco e sessões no próximo `build`. Outros executáveis antigos que estejam no projeto entram: use `[build].exclude`.
- **`SOLOBIN_CACHE` precisa ser absoluto**, porque o executável troca de pasta ao iniciar.
- **Em `/tmp/solobin-<uid>`, só vale pasta do próprio usuário e fechada aos outros.** Sem isso, outro usuário da máquina poria ali o código que vamos executar.
- **`SOLOBIN_DATA` é sempre definida pelo runtime**, também no projeto (`storage/`), e `storage_path()` lê dela. Relativa, parte da pasta do executável; `--data` relativo parte de onde o comando foi chamado. Fora de um executável empacotado, `--data` é erro.
- **`LARAVEL_STORAGE_PATH` e `DB_DATABASE` do usuário vencem.** O primeiro relativo é erro; o segundo relativo dá aviso, porque os dois apontariam para a pasta do código, que o próximo `build` troca.
- **As extensões conferidas são as do projeto e as dos pacotes instalados**, fora os de desenvolvimento. Polyfill de extensão que já existe no PHP não conta, nem o que ele pede: `symfony/polyfill-mbstring` exige `iconv`, e sem essa regra o Laravel seria recusado. O `solobin check` também confere.
- **Com `--stub` a conferência de extensões é pulada, com aviso.** O PHP que vai rodar é o do outro arquivo, que não executa aqui.
- **O runtime de `--stub` é validado antes de receber o pacote** (`src/target.rs`): a `libsui` entra em panic com arquivo cortado e aceitaria um que já tem aplicação dentro.
- **`licenses/crates.txt`**, refeito por `scripts/licencas-crates.sh`, reúne a licença das crates que entram no executável de macOS e de Linux.
- **O teste do Laravel usa um `composer.lock` próprio** (`tests/apps/laravel/`), sem pacotes de desenvolvimento nem dados dos autores, para não mudar de versão sozinho. Os pacotes ficam em `target/`.
- **`miniz_oxide` e `sha2` são otimizadas também em depuração.** Cada `build` comprime dezenas de MB; o arquivo `pacote` caiu de 74 s para 17 s.

### Correções depois da revisão

Os três casos foram reproduzidos por teste antes da correção.

- **Duas instalações do mesmo executável dividiam a pasta do código.** Depois de um `artisan optimize` em produção, homologação lia dali a chave, as senhas e o banco de produção, e um `migrate:fresh` apagava os dados errados. A chave da pasta extraída agora inclui o caminho do executável e o da pasta de dados. Preferido a `APP_CONFIG_CACHE` porque isola tudo que é gravado em `bootstrap/cache`, inclusive rotas, eventos e o que os pacotes guardam lá. Custa uma cópia do código por instalação.
- **O navegador ficava com CSS e JS antigos depois da troca do executável.** O `ETag` sai da data e do tamanho, e a data dentro do pacote é sempre a mesma. O arquivo extraído fica com a data da extração, então o `ETag` muda a cada versão e o pacote continua reproduzível. Os estáticos saem com `Cache-Control: no-cache` e sem `Last-Modified`, e `If-Modified-Since` é ignorado: ao voltar para um executável antigo, a data andaria para trás.
- **A pasta de dados entrava no pacote quando o executável já tinha saído do projeto.** O runtime deixa `.solobin-dados` na pasta de dados e o `build` pula toda pasta com essa marca. Excluir qualquer nome terminado em `-dados` tiraria pastas da aplicação, como `views/meus-dados`. Com a marca na raiz do projeto (`--data .`), o `build` recusa, porque não há como separar.

### Limites conhecidos

- O nome do executável decide a pasta de dados. Renomeou ou mudou de pasta, defina `SOLOBIN_DATA`; o `serve` mostra a que está em uso.
- O cache não é limpo: cada `build` deixa uma pasta por instalação.
- Com vários servidores atrás de um balanceador, cada um tem o seu `ETag` para o mesmo arquivo de `public/`: o navegador pode baixar de novo o que já tinha, nunca ficar com o antigo.
- Arquivo de `public/` baixado pela metade e retomado depois da troca do executável mistura as duas versões. O `tower-http` 0.7.1 ignora `If-Range` e responde 206 com o arquivo novo (reproduzido com `curl`).
- Duas versões do mesmo executável no ar dividem o mesmo SQLite.
- `[[worker]]` não passa argumentos ao script, então não serve para `artisan queue:work`.
- Não testado: executável rodando em Linux. O `--stub` foi conferido com um ELF montado pelo teste, que mostra o alvo e a gravação do pacote, não a execução. Também não testados: MySQL, Vite e Laravel com trabalho na fila.

## T8: repositório e página (23/12/2026)

- **Fonte dos títulos: Lilex Bold (SIL OFL).** O padrão de design pede fonte própria em WOFF2 no repositório, o que substitui o "sem fonte externa" da arquitetura; nenhum pedido sai da página. O TTF já estava na máquina e foi convertido para WOFF2 com o Brotli do Node, sem baixar nada.
- **Vídeo sem `script`.** `scripts/gravar.mjs` roda os comandos de verdade, guarda a saída e desenha cada passo no Chrome sem janela, controlado por pipe, sem abrir porta. Precisa de Node 22 ou mais novo.
- **O CI usa `prova.sh todos` no PHP padrão**, que deixa de fora só o teste `laravel` (ver "Correções da validação final"). O job do completo roda `e2e`, `sapi` e `laravel`.
- **`pages.yml`** publica `site/` com o envio e a publicação em jobs separados.
- **Os documentos apontam a fila da máquina por caminho relativo** (`../programa/bin/vez`). Os commits antigos de `docs/plano.md` ainda trazem o caminho da pasta pessoal; o histórico não foi reescrito.
- **Não testado:** os workflows (só o YAML foi lido), a página publicada e um leitor de tela.
- **`serve` e `dev` criam `storage/` no projeto.** O trecho de worker da página quebrava em projeto novo: o runtime define `storage_path()`, mas só criava a pasta no executável. Se não der para criar (projeto só de leitura), o servidor avisa no log e sobe assim mesmo; `solobin run` continua sem criar pasta. `tests/fundo.rs` cola o trecho da própria página em um `solobin new`.

## T9: QA (23/12/2026)

- **A prova roda com `PHP_ROOT=.php/completo`.** Sem ele, `todos` falha no teste `laravel`. A correção do script ou da documentação ficou com o dev (bug 1 de `docs/validacao.md`).
- **Mídias gravadas com o PHP padrão**, que é o que o README entrega, depois de a prova passar com o completo.
- **Clone local no lugar do GitHub** para seguir o README, porque o repositório não foi publicado. Porta 4239 no lugar da 8000.

## Correções da validação final (23/12/2026)

- **Licenças do código que vem no fonte do PHP.** `licenses/php/` traz os arquivos de licença e `avisos-do-codigo.txt`, com os avisos de copyright dos `.c` e `.h` das pastas que entram no executável. Só o `README.REDIST.BINS` não bastava: ele não cita David M. Gay (`zend_strtod.c`), LLVM (`zend_sort.c`) nem a MongoDB (`timelib`). `scripts/licencas-php.sh` refaz a pasta do `.tar.xz` conferido.
- **O `NOTICE` também prometia as licenças da biblioteca padrão do Rust, e elas não estavam lá.** Agora estão em `licenses/rust-std.txt`, tiradas do aviso que vem com o próprio compilador.
- **As licenças valem para os dois conjuntos de PHP.** O padrão mostra também a da `libmagic` e a da `libbcmath`, que só o completo usa. Mostrar a mais não faz mal; separar pediria outra lista para manter. O executável cresceu de 12,9 para 13,5 MB.
- **`prova.sh todos` no PHP padrão pula só o teste do Laravel e avisa no fim que ele não rodou.** Em qualquer outro PHP ele roda, e falha se faltar extensão. Baixar e compilar o completo sozinho custaria mais de dez minutos a quem só quer rodar a suíte.
- **O `.gitignore` do projeto novo leva o nome do executável e a pasta de dados.** `!/loja/` mantém no Git uma pasta de código com o mesmo nome.
- **Extensão que falta é erro próprio do `check`**, separado do erro de sintaxe: não há o que corrigir no código.
- **A tarefa de `parallel()` continua sem carregar `routes/web.php`.** Carregar registraria as rotas de novo em cada thread de tarefa. O README explica e os exemplos usam classes.
- **A primeira extração avisa no stderr, em qualquer comando do executável.** O stdout de `./loja run` continua só do script.
- **Uma extração por vez no cache, com trava na própria pasta.** Com a trava, `<pasta>.tmp-*` só pode ser sobra de quem foi morto, e a próxima execução a apaga. Olhar se o PID existe erraria entre contêineres que dividem o cache. Só sai a sobra da mesma versão e instalação. Se o sistema de arquivos não aceita trava, vale o comportamento antigo.
- **O vídeo sai de um `bash` só.** `scripts/gravar.mjs` manda ao `bash` a mesma variável que desenha, e para se um comando falhar. A única linha fora do vídeo encerra o servidor depois do fim.
- **As barras de `parallel()` dividem uma linha do tempo**, então a proporção é a dos números em qualquer ponto da rolagem. (Trocado em 25/12/2026: as barras ficaram paradas, e quem confere é `qa/page.spec.ts`.)
- **O título deixou de prometer metade do tempo.** Os 83 e 42 ms não se repetiram. Medido de novo com o binário de release e a carga do Mac entre 9 e 35: oito séries de 7 pedidos, medianas de 214 a 246 ms em série e de 117 a 151 ms com `parallel()`. A página mostra a mediana das oito, 227 e 137 ms.

## Troca de nome para solobin (23/12/2026)

O dono não gostou do nome anterior e pediu a troca em tudo. O nome é sempre em minúsculas, inclusive em título e em começo de frase. A exceção é o código, onde a linguagem pede outra forma: `Solobin\` no PHP e `SOLOBIN_*` nas variáveis.

- **Sem compatibilidade com o nome anterior.** Não houve versão distribuída: namespace, funções nativas, `solobin.toml`, variáveis, seção do executável, marca do pacote (`SOLO1`), cache e marca da pasta de dados mudaram sem apelido. Executável gerado antes continua rodando sozinho, mas não divide cache com os novos.
- **O prefixo das funções em C passou de duas letras do nome antigo para `sb_`.**
- **Os dois PHP são recompilados quando a pasta do projeto muda de lugar.** O caminho entrou no `.pronto` de cada um. No mínimo, o `php-config` grava o caminho absoluto, e o `build.rs` quebraria apontando para a pasta antiga. No completo o `php-config` é relativo, mas as bibliotecas gravam o caminho da compilação, e o nome antigo ia parar em todo executável de Laravel. A mudança no script também troca a chave do cache no CI.
- **O desenho da página é outro** (`arquitetura.md`, "Página e direção visual"). As telas de exemplo e de erro mantêm a composição e trocam o fundo claro, de creme para cinza frio.
- **O botão da abertura encaixa o desenho, não roda nada.** Por isso se chama "Montar"; a saída mostrada é a da sessão gravada no vídeo.
- **O endereço do `git remote` local não foi trocado**: depende de renomear o repositório no GitHub, que é do dono.

## Página: título gravado e peças na largura toda (25/12/2026)

O dono achou as páginas do programa parecidas demais. A ficha deste projeto em `../programa/DESIGN.md` manda na composição; as três peças, o aço, o vermelho, a Lilex e o texto ficaram.

- **As peças foram redesenhadas com outras medidas**, para caber "SUA APLICAÇÃO" na cabeça do parafuso e o título no corpo do PHP. São três desenhos em um eixo só, esticados até a caixa (`preserveAspectRatio="none"`), em vez de um deitado e outro em pé.
- **O título continua na peça depois de montar.** Só os nomes das peças saem, e no lugar de "PHP 8.5" entram `./loja` e 13,5 MB.
- **O desenho em pé vale até 899 px**, não só no celular: entre 640 e 899 px, "APLICAÇÃO" não caberia na cabeça do parafuso. No celular deitado, por isso, as peças pedem rolagem.
- **O escovado é ruído esticado, não listra.** Risco regular de 1 px virava uma pauta. O ruído satura, então `--brush` é o teto do que ele escurece em qualquer navegador: 10% no claro, com o link vermelho em 4,7:1 no pior pixel, e 4% no escuro. Antes eram 60% de um ruído sem teto, e o pior pixel ficava em 4,50:1.
- **O número medido abre o espaço entre os algarismos** (`-.02em`, era `-.06em`): o 1, o 6 e o 4 se encostavam. A legenda só fica ao lado a partir de 1024 px, para o comando do `ab` caber inteiro numa linha.
- **O claro virou o tema padrão**, como na ficha; o escuro segue o sistema.
- **O fim da página tem um comando para copiar**, que é o do README até o `prova.sh release`, e quatro passos no lugar do bloco de terminal.
- **Saíram as animações ligadas à rolagem e a de entrada.** O único movimento da página é o das peças, mais o cursor, que pisca quatro vezes e para.
- **Código não rola de lado**: no celular a linha comprida quebra. Por isso o bloco deixou de receber foco.
- **Arquivos de `site/` em inglês** (`styles.css`, `fonts/`, `media/`). Os scripts de gravação foram apontados para lá, mas não foram rodados de novo.
- **`qa/` no lugar de `scripts/conferir-pagina.mjs`.** O Playwright cobre o que ele conferia, em três navegadores, e roda no CI. `scripts/chrome.mjs` fica, porque a gravação usa.
