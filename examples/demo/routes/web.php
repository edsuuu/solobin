<?php

declare(strict_types=1);

use App\Notes;
use App\Report;
use Canivete\Request;
use Canivete\Route;

Route::get('/', fn () => view('inicio', ['notes' => Notes::all()]));

// Parâmetro com tipo: /pedidos/abc responde 404.
Route::get('/pedidos/{id}', fn (int $id) => ['pedido' => $id]);

Route::post('/notas', function (Request $request) {
    $text = trim((string) $request->input('texto'));
    if ($text === '' || mb_strlen($text) > 200) {
        return view('inicio', ['notes' => Notes::all(), 'error' => 'Escreva de 1 a 200 caracteres.'], 422);
    }
    Notes::add($text);

    return redirect('/', 303);
});

// parallel(): uma função por linha.
Route::get('/relatorio', function () {
    [$sales, $stock] = parallel([
        fn () => Report::primes(200_000),
        fn () => Report::primes(200_000),
    ]);

    return ['vendas' => $sales, 'estoque' => $stock];
});

Route::get('/batimento', function () {
    $file = storage_path('batimento.txt');

    return ['batimento' => is_file($file) ? (int) file_get_contents($file) : null];
});

// Erro de propósito: no dev mostra arquivo e linha; no serve é um 500 sem detalhes.
Route::get('/erro', function () {
    $order = ['id' => 42];

    return $order['total'];
});
