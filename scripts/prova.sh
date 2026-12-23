#!/bin/sh
# Uso: scripts/prova.sh <teste...|todos|release>
# VEZ: comando de fila na frente do trabalho pesado. PHP_ROOT: PHP a usar (padrão .php/minimo).
# "todos" no PHP padrão deixa o teste do Laravel de fora e avisa: ele pede o PHP completo.
set -eu

if [ $# -eq 0 ]; then
    sed -n '2,4s/^# //p' "$0" >&2
    exit 2
fi

cd "$(dirname "$0")/.."
VEZ=${VEZ:-}
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

if [ -z "${PHP_ROOT:-}" ]; then
    $VEZ scripts/php-minimo.sh
    PHP_ROOT=.php/minimo
fi
PHP_ROOT=$(cd "$PHP_ROOT" && pwd)
export PHP_ROOT
CARGO_TARGET_DIR=$PWD/target/$(basename "$PHP_ROOT")
export CARGO_TARGET_DIR

for name in "$@"; do
    case $name in
        todos)
            skip=
            if [ "$(basename "$PHP_ROOT")" = minimo ]; then
                skip="--skip laravel_runs_from_the_project_and_alone_from_the_executable"
            fi
            $VEZ cargo test --locked -- --test-threads=1 $skip
            if [ -n "$skip" ]; then
                echo "prova: o teste do Laravel NÃO rodou; rode PHP_ROOT=.php/completo scripts/prova.sh laravel" >&2
            fi
            ;;
        release) $VEZ cargo build --locked --release ;;
        *) $VEZ cargo test --locked --bins --test "$name" -- --test-threads=1 ;;
    esac
done
