<?php

declare(strict_types=1);

use App\Http\Controllers\OrderController;
use App\Http\Middleware\RequireKey;
use App\Http\Middleware\Trace;
use Canivete\Request;
use Canivete\Route;

Route::get('/', fn () => 'inicio');

foreach (['get', 'post', 'put', 'patch', 'delete'] as $verb) {
    Route::$verb('/verbo', fn (Request $request) => $request->method());
}

Route::get('/pedidos/{id}', fn (Request $request, int $id) => ['id' => $id, 'path' => $request->path()]);
Route::get('/artigos/{slug?}', fn (?string $slug = null) => ['slug' => $slug]);
Route::get('/usuarios/{name}', fn (string $name) => $name)->where('name', '[a-zç]+')->name('users.show');
Route::get('/link', fn () => route('users.show', ['name' => 'ana', 'aba' => 1]));
Route::get('/controlador/{id}', [OrderController::class, 'show']);

Route::group(['prefix' => 'admin', 'middleware' => [Trace::class]], function (): void {
    Route::get('/', fn () => 'painel');
    Route::group(['prefix' => 'api', 'middleware' => [RequireKey::class]], function (): void {
        Route::get('/relatorio', function (): string {
            header('X-Ordem: action', false);

            return 'relatorio';
        })->middleware(fn (Request $request, Closure $next) => $next($request)->header('X-Item', 'sim'));
    });
});

Route::get('/pagina', fn (Request $request) => view('pages.hello', ['name' => $request->query('name', '')]));
Route::get('/sem-pagina', fn () => view('../routes/web'));

Route::get('/aviso', function (): string {
    $list = [];

    return 'segredo' . $list['nada'];
});

Route::get('/ambiente', fn () => [
    env('CANIVETE_TESTE'), env('LIGADO'), env('NADA', 'padrao'), config('loja.nome'), config('loja.nada', 'x'),
    storage_path('logs') === __DIR__ . '/../storage/logs' || storage_path('logs') === dirname(__DIR__) . '/storage/logs',
    DATA_GET_LIVRE,
]);

Route::post('/dados', fn (Request $request) => [
    $request->query('a'), $request->input('a'), $request->input('item.nome'), $request->json('item.nome'),
    $request->header('x-dono'), $request->cookie('c'), $request->file('arquivo')['name'] ?? null,
    strlen($request->body()) > 0, $request->ip(),
]);

Route::get('/respostas/json', fn () => json(['a' => 1], 201, ['X-A' => 'b']));
Route::get('/respostas/texto', fn () => response('feito', 202, ['X-Lista' => ['1', '2']]));
Route::get('/respostas/redireciona', fn () => redirect('/destino'));
Route::get('/respostas/para', fn (Request $request) => redirect($request->query('to')));
Route::get('/respostas/cookies', function () {
    session_start(['name' => 'sessao', 'save_path' => dirname(__DIR__)]);
    $_SESSION['visits'] = ($_SESSION['visits'] ?? 0) + 1;
    setcookie('a', '1');

    return response((string) $_SESSION['visits'])->header('set-cookie', ['tema=escuro', 'c=3']);
});
Route::get('/respostas/proibido', fn () => abort(403, 'Sem <acesso>'));
