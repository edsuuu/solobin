<?php

declare(strict_types=1);

$extensions = array_map(strtolower(...), get_loaded_extensions());
sort($extensions);

echo 'PHP ', PHP_VERSION, PHP_ZTS ? ' ZTS' : ' NTS', PHP_EOL;
echo 'Extensões: ', implode(' ', $extensions), PHP_EOL;
