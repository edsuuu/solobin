<?php

declare(strict_types=1);

$cases = require '../cases.php';
$result = $cases[parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH)]();
if (is_array($result)) {
    header('Content-Type: application/json');
    $result = json_encode($result, JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES);
}

echo $result;
