<?php

declare(strict_types=1);

namespace Canivete;

use JsonException;

/**
 * `a.b` entra em arrays; uma chave que já tem ponto no nome vem primeiro.
 * Fica fora do espaço global para o data_get() do illuminate/support, que lê objetos, poder se declarar.
 */
function data_get(mixed $data, ?string $key, mixed $default = null): mixed
{
    if (is_null($key)) {
        return $data;
    }
    if (is_array($data) && array_key_exists($key, $data)) {
        return $data[$key];
    }
    foreach (explode('.', $key) as $part) {
        if (!is_array($data) || !array_key_exists($part, $data)) {
            return $default;
        }
        $data = $data[$part];
    }

    return $data;
}

/**
 * Guarda as superglobais, que o runtime refaz a cada pedido. Assim uma tarefa de parallel() que captura o
 * Request lê o mesmo pedido em outra thread.
 */
final class Request
{
    private array $query;
    private array $form;
    private array $cookies;
    private array $files;
    private array $server;
    private ?string $body = null;

    public function __construct()
    {
        $this->query = $_GET;
        $this->form = $_POST;
        $this->cookies = $_COOKIE;
        $this->files = $_FILES;
        $this->server = $_SERVER;
    }

    /**
     * O corpo só é copiado aqui: php://input não existe na outra thread.
     */
    public function __serialize(): array
    {
        return ['body' => $this->body()] + get_object_vars($this);
    }

    public function __unserialize(array $data): void
    {
        foreach ($data as $name => $value) {
            $this->$name = $value;
        }
    }

    public function method(): string
    {
        return $this->server['REQUEST_METHOD'];
    }

    public function path(): string
    {
        $path = trim(rawurldecode(explode('?', $this->server['REQUEST_URI'], 2)[0]), '/');

        return $path === '' ? '/' : $path;
    }

    public function query(?string $key = null, mixed $default = null): mixed
    {
        return data_get($this->query, $key, $default);
    }

    /**
     * Corpo (JSON ou formulário) e query string juntos; o corpo vence.
     *
     * @throws HttpException
     */
    public function input(?string $key = null, mixed $default = null): mixed
    {
        $body = $this->isJson() ? $this->json() : $this->form;

        return data_get((is_array($body) ? $body : []) + $this->query, $key, $default);
    }

    /**
     * @throws HttpException quando o pedido diz que é JSON e não é
     */
    public function json(?string $key = null, mixed $default = null): mixed
    {
        $body = $this->isJson() ? $this->body() : '';
        if ($body === '') {
            return data_get([], $key, $default);
        }

        try {
            return data_get(json_decode($body, true, 512, JSON_THROW_ON_ERROR), $key, $default);
        } catch (JsonException) {
            throw new HttpException(400, 'JSON inválido');
        }
    }

    public function header(string $name, ?string $default = null): ?string
    {
        return $this->server['HTTP_' . strtoupper(strtr($name, '-', '_'))] ?? $default;
    }

    public function cookie(string $name, mixed $default = null): mixed
    {
        return $this->cookies[$name] ?? $default;
    }

    /**
     * @return array<string, mixed>|null a entrada de $_FILES
     */
    public function file(string $name): ?array
    {
        $file = $this->files[$name] ?? null;

        return is_null($file) || $file['error'] === UPLOAD_ERR_NO_FILE ? null : $file;
    }

    public function body(): string
    {
        return $this->body ?? (string) file_get_contents('php://input');
    }

    /**
     * O par da conexão. X-Forwarded-For não é confiado.
     */
    public function ip(): ?string
    {
        return $this->server['REMOTE_ADDR'] ?? null;
    }

    private function isJson(): bool
    {
        $type = $this->server['CONTENT_TYPE'] ?? '';

        return str_contains($type, '/json') || str_contains($type, '+json');
    }
}
