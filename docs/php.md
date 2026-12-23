# PHP embutido

O solobin liga contra um PHP ZTS com SAPI embed estática. Há dois conjuntos, ambos com PHP 8.5.14.

| | Padrão | Completo |
|---|---|---|
| Script | `scripts/php-minimo.sh` | `scripts/php-completo.sh` |
| Pasta | `.php/minimo` | `.php/completo` |
| Serve para | API, SQLite, chamadas HTTPS por curl | Laravel, openssl, sodium, MySQL |
| Bibliotecas | do sistema (dinâmicas) | compiladas junto (estáticas) |
| Precisa de | `cc` e `make` | `cc`, `make`, `autoconf` e `cmake` |
| Sistema | macOS arm64 e Linux x86_64 (Ubuntu 24.04, no CI) | só macOS arm64 |

```sh
scripts/prova.sh todos                                   # usa o padrão e deixa de fora só o teste do Laravel
scripts/php-completo.sh && PHP_ROOT=.php/completo scripts/prova.sh todos   # tudo; pede composer e Packagist
```

## Extensões

**Padrão:** `ctype`, `curl`, `filter`, `mbstring` (sem `mbregex`), `pdo`, `pdo_sqlite`, `phar`, `session`, `sqlite3` e `tokenizer`, além do que todo PHP traz (`core`, `date`, `hash`, `json`, `pcre`, `random`, `reflection`, `spl`, `standard`, `uri`, `lexbor`, `opcache`).

**Completo:** tudo do padrão, mais `bcmath`, `dom`, `fileinfo`, `libxml`, `openssl`, `pdo_mysql` (com `mysqlnd`), `posix`, `simplexml`, `sockets`, `sodium`, `xml`, `xmlreader`, `xmlwriter` e `zlib`.

Fora dos dois: `intl`, `gd`, `redis`, `pgsql`, `zip`, `pcntl`. Extensão dinâmica não carrega.

`solobin version` mostra o que o executável em uso realmente traz. Para conferir o completo:

```sh
target/completo/debug/solobin run scripts/conferir-completo.php
```

## De onde vem cada biblioteca

No padrão, `libcurl`, `libsqlite3` e `libiconv` são do sistema. O executável depende delas na máquina de destino.

No completo, o executável só depende de `libSystem`, `libresolv` e dos frameworks `CoreFoundation`, `CoreServices` e `SystemConfiguration` (conferido com `otool -L`).

| Biblioteca | Versão | Licença |
|---|---|---|
| PHP | 8.5.14 | PHP 3.01 |
| OpenSSL | 4.1.1 | Apache 2.0 |
| curl | 8.24.0 | curl |
| libsodium | 1.0.23 | ISC |
| SQLite | 3.55.0 | domínio público |
| libxml2 | 2.15.4 | MIT |
| zlib | 1.4 | zlib |
| xz (liblzma) | 5.8.5 | 0BSD |
| GNU libiconv | 1.19.1 | LGPL 2.0 ou posterior |

Endereço e SHA-256 de cada uma estão em `scripts/php-completo.sh`. Os textos de licença estão em `licenses/PHP.txt` e `licenses/spc/`, copiados de `.php/completo/license` depois da compilação.

O fonte do PHP traz código de outros autores com aviso próprio: PCRE2, Lexbor, uriparser, xxHash, libmbfl, libmagic e outros. `licenses/php/` tem as licenças deles e, em `avisos-do-codigo.txt`, os avisos que só existem nos arquivos `.c` e `.h`. Mudou a versão do PHP, rode `scripts/licencas-php.sh`. `solobin licenses` mostra tudo.

**LGPL.** A GNU libiconv entra estática, assim como a `libmbfl` e a `libbcmath` que vêm no código do PHP. A LGPL pede que quem recebe o executável possa trocar a biblioteca e ligar de novo. O código do solobin é aberto e a aplicação empacotada é código PHP, então dá para recompilar o runtime e empacotar outra vez. Isto não é parecer jurídico.

**HTTPS.** No macOS, o OpenSSL do completo lê os certificados de `/etc/ssl/cert.pem`.

## Como o completo é montado

O `scripts/php-completo.sh` usa o [StaticPHP](https://github.com/crazywhalecc/static-php-cli) 3.0.1.

- Baixa o `spc`, o `pkg-config` e as fontes de endereços fixos, confere o SHA-256 e entrega os arquivos ao `spc`. Não consulta a API do GitHub, então não há limite por hora nem `GITHUB_TOKEN`.
- Não instala nada. O `spc doctor` não é chamado, porque instala pacotes pelo Homebrew sem perguntar. O Homebrew fica fora do `PATH`; só `autoconf` e `cmake` entram, por link em `.php/tools/bin`. Faltando um deles, o script sai com código 75.
- Trabalha dentro de `.php/spc`, com duas compilações em paralelo. O log fica em `.php/completo.log`.
- Se `.php/completo` já confere com a pasta do projeto e a lista de extensões e downloads, não faz nada. Para refazer, apague `.php/completo`.

Tempo medido em um Mac arm64 de 8 núcleos dividido com outras compilações: 804 s no `spc` (15 min no total, com os downloads). O PHP foi 8 min disso e o OpenSSL, 2 min.

## Como acrescentar uma extensão

1. Ponha o nome em `EXTENSIONS`, no `scripts/php-completo.sh`.
2. Rode o script. Se a extensão pedir biblioteca que não está na lista, a compilação para (o `spc` roda sem rede) e o log diz qual é.
3. Acrescente a linha em `DOWNLOADS`, com o nome que o `spc` usa, o SHA-256 publicado por quem distribui e o endereço com a versão. Rode de novo.
4. Copie `.php/completo/license/` para `licenses/spc/` e atualize as tabelas daqui.

## Limites conhecidos

- Linux não é montado. O StaticPHP compila ali para musl, o que pede a toolchain dele (instalada pelo `spc doctor`) e o alvo musl do Rust. Nada disso foi testado.
- macOS Intel não é montado.
- As bibliotecas são compiladas para macOS 12. Rodar o executável em macOS anterior ao desta máquina não foi testado.
- JIT: não testado.
