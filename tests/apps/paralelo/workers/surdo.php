<?php

declare(strict_types=1);

register_shutdown_function(fn () => file_put_contents('surdo', 'interrompido'));
file_put_contents('surdo', 'rodando');
while (true);
