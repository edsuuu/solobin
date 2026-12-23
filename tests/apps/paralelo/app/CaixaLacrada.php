<?php

declare(strict_types=1);

namespace App;

use LogicException;

final class CaixaLacrada
{
    public function __serialize(): array
    {
        throw new LogicException('a caixa está lacrada');
    }
}
