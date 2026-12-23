<?php

declare(strict_types=1);

define('Canivete\BASE_PATH', getcwd());

require __DIR__ . '/Request.php';
require __DIR__ . '/Response.php';
require __DIR__ . '/HttpException.php';
require __DIR__ . '/RouteItem.php';
require __DIR__ . '/Router.php';
require __DIR__ . '/Route.php';
require __DIR__ . '/ErrorPage.php';
require __DIR__ . '/Parallel.php';
require __DIR__ . '/helpers.php';

// Depreciação fica no log: biblioteca antiga não derruba a aplicação.
set_error_handler(static function (int $severity, string $message, string $file, int $line): bool {
    if ((error_reporting() & $severity) === 0) {
        return false;
    }
    if (in_array($severity, [E_DEPRECATED, E_USER_DEPRECATED], true)) {
        // Devolver `true` impede o PHP de escrever o aviso dentro da resposta, no modo de desenvolvimento.
        error_log("Deprecated: $message in $file on line $line");

        return true;
    }

    throw new ErrorException($message, 0, $severity, $file, $line);
});

// Depois dos ajudantes: os do illuminate/support só se declaram quando o nome está livre.
if (is_file(Canivete\BASE_PATH . '/vendor/autoload.php')) {
    require Canivete\BASE_PATH . '/vendor/autoload.php';
}

// O Composer vem antes: a serializable-closure que a aplicação instalou vence a embutida.
spl_autoload_register(static function (string $class): void {
    $folders = [
        'App\\' => Canivete\BASE_PATH . '/app/',
        'Laravel\\SerializableClosure\\' => __DIR__ . '/vendor/serializable-closure/src/',
    ];
    foreach ($folders as $prefix => $folder) {
        $file = $folder . strtr(substr($class, strlen($prefix)), '\\', '/') . '.php';
        if (str_starts_with($class, $prefix) && is_file($file)) {
            require $file;
        }
    }
});
