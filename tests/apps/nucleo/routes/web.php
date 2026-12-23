<?php

declare(strict_types=1);

use Canivete\Route;

// Uma letra por subida da aplicação.
file_put_contents('subidas', 'x', FILE_APPEND | LOCK_EX);

Route::get('/', fn () => 'ok');
Route::get('/subidas', fn () => (string) strlen(file_get_contents('subidas')));
Route::get('/dormir/{ms}', function (int $ms) {
    usleep($ms * 1000);

    return 'acordou';
});
// Ocupa a CPU em PHP: o vigia consegue interromper.
Route::get('/ocupado/{micros}', function (int $micros) {
    $end = hrtime(true) + $micros * 1000;
    while (hrtime(true) < $end);

    return 'pronto';
});
Route::get('/laco', function () {
    while (true);
});
// Parado no sistema: a interrupção só vale quando a chamada volta.
Route::get('/preso/{seconds}', function (int $seconds) {
    sleep($seconds);

    return 'voltou';
});
Route::get('/excecao', fn () => throw new RuntimeException('segredo'));
Route::get('/inexistente', fn () => funcao_que_nao_existe());
Route::get('/sair', function () {
    exit;
});
Route::get('/memoria', fn () => str_repeat('a', 1 << 30));
Route::get('/recursao', function () {
    $dig = function (int $depth) use (&$dig): int {
        return $dig($depth + 1) + 1;
    };

    return (string) $dig(0);
});
Route::post('/upload', function () {
    file_put_contents('envios', 'x', FILE_APPEND | LOCK_EX);
    $file = $_FILES['arquivo'];

    return [$file['error'], $file['size'], hash_file('sha256', $file['tmp_name']), $_POST['campo']];
});
Route::get('/envios', fn () => (string) (is_file('envios') ? filesize('envios') : 0));
