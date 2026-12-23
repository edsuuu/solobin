<?php

declare(strict_types=1);

namespace App;

/**
 * O mesmo que Caixa, com __sleep() e propriedades privadas.
 */
final class CaixaAntiga
{
    public function __construct(private mixed $guardado, private mixed $descartado = null)
    {
    }

    public function __sleep(): array
    {
        return ['guardado'];
    }

    public function abrir(): mixed
    {
        return ($this->guardado)();
    }
}
