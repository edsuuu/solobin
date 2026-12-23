<?php

declare(strict_types=1);

namespace App\Http\Middleware;

use Canivete\Request;
use Canivete\Response;
use Closure;

final class RequireKey
{
    public function handle(Request $request, Closure $next): Response
    {
        header('X-Ordem: inner-before', false);
        if ($request->query('chave') !== 'sim') {
            return response('sem chave', 401);
        }
        $response = $next($request);
        header('X-Ordem: inner-after', false);

        return $response;
    }
}
