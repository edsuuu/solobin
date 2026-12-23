#!/bin/sh
# Compila o PHP completo (openssl, sodium, pdo_mysql e o que o Laravel exige) com o StaticPHP em .php/completo.
# Nada é instalado no sistema. VEZ: comando de fila na frente da compilação.
# Sai com 75 quando falta algo que depende do dono.
set -eu

EXTENSIONS=bcmath,ctype,curl,dom,fileinfo,filter,mbstring,openssl,pdo,pdo_mysql,pdo_sqlite,phar,posix,session,simplexml,sockets,sodium,sqlite3,tokenizer,xml,xmlreader,xmlwriter,zlib

# nome do artefato no StaticPHP, SHA-256 e endereço. spc e pkg-config são binários; o resto é fonte.
DOWNLOADS="
spc a69cdcfa0386dcc95e1899a9dcc35af5cb50ee520fc522f36886214efbdf4a47 https://github.com/crazywhalecc/static-php-cli/releases/download/3.0.1/spc-macos-aarch64.tar.gz
pkg-config 7541c2f775e6a535acb47c8bab0a60d4c4c13eb62d09df334b21fecedd71a21e https://github.com/static-php/hosted/releases/download/2026.2.17/pkg-config-aarch64-darwin.txz
php-src 1aa2b57cb65747377cb76c54c21780b6fb5b1906af431f8e2812e5ab3435e17e https://www.php.net/distributions/php-8.5.14.tar.xz
openssl cb6a1080edd2f71fd0cf785d57df479fe67998aa166151f407cb50e50db8fc62 https://github.com/openssl/openssl/releases/download/openssl-4.1.1/openssl-4.1.1.tar.gz
libsodium 7a43b97568d3a6b6dbfe1ccef8f13a7a0a04d8ec06499c0353014d5bfe47adf4 https://github.com/jedisct1/libsodium/releases/download/1.0.23-RELEASE/libsodium-1.0.23.tar.gz
curl fc2186817a3966cc99567da5d7284bcd5ed0538d654a634f666ebeeeebe4b174 https://github.com/curl/curl/releases/download/curl-8_24_0/curl-8.24.0.tar.xz
zlib 02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584 https://github.com/madler/zlib/releases/download/v1.4/zlib-1.4.tar.gz
xz 753b33d20371fc0765e202763ef7771000b255fcb0b73951cf8c2baa86be47d2 https://github.com/tukaani-project/xz/releases/download/v5.8.5/xz-5.8.5.tar.xz
libxml2 98087fd181d9070724f3fbc65c7377db03038eb92bd882374daff44940138821 https://download.gnome.org/sources/libxml2/2.15/libxml2-2.15.4.tar.xz
libiconv 9a06844846d664d7122161700c10a64480d7c7bcead3091925a785b38c91edab https://ftp.gnu.org/gnu/libiconv/libiconv-1.19.1.tar.gz
sqlite 1d9c4569215c99f8e8e1c4a8aa405a89105de45bb1ce010a6bfba9dfa74049e8 https://www.sqlite.org/2026/sqlite-autoconf-3550000.tar.gz
"

root=$(cd "$(dirname "$0")/.." && pwd)
prefix=$root/.php/completo
spc=$root/.php/spc
tools=$root/.php/tools/bin
# As bibliotecas gravam o caminho absoluto da compilação: pasta que mudou de lugar pede outra.
stamp=$(echo "$prefix $EXTENSIONS $DOWNLOADS" | shasum -a 256)

if [ "$(cat "$prefix/.pronto" 2>/dev/null)" = "$stamp" ]; then
    exit 0
fi

if [ "$(uname -sm)" != "Darwin arm64" ]; then
    echo "O PHP completo só é montado em macOS arm64. Em $(uname -sm) use scripts/php-minimo.sh (docs/php.md)." >&2
    exit 75
fi

# downloads/ sai junto para o cache do spc não trazer arquivo que não passou pela conferência.
rm -rf "$prefix" "$tools" "$spc/buildroot" "$spc/source" "$spc/pkgroot" "$spc/downloads"
mkdir -p "$spc/fontes" "$spc/pkgroot/bin" "$tools"

# O spc roda sem o Homebrew no PATH: entram só as duas ferramentas que o macOS não traz.
for tool in autoconf autoheader cmake; do
    if ! path=$(command -v $tool); then
        echo "Falta $tool nesta máquina. O script não instala nada; instale e rode de novo." >&2
        exit 75
    fi
    ln -s "$path" "$tools/$tool"
done

checks() {
    [ -f "$2" ] && echo "$1  $2" | shasum -a 256 -c - >/dev/null 2>&1
}

# Argumentos do spc: cada fonte vem do arquivo já conferido, nunca direto da rede.
set --
while read -r name sha url; do
    [ -n "$name" ] || continue
    file=$spc/fontes/${url##*/}
    if ! checks "$sha" "$file"; then
        echo "Baixando ${url##*/}"
        curl -fsSL --retry 3 -o "$file.parcial" "$url"
        if ! checks "$sha" "$file.parcial"; then
            rm -f "$file.parcial"
            echo "SHA-256 de ${url##*/} não confere; o arquivo foi apagado" >&2
            exit 1
        fi
        mv "$file.parcial" "$file"
    fi
    case $name in
        spc) tar -xzf "$file" -C "$spc" ;;
        pkg-config) tar -xJf "$file" -C "$spc/pkgroot" --strip-components 1 buildroot/bin/pkg-config ;;
        *) set -- "$@" "--dl-custom-url=$name:file://$file" ;;
    esac
done <<END
$DOWNLOADS
END

# Daqui em diante, só o que está na lista acima. Sem o Homebrew no PATH e sem `spc doctor`, que instala pacotes
# sem perguntar. O proxy morto faz o spc falhar, em vez de baixar sem conferência algo que falte na lista.
unset PKG_CONFIG_PATH
export PATH="$tools:/usr/bin:/bin:/usr/sbin:/sbin" PKG_ROOT_PATH="$spc/pkgroot" SPC_CONCURRENCY=2 SPC_SKIP_DOCTOR_CHECK=1
export http_proxy=http://127.0.0.1:9 https_proxy=http://127.0.0.1:9

cd "$spc"
log=$root/.php/completo.log
echo "Compilando o PHP completo (cerca de 15 minutos); log em $log"
if ! ${VEZ:-} ./spc build:php-embed "$EXTENSIONS" --enable-zts "$@" >"$log" 2>&1; then
    tail -40 "$log" >&2
    exit 1
fi

# Mesmo formato de .php/minimo, no que o build.rs usa: include/, lib/libphp.a e bin/php-config.
mkdir -p "$prefix/bin" "$prefix/lib"
cp -R buildroot/include buildroot/license "$prefix/"
cp buildroot/lib/*.a "$prefix/lib/"
# O spc não exporta a licença do zlib.
cp source/zlib/LICENSE "$prefix/license/zlib_LICENSE.txt"

includes=$(./spc spc-config "$EXTENSIONS" --includes | tr ' ' '\n' | grep '^-I' | sed "s|$spc/buildroot|\$root|" | tr '\n' ' ')
# O build.rs já liga o libphp.a e recebe a pasta por --ldflags.
libs=$(./spc spc-config "$EXTENSIONS" --libs | tr ' ' '\n' | grep -v -e '^-L' -e '^-lphp$' -e '^-pthread$' | tr '\n' ' ')

cat >"$prefix/bin/php-config" <<END
#!/bin/sh
# Gerado por scripts/php-completo.sh.
root=\$(cd "\$(dirname "\$0")/.." && pwd)
case \$1 in
    --includes) echo "$includes" ;;
    --ldflags) echo "-L\$root/lib" ;;
    --libs) echo "$libs" ;;
    *) exit 1 ;;
esac
END
chmod +x "$prefix/bin/php-config"

rm -rf buildroot source pkgroot
echo "$stamp" >"$prefix/.pronto"
echo "PHP completo pronto em $prefix"
