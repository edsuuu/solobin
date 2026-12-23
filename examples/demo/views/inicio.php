<?php declare(strict_types=1); ?>
<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title><?= e(env('APP_NAME', 'Demo do solobin')) ?></title>
<style>
:root { color-scheme: dark light; --fundo: #14171A; --superficie: #1D2227; --borda: #3A434B; --texto: #E9EDF0;
  --suave: #A3AEB7; --destaque: #FF6B78; --vermelho: #C81E3A;
  --mono: ui-monospace, "SF Mono", "Cascadia Mono", Menlo, Consolas, monospace; }
@media (prefers-color-scheme: light) {
  :root { --fundo: #F1F3F5; --superficie: #FFFFFF; --borda: #C9CED3; --texto: #1A1D20; --suave: #4A545C;
    --destaque: #B3152F; --vermelho: #B3152F; }
}
* { box-sizing: border-box; }
body { margin: 0; background: var(--fundo); color: var(--texto); border-top: 8px solid var(--vermelho);
  font: 1rem/1.6 system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; }
main { max-width: 64rem; margin: 0 auto; padding: 32px 16px 48px; display: grid; gap: 48px;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 24rem), 1fr)); }
h1, h2 { margin: 0 0 16px; font-family: var(--mono); line-height: 1.2; }
h1 { font-size: 1.75rem; }
h2 { font-size: 1.25rem; }
a { color: var(--destaque); }
:focus-visible { outline: 2px solid var(--destaque); outline-offset: 2px; }
ul { margin: 0; padding: 0; list-style: none; }
li { padding: 12px 0; border-top: 1px solid var(--borda); overflow-wrap: anywhere; }
li a { font-family: var(--mono); }
li span { display: block; color: var(--suave); }
form { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 16px; }
label { flex-basis: 100%; }
input, button { min-height: 44px; border-radius: 6px; font: inherit; }
input { flex: 1; min-width: 0; padding: 0 12px; border: 1px solid var(--suave); background: var(--superficie);
  color: var(--texto); }
button { padding: 0 20px; border: 0; background: var(--vermelho); color: #fff; font-weight: 600; cursor: pointer; }
.error { margin: 0 0 16px; color: var(--destaque); font-weight: 600; }
.empty { color: var(--suave); }
</style>
</head>
<body>
<main>
<section aria-labelledby="rotas">
<h1 id="rotas"><?= e(env('APP_NAME', 'Demo do solobin')) ?></h1>
<ul>
<li><a href="/pedidos/42">/pedidos/42</a><span>Parâmetro com tipo, resposta em JSON</span></li>
<li><a href="/relatorio">/relatorio</a><span>Duas funções ao mesmo tempo com parallel()</span></li>
<li><a href="/batimento">/batimento</a><span>Hora gravada pelo worker de fundo</span></li>
<li><a href="/erro">/erro</a><span>Erro de propósito</span></li>
</ul>
</section>
<section aria-labelledby="notas">
<h2 id="notas">Notas em SQLite</h2>
<form method="post" action="/notas">
<label for="texto">Nova nota</label>
<input id="texto" name="texto" required maxlength="200" autocomplete="off"<?= empty($error) ? '' : ' aria-invalid="true" aria-describedby="falha"' ?>>
<button>Gravar</button>
</form>
<?php if (!empty($error)): ?>
<p class="error" id="falha" role="alert"><?= e($error) ?></p>
<?php endif ?>
<?php if (empty($notes)): ?>
<p class="empty">Nenhuma nota ainda. A primeira que você gravar aparece aqui.</p>
<?php else: ?>
<ul>
<?php foreach ($notes as $note): ?>
<li><?= e($note) ?></li>
<?php endforeach ?>
</ul>
<?php endif ?>
</section>
</main>
</body>
</html>
