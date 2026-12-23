<?php

declare(strict_types=1);

use Canivete\ErrorPage;
use Canivete\Request;
use Canivete\Route;
use Canivete\TaskTimeout;

require __DIR__ . '/boot.php';

$dev = canivete_info()['dev'];
$failure = null;
try {
    require Canivete\BASE_PATH . '/routes/web.php';
} catch (Throwable $exception) {
    // Em desenvolvimento o erro vai para a tela; fora dele a thread cai e tenta subir de novo.
    if (!$dev) {
        throw $exception;
    }
    $failure = $exception;
}

$handler = static function () use ($dev, $failure): void {
    ob_start();
    try {
        if ($failure !== null) {
            throw $failure;
        }
        Route::dispatch(new Request())->send();
    } catch (Throwable $exception) {
        // A pilha de uma recursão sem fim tem dezenas de milhares de linhas.
        error_log(implode("\n", array_slice(explode("\n", (string) $exception), 0, 20)));
        while (ob_get_level() > 0) {
            ob_end_clean();
        }
        header_remove();
        $timedOut = $exception instanceof TaskTimeout;
        http_response_code($timedOut ? 504 : 500);
        header('Content-Type: text/' . ($dev ? 'html' : 'plain') . '; charset=utf-8');
        echo $timedOut && !$dev ? 'Tempo esgotado' : ErrorPage::render($exception, $dev, Canivete\BASE_PATH);
    }
};

while (canivete_handle_request($handler));
