<?php

declare(strict_types=1);

use Canivete\Route;

Route::get('/', fn () => 'versão 1');
Route::get('/pastas', fn () => [Canivete\BASE_PATH, storage_path(), env('CHAVE')]);
Route::get('/gravar/{text}', fn (string $text) => (string) file_put_contents(storage_path('nota.txt'), $text));
Route::get('/ler', fn () => file_get_contents(storage_path('nota.txt')));
