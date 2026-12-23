<?php

declare(strict_types=1);

file_put_contents('classico', function_exists('parallel') ? 'com framework' : 'sem framework');
while (!canivete_stopping()) {
    usleep(10_000);
}
file_put_contents('classico', ', parou', FILE_APPEND);
