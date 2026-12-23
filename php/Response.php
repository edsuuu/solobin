<?php

declare(strict_types=1);

namespace Canivete;

use JsonException;
use JsonSerializable;

final class Response
{
    /**
     * @param int|null $status null mantém o que a aplicação definiu com http_response_code()
     * @param array<string, string|array<int, string>> $headers
     */
    public function __construct(private string $content = '', private ?int $status = 200, private array $headers = [])
    {
    }

    /**
     * O que uma rota devolve: Response sai como está, array vira JSON e o resto vira texto.
     *
     * @throws JsonException
     */
    public static function from(mixed $result): self
    {
        if ($result instanceof self) {
            return $result;
        }
        if (is_array($result) || $result instanceof JsonSerializable) {
            return new self(self::encode($result), null, ['Content-Type' => 'application/json']);
        }

        return new self((string) $result, null);
    }

    /**
     * @throws JsonException
     */
    public static function encode(mixed $data): string
    {
        return json_encode($data, JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES);
    }

    public function header(string $name, string|array $value): self
    {
        $this->headers[$name] = $value;

        return $this;
    }

    public function status(): int
    {
        return $this->status ?? http_response_code();
    }

    public function content(): string
    {
        return $this->content;
    }

    public function setContent(string $content): self
    {
        $this->content = $content;

        return $this;
    }

    public function send(): void
    {
        if (!is_null($this->status)) {
            http_response_code($this->status);
        }
        foreach ($this->headers as $name => $values) {
            $isCookie = strcasecmp($name, 'Set-Cookie') === 0;
            foreach (array_values((array) $values) as $index => $value) {
                header("$name: $value", $index === 0 && !$isCookie);
            }
        }

        echo $this->content;
    }
}
