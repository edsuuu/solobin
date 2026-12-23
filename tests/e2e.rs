//! Fio de ponta a ponta: new, serve, run, build e version.

mod comum;

use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use comum::{Server, TempFolder, canivete, command, port, text};

const PORT: u16 = 4230;

/// `canivete new ola` em pasta temporária.
fn new_project(folder: &TempFolder) -> PathBuf {
    let output = command(&canivete(), folder.path(), folder).args(["new", "ola"]).output().unwrap();
    assert!(output.status.success(), "{}", text(&output));

    folder.path().join("ola")
}

fn build(project: &Path, cache: &TempFolder) -> PathBuf {
    let output = command(&canivete(), project, cache).arg("build").output().unwrap();
    assert!(output.status.success(), "{}", text(&output));

    project.join("ola")
}

fn run_script(code: &str, arguments: &[&str]) -> std::process::Output {
    let folder = TempFolder::new();
    fs::write(folder.path().join("script.php"), code).unwrap();

    command(&canivete(), folder.path(), &folder).args(["run", "script.php"]).args(arguments).output().unwrap()
}

#[test]
fn new_project_answers_the_route() {
    let folder = TempFolder::new();
    let project = new_project(&folder);
    let mut server = Server::start(&canivete(), &project, &["serve"], port(PORT)).unwrap();

    let response = server.get("/");
    assert_eq!((response.status, response.body.as_slice()), (200, "olá".as_bytes()));
    assert!(response.head.contains("content-type: text/html; charset=utf-8"), "{}", response.head);
    assert_eq!(server.get("/nada").status, 404);
}

#[test]
fn new_refuses_an_existing_folder() {
    let folder = TempFolder::new();
    let project = new_project(&folder);
    fs::write(project.join("routes/web.php"), "meu código").unwrap();

    let output = command(&canivete(), folder.path(), &folder).args(["new", "ola"]).output().unwrap();
    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(project.join("routes/web.php")).unwrap(), "meu código");
}

#[test]
fn request_and_response_reach_the_other_side() {
    let folder = TempFolder::new();
    let project = new_project(&folder);
    fs::write(project.join("canivete.toml"), "[server]\nworkers = 1\n").unwrap();
    fs::write(
        project.join("routes/web.php"),
        r#"<?php
use Canivete\Route;

$boot = uniqid();
Route::post('/eco', function () {
    http_response_code(201);
    header('X-Teste: sim');
    header('Set-Cookie: a=1', false);
    header('Set-Cookie: b=2', false);

    return [
        'method' => $_SERVER['REQUEST_METHOD'],
        'uri' => $_SERVER['REQUEST_URI'],
        'query' => $_SERVER['QUERY_STRING'],
        'get' => $_GET,
        'header' => $_SERVER['HTTP_X_DONO'] ?? null,
        'proxy' => $_SERVER['HTTP_PROXY'] ?? null,
        'body' => file_get_contents('php://input'),
    ];
});
Route::post('/tamanho', fn () => (string) strlen(file_get_contents('php://input')));
Route::post('/aberto', function () {
    static $inputs = [];
    $inputs[] = fopen('php://input', 'r');
    $closed = count(array_filter($inputs, fn ($input) => !is_resource($input)));
    $text = stream_get_contents(end($inputs));
    if (count($inputs) > 3) {
        array_shift($inputs);
    }

    return $closed . $text;
});
Route::get('/limpo', fn () => [$_GET, $_POST, $_COOKIE, $_SERVER['HTTP_X_DONO'] ?? null, http_response_code()]);
Route::get('/boot', fn () => $boot);
Route::get('/excecao', fn () => throw new RuntimeException('segredo'));
Route::get('/sair', function () { exit; });
Route::get('/memoria', fn () => str_repeat('a', 1 << 30));
"#,
    )
    .unwrap();
    let mut server = Server::start(&canivete(), &project, &["serve"], port(PORT)).unwrap();

    let headers = ["X-Dono: ana", "Proxy: http://mal", "Cookie: c=1", "Content-Type: text/plain"];
    let response = server.send("POST", "/eco?x=1", &headers, b"corpo");
    let body = String::from_utf8(response.body).unwrap();
    assert_eq!(response.status, 201);
    for line in ["x-teste: sim", "set-cookie: a=1", "set-cookie: b=2", "content-type: application/json"] {
        assert!(response.head.contains(line), "faltou {line}: {}", response.head);
    }
    assert_eq!(
        body,
        r#"{"method":"POST","uri":"/eco?x=1","query":"x=1","get":{"x":"1"},"header":"ana","proxy":null,"body":"corpo"}"#
    );

    let clean = server.get("/limpo");
    assert_eq!(String::from_utf8(clean.body).unwrap(), "[[],[],[],null,200]");

    let large = vec![b'x'; 5 << 20];
    assert_eq!(server.send("POST", "/tamanho", &[], &large).body, (5 << 20).to_string().as_bytes());
    assert_eq!(server.send("POST", "/tamanho", &["Content-Length: 9437184"], b"").status, 413);

    // A aplicação guarda php://input entre pedidos: o anterior chega fechado e nunca aponta para memória liberada.
    for (index, closed) in [0, 1, 2, 3, 3, 3, 3, 3].into_iter().enumerate() {
        let sent = format!("-pedido {index}");
        let response = server.send("POST", "/aberto", &[], sent.as_bytes());
        assert_eq!(String::from_utf8(response.body).unwrap(), format!("{closed}{sent}"));
    }

    let boot = server.get("/boot").body;
    let exception = server.get("/excecao");
    assert_eq!(exception.status, 500);
    assert!(!String::from_utf8(exception.body).unwrap().contains("segredo"));
    assert_eq!(server.get("/boot").body, boot, "a aplicação deveria continuar na memória");

    let pid = server.pid();
    for uri in ["/sair", "/memoria"] {
        assert_eq!(server.get(uri).status, 500, "{uri}");
        assert_eq!(server.get("/limpo").status, 200, "depois de {uri}");
    }
    assert_eq!(server.pid(), pid);
}

#[test]
fn packed_application_runs_alone() {
    let folder = TempFolder::new();
    let project = new_project(&folder);
    fs::write(project.join(".env"), "SENHA=segredo").unwrap();
    let packed = build(&project, &folder);
    let empty = TempFolder::new();
    let copy = empty.path().join("ola");
    fs::copy(&packed, &copy).unwrap();
    fs::remove_dir_all(&project).unwrap();

    let mut server = Server::start(&copy, empty.path(), &[], port(PORT)).unwrap();
    let response = server.get("/");
    assert_eq!((response.status, response.body.as_slice()), (200, "olá".as_bytes()));
}

#[cfg(target_os = "macos")]
#[test]
fn packed_application_has_a_valid_signature() {
    let folder = TempFolder::new();
    let packed = build(&new_project(&folder), &folder);
    let output = std::process::Command::new("codesign").args(["-v", "--strict"]).arg(packed).output().unwrap();
    assert!(output.status.success(), "{}", text(&output));
}

/// O pacote acrescenta um comando ao cabeçalho Mach-O. Sem folga, ele cairia em cima da primeira função
/// do programa, e nem o `codesign` percebe.
#[cfg(target_os = "macos")]
#[test]
fn packing_does_not_overwrite_the_code() {
    let folder = TempFolder::new();
    let bytes = fs::read(build(&new_project(&folder), &folder)).unwrap();
    let number = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let header_end = 32 + number(20);
    // `sectname` e `segname` ocupam 16 bytes cada; `offset` fica no byte 48 da seção.
    let name = b"__text\0\0\0\0\0\0\0\0\0\0__TEXT\0";
    let section = bytes[..header_end].windows(name.len()).position(|window| window == name).unwrap();
    let code = number(section + 48);

    assert!(header_end <= code, "o cabeçalho termina em {header_end} e o código começa em {code}");
}

#[test]
fn packed_application_cannot_be_packed_again() {
    let folder = TempFolder::new();
    let project = new_project(&folder);
    let packed = build(&project, &folder);
    let output = command(&packed, &project, &folder).args(["build", "-o", "outro"]).output().unwrap();
    assert!(!output.status.success());
    assert!(text(&output).contains("já tem uma aplicação dentro"), "{}", text(&output));
    assert!(!project.join("outro").exists());
}

#[test]
fn run_prints_the_script_output() {
    let output = run_script("<?php echo 'oi ', $argv[1], ' ', $argc;", &["--mundo"]);
    assert_eq!(text(&output), "oi --mundo 2");
    assert!(output.status.success());
}

#[test]
fn run_fails_when_the_script_fails() {
    let output = run_script("<?php nao_existe();", &[]);
    assert_eq!(output.status.code(), Some(255));
    assert!(text(&output).contains("undefined function nao_existe"), "{}", text(&output));
}

#[test]
fn run_opens_sqlite_and_has_curl() {
    let output = run_script(
        r#"<?php
$database = new PDO('sqlite:' . __DIR__ . '/dados.sqlite');
$database->exec('CREATE TABLE pessoas (nome TEXT)');
$database->prepare('INSERT INTO pessoas VALUES (?)')->execute(['Ana']);
echo $database->query('SELECT nome FROM pessoas')->fetchColumn(), ' ', curl_version()['version'];
"#,
        &[],
    );
    assert!(output.status.success(), "{}", text(&output));
    assert!(text(&output).starts_with("Ana "), "{}", text(&output));
    assert!(text(&output).len() > "Ana ".len(), "{}", text(&output));
}

#[test]
fn version_shows_php_and_extensions() {
    let folder = TempFolder::new();
    let output = command(&canivete(), folder.path(), &folder).arg("version").output().unwrap();
    let shown = text(&output);
    assert!(output.status.success(), "{shown}");
    for part in [env!("CARGO_PKG_VERSION"), "PHP 8.5.", "ZTS", "pdo_sqlite", "curl"] {
        assert!(shown.contains(part), "faltou {part}: {shown}");
    }
}

#[test]
fn busy_port_fails_instead_of_passing() {
    let folder = TempFolder::new();
    let project = new_project(&folder);
    let port = port(PORT);
    let _other = TcpListener::bind(("127.0.0.1", port)).unwrap();

    assert!(Server::start(&canivete(), &project, &["serve"], port).is_err());
    let output = command(&canivete(), &project, &folder).args(["serve", "--port", &port.to_string()]).output().unwrap();
    assert!(!output.status.success());
    assert!(text(&output).contains("não consegui abrir"), "{}", text(&output));
}
