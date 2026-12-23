<?php

declare(strict_types=1);

namespace App\Http\Controllers;

use Canivete\Response;

final class HomeController
{
    public function show(string $name = 'mundo'): Response
    {
        return view('home', ['name' => $name]);
    }
}
