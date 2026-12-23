#!/bin/sh
# Uso: scripts/conferir-repo.sh [--midia]
# Confere arquivos de comunidade, workflows, página e exemplo. Usa a porta 4239 e o binário de release.
# Com --midia, confere também as gravações de site/midia e, no Chrome sem janela, as lâminas da página.
set -eu

cd "$(dirname "$0")/.."
binary=$PWD/target/$(basename "${PHP_ROOT:-.php/minimo}")/release/canivete

fail() {
    echo "conferir-repo: $1" >&2
    exit 1
}

for file in README.md README.en.md LICENSE NOTICE CONTRIBUTING.md CODE_OF_CONDUCT.md SECURITY.md \
    .github/ISSUE_TEMPLATE/bug.yml .github/ISSUE_TEMPLATE/ideia.yml .github/ISSUE_TEMPLATE/config.yml \
    .github/pull_request_template.md .github/workflows/ci.yml .github/workflows/pages.yml \
    docs/primeiras-tarefas.md site/index.html site/estilo.css site/fontes/OFL.txt; do
    [ -s "$file" ] || fail "falta $file"
done

for file in .github/workflows/*.yml .github/ISSUE_TEMPLATE/*.yml; do
    ruby -ryaml -e 'YAML.load_file(ARGV[0])' "$file" || fail "YAML inválido em $file"
done

# licenses/, as bibliotecas embutidas e os arquivos de trava trazem os e-mails que os autores publicaram.
published() {
    git ls-files -z --cached --others --exclude-standard -- . ':!licenses' ':!php/vendor' ':!*.lock' \
        ':!site/fontes/OFL.txt' ':!LICENSE'
}
if published | xargs -0 grep -IlE '[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}'; then
    fail "há endereço de e-mail nos arquivos acima"
fi
# O padrão é montado em duas partes para este arquivo não se acusar.
if published | xargs -0 grep -IlE "/Users""/[a-z]"; then
    fail "há caminho da pasta pessoal nos arquivos acima"
fi

if grep -nE "(src|poster)=\"(https?:)?//|<link[^>]*href=\"(https?:)?//" site/index.html ||
    grep -nE "url\(['\"]?(https?:)?//|@import" site/estilo.css; then
    fail "a página pede recurso de fora"
fi

{
    grep -oE '(src|href|poster)="[^"]+"' site/index.html | cut -d'"' -f2
    grep -oE 'url\([^)]+\)' site/estilo.css | sed "s/url(//; s/)//; s/['\"]//g"
} | while IFS= read -r reference; do
    case $reference in
        http*|\#*|data:*) ;;
        *) [ -f "site/$reference" ] || fail "a página aponta para site/$reference, que não existe" ;;
    esac
done
for reference in $(grep -ohE '\]\([^)#]+' README.md README.en.md CONTRIBUTING.md | sed 's/](//'); do
    case $reference in
        http*) ;;
        *) [ -e "$reference" ] || fail "a documentação aponta para $reference, que não existe" ;;
    esac
done

for file in README.md site/index.html; do
    grep -q 'mesmo sistema e a mesma arquitetura' "$file" || fail "$file sem o aviso de sistema e arquitetura"
    grep -qi 'closure por linha' "$file" || fail "$file sem o limite de uma closure por linha"
done

[ -x "$binary" ] || fail "não achei $binary; rode scripts/prova.sh release"
url=http://127.0.0.1:4239
if curl -s -o /dev/null --max-time 2 "$url/"; then
    fail "a porta 4239 já está ocupada"
fi
temporary=/private/tmp
[ -d "$temporary" ] || temporary=/tmp
work=$(mktemp -d "$temporary/canivete-XXXXXX")
server=
finish() {
    if [ -n "$server" ]; then
        kill "$server" 2>/dev/null || true
        wait "$server" 2>/dev/null || true
    fi
    rm -rf "$work"
}
trap finish EXIT
trap 'exit 1' INT TERM

# Em cópia, para o banco e o batimento não ficarem no repositório.
cp -R examples/demo "$work/demo"
rm -rf "$work/demo/storage" "$work/demo/.env"
export CANIVETE_CACHE="$work/cache"
cd "$work/demo"
"$binary" check >/dev/null || fail "examples/demo não passa no canivete check"
"$binary" serve --port 4239 >"$work/server.log" 2>&1 &
server=$!
tries=0
until curl -s -o /dev/null --max-time 2 "$url/"; do
    tries=$((tries + 1))
    if [ "$tries" -gt 100 ] || ! kill -0 "$server" 2>/dev/null; then
        cat "$work/server.log" >&2
        fail "o exemplo não subiu"
    fi
    sleep 0.1
done

expect() {
    wanted=$1
    part=$2
    shift 2
    status=$(curl -s -o "$work/body" -w '%{http_code}' --max-time 20 "$@") || true
    [ "$status" = "$wanted" ] || fail "$* respondeu $status, esperado $wanted"
    [ -z "$part" ] || grep -q "$part" "$work/body" || fail "$* sem \"$part\" na resposta"
}
expect 200 'Nenhuma nota ainda' "$url/"
expect 200 '"pedido":42' "$url/pedidos/42"
expect 404 'não encontrada' "$url/pedidos/abc"
expect 422 'Escreva de 1 a 200' -d 'texto=' "$url/notas"
expect 303 '' -d 'texto=parafuso' "$url/notas"
expect 200 'parafuso' "$url/"
expect 200 '"vendas":17984' "$url/relatorio"
sleep 1
expect 200 '"batimento":[0-9]' "$url/batimento"
expect 500 'Erro interno' "$url/erro"
cd "$OLDPWD"

if [ "${1:-}" = --midia ]; then
    for file in terminal.mp4 app.png erro-dev.png; do
        [ -s "site/midia/$file" ] || fail "falta site/midia/$file"
    done
    seconds=$(ffprobe -v error -show_entries format=duration -of csv=p=0 site/midia/terminal.mp4)
    awk -v seconds="$seconds" 'BEGIN { exit !(seconds > 5) }' || fail "o vídeo tem só $seconds s"
    node scripts/conferir-laminas.mjs "$work" || fail "a conferência das lâminas da página falhou"
fi

echo "conferir-repo: aprovado"
