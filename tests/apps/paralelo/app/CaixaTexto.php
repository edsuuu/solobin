<?php

declare(strict_types=1);

namespace App;

use Closure;
use Laravel\SerializableClosure\SerializableClosure;

/**
 * Serializa a função por conta própria: de fora só se vê um texto.
 */
final class CaixaTexto
{
    public function __construct(private Closure $guardado)
    {
    }

    public function __serialize(): array
    {
        return ['texto' => serialize(SerializableClosure::unsigned($this->guardado))];
    }

    public function __unserialize(array $data): void
    {
        $this->guardado = unserialize($data['texto'])->getClosure();
    }

    public function abrir(): mixed
    {
        return ($this->guardado)();
    }
}
