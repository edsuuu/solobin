#!/bin/sh
# Refaz licenses/crates.txt com a licença das crates que entram no executável de macOS e de Linux, e
# licenses/rust-std.txt com as da biblioteca padrão. Rode depois de mudar o Cargo.lock ou a versão do Rust. Lê o que o
# Cargo e o rustup já baixaram, sem rede.
set -eu

cd "$(dirname "$0")/.."
sources=${CARGO_HOME:-$HOME/.cargo}/registry/src

for target in aarch64-apple-darwin x86_64-unknown-linux-gnu; do
    cargo tree --locked --offline --edges normal --prefix none --target "$target" --format '{p}|{l}'
done | sed 's/ (.*)|/|/; s/ (\*)$//' | grep -v '^canivete ' | sort -u | while IFS='|' read -r crate license; do
    folder=$(find "$sources" -mindepth 2 -maxdepth 2 -name "$(echo "$crate" | sed 's/ v/-/')" | head -1)
    printf '\n---- %s (%s) ----\n' "$crate" "$license"
    files=$(find "$folder" -maxdepth 1 -type f \( -iname 'licen[sc]e*' -o -iname 'copying*' -o -iname 'unlicense*' \) | sort)
    # Quem oferece a Apache junto de outra vai só com a outra, bem mais curta.
    others=$(echo "$files" | grep -vi apache || true)
    [ -n "$files" ] || { echo "$crate não tem arquivo de licença" >&2; exit 1; }
    echo "${others:-$files}" | while read -r file; do
        printf '\n'
        tr -d '\r' <"$file"
    done
done >licenses/crates.txt

# O aviso da biblioteca padrão vem em HTML. MIT e Unicode são as licenças que ele cita sem reproduzir.
notices=$(rustc --print sysroot)/share/doc/rust
{
    perl -CSD -0777 -pe '
        s/<head>.*?<\/head>//s; s/<h2>Table of Contents.*?<\/ul>//s; s/<[^>]+>//g;
        s/&lt;/</g; s/&gt;/>/g; s/&quot;/"/g; s/&#(\d+);/chr $1/ge; s/&#x([0-9a-f]+);/chr hex $1/gie; s/&amp;/&/g;
        s/[ \t\r]+$//mg; s/\n{3,}/\n\n/g;
    ' "$notices/COPYRIGHT-library.html"
    for name in MIT Unicode-3.0; do
        printf '\n---- %s ----\n\n' "$name"
        cat "$notices/licenses/$name.txt"
    done
} >licenses/rust-std.txt
