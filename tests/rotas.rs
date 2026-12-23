//! O framework em PHP pelo lado de fora: rotas, requisição, resposta, ajudantes, página de erro e `check`.

mod comum;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use comum::{Server, TempFolder, canivete, command, port, text};

const PORT: u16 = 4231;

fn copy(source: &Path, target: &Path) {
    fs::create_dir_all(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let to = target.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// Copia `tests/apps/rotas` para `folder`, com um `.env`.
fn install(folder: &Path) {
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/apps/rotas"), folder);
    fs::write(folder.join(".env"), "CANIVETE_TESTE=\"do .env\"\nLIGADO=true\n").unwrap();
    fs::write(folder.join("canivete.toml"), "[server]\nworkers = 1\n").unwrap();
}

fn serve(folder: &Path) -> Server {
    Server::start(&canivete(), folder, &["serve"], port(PORT)).unwrap()
}

fn assert_answers(server: &mut Server, uri: &str, status: u16, body: &str) {
    let response = server.get(uri);
    assert_eq!((response.status, response.text().as_str()), (status, body), "{uri}");
}

/// Os valores de `X-Ordem`, na ordem em que saíram.
fn order(head: &str) -> Vec<&str> {
    head.lines().filter_map(|line| line.strip_prefix("x-ordem: ")).collect()
}

fn check_routes(server: &mut Server) {
    for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
        assert_eq!(server.send(method, "/verbo", &[], b"").text(), method);
    }
    assert_answers(server, "/", 200, "inicio");

    let order_response = server.get("/pedidos/42?x=1");
    assert!(order_response.head.contains("content-type: application/json"), "{}", order_response.head);
    assert_eq!(order_response.text(), r#"{"id":42,"path":"pedidos/42"}"#);
    assert_eq!(server.get("/pedidos/abc").status, 404);
    assert_eq!(server.get("/pedidos").status, 404);

    assert_answers(server, "/artigos", 200, r#"{"slug":null}"#);
    assert_answers(server, "/artigos/ol%C3%A1", 200, r#"{"slug":"olá"}"#);
    assert_answers(server, "/usuarios/jo%C3%A7a", 200, "joça");
    assert_eq!(server.get("/usuarios/Ana1").status, 404);
    assert_answers(server, "/link", 200, "/usuarios/ana?aba=1");
    assert_answers(server, "/controlador/7", 200, r#"{"order":7,"method":"GET"}"#);
    assert_answers(server, "/nada", 404, "Página não encontrada");

    let refused = server.send("DELETE", "/pedidos/1", &[], b"");
    assert_eq!(refused.status, 405);
    assert!(refused.head.contains("allow: get, head"), "{}", refused.head);
    let head = server.send("HEAD", "/pedidos/1", &[], b"");
    assert_eq!((head.status, head.body.len()), (200, 0));

    let panel = server.get("/admin");
    assert_eq!(panel.text(), "painel");
    assert_eq!(order(&panel.head), ["outer-before", "outer-after"]);

    let report = server.get("/admin/api/relatorio?chave=sim");
    assert_eq!((report.status, report.text().as_str()), (200, "relatorio"));
    assert_eq!(order(&report.head), ["outer-before", "inner-before", "action", "inner-after", "outer-after"]);
    assert!(report.head.contains("x-item: sim"), "{}", report.head);

    let blocked = server.get("/admin/api/relatorio");
    assert_eq!((blocked.status, blocked.text().as_str()), (401, "sem chave"));
    assert_eq!(order(&blocked.head), ["outer-before", "inner-before", "outer-after"]);

    assert_answers(server, "/pagina?name=%3Cb%3E%22", 200, "<p>Olá, &lt;b&gt;&quot;</p>\n");
    for uri in ["/aviso", "/sem-pagina"] {
        assert_answers(server, uri, 500, "Erro interno");
    }
    assert_answers(server, "/ambiente", 200, r#"["do .env",true,"padrao","Canivete","x",true,true]"#);
}

#[test]
fn routes_answer_like_laravel() {
    let folder = TempFolder::new();
    install(folder.path());
    check_routes(&mut serve(folder.path()));
}

#[test]
fn request_and_response_objects() {
    let folder = TempFolder::new();
    install(folder.path());
    let mut server = serve(folder.path());

    let headers = ["Content-Type: application/json", "X-Dono: ana", "Cookie: c=3"];
    let json = server.send("POST", "/dados?a=query", &headers, br#"{"a":"corpo","item":{"nome":"faca"}}"#);
    assert_eq!(json.text(), r#"["query","corpo","faca","faca","ana","3",null,true,"127.0.0.1"]"#);

    let form = ["Content-Type: application/x-www-form-urlencoded"];
    let posted = server.send("POST", "/dados", &form, b"a=1&item[nome]=serra");
    assert_eq!(posted.text(), r#"[null,"1","serra",null,null,null,null,true,"127.0.0.1"]"#);

    let upload = b"--x\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"a.txt\"\r\n\r\noi\r\n--x--\r\n";
    let uploaded = server.send("POST", "/dados", &["Content-Type: multipart/form-data; boundary=x"], upload);
    assert!(uploaded.text().contains(r#""a.txt""#), "{}", uploaded.text());

    let broken = server.send("POST", "/dados", &["Content-Type: application/json"], b"{a");
    assert_eq!((broken.status, broken.text().as_str()), (400, "JSON inválido"));

    let response = server.get("/respostas/json");
    assert_eq!((response.status, response.text().as_str()), (201, r#"{"a":1}"#));
    assert!(response.head.contains("content-type: application/json") && response.head.contains("x-a: b"));

    let response = server.get("/respostas/texto");
    assert_eq!((response.status, response.text().as_str()), (202, "feito"));
    assert!(response.head.contains("x-lista: 1") && response.head.contains("x-lista: 2"), "{}", response.head);

    let response = server.get("/respostas/redireciona");
    assert_eq!(response.status, 302);
    assert!(response.head.contains("location: /destino"), "{}", response.head);

    // O Set-Cookie da resposta se soma aos da sessão e do setcookie(), sem apagar nenhum.
    let first = server.get("/respostas/cookies");
    let cookies: Vec<&str> = first.head.lines().filter_map(|line| line.strip_prefix("set-cookie: ")).collect();
    assert_eq!(cookies.len(), 4, "{}", first.head);
    assert!(cookies[0].starts_with("sessao=") && cookies[1..] == ["a=1", "tema=escuro", "c=3"], "{cookies:?}");
    let session = format!("Cookie: {}", cookies[0].split(';').next().unwrap());
    let second = server.send("GET", "/respostas/cookies", &[&session], b"");
    assert_eq!((first.text().as_str(), second.text().as_str()), ("1", "2"));

    // Quebra de linha num cabeçalho vira erro do pedido, e o mesmo processo segue atendendo.
    let injected = server.get("/respostas/para?to=/a%0d%0aX-I:1");
    assert_eq!((injected.status, injected.text().as_str()), (500, "Erro interno"), "{}", injected.head);
    assert!(!injected.head.contains("x-i:"), "{}", injected.head);
    assert_eq!(server.get("/respostas/para?to=/b").status, 302);

    let response = server.get("/respostas/proibido");
    assert_eq!((response.status, response.text().as_str()), (403, "Sem <acesso>"));
    assert!(response.head.contains("content-type: text/plain"), "{}", response.head);
}

#[test]
fn new_project_keeps_its_executable_and_data_out_of_git() {
    let folder = TempFolder::new();
    for name in ["loja", "a[b]*c?"] {
        let output = command(&canivete(), folder.path(), &folder).args(["new", name]).output().unwrap();
        assert!(output.status.success(), "{}", text(&output));
        let project = folder.path().join(name);
        fs::write(project.join(name), "executável").unwrap();
        fs::create_dir_all(project.join(format!("{name}-dados"))).unwrap();
        fs::write(project.join(format!("{name}-dados/banco.sqlite")), "dados").unwrap();
        // Uma pasta do código com o nome do projeto não pode sumir do Git.
        fs::create_dir_all(project.join("app").join(name)).unwrap();
        fs::write(project.join("app").join(name).join("Codigo.php"), "<?php").unwrap();

        let git = |arguments: &[&str]| {
            let output = Command::new("git").current_dir(&project).args(arguments).output().unwrap();
            assert!(output.status.success(), "{}", text(&output));

            text(&output)
        };
        git(&["init", "--quiet"]);
        let shown = git(&["-c", "core.quotePath=false", "status", "--short", "--untracked-files=all"]);
        let untracked: Vec<_> = shown.lines().map(|line| line[3..].trim_matches('"')).collect();
        assert!(!untracked.iter().any(|path| path.starts_with(name)), "{shown}");
        assert!(untracked.contains(&"canivete.toml") && shown.contains("Codigo.php"), "{shown}");

        // Nem quando ela está na raiz.
        fs::remove_file(project.join(name)).unwrap();
        fs::create_dir(project.join(name)).unwrap();
        fs::write(project.join(name).join("Raiz.php"), "<?php").unwrap();
        assert!(git(&["status", "--short", "--untracked-files=all"]).contains("Raiz.php"));
    }
}

#[test]
fn new_project_runs_the_same_routes() {
    let folder = TempFolder::new();
    let output = command(&canivete(), folder.path(), &folder).args(["new", "loja"]).output().unwrap();
    assert!(output.status.success(), "{}", text(&output));
    let project = folder.path().join("loja");
    for file in [".env.example", ".gitignore", "app/Http/Controllers/HomeController.php", "views/home.php"] {
        assert!(project.join(file).is_file(), "faltou {file}");
    }

    let mut server = serve(&project);
    assert_answers(&mut server, "/", 200, "olá");
    let page = server.get("/ola/%3Cana%3E");
    assert_eq!(page.status, 200);
    assert!(page.text().contains("&lt;ana&gt;"), "{}", page.text());
    drop(server);

    // app/ e views/ viajam dentro do executável.
    let build = command(&canivete(), &project, &folder).arg("build").output().unwrap();
    assert!(build.status.success(), "{}", text(&build));
    let empty = TempFolder::new();
    fs::copy(project.join("loja"), empty.path().join("loja")).unwrap();
    let mut packed = Server::start(&empty.path().join("loja"), empty.path(), &[], port(PORT)).unwrap();
    assert!(packed.get("/ola/ana").text().contains("Olá, ana"));
    drop(packed);
    fs::remove_file(project.join("loja")).unwrap();

    install(&project);
    check_routes(&mut serve(&project));
}

/// O modo `dev` ainda não existe na linha de comando: a página é conferida pela classe que viaja no runtime.
#[test]
fn error_page_shows_the_place_only_in_dev() {
    let folder = TempFolder::new();
    let version = command(&canivete(), folder.path(), &folder).arg("version").output().unwrap();
    assert!(version.status.success(), "{}", text(&version));
    let runtime = fs::read_dir(folder.path()).unwrap().map(|entry| entry.unwrap().path());
    let page = runtime.filter(|path| path.is_dir()).map(|path| path.join("ErrorPage.php")).next().unwrap();
    fs::write(
        folder.path().join("script.php"),
        "<?php\nrequire $argv[1];\ntry {\n    throw new RuntimeException('<segredo>');\n} catch (Throwable $exception) {\n    \
         echo Canivete\\ErrorPage::render($exception, $argv[2] === 'dev', getcwd());\n}\n",
    )
    .unwrap();
    let render = |mode: &str| {
        let mut run = command(&canivete(), folder.path(), &folder);
        let output = run.args(["run", "script.php"]).arg(&page).arg(mode).output().unwrap();
        assert!(output.status.success(), "{}", text(&output));

        text(&output)
    };

    let dev = render("dev");
    for part in ["RuntimeException", "&lt;segredo&gt;", "script.php:4", "throw new RuntimeException", "lang=\"pt-BR\""]
    {
        assert!(dev.contains(part), "faltou {part}: {dev}");
    }
    assert!(!dev.contains("<segredo>"), "{dev}");
    assert!(!dev.contains(folder.path().to_str().unwrap()), "caminho absoluto na página: {dev}");
    assert_eq!(render("serve"), "Erro interno");
}

fn check(project: &Path, cache: &TempFolder) -> Output {
    command(&canivete(), project, cache).arg("check").output().unwrap()
}

#[test]
fn check_names_the_file_and_line() {
    let folder = TempFolder::new();
    let output = command(&canivete(), folder.path(), &folder).args(["new", "loja"]).output().unwrap();
    assert!(output.status.success(), "{}", text(&output));
    let project = folder.path().join("loja");

    let clean = check(&project, &folder);
    assert!(clean.status.success(), "{}", text(&clean));

    fs::create_dir_all(project.join("vendor")).unwrap();
    fs::write(project.join("vendor/exemplo.php"), "<?php (").unwrap();
    assert!(check(&project, &folder).status.success(), "vendor não é conferido");

    fs::write(project.join("app/Broken.php"), "<?php\n\nfunction broken( {\n}\n").unwrap();
    fs::write(project.join("app/Twice.php"), "<?php\nfunction twice() {}\n\nfunction twice() {}\n").unwrap();
    let broken = check(&project, &folder);
    let shown = text(&broken);
    assert_eq!(broken.status.code(), Some(1), "{shown}");
    assert!(shown.contains("app/Broken.php:3"), "{shown}");
    assert!(shown.contains("Twice.php on line 4") || shown.contains("Twice.php:4"), "{shown}");
}
