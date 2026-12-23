//! O executável gerado: o que entra, o que fica de fora, para onde vai e onde grava.

mod comum;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use comum::{Server, TempFolder, app, canivete, command, port, text};

const PORT: u16 = 4237;
const SECRET: &str = "VALOR-SECRETO-7f3a";
const CONFIG: &str = "[server]\nworkers = 1\n";

fn build(project: &TempFolder, arguments: &[&str]) -> Output {
    command(&canivete(), project.path(), &TempFolder::new()).arg("build").args(arguments).output().unwrap()
}

/// Gera `loja` e a deixa sozinha em uma pasta vazia, como em um servidor.
fn install(project: &TempFolder) -> (TempFolder, PathBuf) {
    let server = TempFolder::new();
    let executable = server.path().join("loja");
    replace(project, &executable);

    (server, executable)
}

fn replace(project: &TempFolder, executable: &Path) {
    let output = build(project, &["-o", "loja"]);
    assert!(output.status.success(), "{}", text(&output));
    fs::rename(project.path().join("loja"), executable).unwrap();
}

/// Tem `artisan`, que faz o projeto ser tratado como Laravel, e o link de `artisan storage:link`.
fn fake_laravel() -> TempFolder {
    let project = app("falso-laravel", CONFIG);
    let uploads = project.path().join("storage/app/public");
    fs::create_dir_all(&uploads).unwrap();
    symlink(&uploads, project.path().join("public/storage")).unwrap();

    project
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }

    found
}

/// Roda o executável sozinho em uma pasta e confere que o segredo não está no que ele extraiu. Devolve a
/// raiz da aplicação, que some com a pasta temporária.
fn extract_without_secret(executable: &Path) -> (TempFolder, PathBuf) {
    let (server, cache) = (TempFolder::new(), TempFolder::new());
    let alone = server.path().join("loja");
    fs::rename(executable, &alone).unwrap();
    let run = command(&alone, server.path(), &cache).args(["run", "pastas.php"]).output().unwrap();
    assert!(run.status.success(), "{}", text(&run));
    for file in files(cache.path()) {
        let content = fs::read(&file).unwrap();
        assert!(!content.windows(SECRET.len()).any(|part| part == SECRET.as_bytes()), "{}", file.display());
    }
    let root = PathBuf::from(text(&run).lines().next().unwrap());

    (cache, root)
}

/// ELF de 64 bits com um segmento só. Serve para receber o pacote, não para rodar.
fn minimal_elf(machine: u16) -> Vec<u8> {
    let mut elf = vec![0; 120];
    elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
    elf[18..20].copy_from_slice(&machine.to_le_bytes());
    elf[32] = 64; // onde começam os segmentos
    elf[54] = 56; // tamanho de cada um
    elf[56] = 1; // quantos são
    elf[64] = 1; // PT_LOAD
    elf[96] = 120; // tamanho no arquivo
    elf[104] = 120; // tamanho na memória

    elf
}

#[test]
fn secrets_and_local_data_stay_out_and_are_listed() {
    let project = app("pacote", &format!("{CONFIG}[build]\nexclude = [\"rascunhos\", \"docs/interno.txt\"]\n"));
    let out = [
        ".env",
        ".env.production",
        "auth.json",
        "bootstrap/cache/config.php",
        "database/database.sqlite",
        "database/database.sqlite-wal",
        "docs/interno.txt",
        "loja-dados",
        "node_modules",
        "rascunhos",
        "storage",
        "tests",
    ];
    for path in out {
        let is_folder = !path.contains('.');
        let file = project.path().join(if is_folder { format!("{path}/x.txt") } else { path.to_owned() });
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, format!("<?php return '{SECRET}';")).unwrap();
    }
    fs::write(project.path().join("docs/aberto.txt"), "pode ir").unwrap();

    let output = build(&project, &["-o", "loja"]);
    assert!(output.status.success(), "{}", text(&output));
    let shown = text(&output);
    for path in out {
        assert!(shown.lines().any(|line| line.trim() == path), "{path} não foi listado: {shown}");
    }

    let (_cache, root) = extract_without_secret(&project.path().join("loja"));
    assert!(root.join("docs/aberto.txt").is_file());
    assert!(root.join("bootstrap/cache").is_dir(), "o Laravel exige a pasta, mesmo vazia");
}

#[test]
fn data_stays_out_even_after_the_executable_left_the_project() {
    let project = app("pacote", CONFIG);
    let executable = project.path().join("loja");
    let run = |arguments: &[&str]| {
        assert!(build(&project, &["-o", "loja"]).status.success());
        let run = command(&executable, project.path(), &TempFolder::new()).arg("run").args(arguments).output().unwrap();
        assert!(run.status.success(), "{}", text(&run));
        fs::remove_file(&executable).unwrap();
    };
    let folders = ["loja-dados", "guardados/loja"];
    run(&["pastas.php"]);
    run(&["--data", folders[1], "pastas.php"]);
    for folder in folders {
        fs::write(project.path().join(folder).join("database.sqlite"), SECRET).unwrap();
    }
    fs::create_dir_all(project.path().join("views/meus-dados")).unwrap();
    fs::write(project.path().join("views/meus-dados/tela.php"), "da aplicação").unwrap();

    let output = build(&project, &["-o", "loja-v2"]);
    let shown = text(&output);
    assert!(output.status.success(), "{shown}");
    for path in folders {
        assert!(shown.lines().any(|line| line.trim() == path), "{path} não foi listado: {shown}");
    }
    let (_cache, root) = extract_without_secret(&project.path().join("loja-v2"));
    assert!(root.join("views/meus-dados/tela.php").is_file(), "o nome sozinho não prova que são dados");

    run(&["--data", ".", "pastas.php"]);
    let mixed = build(&project, &["-o", "loja-v3"]);
    assert!(!mixed.status.success() && text(&mixed).contains("pasta de dados"), "{}", text(&mixed));
}

#[test]
fn build_refuses_what_would_not_work_and_leaves_no_file() {
    let broken = |change: &dyn Fn(&Path)| {
        let project = app("pacote", CONFIG);
        change(project.path());
        let output = build(&project, &["-o", "loja"]);
        assert!(!output.status.success(), "{}", text(&output));
        assert!(!project.path().join("loja").exists());

        text(&output)
    };

    let syntax = broken(&|project| fs::write(project.join("app.php"), "<?php\n\nfunction {").unwrap());
    assert!(syntax.contains("app.php:3"), "{syntax}");

    let outside = broken(&|project| symlink("/etc/hosts", project.join("maquinas")).unwrap());
    assert!(outside.contains("maquinas"), "{outside}");

    let composer = r#"{"require": {"php": "^8.3", "ext-json": "*", "ext-imaginaria": "*"}}"#;
    let extension = broken(&|project| fs::write(project.join("composer.json"), composer).unwrap());
    assert!(extension.contains("não tem: imaginaria\n"), "{extension}");
    assert!(extension.contains("scripts/php-completo.sh"), "{extension}");
    let last = extension.lines().last().unwrap();
    assert!(last.contains("faltam extensões") && !extension.contains("corrija"), "{extension}");

    let installed = r#"{"packages": [
        {"name": "a/a", "require": {"ext-alfa": "*", "ext-beta": "*"}},
        {"name": "a/polyfill", "provide": {"ext-alfa": "*"}},
        {"name": "a/inutil", "provide": {"ext-json": "*"}, "require": {"ext-delta": "*"}},
        {"name": "a/teste", "require": {"ext-gama": "*"}}
    ], "dev-package-names": ["a/teste"]}"#;
    let package = broken(&|project| {
        fs::create_dir_all(project.join("vendor/composer")).unwrap();
        fs::write(project.join("vendor/composer/installed.json"), installed).unwrap();
    });
    assert!(package.contains("não tem: beta\n"), "{package}");
}

#[test]
fn target_is_read_from_the_runtime_that_receives_the_package() {
    let project = app("pacote", CONFIG);
    let own = build(&project, &["-o", "loja"]);
    assert!(own.status.success(), "{}", text(&own));
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        assert!(text(&own).contains("gerado para macOS arm64"), "{}", text(&own));
    }

    // Extensão que falta aqui pode existir no PHP do outro sistema.
    fs::write(project.path().join("composer.json"), r#"{"require": {"ext-imaginaria": "*"}}"#).unwrap();
    for (machine, target) in [(62, "Linux x86_64"), (183, "Linux arm64")] {
        fs::write(project.path().join("runtime.elf"), minimal_elf(machine)).unwrap();
        let output = build(&project, &["-o", "loja-linux", "--stub", "runtime.elf"]);
        assert!(output.status.success(), "{}", text(&output));
        assert!(text(&output).contains(&format!("gerado para {target}")), "{}", text(&output));

        let packed = fs::read(project.path().join("loja-linux")).unwrap();
        assert!(packed.starts_with(b"\x7fELF"));
        let start = packed.windows(5).position(|part| part == b"CNVT1").expect("sem pacote");
        let (sum, rest) = packed[start + 5..].split_at(32);
        let length = u64::from_le_bytes(rest[..8].try_into().unwrap()) as usize;
        assert_eq!(Sha256::digest(&rest[8..8 + length]).as_slice(), sum);
        fs::remove_file(project.path().join("loja-linux")).unwrap();
    }
}

#[test]
fn stub_that_cannot_receive_the_package_is_refused() {
    let project = app("pacote", CONFIG);
    let stub = project.path().join("runtime");
    let refused = |bytes: &[u8]| {
        fs::write(&stub, bytes).unwrap();
        let output = build(&project, &["-o", "loja", "--stub", "runtime"]);
        assert!(!output.status.success(), "{}", text(&output));
        assert!(!project.path().join("loja").exists());

        text(&output)
    };

    assert!(refused(b"#!/bin/sh\n").contains("não é um executável"));
    let own = fs::read(canivete()).unwrap();
    assert!(refused(&own[..own.len() / 2]).contains("incompleto"), "download pela metade");

    fs::write(&stub, minimal_elf(62)).unwrap();
    for base in [&["--stub", "runtime"][..], &[]] {
        let packed = build(&project, &[&["-o", "pronto"][..], base].concat());
        assert!(packed.status.success(), "{}", text(&packed));
        let bytes = fs::read(project.path().join("pronto")).unwrap();
        fs::remove_file(project.path().join("pronto")).unwrap();
        assert!(refused(&bytes).contains("já tem uma aplicação dentro"));
    }
    let missing = build(&project, &["--stub", "nada"]);
    assert!(text(&missing).contains("nada"), "{}", text(&missing));
}

#[test]
fn many_instances_can_extract_at_the_same_time() {
    let (server, executable) = install(&app("pacote", CONFIG));
    let cache = TempFolder::new();
    let start = || {
        command(&executable, server.path(), &cache)
            .args(["run", "pastas.php"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };

    // A segunda volta encontra o cache apagado e o refaz.
    for _ in 0..2 {
        let instances: Vec<_> = (0..6).map(|_| start()).collect();
        for instance in instances {
            let output = instance.wait_with_output().unwrap();
            assert!(output.status.success(), "{}", text(&output));
        }
        let folders: Vec<_> = fs::read_dir(cache.path()).unwrap().map(|entry| entry.unwrap().path()).collect();
        assert_eq!(folders.len(), 1, "sobrou pasta temporária: {folders:?}");
        fs::remove_dir_all(&folders[0]).unwrap();
    }
}

#[test]
fn first_run_says_it_is_extracting_and_removes_what_an_interrupted_one_left() {
    let (server, executable) = install(&app("pacote", CONFIG));
    let cache = TempFolder::new();
    let run = || {
        let output = command(&executable, server.path(), &cache).args(["run", "pastas.php"]).output().unwrap();
        assert!(output.status.success(), "{}", text(&output));

        String::from_utf8(output.stderr).unwrap()
    };

    assert!(run().contains("extraindo a aplicação"));
    assert_eq!(run(), "", "só na primeira execução");

    // O que fica quando o processo é morto no meio: a pasta temporária, sem a definitiva.
    let extracted = fs::read_dir(cache.path()).unwrap().next().unwrap().unwrap().path();
    let leftover = PathBuf::from(format!("{}.tmp-999999", extracted.display()));
    fs::rename(&extracted, &leftover).unwrap();
    let other = cache.path().join("outra-0123456789ab.tmp-1");
    fs::create_dir(&other).unwrap();
    assert!(run().contains("extraindo a aplicação"));
    assert!(extracted.is_dir() && !leftover.exists(), "a pasta interrompida continua no cache");
    assert!(other.is_dir(), "a pasta de outra aplicação não pode ser apagada");
}

#[test]
fn data_survives_a_new_build() {
    let project = app("pacote", CONFIG);
    let (server, executable) = install(&project);
    let data = server.path().canonicalize().unwrap().join("loja-dados");
    let elsewhere = TempFolder::new();

    let mut first = Server::start(&executable, elsewhere.path(), &[], port(PORT)).unwrap();
    assert_eq!(first.get("/").text(), "versão 1");
    assert_eq!(first.get("/gravar/importante").status, 200);
    drop(first);
    assert_eq!(fs::read_to_string(data.join("nota.txt")).unwrap(), "importante");
    assert_eq!(fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);

    let routes = project.path().join("routes/web.php");
    fs::write(&routes, fs::read_to_string(&routes).unwrap().replace("versão 1", "versão 2")).unwrap();
    replace(&project, &executable);
    let mut second = Server::start(&executable, server.path(), &["serve"], port(PORT)).unwrap();
    assert_eq!(second.get("/").text(), "versão 2");
    assert_eq!(second.get("/ler").text(), "importante");
}

/// Duas instalações do mesmo executável, do mesmo usuário e com o mesmo cache.
#[test]
fn installations_do_not_share_the_extracted_folder() {
    let (production, executable) = install(&app("pacote", CONFIG));
    let (staging, cache) = (TempFolder::new(), TempFolder::new());
    let copy = staging.path().join("loja");
    fs::copy(&executable, &copy).unwrap();
    let root = |executable: &Path, arguments: &[&str]| {
        let mut command = command(executable, production.path(), &cache);
        let output = command.arg("run").args(arguments).arg("pastas.php").output().unwrap();
        assert!(output.status.success(), "{}", text(&output));

        text(&output).lines().next().unwrap().to_owned()
    };

    let first = root(&executable, &[]);
    assert_eq!(root(&executable, &[]), first);
    assert_ne!(root(&copy, &[]), first);
    let shared = ["--data", "outra"];
    assert_ne!(root(&executable, &shared), first, "o cache do Laravel guarda o caminho dos dados");
    assert_ne!(root(&executable, &shared), root(&copy, &shared), "com os mesmos dados, cada uma tem o seu .env");
}

#[test]
fn new_build_replaces_the_files_the_browser_already_has() {
    let project = app("pacote", CONFIG);
    let style = project.path().join("public/app.css");
    fs::create_dir_all(style.parent().unwrap()).unwrap();
    fs::write(&style, "body{color:red}").unwrap();
    let (server, executable) = install(&project);

    let mut old = Server::start(&executable, server.path(), &[], port(PORT)).unwrap();
    let head = old.get("/app.css").head;
    let etag = head.lines().find_map(|line| line.strip_prefix("etag: ")).expect("resposta sem etag");
    let known = format!("If-None-Match: {etag}");
    let unchanged = old.send("GET", "/app.css", &[&known], b"");
    assert_eq!(unchanged.status, 304);
    for head in [&head, &unchanged.head] {
        assert!(head.contains("cache-control: no-cache"), "{head}");
    }
    drop(old);

    fs::write(&style, "body{color:tan}").unwrap();
    replace(&project, &executable);
    let mut new = Server::start(&executable, server.path(), &[], port(PORT)).unwrap();
    // A data não diz qual é a versão: voltar para um executável antigo traz arquivos mais velhos.
    for condition in [known.as_str(), "If-Modified-Since: Thu, 31 Dec 2099 23:59:59 GMT"] {
        let response = new.send("GET", "/app.css", &[condition], b"");
        assert_eq!((response.status, response.text().as_str()), (200, "body{color:tan}"), "{condition}");
    }
}

#[test]
fn data_folder_can_be_chosen() {
    let (server, executable) = install(&app("pacote", CONFIG));
    let (chosen, cache) = (TempFolder::new(), TempFolder::new());
    let run = |arguments: &[&str], variable: &str| {
        let mut command = command(&executable, chosen.path(), &cache);
        let output = command.env("CANIVETE_DATA", variable).arg("run").args(arguments).output().unwrap();

        (output.status.success(), text(&output))
    };
    let folder = |path: &Path| path.canonicalize().unwrap().display().to_string();
    // `pastas.php` mostra a raiz e, na segunda linha, a pasta de dados; o aviso de extração vem depois.
    let data = |shown: String| shown.lines().nth(1).unwrap().to_owned();

    // Na linha de comando, a partir de onde a pessoa está; na variável, a partir do executável.
    let (_, shown) = run(&["--data", "aqui", "pastas.php"], "ignorada");
    assert_eq!(data(shown), folder(&chosen.path().join("aqui")));
    let (_, shown) = run(&["pastas.php"], "perto");
    assert_eq!(data(shown), folder(&server.path().join("perto")));
    let absolute = chosen.path().join("absoluta");
    let (_, shown) = run(&["pastas.php"], absolute.to_str().unwrap());
    assert_eq!(data(shown), folder(&absolute));

    fs::set_permissions(server.path(), fs::Permissions::from_mode(0o500)).unwrap();
    let (success, shown) = run(&["pastas.php"], "");
    fs::set_permissions(server.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(!success && shown.contains("--data"), "{shown}");

    let project = app("pacote", CONFIG);
    let source = command(&canivete(), project.path(), &cache).args(["run", "--data", "x", "pastas.php"]).output();
    assert!(text(&source.unwrap()).contains("--data"), "fora do executável a opção não vale");
}

#[test]
fn environment_file_is_read_beside_the_executable() {
    let (server, executable) = install(&app("pacote", CONFIG));
    fs::write(server.path().join(".env"), "CHAVE=arquivo").unwrap();
    let elsewhere = TempFolder::new();

    for (variables, expected) in [(&[][..], "arquivo"), (&[("CHAVE", "ambiente")][..], "ambiente")] {
        let mut server = Server::start_with(&executable, elsewhere.path(), &[], port(PORT), variables).unwrap();
        let answer = server.get("/pastas").text();
        assert!(answer.ends_with(&format!(r#","{expected}"]"#)), "{answer}");
    }
}

#[test]
fn laravel_writes_only_in_the_data_folder() {
    let project = fake_laravel();
    let output = build(&project, &["-o", "loja"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(text(&output).lines().any(|line| line.trim() == "public/storage"), "{}", text(&output));

    let (server, executable) = install(&project);
    let data = server.path().canonicalize().unwrap().join("loja-dados");
    fs::write(server.path().join(".env"), "APP_KEY=chave").unwrap();
    let mut packed = Server::start(&executable, server.path(), &[], port(PORT)).unwrap();
    let database = data.join("database.sqlite").display().to_string();
    let shown = packed.get("/qualquer").text();
    assert_eq!(shown, format!("{}\n{database}\nchave\n/qualquer", data.display()));
    drop(packed);
    for folder in ["app/public", "framework/cache/data", "framework/sessions", "framework/views", "logs"] {
        assert!(data.join(folder).is_dir(), "faltou {folder}");
    }

    let cache = TempFolder::new();
    let artisan = |variables: &[(&str, &str)]| {
        let mut command = command(&executable, cache.path(), &cache);
        let output = command.envs(variables.iter().copied()).args(["run", "artisan", "migrate", "--force"]).output();

        text(&output.unwrap())
    };
    assert!(artisan(&[]).contains("extraindo"), "a primeira execução avisa");
    assert_eq!(artisan(&[]), format!("{database}\nartisan migrate --force"));
    assert!(artisan(&[("DB_CONNECTION", "sqlite")]).starts_with(&database));
    assert!(artisan(&[("DB_CONNECTION", "mysql")]).starts_with("nada"));
    assert!(artisan(&[("DB_DATABASE", "/srv/x.sqlite")]).starts_with("/srv/x.sqlite"));
    let relative = artisan(&[("DB_DATABASE", "database/x.sqlite")]);
    assert!(relative.contains("caminho absoluto") && relative.contains("database/x.sqlite\n"), "{relative}");
    let storage = artisan(&[("LARAVEL_STORAGE_PATH", "guardar")]);
    assert!(storage.contains("LARAVEL_STORAGE_PATH precisa ser um caminho absoluto"), "{storage}");
    assert!(!cache.path().join("guardar").exists());
}

#[test]
fn uploads_are_served_from_the_storage_folder() {
    let project = fake_laravel();
    let (folder, executable) = install(&project);
    let source = Server::start(&canivete(), project.path(), &["serve"], port(PORT));
    check_uploads(source.unwrap(), &project.path().join("storage/app/public"));

    let packed = Server::start(&executable, folder.path(), &[], port(PORT)).unwrap();
    check_uploads(packed, &folder.path().join("loja-dados/app/public"));
}

fn check_uploads(mut server: Server, uploads: &Path) {
    fs::create_dir_all(uploads.join("fotos")).unwrap();
    fs::write(uploads.join("fotos/a b.txt"), "enviado").unwrap();
    fs::write(uploads.join("x.php"), format!("<?php echo '{SECRET}';")).unwrap();
    fs::write(uploads.join(".oculto"), SECRET).unwrap();
    fs::write(uploads.parent().unwrap().join("privado.txt"), SECRET).unwrap();
    symlink("../privado.txt", uploads.join("atalho.txt")).unwrap();
    symlink("x.php", uploads.join("disfarce.txt")).unwrap();

    let sent = server.get("/storage/fotos/a%20b.txt");
    assert_eq!((sent.status, sent.text().as_str()), (200, "enviado"));
    assert!(sent.head.contains("content-type: text/plain"), "{}", sent.head);
    for path in ["x.php", "X.PHP", ".oculto", "atalho.txt", "disfarce.txt", "../privado.txt", "%2e%2e/privado.txt"] {
        let response = server.get(&format!("/storage/{path}"));
        assert_eq!(response.status, 404, "{path}");
        assert!(!response.text().contains(SECRET), "{path}: {}", response.text());
    }
    // O Laravel tem rota própria em /storage, para arquivo privado com URL assinada.
    assert!(server.get("/storage/nada.txt").text().ends_with("/storage/nada.txt"));
}

#[test]
fn storage_is_an_ordinary_path_outside_laravel() {
    let project = app("pacote", CONFIG);
    let uploads = project.path().join("storage/app/public");
    fs::create_dir_all(&uploads).unwrap();
    fs::write(uploads.join("a.txt"), SECRET).unwrap();
    let mut server = Server::start(&canivete(), project.path(), &["serve"], port(PORT)).unwrap();

    assert_eq!(server.get("/storage/a.txt").status, 404);
    let root = project.path().canonicalize().unwrap();
    let expected = format!(r#"["{0}","{0}/storage",null]"#, root.display());
    assert_eq!(server.get("/pastas").text(), expected);
}

#[test]
fn build_is_fast_and_the_same_project_gives_the_same_package() {
    let project = app("pacote", CONFIG);
    let start = Instant::now();
    let packages = [(); 2].map(|()| {
        assert!(build(&project, &["-o", "loja"]).status.success());

        fs::read(project.path().join("loja")).unwrap()
    });
    assert!(start.elapsed() < Duration::from_secs(10), "{:?} em dois builds", start.elapsed());
    assert!(packages[0] == packages[1], "o segundo build mudou, e mudaria a pasta do cache");
}

#[test]
fn licenses_travel_inside_the_executable() {
    let (server, executable) = install(&app("pacote", CONFIG));
    for program in [canivete(), executable] {
        let output = command(&program, server.path(), &TempFolder::new()).arg("licenses").output().unwrap();
        let shown = text(&output);
        assert!(output.status.success(), "{shown}");
        // Do PCRE2 em diante, o que vem dentro do fonte do PHP; o último é a biblioteca padrão do Rust.
        for part in [
            "Canivete",
            "PHP License",
            "FrankenPHP",
            "serializable-closure",
            "libsui",
            "PCRE2 LICENCE",
            "University of Cambridge",
            "Lexbor",
            "uriparser",
            "Yann Collet",
            "Makoto Matsumoto",
            "Christos Zoulas",
            "David M. Gay",
            "The Rust Standard Library",
        ] {
            assert!(shown.contains(part), "faltou {part}");
        }
    }

    // Quem lê pode sair antes do fim, como em `canivete licenses | head`.
    let mut child = Command::new(canivete()).arg("licenses").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    drop(child.as_mut().unwrap().stdout.take());
    let output = child.unwrap().wait_with_output().unwrap();
    assert_eq!((output.status.code(), text(&output).as_str()), (Some(0), ""));
}
