<?php

declare(strict_types=1);

use function Canivete\stopping;

$folder = storage_path();
if (!is_dir($folder)) {
    mkdir($folder, 0700, true);
}
while (!stopping()) {
    file_put_contents("$folder/batimento.txt", (string) time(), LOCK_EX);
    sleep(1);
}
