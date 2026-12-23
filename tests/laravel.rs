//! Um `laravel/laravel` de verdade no modo clássico, do projeto e do executável. Pede o PHP completo, o
//! `composer` da máquina e acesso ao Packagist; sem um deles falha, em vez de passar sem testar.

mod comum;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use comum::{Response, Server, TempFolder, canivete, command, copy, port, text};

const PORT: u16 = 4238;
const SKELETON: &str = "laravel/laravel:13.11.0";

/// O Composer da máquina, sem ler nem gravar na pasta pessoal. Os pacotes ficam em `target/`.
fn composer(home: &TempFolder, folder: &Path, arguments: &[&str]) {
    let output = Command::new("composer")
        .current_dir(folder)
        .env("COMPOSER_HOME", home.path())
        .env("COMPOSER_CACHE_DIR", Path::new(env!("CARGO_TARGET_TMPDIR")).join("composer"))
        .args(["--no-interaction", "--no-scripts", "--prefer-dist"])
        .args(arguments)
        .output()
        .expect("falta o composer");
    assert!(output.status.success(), "composer {arguments:?}: {}", text(&output));
}

/// Projeto novo com as versões de `tests/apps/laravel/composer.lock`, mais as rotas e a migração de teste.
fn create_project(folder: &TempFolder) -> PathBuf {
    let version = command(&canivete(), folder.path(), folder).arg("version").output().unwrap();
    assert!(text(&version).contains("openssl"), "rode com PHP_ROOT=.php/completo (scripts/php-completo.sh)");

    let home = TempFolder::new();
    composer(&home, folder.path(), &["create-project", "--no-install", SKELETON, "loja"]);
    let project = folder.path().join("loja");
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/apps/laravel"), &project);
    composer(&home, &project, &["install", "--no-dev"]);
    fs::write(project.join("canivete.toml"), "[server]\nworkers = 2\n").unwrap();

    project
}

struct Program<'a> {
    executable: PathBuf,
    folder: &'a Path,
    cache: &'a TempFolder,
}

impl Program<'_> {
    fn artisan(&self, arguments: &[&str]) -> String {
        let mut command = command(&self.executable, self.folder, self.cache);
        let output = command.args(["run", "artisan"]).args(arguments).output().unwrap();
        assert!(output.status.success(), "artisan {arguments:?}: {}", text(&output));

        String::from_utf8(output.stdout).unwrap()
    }

    /// Com o cache deste programa: é nele que `artisan optimize` guarda a configuração e as rotas.
    fn serve(&self) -> Visitor {
        let cache = [("CANIVETE_CACHE", self.cache.path().to_str().unwrap())];

        Visitor::new(Server::start_with(&self.executable, self.folder, &[], port(PORT), &cache).unwrap())
    }

    /// `.env` mínimo: nada de `DB_DATABASE`, para o banco ficar no caminho padrão.
    fn configure(&self, name: &str) -> String {
        let key = self.artisan(&["key:generate", "--show", "--no-ansi"]).trim().to_owned();
        assert!(key.starts_with("base64:"), "{key}");
        fs::write(self.folder.join(".env"), format!("APP_NAME={name}\nAPP_KEY={key}\nDB_CONNECTION=sqlite\n")).unwrap();
        self.artisan(&["migrate", "--force"]);

        key
    }
}

/// Navegador: guarda os cookies e o código contra CSRF.
struct Visitor {
    server: Server,
    cookies: Vec<String>,
    token: String,
}

impl Visitor {
    fn new(server: Server) -> Visitor {
        Visitor { server, cookies: Vec::new(), token: String::new() }
    }

    fn send(&mut self, method: &str, uri: &str, content_type: &str, body: &[u8]) -> Response {
        let cookie = format!("Cookie: {}", self.cookies.join("; "));
        let token = format!("X-CSRF-TOKEN: {}", self.token);
        let content_type = format!("Content-Type: {content_type}");
        let response = self.server.send(method, uri, &[&cookie, &token, &content_type], body);
        if !response.cookies.is_empty() {
            self.cookies.clone_from(&response.cookies);
        }

        response
    }

    fn get(&mut self, uri: &str) -> String {
        let response = self.send("GET", uri, "text/plain", b"");
        assert_eq!(response.status, 200, "{uri}: {}", response.text());

        response.text()
    }

    /// Quantas vezes esta sessão já veio aqui.
    fn visit(&mut self) -> String {
        let answer = self.get("/visitas");
        let (count, token) = answer.trim_matches(['[', ']']).split_once(',').unwrap();
        self.token = token.trim_matches('"').to_owned();

        count.to_owned()
    }

    fn uses_database_session_and_uploads(&mut self) -> String {
        assert!(self.get("/").contains("<html"));
        assert_eq!((self.visit(), self.visit()), ("1".to_owned(), "2".to_owned()));

        let form = "application/x-www-form-urlencoded";
        let token = std::mem::take(&mut self.token);
        assert_eq!(self.send("POST", "/notas", form, b"text=mal").status, 419, "sem o código contra CSRF");
        self.token = token;
        let saved = self.send("POST", "/notas", form, "text=pão".as_bytes());
        assert_eq!(saved.status, 302, "{}", saved.text());
        assert_eq!(self.get("/notas"), r#"["p\u00e3o"]"#);

        let body = "--corte\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"a.txt\"\r\n\r\nfoto\r\n--corte--\r\n";
        let sent = self.send("POST", "/fotos", "multipart/form-data; boundary=corte", body.as_bytes());
        assert_eq!(sent.status, 200, "{}", sent.text());
        let uri = format!("/storage/{}", sent.text());
        assert_eq!(self.get(&uri), "foto");

        uri
    }
}

fn build(project: &Path, cache: &TempFolder, target: &Path) -> String {
    let output = command(&canivete(), project, cache).args(["build", "-o", "pronto"]).output().unwrap();
    assert!(output.status.success(), "{}", text(&output));
    fs::rename(project.join("pronto"), target).unwrap();

    text(&output)
}

#[test]
fn laravel_runs_from_the_project_and_alone_from_the_executable() {
    let (folder, cache) = (TempFolder::new(), TempFolder::new());
    let project = create_project(&folder);

    let source = Program { executable: canivete(), folder: &project, cache: &cache };
    let development_key = source.configure("Projeto");
    source.artisan(&["storage:link"]);
    let mut visitor = Visitor::new(Server::start(&canivete(), &project, &["serve"], port(PORT)).unwrap());
    visitor.uses_database_session_and_uploads();
    let database = project.join("database/database.sqlite").display().to_string().replace('/', "\\/");
    assert_eq!(visitor.get("/ambiente"), format!(r#"["Projeto",false,"{database}"]"#));
    drop(visitor);

    // A configuração em cache tem a chave e o nome do projeto já resolvidos.
    source.artisan(&["config:cache"]);
    let cached = fs::read_to_string(project.join("bootstrap/cache/config.php")).unwrap();
    assert!(cached.contains(&development_key));

    let install = TempFolder::new();
    let executable = install.path().join("loja");
    let shown = build(&project, &cache, &executable);
    for path in [".env", "bootstrap/cache/config.php", "database/database.sqlite", "public/storage", "storage"] {
        assert!(shown.lines().any(|line| line.trim() == path), "{path} não foi listado: {shown}");
    }

    let server_cache = TempFolder::new();
    let packed = Program { executable: executable.clone(), folder: install.path(), cache: &server_cache };
    packed.configure("Servidor");
    let mut visitor = packed.serve();
    let photo = visitor.uses_database_session_and_uploads();
    let database = install.path().join("loja-dados/database.sqlite").display().to_string().replace('/', "\\/");
    assert_eq!(visitor.get("/ambiente"), format!(r#"["Servidor",false,"{database}"]"#));
    assert_eq!(visitor.get("/versao"), "versão 1");
    let cookies = visitor.cookies.clone();
    drop(visitor);

    // O mesmo executável e o mesmo usuário, em outra pasta: nada de um pode chegar ao outro.
    packed.artisan(&["optimize"]);
    let staging = TempFolder::new();
    let copy = staging.path().join("loja");
    fs::copy(&executable, &copy).unwrap();
    let other = Program { executable: copy, folder: staging.path(), cache: &server_cache };
    other.configure("Homologação");
    other.artisan(&["migrate:fresh", "--force"]);
    let mut visitor = other.serve();
    let other_database = staging.path().join("loja-dados/database.sqlite").display().to_string().replace('/', "\\/");
    assert_eq!(visitor.get("/ambiente"), format!(r#"["Homologa\u00e7\u00e3o",false,"{other_database}"]"#));
    assert_eq!(visitor.get("/notas"), "[]");
    drop(visitor);
    let mut visitor = packed.serve();
    assert_eq!(visitor.get("/ambiente"), format!(r#"["Servidor",true,"{database}"]"#), "a configuração em cache vale");
    assert_eq!(visitor.get("/notas"), r#"["p\u00e3o"]"#);
    drop(visitor);

    let routes = project.join("routes/web.php");
    fs::write(&routes, fs::read_to_string(&routes).unwrap().replace("versão 1", "versão 2")).unwrap();
    build(&project, &cache, &executable);
    packed.artisan(&["migrate", "--force"]);
    let mut visitor = packed.serve();
    visitor.cookies = cookies;
    assert_eq!(visitor.get("/versao"), "versão 2");
    assert_eq!(visitor.get("/notas"), r#"["p\u00e3o"]"#);
    assert_eq!(visitor.get(&photo), "foto");
    assert_eq!(visitor.visit(), "3", "a sessão também continua");
}
