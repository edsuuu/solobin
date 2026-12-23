<?php

declare(strict_types=1);

/**
 * @throws JsonException
 */
$read = static function (string $file): array {
    return is_file($file) ? json_decode(file_get_contents($file), true, flags: JSON_THROW_ON_ERROR) : [];
};

// O composer.json do Laravel não cita extensões: quem pede são os pacotes instalados.
$installed = $read('vendor/composer/installed.json');
$packages = [$read('composer.json')];
foreach ($installed['packages'] ?? [] as $package) {
    if (!in_array($package['name'], $installed['dev-package-names'] ?? [], true)) {
        $packages[] = $package;
    }
}

// O Composer escreve "Zend OPcache" como ext-zend-opcache.
$loaded = array_map(static fn (string $name) => strtolower('ext-' . strtr($name, ' ', '-')), get_loaded_extensions());
$available = $loaded;
$required = [];
foreach ($packages as $package) {
    $provided = array_map(strtolower(...), array_keys(($package['provide'] ?? []) + ($package['replace'] ?? [])));
    // Polyfill de uma extensão que existe aqui não é usado, nem o que ele pede.
    if (!empty(array_intersect($provided, $loaded))) {
        continue;
    }
    $available = [...$available, ...$provided];
    $required = [...$required, ...array_map(strtolower(...), array_keys($package['require'] ?? []))];
}

$missing = array_filter($required, static fn (string $name) => str_starts_with($name, 'ext-'));
$missing = array_unique(array_diff($missing, $available));
if (empty($missing)) {
    exit(0);
}

$names = implode(', ', array_map(static fn (string $name) => substr($name, 4), $missing));
fwrite(STDERR, "O projeto pede extensões que este PHP não tem: $names" . PHP_EOL);
fwrite(STDERR, 'Compile o canivete com o PHP de scripts/php-completo.sh; docs/php.md tem a lista.' . PHP_EOL);
exit(1);
