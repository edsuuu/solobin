# Como contribuir

Comece pelas [primeiras tarefas](docs/primeiras-tarefas.md) ou abra uma issue antes de uma mudança grande.

## Preparar

Siga a instalação do [README](README.md). Os testes usam as portas 4230 a 4239 em `127.0.0.1`.

```sh
scripts/prova.sh rotas sapi        # os arquivos de tests/ que interessam
scripts/conferir-repo.sh           # arquivos de comunidade, página e exemplo
(cd qa && npm ci && npx playwright install && npm test)   # a página, em três navegadores
```

O teste `laravel` pede o PHP completo e o Composer: `PHP_ROOT=.php/completo scripts/prova.sh laravel`.

## Regras

- Teste que falha antes, correção depois.
- O menor código que resolve. Sem dependência nova sem conversa.
- Código e identificadores em inglês; mensagens, documentação e comentários em português.
- `cargo fmt` e `cargo clippy` sem avisos novos.
- Commit em uma linha: `tipo: descrição curta`.
- Diga no PR o que você executou e o que não testou.
- Não ponha caminhos da sua máquina, e-mails ou segredos em arquivos.

As contribuições entram sob a licença Apache-2.0.
