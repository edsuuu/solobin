<?php

declare(strict_types=1);

namespace App\Http\Controllers;

use Canivete\Request;

final class OrderController
{
    public function show(Request $request, int $id): array
    {
        return ['order' => $id, 'method' => $request->method()];
    }
}
