# Laravel no Canivete

Uma aplicação Laravel comum roda no modo clássico: o `public/index.php` sobe do zero a cada pedido, como no PHP-FPM. Precisa do canivete compilado com o PHP completo:

```sh
scripts/php-completo.sh
PHP_ROOT=.php/completo cargo build --release
```

Com o PHP padrão, o `canivete build` recusa o projeto e diz quais extensões faltam.

Testado com `laravel/laravel` 13.11.0 no macOS arm64 (`tests/laravel.rs`): página inicial, banco SQLite, sessão no banco, proteção contra CSRF, upload e `/storage`, no projeto e no executável.

## No projeto

```sh
canivete run artisan migrate
canivete serve            # ou: canivete dev
```

Nada muda no projeto. O modo clássico é escolhido porque existe `public/index.php`. O `canivete.toml` é opcional; sem ele valem os padrões (8 MB por envio, 30 s por pedido).

## No servidor

```sh
composer install --no-dev --optimize-autoloader
npm run build                                   # se o projeto usa Vite
canivete build                                  # gera ./loja e lista o que ficou de fora
scp loja servidor:/srv/loja/
```

No servidor, que precisa do mesmo sistema e da mesma arquitetura, sem PHP instalado:

```sh
cd /srv/loja
./loja run artisan key:generate --show          # copie o valor para APP_KEY no .env
./loja run artisan migrate --force
./loja --port 8000
```

`/srv/loja/.env`, ao lado do executável:

```
APP_NAME=Loja
APP_ENV=production
APP_DEBUG=false
APP_KEY=base64:...
APP_URL=https://loja.example
```

- O `.env` do projeto nunca vai no executável. O runtime lê o que está ao lado dele e põe as variáveis no ambiente; a que já existe no ambiente vence.
- Mudou o `.env`? Reinicie.
- `./loja run artisan optimize` é opcional e vale só para aquela instalação e aquele `build`: outra pasta com o mesmo executável não enxerga a configuração em cache. Rode de novo depois de trocar o executável ou de mudar o `.env`, como em qualquer Laravel.
- `bootstrap/cache/*.php` fica fora do pacote. Um `artisan config:cache` no projeto levaria a chave e as senhas para dentro do executável, e o Laravel passaria a ignorar o `.env` do servidor.

## Onde ficam os dados

Ao lado do executável, em `<executável>-dados`:

| O que | Onde |
|---|---|
| Banco SQLite | `loja-dados/database.sqlite` |
| Sessão e cache no banco (padrão do Laravel 13) | no mesmo arquivo |
| Uploads do disco `public` | `loja-dados/app/public` |
| Uploads do disco `local` | `loja-dados/app/private` |
| Log | `loja-dados/logs/laravel.log` |

Para atualizar, troque o executável, rode `migrate --force` e inicie de novo. Os dados continuam lá.

- **Outra pasta:** `./loja --data /var/lib/loja` e `./loja run --data /var/lib/loja artisan migrate --force`, ou `CANIVETE_DATA=/var/lib/loja` no ambiente ou no `.env`. Use a mesma nos dois comandos. Na variável, caminho relativo parte da pasta do executável.
- **O nome importa.** `loja-v2` procura `loja-v2-dados`. Se o nome ou a pasta do executável muda a cada versão, defina `CANIVETE_DATA`.
- **O código fica em outro lugar.** Ele é extraído para o cache do usuário, uma cópia por instalação (pasta do executável mais pasta de dados), e troca a cada `build`. Não grave em `base_path()` nem em `database_path()`: use `storage_path()`.
- **`DB_DATABASE` relativo** cai na pasta do código. O runtime avisa ao iniciar; use um caminho absoluto ou apague a linha.
- **A pasta de dados não entra no próximo `build`.** O executável deixa nela um arquivo vazio, `.canivete-dados`, e o `build` pula e lista toda pasta que o tem, mesmo que o executável já tenha saído dali. Banco ou uploads que você mandou para outro lugar do projeto, com `DB_DATABASE` ou `LARAVEL_STORAGE_PATH`, precisam de `[build].exclude`.
- `LARAVEL_STORAGE_PATH` e `DB_DATABASE` definidos por você são respeitados. O primeiro precisa ser absoluto; relativo, o executável não inicia.

## `/storage`

`GET /storage/<arquivo>` é servido de `storage/app/public` no projeto e da pasta de dados no executável, sem precisar de `artisan storage:link`. Arquivo `.php` ou oculto dá 404. O que não existe ali segue para a aplicação, que tem rota própria para arquivo privado com URL assinada.

O link `public/storage` criado por `storage:link` fica fora do pacote. Qualquer outro link simbólico faz o `build` recusar. Pacote de um repositório `path` do Composer entra com `"options": {"symlink": false}`.

## CSS, JavaScript e imagens de `public/`

Saem com `ETag` e `Cache-Control: no-cache`: o navegador guarda o arquivo e pergunta se mudou antes de usar. Trocou o executável, o próximo pedido já traz a versão nova, também em arquivo sem hash no nome.

## O que não é suportado

- **Modo worker.** O Laravel sobe a cada pedido. Para tê-lo na memória entre pedidos, use o FrankenPHP com Octane.
- **Filas e agendador mantidos pelo Canivete.** `[[worker]]` não passa argumentos ao script, então não serve para `artisan queue:work`. `./loja run artisan queue:work` por fora inicia e termina com a fila vazia; com trabalho na fila não foi testado. `schedule:run` chama o `php` do sistema para as tarefas em segundo plano, e no servidor ele não existe.
- **`parallel()`** é do framework do Canivete, que o modo clássico não carrega.
- **Laravel no Linux.** Não foi testado: o PHP completo só é montado em macOS arm64.
