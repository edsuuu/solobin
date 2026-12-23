<?php

declare(strict_types=1);

// Confere o PHP completo: canivete run scripts/conferir-completo.php
function check(bool $passed, string $what): void
{
    if (! $passed) {
        fwrite(STDERR, 'Falhou: ' . $what . PHP_EOL);
        exit(1);
    }

    echo 'ok  ', $what, PHP_EOL;
}

$iv = random_bytes(16);
$key = random_bytes(32);
$encrypted = openssl_encrypt('segredo', 'aes-256-cbc', $key, 0, $iv);
check(openssl_decrypt($encrypted, 'aes-256-cbc', $key, 0, $iv) === 'segredo', 'openssl_encrypt');

$nonce = random_bytes(SODIUM_CRYPTO_SECRETBOX_NONCEBYTES);
$box = sodium_crypto_secretbox('segredo', $nonce, $key);
check(sodium_crypto_secretbox_open($box, $nonce, $key) === 'segredo', 'sodium_crypto_secretbox');

$database = new PDO('sqlite::memory:');
check($database->query('SELECT 1 + 1')->fetchColumn() === 2, 'SQLite em memória por PDO');
check(in_array('mysql', PDO::getAvailableDrivers(), true), 'driver mysql no PDO');
check(str_starts_with(curl_version()['ssl_version'], 'OpenSSL/'), 'curl com OpenSSL, ' . curl_version()['version']);
