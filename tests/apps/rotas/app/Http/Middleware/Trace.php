<?php

declare(strict_types=1);

namespace App\Http\Middleware;

use Closure;
use Solobin\Request;
use Solobin\Response;

final class Trace
{
    public function handle(Request $request, Closure $next): Response
    {
        header('X-Ordem: outer-before', false);
        $response = $next($request);
        header('X-Ordem: outer-after', false);

        return $response;
    }
}
