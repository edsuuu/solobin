<?php

declare(strict_types=1);

use Canivete\Parallel;

// Os argumentos na pilha de uma exceção costumam ter closures, que não voltam para quem chamou.
ini_set('zend.exception_ignore_args', '1');
define('Canivete\IN_TASK', true);

require __DIR__ . '/boot.php';

while (canivete_handle_task(Parallel::execute(...)));
