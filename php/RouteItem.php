<?php

declare(strict_types=1);

namespace Canivete;

use Closure;
use InvalidArgumentException;

final class RouteItem
{
    private const PLACEHOLDER = '#(/?\{\w+\??\})#';

    /** @var array<string, string> */
    private array $wheres = [];
    private ?string $name = null;

    public function __construct(
        public readonly string $method,
        public readonly string $uri,
        public readonly Closure|array $action,
        private array $middleware,
    ) {
    }

    public function where(string|array $name, ?string $pattern = null): self
    {
        $this->wheres = array_merge($this->wheres, is_array($name) ? $name : [$name => $pattern]);

        return $this;
    }

    public function middleware(string|Closure|array $middleware): self
    {
        $this->middleware = [...$this->middleware, ...array_values(Router::wrap($middleware))];

        return $this;
    }

    public function name(string $name): self
    {
        $this->name = $name;

        return $this;
    }

    public function routeName(): ?string
    {
        return $this->name;
    }

    /**
     * @return array<int, string|Closure>
     */
    public function middlewareStack(): array
    {
        return $this->middleware;
    }

    /**
     * @return array<string, string>|null os parâmetros presentes, ou null se o caminho não é desta rota
     */
    public function match(string $path): ?array
    {
        $pattern = '';
        foreach (preg_split(self::PLACEHOLDER, $this->uri, -1, PREG_SPLIT_DELIM_CAPTURE) as $index => $part) {
            if ($index % 2 === 0) {
                $pattern .= preg_quote($part, '#');
                continue;
            }
            [$slash, $name, $optional] = $this->placeholder($part);
            $value = str_replace('#', '\#', $this->wheres[$name] ?? '[^/]+');
            $piece = "$slash(?<$name>$value)";
            $pattern .= $optional ? "(?:$piece)?" : $piece;
        }

        if (preg_match("#^$pattern$#sDu", $path, $matches, PREG_UNMATCHED_AS_NULL) !== 1) {
            return null;
        }

        return array_filter($matches, fn (mixed $value, int|string $key) => is_string($key) && !is_null($value), ARRAY_FILTER_USE_BOTH);
    }

    /**
     * O que não é parâmetro do caminho vira query string.
     *
     * @throws InvalidArgumentException
     */
    public function url(array $parameters): string
    {
        $url = '';
        foreach (preg_split(self::PLACEHOLDER, $this->uri, -1, PREG_SPLIT_DELIM_CAPTURE) as $index => $part) {
            if ($index % 2 === 0) {
                $url .= $part;
                continue;
            }
            [$slash, $name, $optional] = $this->placeholder($part);
            if (isset($parameters[$name])) {
                $url .= $slash . rawurlencode((string) $parameters[$name]);
                unset($parameters[$name]);
                continue;
            }
            if (!$optional) {
                throw new InvalidArgumentException("Falta o parâmetro $name na rota $this->uri");
            }
        }
        $url = $url === '' ? '/' : $url;

        return empty($parameters) ? $url : $url . '?' . http_build_query($parameters);
    }

    /**
     * @return array{string, string, bool} barra, nome e se é opcional
     */
    private function placeholder(string $part): array
    {
        preg_match('#^(/?)\{(\w+)(\??)\}$#', $part, $found);

        return [$found[1], $found[2], $found[3] === '?'];
    }
}
