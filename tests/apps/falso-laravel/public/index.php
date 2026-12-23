<?php

declare(strict_types=1);

// Só mostra o que o runtime preparou para um projeto com artisan.
$names = ['LARAVEL_STORAGE_PATH', 'DB_DATABASE', 'APP_KEY'];
echo implode("\n", array_map(fn (string $name) => $_ENV[$name] ?? 'nada', $names)), "\n", $_SERVER['REQUEST_URI'];
