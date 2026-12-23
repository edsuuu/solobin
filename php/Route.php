<?php

declare(strict_types=1);

namespace Canivete;

use Closure;

final class Route
{
    private static ?Router $router = null;

    public static function get(string $uri, Closure|array $action): RouteItem
    {
        return self::router()->add('GET', $uri, $action);
    }

    public static function post(string $uri, Closure|array $action): RouteItem
    {
        return self::router()->add('POST', $uri, $action);
    }

    public static function put(string $uri, Closure|array $action): RouteItem
    {
        return self::router()->add('PUT', $uri, $action);
    }

    public static function patch(string $uri, Closure|array $action): RouteItem
    {
        return self::router()->add('PATCH', $uri, $action);
    }

    public static function delete(string $uri, Closure|array $action): RouteItem
    {
        return self::router()->add('DELETE', $uri, $action);
    }

    /**
     * @param array{prefix?: string, middleware?: string|Closure|array<int, string|Closure>} $attributes
     */
    public static function group(array $attributes, Closure $routes): void
    {
        self::router()->group($attributes, $routes);
    }

    public static function dispatch(Request $request): Response
    {
        return self::router()->dispatch($request);
    }

    public static function url(string $name, array $parameters = []): string
    {
        return self::router()->url($name, $parameters);
    }

    private static function router(): Router
    {
        return self::$router ??= new Router();
    }
}
