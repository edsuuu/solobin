//! O que a aplicação PHP enxerga, igual no modo worker e no clássico.

mod comum;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use comum::{Response, Server, TempFolder, canivete, command, port, text};

const PORT: u16 = 4232;
const MODES: [&str; 2] = ["worker", "classic"];
const FORM: &str = "Content-Type: application/x-www-form-urlencoded";
const MULTIPART: &str = "Content-Type: multipart/form-data; boundary=corte";

/// Cópia de `tests/apps/sapi` com um worker só: tudo passa pela mesma thread do PHP.
struct App(TempFolder);

impl App {
    fn new(mode: &str, server: &str, rest: &str) -> App {
        let folder = TempFolder::new();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/apps/sapi");
        for file in ["cases.php", "routes/web.php", "public/index.php"] {
            let target = folder.path().join(file);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(source.join(file), target).unwrap();
        }
        let config = format!("mode = \"{mode}\"\n[server]\nworkers = 1\n{server}\n{rest}\n");
        fs::write(folder.path().join("canivete.toml"), config).unwrap();

        App(folder)
    }

    fn start(&self, variables: &[(&str, &str)]) -> Server {
        Server::start_with(&canivete(), self.0.path(), &["serve"], port(PORT), variables).unwrap()
    }
}

/// Roda a mesma conferência nos dois modos, cada um com seu servidor.
fn in_both_modes(check: impl Fn(&mut Server, &str)) {
    for mode in MODES {
        let app = App::new(mode, "", "");
        check(&mut app.start(&[]), mode);
    }
}

fn multipart(field: &str, content: &[u8]) -> Vec<u8> {
    let head = format!(
        "--corte\r\nContent-Disposition: form-data; name=\"campo\"\r\n\r\n{field}\r\n--corte\r\n\
         Content-Disposition: form-data; name=\"arquivo\"; filename=\"dados.bin\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    );

    [head.as_bytes(), content, b"\r\n--corte--\r\n"].concat()
}

fn content(length: usize) -> Vec<u8> {
    (0..length).map(|index| (index * 31 + index / 251) as u8).collect()
}

fn assert_uploaded(response: &Response, content: &[u8]) {
    let sum: String = Sha256::digest(content).iter().map(|byte| format!("{byte:02x}")).collect();
    let expected =
        format!(r#"["dados.bin","application/octet-stream",0,{},"{sum}",true,{{"campo":"olá"}},"#, content.len());
    assert_eq!(response.status, 200, "{}", response.text());
    assert!(response.text().starts_with(&expected), "{}", response.text());
}

#[test]
fn server_variables_describe_the_request() {
    in_both_modes(|server, mode| {
        let headers = [
            "X-Dono: ana",
            "X_Dono: mal",
            "X.Dono: mal",
            "Authorization: Basic YW5hOnNlbmhh",
            "Content-Type: text/plain",
        ];
        let response = server.send("POST", "/server?x=1&y=%20", &headers, b"corpo");
        let port = port(PORT);
        assert_eq!(
            response.text(),
            format!(
                r#"["POST","/server?x=1&y=%20","x=1&y=%20","HTTP/1.1","teste","127.0.0.1","{port}","127.0.0.1","http","text/plain","5","ana","ana","senha","POST",true,true,true]"#
            ),
            "{mode}"
        );
    });
}

#[test]
fn form_json_and_raw_body_arrive() {
    in_both_modes(|server, mode| {
        let headers = [FORM, "Cookie: c=3; d=4"];
        let form = server.send("POST", "/dados?g=1&lista[]=a&lista[]=b", &headers, b"p=2&nome=Jos%C3%A9");
        assert_eq!(
            form.text(),
            r#"[{"g":"1","lista":["a","b"]},{"p":"2","nome":"José"},{"c":"3","d":"4"},{"g":"1","lista":["a","b"],"p":"2","nome":"José"},[],null,"p=2&nome=Jos%C3%A9","1","2","3",null,"application/x-www-form-urlencoded",200]"#,
            "{mode}"
        );

        for method in ["POST", "PUT"] {
            let json = server.send(method, "/dados", &["Content-Type: application/json"], br#"{"a":1}"#);
            let expected = if (method, mode) == ("PUT", "worker") { 405 } else { 200 };
            assert_eq!(json.status, expected, "{mode} {method}");
            if expected == 200 {
                assert_eq!(
                    json.text(),
                    r#"[[],[],[],[],[],null,"{\"a\":1}",null,null,null,null,"application/json",200]"#,
                    "{mode} {method}"
                );
            }
        }
    });
}

#[test]
fn status_headers_cookies_and_redirect_leave() {
    in_both_modes(|server, mode| {
        let response = server.get("/cabecalhos");
        assert_eq!((response.status, response.text().as_str()), (202, "pendentes"), "{mode}");
        for line in ["x-fica: 1", "set-cookie: a=1", "set-cookie: b=2; httponly"] {
            assert!(response.head.contains(line), "{mode}: faltou {line}: {}", response.head);
        }
        assert!(!response.head.contains("x-some"), "{mode}: {}", response.head);

        let redirect = server.get("/redireciona");
        assert_eq!(redirect.status, 302, "{mode}");
        assert!(redirect.head.contains("location: /destino"), "{mode}: {}", redirect.head);
        assert!(!server.get("/").head.contains("location"), "{mode}");
    });
}

#[test]
fn upload_arrives_whole_and_the_temporary_file_is_removed() {
    in_both_modes(|server, mode| {
        let content = content(5 << 20);
        let response = server.send("POST", "/upload", &[MULTIPART], &multipart("olá", &content));
        assert_uploaded(&response, &content);

        let body = response.text();
        let temporary = body.rsplit('"').nth(1).unwrap();
        assert!(temporary.starts_with('/'), "{mode}: {body}");
        assert!(!Path::new(temporary).exists(), "{mode}: {temporary} ficou para trás");
    });
}

#[test]
fn php_limits_follow_max_body_mb() {
    for mode in MODES {
        let app = App::new(mode, "max_body_mb = 50", "[php]\nmemory_limit = \"64M\"\nini = { precision = \"5\" }");
        let mut server = app.start(&[]);
        assert_eq!(server.get("/limites").text(), r#"["50M","50M","64M","5"]"#, "{mode}");

        let content = content(20 << 20);
        assert_uploaded(&server.send("POST", "/upload", &[MULTIPART], &multipart("olá", &content)), &content);
        assert_eq!(server.send("POST", "/", &["Content-Length: 52428801"], b"").status, 413, "{mode}");
        drop(server);

        let app = App::new(mode, "", "[php]\nini = { upload_max_filesize = \"1K\" }");
        let mut server = app.start(&[]);
        assert_eq!(server.get("/limites").text(), r#"["8M","1K","128M","14"]"#, "{mode}");
        // 1 = UPLOAD_ERR_INI_SIZE
        let refused = server.send("POST", "/upload", &[MULTIPART], &multipart("olá", &[b'x'; 2048]));
        assert!(refused.status == 500 || refused.text().contains(r#""",1,0"#), "{mode}: {}", refused.text());
    }
}

#[test]
fn one_request_never_sees_the_data_of_another() {
    in_both_modes(|server, mode| {
        let clean = r#"[[],[],[],[],[],null,"",null,null,null,null,null,200]"#;
        for index in 0..100 {
            let headers = ["X-Dono: ana", "Cookie: c=1", "Authorization: Basic YW5hOnNlbmhh", MULTIPART];
            let sent = server.send("POST", "/dados?g=1", &headers, &multipart("segredo", b"arquivo"));
            assert!(sent.text().contains("segredo") && sent.text().contains("dados.bin"), "{mode}: {}", sent.text());

            assert_eq!(server.get("/dados").text(), clean, "{mode}, rodada {index}");
        }
    });
}

#[test]
fn session_belongs_to_its_cookie() {
    in_both_modes(|server, mode| {
        let first = server.get("/sessao");
        assert_eq!(first.text(), "[1]", "{mode}");
        let cookie = first.head.lines().find_map(|line| line.strip_prefix("set-cookie: ")).unwrap();
        let cookie = format!("Cookie: {}", cookie.split(';').next().unwrap().replace("phpsessid", "PHPSESSID"));

        assert_eq!(server.get("/sem-sessao").text(), r#"[false,"",true]"#, "{mode}");
        assert_eq!(server.send("GET", "/sessao", &[&cookie], b"").text(), "[2]", "{mode}");
        assert_eq!(server.get("/sessao").text(), "[1]", "{mode}: outra pessoa entrou na sessão");
        assert_eq!(server.send("GET", "/sessao", &[&cookie], b"").text(), "[3]", "{mode}");
    });
}

#[test]
fn dotenv_reaches_php_and_the_real_environment_wins() {
    for mode in MODES {
        let app = App::new(mode, "", "");
        let dotenv = "SO_NO_ARQUIVO=\"do arquivo\" # nota\nNOS_DOIS=arquivo\nCOMPOSTA=\"${NOS_DOIS}/x\"\n";
        fs::write(app.0.path().join(".env"), dotenv).unwrap();
        let mut server = app.start(&[("NOS_DOIS", "real")]);

        let expected =
            r#"[["do arquivo","do arquivo","do arquivo"],["real","real","real"],["real/x","real/x","real/x"]]"#;
        for _ in 0..2 {
            assert_eq!(server.get("/ambiente").text(), expected, "{mode}");
        }
    }
}

/// Registrado uma vez, na subida da aplicação, o tratador vale para todos os pedidos do worker.
#[test]
fn session_handler_survives_between_requests() {
    let app = App::new("worker", "", "");
    let routes = r#"<?php
final class MemorySession implements SessionHandlerInterface
{
    private array $sessions = [];
    public function open(string $path, string $name): bool { return true; }
    public function close(): bool { return true; }
    public function read(string $id): string { return $this->sessions[$id] ?? ''; }
    public function write(string $id, string $data): bool { $this->sessions[$id] = $data; return true; }
    public function destroy(string $id): bool { unset($this->sessions[$id]); return true; }
    public function gc(int $lifetime): int { return 0; }
}
session_set_save_handler(new MemorySession());
Canivete\Route::get('/', function () {
    session_start();
    return [$_SESSION['total'] = ($_SESSION['total'] ?? 0) + 1];
});
"#;
    fs::write(app.0.path().join("routes/web.php"), routes).unwrap();
    let mut server = app.start(&[]);
    for total in 1..=3 {
        let response = server.send("GET", "/", &["Cookie: PHPSESSID=abcdefabcdefabcdefabcdefabcdefab"], b"");
        assert_eq!(response.text(), format!("[{total}]"));
    }
}

/// Empacotado, o `.env` que vale é o da pasta do executável, não o de quem chamou nem o do projeto.
#[test]
fn packed_application_reads_the_dotenv_beside_it() {
    for mode in MODES {
        let app = App::new(mode, "", "");
        fs::write(app.0.path().join(".env"), "SO_NO_ARQUIVO=projeto").unwrap();
        let folder = TempFolder::new();
        let packed = folder.path().join("loja");
        let build = command(&canivete(), app.0.path(), &app.0).args(["build", "-o"]).arg(&packed).output().unwrap();
        assert!(build.status.success(), "{}", text(&build));
        fs::write(folder.path().join(".env"), "SO_NO_ARQUIVO=servidor").unwrap();

        let mut server = Server::start(&packed, app.0.path(), &[], port(PORT)).unwrap();
        let expected = r#"[["servidor","servidor","servidor"],[null,null,false],[null,null,false]]"#;
        assert_eq!(server.get("/ambiente").text(), expected, "{mode}");
    }
}

#[test]
fn invalid_dotenv_stops_the_server_with_the_line() {
    let app = App::new("worker", "", "");
    fs::write(app.0.path().join(".env"), "A=1\nB=\"abre\ne fecha\"\n").unwrap();
    let output = command(&canivete(), app.0.path(), &app.0).arg("serve").output().unwrap();
    assert!(!output.status.success());
    assert!(text(&output).contains(".env, linha 2"), "{}", text(&output));
}

#[test]
fn time_limit_interrupts_only_the_request() {
    in_both_modes(|server, mode| {
        for uri in ["/prazo", "/prazo-ini", "/prazo-dormindo"] {
            let start = Instant::now();
            assert_eq!(server.get(uri).status, 500, "{mode} {uri}");
            assert!(start.elapsed() >= Duration::from_secs(1), "{mode} {uri}: {:?}", start.elapsed());
            assert!(start.elapsed() < Duration::from_secs(8), "{mode} {uri}: {:?}", start.elapsed());
            assert_eq!(server.get("/prazo-atual").text(), r#"["0"]"#, "{mode} depois de {uri}");
        }
    });
}

#[test]
fn time_limit_from_the_configuration_counts_per_request() {
    for mode in MODES {
        let app = App::new(mode, "", "[php]\nini = { max_execution_time = \"1\", max_input_time = \"1\" }");
        let mut server = app.start(&[]);
        // Parado, o worker não gasta o prazo do pedido seguinte.
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(server.get("/prazo-atual").text(), r#"["1"]"#, "{mode}");
        assert_eq!(server.get("/laco").status, 500, "{mode}");
        assert_eq!(server.get("/").text(), "ok", "{mode}");
    }
}

#[test]
fn failures_stay_in_their_request() {
    in_both_modes(|server, mode| {
        let pid = server.pid();
        for uri in ["/excecao", "/inexistente", "/memoria", "/recursao", "/recursao-nativa", "/fatal-depois-da-saida"] {
            let response = server.get(uri);
            assert_eq!(response.status, 500, "{mode} {uri}");
            assert!(!response.text().contains("segredo"), "{mode} {uri}: {}", response.text());
            assert_eq!(server.get("/").text(), "ok", "{mode} depois de {uri}");
        }

        // No clássico `exit` é o fim normal de um script; no worker ele encerraria o laço.
        let exited = server.get("/sair");
        let expected = if mode == "classic" { (200, "saiu") } else { (500, "Erro interno") };
        assert_eq!((exited.status, exited.text().as_str()), expected, "{mode}");
        assert_eq!(server.get("/").text(), "ok", "{mode}");
        assert_eq!(server.pid(), pid);
    });
}

/// O PHP avisa destes formulários enquanto monta `$_POST`, sem depender do código da aplicação.
#[test]
fn hostile_multipart_keeps_the_server_up() {
    let file = "--corte\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"a\"\r\n\r\nabc";
    let limit = "--corte\r\nContent-Disposition: form-data; name=\"MAX_FILE_SIZE\"\r\n\r\n1\r\n";
    let long = format!("Content-Type: multipart/form-data; boundary={}", "x".repeat(6000));
    let cases = [
        (MULTIPART, format!("{limit}{file}\r\n--corte--\r\n")),
        (MULTIPART, file.to_owned()),
        (long.as_str(), "x".to_owned()),
    ];
    in_both_modes(|server, mode| {
        for (header, body) in &cases {
            assert_eq!(server.send("POST", "/", &[header], body.as_bytes()).status, 200, "{mode} {body}");
            assert_eq!(server.get("/").text(), "ok", "{mode}");
        }
    });
}

/// O pedido falha antes de o script começar: a memória acaba enquanto o PHP monta `$_POST`.
#[test]
fn request_that_does_not_fit_in_memory_fails_alone() {
    for mode in MODES {
        let app = App::new(mode, "", "[php]\nmemory_limit = \"4M\"");
        let mut server = app.start(&[]);
        for _ in 0..3 {
            let body = [b"p=".as_slice(), &vec![b'x'; 6 << 20]].concat();
            assert_eq!(server.send("POST", "/", &[FORM], &body).status, 500, "{mode}");
            assert_eq!(server.get("/").text(), "ok", "{mode}");
        }
    }
}

#[test]
fn application_stays_in_memory_only_in_worker_mode() {
    in_both_modes(|server, mode| {
        let info = concat!(r#"[{"version":""#, env!("CARGO_PKG_VERSION"), r#"","dev":false},false]"#);
        assert_eq!(server.get("/info").text(), info, "{mode}");
        let same = server.get("/boot").text() == server.get("/boot").text();
        assert_eq!(same, mode == "worker", "{mode}");
    });
}

#[test]
fn mode_is_detected_from_the_project() {
    let app = App::new("worker", "", "");
    let config = app.0.path().join("canivete.toml");
    fs::write(&config, "[server]\nworkers = 1\n").unwrap();
    assert_ne!(app.start(&[]).get("/").status, 404);
    let mut server = app.start(&[]);
    assert_ne!(server.get("/boot").text(), server.get("/boot").text(), "public/index.php pede o modo clássico");
    drop(server);

    fs::remove_dir_all(app.0.path().join("public")).unwrap();
    let mut server = app.start(&[]);
    assert_eq!(server.get("/boot").text(), server.get("/boot").text());
}

fn run_script(code: &str, input: &[u8]) -> Output {
    let folder = TempFolder::new();
    fs::write(folder.path().join("script.php"), code).unwrap();
    fs::write(folder.path().join(".env"), "SO_NO_ARQUIVO=sim").unwrap();
    let mut child = command(&canivete(), folder.path(), &folder)
        .args(["run", "script.php", "--opcao", "valor"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();

    child.wait_with_output().unwrap()
}

#[test]
fn run_looks_like_the_php_command_line() {
    let output = run_script(
        r#"<?php
echo json_encode([
    PHP_SAPI, php_sapi_name(), $argv, $_SERVER['argv'] === $argv, $_SERVER['argc'], $_SERVER['SCRIPT_NAME'],
    $_ENV['SO_NO_ARQUIVO'], getenv('SO_NO_ARQUIVO'), trim(fgets(STDIN)), isset($_SERVER['REQUEST_METHOD']),
]);
fwrite(STDOUT, "|saida");
echo '|fim';
fwrite(STDERR, 'erro');
exit(3);
"#,
        b"linha\n",
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        r#"["cli","cli",["script.php","--opcao","valor"],true,3,"script.php","sim","sim","linha",false]|saida|fim"#
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), "erro");
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn run_warns_about_a_line_break_in_a_header() {
    let output = run_script("<?php header(\"X-A: 1\\r\\nX-B: 2\"); echo 'segue';", b"");
    assert!(output.status.success(), "{:?}: {}", output.status, text(&output));
    assert!(text(&output).contains("new line detected") && text(&output).contains("segue"), "{}", text(&output));
}

#[test]
fn run_warns_about_a_header_after_the_output() {
    let output = run_script("<?php echo 'antes'; flush(); header('X-A: 1'); echo 'segue';", b"");
    assert!(output.status.success(), "{:?}: {}", output.status, text(&output));
    assert!(text(&output).contains("headers already sent") && text(&output).contains("segue"), "{}", text(&output));
}

#[test]
fn run_obeys_the_time_limit() {
    let start = Instant::now();
    let output = run_script("<?php set_time_limit(1); while (true);", b"");
    assert_eq!(output.status.code(), Some(255), "{}", text(&output));
    assert!(text(&output).contains("Maximum execution time of 1 second exceeded"), "{}", text(&output));
    assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());
}

#[test]
fn run_reports_the_code_of_a_shutdown_function() {
    let output = run_script("<?php register_shutdown_function(fn () => exit(7));", b"");
    assert_eq!(output.status.code(), Some(7), "{}", text(&output));
}
