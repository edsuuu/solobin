#!/bin/sh
# Uso: scripts/gravar-demo.sh
# Grava site/midia com o binário de release na porta 4239. Precisa de node 22+, ffmpeg e Google Chrome (ou $CHROME).
# Nesta máquina, sob a fila de tela. Nada da tela é capturado: o Chrome roda sem janela.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
binary=$root/target/$(basename "${PHP_ROOT:-.php/minimo}")/release/canivete
if [ ! -x "$binary" ]; then
    echo "gravar-demo: não achei $binary; rode scripts/prova.sh release" >&2
    exit 1
fi

temporary=/private/tmp
[ -d "$temporary" ] || temporary=/tmp
work=$(mktemp -d "$temporary/canivete-XXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' INT TERM

node "$root/scripts/gravar.mjs" "$binary" "$work"
