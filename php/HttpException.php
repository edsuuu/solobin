<?php

declare(strict_types=1);

namespace Canivete;

use RuntimeException;

/**
 * Encerra o pedido com um status: abort(), rota inexistente, método errado.
 */
final class HttpException extends RuntimeException
{
    public function __construct(public readonly int $status, string $message = '', private readonly array $headers = [])
    {
        parent::__construct($message === '' && $status === 404 ? 'Página não encontrada' : $message);
    }

    public function toResponse(): Response
    {
        $headers = ['Content-Type' => 'text/plain; charset=utf-8'] + $this->headers;

        return new Response($this->getMessage(), $this->status, $headers);
    }
}
