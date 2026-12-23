//! `canivete dev`: o código novo vale no pedido seguinte e o erro aparece na tela.

mod comum;

use std::fs;

use comum::{Server, TempFolder, app, canivete, port};

const PORT: u16 = 4233;

fn start(folder: &TempFolder, command: &str) -> Server {
    Server::start(&canivete(), folder.path(), &[command], port(PORT)).unwrap()
}

fn write(folder: &TempFolder, file: &str, content: &str) {
    let target = folder.path().join(file);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, content).unwrap();
}

fn route(body: &str) -> String {
    format!("<?php\n\nCanivete\\Route::get('/', function () {{\n    {body}\n}});\n")
}

fn assert_shows(server: &mut Server, parts: &[&str]) {
    let response = server.get("/");
    assert_eq!(response.status, 500, "{}", response.text());
    for part in parts {
        assert!(response.text().contains(part), "faltou {part}: {}", response.text());
    }
}

#[test]
fn change_is_seen_by_the_next_request() {
    let folder = app("nucleo", "[server]\nworkers = 2\n");
    write(&folder, "routes/web.php", &route("return (new App\\Saudacao())->text();"));
    write(&folder, "app/Saudacao.php", "<?php namespace App; class Saudacao { function text() { return 'um'; } }");
    let mut server = start(&folder, "dev");
    assert_eq!(server.get("/").text(), "um");

    for text in ["dois", "três", "quatro"] {
        let class = format!("<?php namespace App; class Saudacao {{ function text() {{ return '{text}'; }} }}");
        write(&folder, "app/Saudacao.php", &class);
        assert_eq!(server.get("/").text(), text);
    }
    write(&folder, "routes/web.php", &route("return 'rota nova';"));
    assert_eq!(server.get("/").text(), "rota nova");
}

#[test]
fn errors_show_message_file_and_line() {
    let folder = app("nucleo", "[server]\nworkers = 1\n");
    write(&folder, "routes/web.php", &route("throw new RuntimeException('faltou o pedido');"));
    let mut server = start(&folder, "dev");

    assert_shows(&mut server, &["faltou o pedido", "routes/web.php:4"]);

    // A aplicação nem sobe: erro de sintaxe.
    write(&folder, "routes/web.php", &route("return 1 +;"));
    assert_shows(&mut server, &["ParseError", "syntax error", "routes/web.php:4"]);

    // Erro fatal de compilação, que o PHP não deixa capturar.
    write(&folder, "routes/web.php", "<?php\nfunction repetida() {}\nfunction repetida() {}\n");
    assert_shows(&mut server, &["Cannot redeclare", "routes/web.php on line 3"]);

    // Erro fatal durante o pedido.
    write(&folder, "routes/web.php", &route("return str_repeat('a', 1 << 30);"));
    assert_shows(&mut server, &["Allowed memory size", "routes/web.php on line 4"]);

    write(&folder, "routes/web.php", &route("return 'consertado';"));
    assert_eq!(server.get("/").text(), "consertado");
}

#[test]
fn serve_shows_nothing_about_the_error() {
    let folder = app("nucleo", "[server]\nworkers = 1\n");
    write(&folder, "routes/web.php", &route("throw new RuntimeException('faltou o pedido');"));
    let mut server = start(&folder, "serve");

    let response = server.get("/");

    assert_eq!((response.status, response.text().as_str()), (500, "Erro interno"));
}

#[test]
fn classic_mode_rereads_and_shows_errors_too() {
    let folder = app("nucleo", "[server]\nworkers = 1\n");
    write(&folder, "public/index.php", "<?php echo 'um';");
    let mut server = start(&folder, "dev");
    assert_eq!(server.get("/").text(), "um");

    write(&folder, "public/index.php", "<?php echo 'dois';");
    assert_eq!(server.get("/").text(), "dois");

    write(&folder, "public/index.php", "<?php\nfuncao_que_nao_existe();\n");
    assert_shows(&mut server, &["funcao_que_nao_existe", "index.php:2"]);
}
