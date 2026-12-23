# Canivete

A PHP runtime written in Rust: Laravel-style routes, `parallel()` on real threads, and `canivete build`, which produces a single executable containing PHP, the HTTP server and your application.

The server needs the **same operating system and CPU architecture** as the machine that built the binary. Running on Linux has not been tested. Only macOS arm64 has.

```sh
git clone https://github.com/edsuuu/canivete && cd canivete
scripts/prova.sh release
export PATH="$PWD/target/minimo/release:$PATH"
canivete new ../shop && cd ../shop
canivete dev      # http://127.0.0.1:8000
canivete build    # ./shop
```

`parallel()` accepts one closure per line. Laravel apps need `scripts/php-completo.sh`. Full documentation and known limits are in the [Portuguese README](README.md).

Apache-2.0.
