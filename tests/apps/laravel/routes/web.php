<?php

declare(strict_types=1);

use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Route;

Route::view('/', 'welcome');
Route::get('/versao', fn () => 'versão 1');
Route::get('/notas', fn () => DB::table('notes')->pluck('text'));
Route::get('/visitas', fn (Request $request) => [$request->session()->increment('visits'), csrf_token()]);
Route::get('/ambiente', fn () => [config('app.name'), app()->configurationIsCached(), DB::getDatabaseName()]);
// Passam pela proteção contra CSRF, como um formulário.
Route::post('/notas', function (Request $request) {
    DB::table('notes')->insert(['text' => $request->input('text')]);

    return redirect('/notas');
});
Route::post('/fotos', fn (Request $request) => $request->file('photo')->store('fotos', 'public'));
