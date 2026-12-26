# solobin: objetivo

## Para quem

Quem escreve PHP no estilo do Laravel e quer entregar uma API, um painel interno ou um serviço pequeno sem montar PHP, extensões, Nginx, FPM e Supervisor na máquina de destino. A pessoa conhece `Route::get`, controllers e Composer. Não precisa saber Rust nem C.

## O que a pessoa consegue no final

```sh
solobin new loja && cd loja
solobin dev                  # http://127.0.0.1:8000, relê o código a cada requisição
solobin build                # gera ./loja, um arquivo só, para o sistema e a arquitetura desta máquina
scp loja servidor:           # o servidor não tem PHP instalado, mas tem o mesmo sistema e arquitetura
./loja                       # serve a aplicação
```

O executável vale para o sistema e a arquitetura em que o `build` rodou, e o `build` diz o alvo ao terminar (`gerado para macOS arm64`). Gerado no Mac e copiado para um servidor Linux, ele não inicia (`Exec format error`). Para Linux, rode o `build` em Linux (na própria máquina ou no CI) ou passe `--stub` com um runtime de Linux. Ainda não há runtime de Linux pronto para baixar: o CI compila um, mas não o guarda. Em Linux, a execução foi testada só no Ubuntu 24.04 x86_64, no CI, com o `build` feito ali mesmo; `--stub` não foi testado rodando.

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

1. Escreve rotas, controllers e middleware com os nomes que já usa no Laravel.
2. A aplicação sobe uma vez por thread e fica na memória entre as requisições.
3. `parallel()` roda funções ao mesmo tempo em threads de verdade, em vários núcleos. Cada função fica em sua linha, como no exemplo.
4. Declara um worker de fundo no `solobin.toml` e o runtime o mantém vivo.
5. `solobin build` gera um executável único em segundos, sem compilador.
6. Uma aplicação Laravel comum roda no modo clássico (uma inicialização por requisição), inclusive empacotada, com o PHP completo (`scripts/php-completo.sh`).

## O que o PHP tem de ruim, em ordem de prioridade

Cada linha diz o que o solobin faz e o que continua sendo limite da linguagem.

| # | Problema | O que o solobin faz | Estado | Limite que fica |
|---|---|---|---|---|
| 1 | Publicar exige PHP, extensões, servidor web e FPM instalados e configurados | Um executável com o PHP, as extensões, o servidor HTTP e a aplicação (C10) | resolve | O binário só roda no sistema e na arquitetura em que o `build` rodou (ou do `--stub`): gerado no Mac, não roda em servidor Linux. O PHP padrão usa o SQLite e o curl do sistema; no Linux o servidor precisa ter `libsqlite3` e `libcurl` |
| 2 | Cada requisição sobe a aplicação do zero | Worker persistente: sobe uma vez por thread (C5) | resolve | Estado estático ou global passa de uma requisição para a outra. Reciclagem por `max_requests` atenua; não há detecção automática |
| 3 | Código do usuário não roda em paralelo | `parallel()` em threads do sistema, uma por núcleo (C8) | resolve | Nada é compartilhado: argumentos e retorno são copiados por `serialize`. Função que captura conexão, arquivo aberto ou objeto não serializável não cruza threads. Uma closure por linha: duas que começam na mesma linha, inclusive `array_map(fn ($id) => fn () => ..., $ids)`, são recusadas com exceção que pede uma função por linha ou `[Classe::class, 'metodo', ...args]` |
| 4 | Trabalho de fundo exige Supervisor, cron ou systemd | Workers de fundo declarados no `solobin.toml`, reiniciados com espera crescente (C9) | resolve | Sem fila persistente nem agendador na v1 |
| 5 | Limite de tempo não é confiável: conta só CPU em alguns sistemas e, com threads no macOS, o alarme mata o processo inteiro (medido no protótipo) | Vigia em Rust com relógio de parede, igual em todo sistema; falha de uma requisição não derruba as outras (C6) | resolve | Chamada bloqueada no sistema (consulta lenta, `sleep`) só é interrompida quando retorna. O cliente recebe 504 antes disso |
| 6 | Erro de sintaxe e aviso só aparecem quando a linha executa em produção | `solobin check` compila todos os arquivos e o `build` recusa erro; avisos viram exceção no framework (C11) | atenua | Não há verificador de tipos. PHPStan continua sendo ferramenta à parte |
| 7 | Configuração espalhada em `php.ini`, pool do FPM e servidor web | Um `solobin.toml` com padrões de produção | resolve | Diretivas de `php.ini` continuam existindo; passam por `[php].ini` |
| 8 | Qualquer `.php` dentro da pasta pública é executável (upload vira execução de código) | Só o ponto de entrada executa; `public/` é servida como arquivo e nunca entrega nem roda `.php` (C12) | resolve | |
| 9 | Instalar extensão exige `pecl`, compilador e sorte | Dois conjuntos fixos, listados por `solobin version`: o padrão (com `pdo_sqlite`, `sqlite3` e `curl`) e o completo (acrescenta `openssl`, `sodium`, `pdo_mysql` e o que o Laravel exige). O `build` recusa extensão pedida no `composer.json` que falte e diz qual script usar | atenua | Não carrega extensão dinâmica. Extensão fora da lista exige recompilar o runtime |
| 10 | I/O bloqueante: uma requisição em andamento ocupa uma thread | Pool de threads, fila limitada e 503 quando enche (C7) | atenua | Não há laço de eventos nem I/O assíncrono. WebSocket, SSE e resposta em streaming ficam fora da v1 |
| 11 | Biblioteca padrão inconsistente, `==` frouxo, conversão implícita | Modelo de projeto nasce com `strict_types` | não resolve | É a linguagem. Quem quiser `Str`, `Arr` e coleções instala `illuminate/support` pelo Composer |
| 12 | O código-fonte vai junto com a entrega | Vai compactado dentro do binário | não resolve | Não é proteção de código. Quem tem o binário extrai o fonte |
| 13 | JIT | Não ligado | não resolve | Indisponível em PHP com threads no macOS ARM64 (medido: `JIT => Not Available`) |

## Critérios de aceite

Conferidos no macOS 27 ARM64, com Rust 1.97.1 e Command Line Tools (sem Xcode). Testes usam portas de 4230 a 4239 em `127.0.0.1`. Cada critério vira uma linha em `docs/validacao.md` com o comando e o resultado.

1. **Build do runtime.** `scripts/php-minimo.sh && cargo build --release` termina com código 0. `target/release/solobin version` mostra a versão do solobin, `PHP 8.5.x`, `ZTS` e a lista de extensões, com `pdo_sqlite` e `curl`. `solobin run` em um script que cria tabela, grava e lê em SQLite por PDO e chama `curl_version()` sai com 0.
2. **Projeto novo roda.** `solobin new ola && cd ola && solobin serve --port 4230` e `curl -s 127.0.0.1:4230/` devolve 200 com o texto definido em `routes/web.php`.
3. **Rotas no estilo do Laravel.** Parâmetro `{id}`, opcional `{slug?}`, restrição `where`, grupo com prefixo e middleware, controller `[Classe::class, 'metodo']`, array vira JSON com `Content-Type: application/json`, rota inexistente dá 404 e método errado dá 405 com `Allow`. `cargo test --test rotas`.
4. **Dados da requisição e da resposta.** Query, formulário, JSON, upload multipart de 5 MB com soma conferida, cookies, cabeçalhos e corpo bruto chegam certos; status, cabeçalhos, dois `Set-Cookie` e redirecionamento saem certos. Vale no modo worker e no clássico, e os dados de uma requisição não aparecem na seguinte. Com `max_body_mb = 50`, um upload de 20 MB chega inteiro. `cargo test --test sapi`.
5. **Worker persistente.** Com 4 workers e `max_requests = 0` (sem reciclagem), depois de 10.000 requisições, a rota de diagnóstico do teste conta exatamente 4 inicializações. Com 1 worker e `max_requests = 100`, 1.000 requisições dão 10 inicializações. `ab -k -c 32 -n 20000` na rota inicial registra pelo menos 5.000 requisições por segundo. `cargo test --test worker` e a medição do `ab`.
6. **Falha contida.** Rotas que lançam exceção, chamam função inexistente, chamam `exit`, estouram memória e recursam sem fim devolvem 500; a requisição seguinte devolve 200 e o PID é o mesmo. Rota em laço infinito devolve 504 em até `request_timeout` + 1 s, o servidor continua atendendo e o número de workers volta ao configurado. Requisição que termina junto do prazo não derruba a seguinte. Com todos os workers presos em chamada do sistema, o total de threads não passa de 2 × `workers` e as novas requisições recebem 503. `cargo test --test falhas` e os testes de unidade do `pool.rs`.
7. **Fila cheia.** Com 1 worker, fila de 2 e 10 requisições lentas simultâneas, todas recebem resposta; as que não couberam recebem 503 com `Retry-After`. `cargo test --test fila`.
8. **Paralelismo real.** `parallel()` com 4 tarefas de CPU termina em menos de 2 vezes o tempo de uma tarefa, medido na mesma execução; os resultados vêm na ordem; exceção na tarefa é relançada em quem chamou com a mensagem original; função que captura recurso falha com mensagem que diz o motivo. Duas closures na mesma linha e `array_map(fn ($id) => fn () => ..., $ids)` em uma linha nunca devolvem valor errado: ou o resultado certo, ou a exceção que manda pôr cada função em sua linha. `cargo test --test paralelo`.
9. **Worker de fundo e encerramento.** Worker declarado no `solobin.toml` roda; se termina ou falha, volta com espera crescente; no SIGTERM, `Solobin\stopping()` passa a `true`, a requisição HTTP em andamento termina com 200 e o processo sai com código 0 em até `shutdown_timeout`. `cargo test --test fundo`.
10. **Binário único.** `solobin build` no projeto de exemplo gera um arquivo em menos de 5 s. Copiado sozinho para uma pasta vazia e iniciado com `env -i SOLOBIN_CACHE=<temporário> ./ola --port 4237` (sem PHP no PATH, sem outras variáveis), responde igual ao `serve`. No macOS, `codesign -v --strict ./ola` passa. O `build` imprime o alvo (`gerado para macOS arm64`); com `--stub` apontando para um ELF, a saída é um ELF com o pacote dentro, conferido pelo conteúdo e não executado. A escolha da pasta de cache sem `HOME` é coberta por teste de unidade, sem gravar na pasta pessoal. O tamanho do arquivo vai para a validação. `cargo test --test pacote`.
11. **Check.** Com erro de sintaxe em qualquer `.php` do projeto, `solobin check` sai com código diferente de 0 e mostra arquivo e linha; `solobin build` recusa.
12. **Segredos e arquivos.** `.env`, `auth.json`, `bootstrap/cache/config.php` e `database/database.sqlite` não entram no binário: o teste põe o mesmo valor marcado nos quatro, empacota e não o encontra no conteúdo extraído, e o `build` lista o que deixou de fora. O binário lê `.env` da pasta onde o executável está, no modo worker e no clássico; variável do ambiente real tem precedência. `GET /.env`, `GET /../solobin.toml` e `GET /shell.php` (arquivo dentro de `public/`) devolvem 404, sem entregar nem executar. `cargo test --test pacote` e `--test estatico`.
13. **Limites de entrada.** Corpo maior que `max_body` devolve 413 sem acordar o PHP. Cabeçalhos enviados devagar têm a conexão fechada em até `header_timeout` + 1 s. `cargo test --test limites`.
14. **Modo de desenvolvimento.** Em `solobin dev`, alterar um arquivo de rota muda a resposta seguinte sem reiniciar. Erro mostra página com mensagem, arquivo e linha; em `serve` a resposta é um 500 genérico, sem caminho de arquivo. `cargo test --test dev`.
15. **Laravel de verdade no modo clássico.** Com o PHP completo (`scripts/php-completo.sh`), um `laravel/laravel` 13 criado pelo Composer, com o banco no caminho padrão (`DB_DATABASE` não definido), responde 200 na página inicial, grava e lê no SQLite e mantém sessão por cookie, tanto em `solobin serve` quanto empacotado. No empacotado, o `.env` fica ao lado do executável e a migração roda pelo próprio binário (`./loja run artisan migrate --force`), sem PHP na máquina. Depois de um segundo `build` com o código alterado, os dados gravados continuam lá. Arquivo em `storage/app/public` responde em `/storage/...` nos dois casos. `cargo test --test laravel`. Depende do build completo pelo StaticPHP, que não foi executado no planejamento; se ele não sair, o critério fica como não testado, com o motivo, e o README diz que Laravel não foi testado.
16. **Documentação.** Alguém segue o `README.md` em uma pasta vazia e chega ao binário rodando, sem passo que não esteja escrito. O README traz a tabela do que o PHP tem de ruim com o estado de cada linha e os limites conhecidos. Diz qual script de PHP usar e as extensões de cada conjunto, que o servidor precisa do mesmo sistema e arquitetura de quem gerou o binário, em qual Linux a execução foi testada, onde fica o cache e que `parallel()` aceita uma closure por linha. Existe `README.en.md` curto.
17. **Linux.** O workflow de CI compila o runtime e roda a suíte em Ubuntu x86_64. Não é conferível nesta máquina; a prova é a execução [51794172267](https://github.com/edsuuu/solobin/actions/runs/51794172267).

## Fora da v1

- **Windows.** Etapa 2. O StaticPHP compila para Windows x64 com Visual Studio 2022 e a `libsui` injeta em executável PE; falta máquina para testar.
- **Android.** Etapa 3. Não existe executável único no Android: a entrega é um APK com o runtime como biblioteca nativa. O StaticPHP não tem alvo Android; exige compilar o PHP com o NDK.
- **Assinatura e notarização** de macOS e Windows: dependem de contas e certificados do dono. O binário sai com assinatura ad hoc válida.
- **TLS, HTTP/2 e HTTP/3.** A v1 fala HTTP/1.1; TLS fica com um proxy na frente.
- **WebSocket, SSE e resposta em streaming.** A resposta é montada inteira antes de sair.
- **Modo worker para Laravel** (driver de Octane), **Blade, Eloquent e Artisan** embutidos. Laravel roda no modo clássico; Eloquent entra pelo Composer.
- **Fila persistente e agendador** no estilo `schedule:run`.
- **Extensão dinâmica** e extensões fora da lista padrão (`intl`, `gd`, `redis`, `pgsql`).
- **Empacotar para outro sistema baixando o runtime sozinho.** A v1 aceita `--stub <arquivo>` com um runtime de outro sistema; baixar das releases depende da publicação.
- **Recarregar por observação de arquivos**, métricas Prometheus, proteção ou ofuscação do código.
- **Limpeza automática do cache.** Cada `build` diferente deixa uma pasta extraída; o README diz onde fica e que pode ser apagada com o binário parado.
