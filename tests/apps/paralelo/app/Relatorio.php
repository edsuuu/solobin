<?php

declare(strict_types=1);

namespace App;

use Closure;
use RuntimeException;

final class Relatorio
{
    private mixed $aberto = null;

    public function __construct(private readonly string $loja = 'centro')
    {
    }

    public static function vendas(?string $mes): string
    {
        return "vendas de $mes";
    }

    public static function estoque(): string
    {
        return 'estoque';
    }

    public function daLoja(string $prefixo): string
    {
        return "$prefixo $this->loja";
    }

    public function comThis(): array
    {
        return parallel([
            fn () => $this->daLoja('com this'),
        ]);
    }

    public function semThis(mixed $aberto): array
    {
        $this->aberto = $aberto;

        return parallel([
            fn () => 'sem this',
        ]);
    }

    // O método inteiro em uma linha é o caso do teste.
    public function umaLinha(): array { return parallel([fn () => 'certo']); }

    public static function falha(): never
    {
        throw new class('original') extends RuntimeException {
            public ?Closure $trava = null;
        };
    }
}
