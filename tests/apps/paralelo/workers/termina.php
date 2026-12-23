<?php

declare(strict_types=1);

file_put_contents('subidas', hrtime(true) . "\n", FILE_APPEND | LOCK_EX);
if (is_file('falhar')) {
    throw new RuntimeException('de propósito');
}
