<?php

declare(strict_types=1);

use Canivete\HttpException;
use Canivete\Parallel;
use Canivete\Response;
use Canivete\Route;

function response(string $body = '', int $status = 200, array $headers = []): Response
{
    return new Response($body, $status, $headers);
}

/**
 * @throws JsonException
 */
function json(mixed $data, int $status = 200, array $headers = []): Response
{
    return new Response(Response::encode($data), $status, $headers + ['Content-Type' => 'application/json']);
}

function redirect(string $to, int $status = 302, array $headers = []): Response
{
    return new Response('', $status, $headers + ['Location' => $to]);
}

/**
 * PHP puro em views/: `pages.hello` é views/pages/hello.php. Na view, escape com e().
 *
 * @throws InvalidArgumentException
 */
function view(string $name, array $data = [], int $status = 200): Response
{
    $file = Canivete\BASE_PATH . '/views/' . strtr($name, '.', '/') . '.php';
    if (preg_match('#^[\w-]+([./][\w-]+)*$#D', $name) !== 1 || !is_file($file)) {
        throw new InvalidArgumentException("A view $name não existe");
    }

    $level = ob_get_level();
    ob_start();
    try {
        (static function (): void {
            extract(func_get_arg(1), EXTR_SKIP);
            require func_get_arg(0);
        })($file, $data);

        return new Response((string) ob_get_clean(), $status);
    } finally {
        while (ob_get_level() > $level) {
            ob_end_clean();
        }
    }
}

function e(mixed $value): string
{
    return htmlspecialchars((string) $value, ENT_QUOTES | ENT_SUBSTITUTE);
}

/**
 * @throws HttpException
 */
function abort(int $status, string $message = '', array $headers = []): never
{
    throw new HttpException($status, $message, $headers);
}

function route(string $name, array $parameters = []): string
{
    return Route::url($name, $parameters);
}

/**
 * Roda as tarefas ao mesmo tempo, em outras threads, e devolve os resultados nas mesmas chaves. Uma tarefa
 * é uma closure, uma por linha, ou `[Classe::class, 'metodo', ...args]`.
 *
 * @param array<array-key, Closure|array> $tasks
 * @throws Throwable a exceção da primeira tarefa que falhou, depois de todas terminarem
 */
function parallel(array $tasks): array
{
    return Parallel::run($tasks);
}

/**
 * Só lê o ambiente: quem carrega o .env é o runtime, antes de o PHP subir.
 */
function env(string $key, mixed $default = null): mixed
{
    $value = $_ENV[$key] ?? $_SERVER[$key] ?? null;
    if (is_null($value)) {
        return $default;
    }

    return match ($value) {
        'true', '(true)' => true,
        'false', '(false)' => false,
        'empty', '(empty)' => '',
        'null', '(null)' => null,
        default => $value,
    };
}

/**
 * `loja.nome` é a chave `nome` do array devolvido por config/loja.php.
 */
function config(string $key, mixed $default = null): mixed
{
    static $files = [];

    [$name, $rest] = explode('.', $key, 2) + [1 => null];
    $file = Canivete\BASE_PATH . "/config/$name.php";
    if (preg_match('#^[\w-]+$#D', $name) !== 1 || !is_file($file)) {
        return $default;
    }
    $files[$name] ??= require $file;

    return Canivete\data_get($files[$name], $rest, $default);
}

/**
 * Pasta que a aplicação pode gravar: storage/ no projeto e a pasta de dados no executável empacotado.
 */
function storage_path(string $path = ''): string
{
    return rtrim($_SERVER['CANIVETE_DATA'] . '/' . ltrim($path, '/'), '/');
}
