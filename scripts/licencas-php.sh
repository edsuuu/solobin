#!/bin/sh
# Refaz licenses/php com as licenças e os avisos de copyright do código de terceiros que vem no fonte do PHP.
# Rode depois de mudar a versão do PHP. Usa o .tar.xz que os scripts do PHP já baixaram e conferiram.
set -eu

cd "$(dirname "$0")/.."
version=$(sed -n 's/^VERSION=//p' scripts/php-minimo.sh)
archive=$PWD/.php/php-$version.tar.xz
if [ ! -f "$archive" ]; then
    echo "licencas-php: não achei $archive; rode scripts/php-minimo.sh" >&2
    exit 1
fi
target=$PWD/licenses/php
temporary=/private/tmp
[ -d "$temporary" ] || temporary=/tmp
work=$(mktemp -d "$temporary/canivete-XXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' INT TERM
tar -xJf "$archive" -C "$work" --strip-components 1

rm -rf "$target"
cd "$work"
for file in README.REDIST.BINS TSRM/LICENSE Zend/LICENSE Zend/asm/LICENSE ext/bcmath/libbcmath/LICENSE \
    ext/date/lib/LICENSE.rst ext/fileinfo/libmagic/LICENSE ext/lexbor/LICENSE ext/lexbor/NOTICE \
    ext/mbstring/libmbfl/LICENSE ext/standard/libavifinfo/LICENSE ext/uri/uriparser/COPYING.BSD-3-Clause; do
    mkdir -p "$target/$(dirname "$file")"
    cp "$file" "$target/$file"
done

# O README.REDIST.BINS não cita todos (falta David M. Gay, LLVM e outros). Aqui vai cada comentário com aviso de
# copyright das pastas que entram no executável, uma vez só, fora os do próprio PHP. O JIT não é compilado.
find main TSRM Zend ext/bcmath ext/ctype ext/curl ext/date ext/dom ext/fileinfo ext/filter ext/hash ext/json \
    ext/lexbor ext/libxml ext/mbstring ext/mysqlnd ext/opcache ext/openssl ext/pcre ext/pdo ext/pdo_mysql \
    ext/pdo_sqlite ext/phar ext/posix ext/random ext/reflection ext/session ext/simplexml ext/sockets ext/sodium \
    ext/spl ext/sqlite3 ext/standard ext/tokenizer ext/uri ext/xml ext/xmlreader ext/xmlwriter ext/zlib \
    -type f \( -name '*.c' -o -name '*.h' -o -name '*.S' \) \
    ! -path '*/tests/*' ! -path '*/jit/ir/*' ! -name data_file.c | LC_ALL=C sort | xargs perl -0777 -ne '
        while (m{/\*.*?\*/}gs) {
            my $comment = $&;
            (my $others = $comment) =~ s/.*(The PHP Group|Zend Technologies|Zend by Perforce).*//g;
            next if $others !~ /copyright\s*(\(c\)|\xc2\xa9|\d|by)/i;
            print "---- $ARGV ----\n\n$comment\n\n" if !$seen{$comment}++;
        }
    ' >"$target/avisos-do-codigo.txt"
