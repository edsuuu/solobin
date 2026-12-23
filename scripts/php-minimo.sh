#!/bin/sh
# Compila o PHP padrão (ZTS, embed estático, com PDO, SQLite e curl do sistema) em .php/minimo.
set -eu

VERSION=8.5.14
SHA256=1aa2b57cb65747377cb76c54c21780b6fb5b1906af431f8e2812e5ab3435e17e
FLAGS="--disable-all --enable-embed=static --enable-zts --disable-cgi --disable-phpdbg --without-pear
--enable-mbstring --disable-mbregex --enable-ctype --enable-tokenizer --enable-session --enable-filter
--enable-phar --enable-pdo --with-pdo-sqlite --with-sqlite3 --with-curl"

root=$(cd "$(dirname "$0")/.." && pwd)
prefix=$root/.php/minimo
# O php-config grava o caminho absoluto: pasta que mudou de lugar pede outra compilação.
stamp="$VERSION $prefix $(echo $FLAGS)"

if [ "$(cat "$prefix/.pronto" 2>/dev/null)" = "$stamp" ]; then
    exit 0
fi

if [ "$(uname)" = Darwin ]; then
    export SQLITE_CFLAGS=" " SQLITE_LIBS=-lsqlite3 CURL_CFLAGS=" " CURL_LIBS=-lcurl
else
    for need in "sqlite3:libsqlite3-dev" "libcurl:libcurl4-openssl-dev"; do
        if ! pkg-config --exists "${need%%:*}"; then
            echo "Falta ${need%%:*}. No Debian e no Ubuntu: apt install pkg-config ${need##*:}" >&2
            exit 1
        fi
    done
fi

work=$root/.php/fonte
archive=$root/.php/php-$VERSION.tar.xz
rm -rf "$work" "$prefix"
mkdir -p "$work"

if [ ! -f "$archive" ]; then
    echo "Baixando PHP $VERSION de php.net"
    curl -fsSL --retry 3 -o "$archive.parcial" "https://www.php.net/distributions/php-$VERSION.tar.xz"
    mv "$archive.parcial" "$archive"
fi
if ! echo "$SHA256  $archive" | shasum -a 256 -c - >/dev/null; then
    rm -f "$archive"
    echo "SHA-256 de php-$VERSION.tar.xz não confere; o arquivo foi apagado" >&2
    exit 1
fi

tar -xJf "$archive" -C "$work" --strip-components 1
cd "$work"
log=$root/.php/minimo.log
echo "Compilando PHP $VERSION (alguns minutos); log em $log"
if ! { ./configure --prefix="$prefix" $FLAGS && make -j2 && make install; } >"$log" 2>&1; then
    tail -30 "$log" >&2
    exit 1
fi
echo "$stamp" >"$prefix/.pronto"
rm -rf "$work"
echo "PHP $VERSION pronto em $prefix"
