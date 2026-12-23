//! `public/`: entrega arquivo comum e nada além disso.

mod comum;

use std::fs;
use std::os::unix::fs::symlink;

use comum::{Server, TempFolder, app, canivete, port};

const PORT: u16 = 4235;
const SECRET: &str = "VALOR-SECRETO";

/// A aplicação de teste com tudo que não pode sair de `public/`.
fn folder() -> TempFolder {
    let folder = app("nucleo", "[server]\nworkers = 1\n");
    let public = folder.path().join("public");
    fs::write(folder.path().join(".env"), format!("CHAVE={SECRET}")).unwrap();
    fs::write(public.join(".env"), SECRET).unwrap();
    fs::write(public.join("shell.php"), format!("<?php echo '{SECRET}';")).unwrap();
    fs::create_dir_all(public.join(".git")).unwrap();
    fs::write(public.join(".git/config"), SECRET).unwrap();
    fs::create_dir_all(public.join("css")).unwrap();
    fs::write(public.join("css/com espaço.css"), "body{}").unwrap();
    fs::write(folder.path().join("fora.txt"), SECRET).unwrap();
    symlink(folder.path().join("fora.txt"), public.join("fora.txt")).unwrap();
    symlink(folder.path(), public.join("raiz")).unwrap();
    symlink(public.join("shell.php"), public.join("disfarce.txt")).unwrap();
    symlink(public.join(".env"), public.join("visivel.txt")).unwrap();
    symlink(public.join("robots.txt"), public.join("atalho.txt")).unwrap();

    folder
}

fn serve(folder: &TempFolder) -> Server {
    Server::start(&canivete(), folder.path(), &["serve"], port(PORT)).unwrap()
}

#[test]
fn public_files_are_served_with_their_type() {
    let folder = folder();
    let mut server = serve(&folder);

    let robots = server.get("/robots.txt");
    assert_eq!((robots.status, robots.text().as_str()), (200, "User-agent: *\nDisallow:\n"));
    assert!(robots.head.contains("content-type: text/plain"), "{}", robots.head);

    let style = server.get("/css/com%20espa%C3%A7o.css?v=2");
    assert_eq!((style.status, style.text().as_str()), (200, "body{}"));
    assert!(style.head.contains("content-type: text/css"), "{}", style.head);

    let head = server.send("HEAD", "/robots.txt", &[], b"");
    assert_eq!((head.status, head.body.len()), (200, 0));
    let part = server.send("GET", "/robots.txt", &["Range: bytes=0-3"], b"");
    assert_eq!((part.status, part.text().as_str()), (206, "User"));
    assert_eq!(server.get("/atalho.txt").status, 200, "atalho para dentro de public/ vale");
}

#[test]
fn hidden_php_and_outside_files_are_never_delivered_nor_run() {
    let folder = folder();
    let mut server = serve(&folder);

    for uri in [
        "/.env",
        "/.git/config",
        "/%2eenv",
        "/shell.php",
        "/SHELL.PHP",
        "/shell%2Ephp",
        "/shell.php/",
        "/disfarce.txt",
        "/visivel.txt",
        "/fora.txt",
        "/raiz/.env",
        "/raiz/fora.txt",
        "/raiz/canivete.toml",
        "/../canivete.toml",
        "/%2e%2e/canivete.toml",
        "/css/..%2f..%2fcanivete.toml",
        "/index.php",
    ] {
        for method in ["GET", "POST"] {
            let response = server.send(method, uri, &[], b"");
            assert_eq!(response.status, 404, "{method} {uri}");
            assert!(!response.text().contains(SECRET), "{method} {uri}: {}", response.text());
        }
    }
}

#[test]
fn what_is_not_a_file_goes_to_the_application() {
    let folder = folder();
    let mut server = serve(&folder);

    assert_eq!(server.get("/").text(), "ok");
    assert_eq!(server.get("/css").text(), "Página não encontrada", "sem listagem");
    // O POST em um arquivo é da aplicação, que aqui não tem a rota.
    assert_eq!(server.send("POST", "/robots.txt", &[], b"").text(), "Página não encontrada");
}

#[test]
fn classic_mode_runs_only_the_front_controller() {
    let folder = folder();
    fs::write(folder.path().join("public/index.php"), "<?php echo 'frente';").unwrap();
    let mut server = serve(&folder);

    assert_eq!(server.get("/qualquer").text(), "frente");
    let shell = server.get("/shell.php");
    assert_eq!(shell.status, 404);
    assert!(!shell.text().contains(SECRET));
}
