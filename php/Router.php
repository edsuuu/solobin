<?php

declare(strict_types=1);

namespace Canivete;

use Closure;
use InvalidArgumentException;
use LogicException;
use ReflectionFunction;
use ReflectionNamedType;

final class Router
{
    /** @var array<string, RouteItem> */
    private array $routes = [];
    private string $prefix = '';
    /** @var array<int, string|Closure> */
    private array $middleware = [];

    public function add(string $method, string $uri, Closure|array $action): RouteItem
    {
        $path = rtrim('/' . trim($this->prefix . '/' . trim($uri, '/'), '/'), '/');

        return $this->routes["$method $path"] = new RouteItem($method, $path, $action, $this->middleware);
    }

    public function group(array $attributes, Closure $routes): void
    {
        [$prefix, $middleware] = [$this->prefix, $this->middleware];
        $this->prefix = trim($prefix . '/' . trim($attributes['prefix'] ?? '', '/'), '/');
        $this->middleware = [...$middleware, ...array_values(self::wrap($attributes['middleware'] ?? []))];
        try {
            $routes();
        } finally {
            [$this->prefix, $this->middleware] = [$prefix, $middleware];
        }
    }

    public function dispatch(Request $request): Response
    {
        return $this->respond(fn (): mixed => $this->handle($request));
    }

    /**
     * @throws InvalidArgumentException
     */
    public function url(string $name, array $parameters): string
    {
        foreach ($this->routes as $route) {
            if ($route->routeName() === $name) {
                return $route->url($parameters);
            }
        }

        throw new InvalidArgumentException("Não existe rota com o nome $name");
    }

    /**
     * Uma closure é um middleware só: o cast para array viraria as propriedades dela.
     */
    public static function wrap(string|Closure|array $middleware): array
    {
        return is_array($middleware) ? $middleware : [$middleware];
    }

    /**
     * @throws HttpException
     */
    private function handle(Request $request): Response
    {
        $path = rtrim('/' . trim(rawurldecode(explode('?', $_SERVER['REQUEST_URI'], 2)[0]), '/'), '/');
        $method = $request->method() === 'HEAD' ? 'GET' : $request->method();

        $allowed = [];
        foreach ($this->routes as $route) {
            $parameters = $route->match($path);
            if (is_null($parameters)) {
                continue;
            }
            if ($route->method === $method) {
                return $this->run($route, $request, $parameters);
            }
            $allowed[] = $route->method === 'GET' ? 'GET, HEAD' : $route->method;
        }

        if (empty($allowed)) {
            throw new HttpException(404);
        }

        throw new HttpException(405, '', ['Allow' => implode(', ', array_unique($allowed))]);
    }

    /**
     * Cada etapa devolve uma Response, também quando aborta: o middleware de fora sempre a recebe.
     */
    private function respond(Closure $stage): Response
    {
        try {
            return Response::from($stage());
        } catch (HttpException $exception) {
            return $exception->toResponse();
        }
    }

    private function run(RouteItem $route, Request $request, array $parameters): Response
    {
        $next = function (Request $request) use ($route, $parameters): Response {
            return $this->respond(function () use ($route, $request, $parameters): mixed {
                $action = $route->action;
                if (is_array($action)) {
                    $action = Closure::fromCallable([new $action[0](), $action[1]]);
                }

                return $action(...$this->arguments($action, $request, $parameters));
            });
        };

        foreach (array_reverse($route->middlewareStack()) as $middleware) {
            $next = function (Request $request) use ($middleware, $next): Response {
                return $this->respond(function () use ($middleware, $request, $next): mixed {
                    if (is_string($middleware)) {
                        return (new $middleware())->handle($request, $next);
                    }

                    return $middleware($request, $next);
                });
            };
        }

        return $next($request);
    }

    /**
     * @throws HttpException|LogicException
     */
    private function arguments(Closure $action, Request $request, array $parameters): array
    {
        $arguments = [];
        foreach ((new ReflectionFunction($action))->getParameters() as $parameter) {
            $type = $parameter->getType();
            $type = $type instanceof ReflectionNamedType ? $type->getName() : null;
            $name = $parameter->getName();

            if ($type === Request::class) {
                $arguments[] = $request;
            } elseif (array_key_exists($name, $parameters)) {
                $arguments[] = $this->convert($parameters[$name], $type);
            } elseif ($parameter->isDefaultValueAvailable()) {
                $arguments[] = $parameter->getDefaultValue();
            } elseif ($parameter->allowsNull()) {
                $arguments[] = null;
            } else {
                throw new LogicException("A rota não tem o parâmetro \$$name");
            }
        }

        return $arguments;
    }

    /**
     * @throws HttpException
     */
    private function convert(string $value, ?string $type): int|float|bool|string
    {
        $filter = match ($type) {
            'int' => FILTER_VALIDATE_INT,
            'float' => FILTER_VALIDATE_FLOAT,
            'bool' => FILTER_VALIDATE_BOOLEAN,
            default => null,
        };
        if (is_null($filter)) {
            return $value;
        }

        return filter_var($value, $filter, FILTER_NULL_ON_FAILURE) ?? throw new HttpException(404);
    }
}
