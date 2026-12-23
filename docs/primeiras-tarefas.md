# Primeiras tarefas

Tarefas pequenas para quem está chegando. Abra uma issue dizendo qual vai pegar.

1. **Limpar o cache antigo.** `canivete cache:clear`, ou apagar no início as pastas de builds que não são o atual (`src/bundle.rs`).
2. **Valor em várias linhas no `.env`.** Hoje é erro (`src/dotenv.rs`).
3. **`*` em `[build].exclude`.** Hoje só aceita caminhos (`src/config.rs`).
4. **`If-Range` em `public/`.** Responder o arquivo inteiro quando ele mudou, para a retomada de download não misturar versões (`src/http.rs`).
5. **Links simbólicos internos no `build`.** Hoje todos são recusados; aceitar os que apontam para dentro do projeto, sem ciclo (`src/bundle.rs`).
6. **Argumentos em `[[worker]]`.** Permitiria rodar `artisan queue:work`.
7. **Tirar do fio de rede a consulta ao disco de `public/`** (`src/http.rs`), medindo antes e depois.
8. **Testar em outra distribuição.** Rodar a suíte em Fedora ou Alpine, registrar o que falha e corrigir um caso.
9. **Extensão `intl` ou `gd` no PHP completo** (`scripts/php-completo.sh`, receita em `docs/php.md`).
10. **Limite da conferência de closure.** Hoje também recusa a função que termina na linha em que outra de dentro começa (`php/Parallel.php`).
