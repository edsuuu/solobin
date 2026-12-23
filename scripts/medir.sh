#!/bin/sh
# Uso: scripts/medir.sh
# Sobe o binário de release com um projeto novo e mede a rota inicial com o ab. Falha abaixo do piso.
# VEZ, PHP_ROOT e CANIVETE_TEST_PORT valem como em scripts/prova.sh.
set -eu

cd "$(dirname "$0")/.."
FLOOR=5000
PORT=${CANIVETE_TEST_PORT:-4233}
binary=$PWD/target/$(basename "${PHP_ROOT:-.php/minimo}")/release/canivete
if [ ! -x "$binary" ]; then
    echo "medir: não achei $binary; rode scripts/prova.sh release" >&2
    exit 1
fi
if curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$PORT/"; then
    echo "medir: a porta $PORT já está ocupada" >&2
    exit 1
fi

temporary=/private/tmp
[ -d "$temporary" ] || temporary=/tmp
folder=$(mktemp -d "$temporary/canivete-XXXXXX")
server=
finish() {
    if [ -n "$server" ]; then
        kill "$server" 2>/dev/null || true
        wait "$server" 2>/dev/null || true
    fi
    rm -rf "$folder"
}
trap finish EXIT
trap 'exit 1' INT TERM

export CANIVETE_CACHE="$folder/cache"
"$binary" new "$folder/app" >/dev/null
cd "$folder/app"
"$binary" serve --port "$PORT" >"$folder/server.log" 2>&1 &
server=$!
tries=0
until curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$PORT/"; do
    tries=$((tries + 1))
    if [ "$tries" -gt 100 ] || ! kill -0 "$server" 2>/dev/null; then
        cat "$folder/server.log" >&2
        exit 1
    fi
    sleep 0.1
done

if ! ${VEZ:-} ab -k -c 32 -n 20000 "http://127.0.0.1:$PORT/" >"$folder/ab.txt" 2>&1; then
    cat "$folder/ab.txt" "$folder/server.log" >&2
    exit 1
fi
grep -E '^(Complete requests|Failed requests|Non-2xx|Keep-Alive requests|Requests per second)' "$folder/ab.txt"
awk -v floor="$FLOOR" '
    /^Failed requests:/ { failed = $3 }
    /^Non-2xx responses:/ { refused = $3 }
    /^Requests per second:/ { rate = $4 }
    END {
        if (failed + refused > 0 || rate < floor) {
            printf "medir: reprovado (piso de %d por segundo, sem falhas)\n", floor
            exit 1
        }
        printf "medir: aprovado, %d por segundo (piso de %d)\n", rate, floor
    }
' "$folder/ab.txt"
