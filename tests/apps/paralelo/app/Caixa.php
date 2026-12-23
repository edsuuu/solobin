<?php

declare(strict_types=1);

namespace App;

/**
 * Escolhe o que serializa com __serialize(), e deixa $descartado para trás.
 */
final class Caixa
{
    public function __construct(public mixed $guardado, public mixed $descartado = null)
    {
    }

    public function __serialize(): array
    {
        return ['guardado' => $this->guardado];
    }

    public function abrir(): mixed
    {
        return ($this->guardado)();
    }
}
