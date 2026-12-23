<?php

declare(strict_types=1);

namespace App\Http\Middleware;

use Closure;
use Solobin\Request;
use Solobin\Response;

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
