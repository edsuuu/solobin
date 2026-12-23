<?php

declare(strict_types=1);

use App\Relatorio;

use function Canivete\stopping;

[$vendas] = parallel([
    fn () => Relatorio::vendas(env('LOJA')),
]);
file_put_contents('fila', "$vendas\n", FILE_APPEND | LOCK_EX);
while (!stopping()) {
    usleep(10_000);
}
file_put_contents('fila', "parou\n", FILE_APPEND | LOCK_EX);
