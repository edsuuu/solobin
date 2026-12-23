<?php

declare(strict_types=1);

// Um arquivo por execução: erro fatal de compilação encerra o script.
$file = $argv[1];
try {
    exit(opcache_compile_file($file) ? 0 : 1);
} catch (CompileError $exception) {
    fwrite(STDERR, "$file:{$exception->getLine()}: {$exception->getMessage()}" . PHP_EOL);
    exit(1);
}
