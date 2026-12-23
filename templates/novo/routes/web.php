<?php

declare(strict_types=1);

use App\Http\Controllers\HomeController;
use Canivete\Route;

Route::get('/', fn () => 'olá');
Route::get('/ola/{name?}', [HomeController::class, 'show'])->name('home');
