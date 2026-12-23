<?php

declare(strict_types=1);

use Canivete\Route;

foreach (require __DIR__ . '/../cases.php' as $uri => $action) {
    Route::get($uri, $action);
    Route::post($uri, $action);
}
