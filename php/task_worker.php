<?php

declare(strict_types=1);

use Solobin\Parallel;

// Os argumentos na pilha de uma exceção costumam ter closures, que não voltam para quem chamou.
ini_set('zend.exception_ignore_args', '1');
define('Solobin\IN_TASK', true);

require __DIR__ . '/boot.php';

while (solobin_handle_task(Parallel::execute(...)));
