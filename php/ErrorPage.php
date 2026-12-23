<?php

declare(strict_types=1);

namespace Solobin;

use Throwable;

final class ErrorPage
{
    private const CONTEXT = 5;

    /**
     * Com `$dev`, mostra mensagem, arquivo, linha e trecho; fora dele, nada sobre a aplicação.
     */
    public static function render(Throwable $exception, bool $dev, string $base): string
    {
        if (!$dev) {
            return 'Erro interno';
        }

        [$file, $line] = self::place($exception, $base);
        $root = $base . '/';
        $type = self::escape($exception::class);
        $message = self::escape(str_replace($root, '', $exception->getMessage()));
        $where = self::escape(str_replace($root, '', $file) . ':' . $line);
        $source = self::source($file, $line);

        return <<<HTML
<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>$type</title>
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
main { max-width: 72rem; margin: 0 auto; padding: 48px 16px; overflow-wrap: anywhere; }
.type { margin: 0; color: var(--destaque); font-family: var(--mono); font-size: .875rem; }
h1 { margin: 8px 0 24px; font-size: clamp(1.5rem, 4vw, 2.75rem); line-height: 1.15; white-space: pre-wrap; }
.where { margin: 0 0 8px; color: var(--suave); font-family: var(--mono); font-size: .875rem; }
pre { margin: 0; padding: 16px 0; overflow-x: auto; background: var(--superficie); border: 1px solid var(--borda);
  border-radius: 6px; font: .875rem/1.8 var(--mono); tab-size: 4; overflow-wrap: normal; }
pre:focus-visible { outline: 2px solid var(--destaque); outline-offset: 2px; }
code { display: block; width: max-content; min-width: 100%; font: inherit; }
span { display: block; padding: 0 16px; border-left: 4px solid transparent; }
i { display: inline-block; min-width: 4ch; margin-right: 16px; text-align: right; font-style: normal;
  color: var(--suave); user-select: none; }
mark { display: block; color: inherit; background: color-mix(in srgb, var(--destaque) 18%, transparent); }
mark span { border-left-color: var(--destaque); font-weight: 600; }
</style>
</head>
<body>
<main>
<p class="type">$type</p>
<h1>$message</h1>
<p class="where">$where</p>
$source
</main>
</body>
</html>
HTML;
    }

    /**
     * O erro lançado dentro do framework aponta para a linha da aplicação que o chamou.
     *
     * @return array{string, int}
     */
    private static function place(Throwable $exception, string $base): array
    {
        if (str_starts_with($exception->getFile(), $base . '/')) {
            return [$exception->getFile(), $exception->getLine()];
        }
        foreach ($exception->getTrace() as $frame) {
            if (str_starts_with($frame['file'] ?? '', $base . '/')) {
                return [$frame['file'], $frame['line']];
            }
        }

        return [$exception->getFile(), $exception->getLine()];
    }

    private static function source(string $file, int $line): string
    {
        if (!is_file($file) || !is_readable($file)) {
            return '';
        }

        $first = max(1, $line - self::CONTEXT);
        $html = '';
        foreach (array_slice(file($file, FILE_IGNORE_NEW_LINES), $first - 1, $line + self::CONTEXT - $first + 1) as $index => $text) {
            $number = $first + $index;
            $row = '<span><i>' . $number . '</i>' . self::escape($text) . '</span>';
            $html .= $number === $line ? "<mark>$row</mark>" : $row;
        }

        return '<pre tabindex="0" aria-label="Trecho do arquivo"><code>' . $html . '</code></pre>';
    }

    private static function escape(string $text): string
    {
        return htmlspecialchars($text, ENT_QUOTES | ENT_SUBSTITUTE);
    }
}
