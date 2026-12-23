<?php

declare(strict_types=1);

require __DIR__ . '/boot.php';

// max_execution_time de [php].ini é para pedidos.
set_time_limit(0);

require $_SERVER['SCRIPT_FILENAME'];
