//! `[[worker]]`: roda ao lado do servidor, volta quando cai e para no SIGTERM.

mod comum;

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use comum::{Server, TempFolder, app, canivete, command, get, port, text};

const PORT: u16 = 4236;

fn serve(folder: &TempFolder) -> Server {
    Server::start_with(&canivete(), folder.path(), &["serve"], port(PORT), &[("LOJA", "centro")]).unwrap()
}

fn worker(script: &str) -> String {
    format!(
        "[server]\nworkers = 1\nshutdown_timeout = 2\n[[worker]]\nname = \"teste\"\nscript = \"workers/{script}\"\n"
    )
}

fn wait_for(file: &Path, what: impl Fn(&str) -> bool) -> String {
    let start = Instant::now();
    loop {
        let text = fs::read_to_string(file).unwrap_or_default();
        if what(&text) {
            return text;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "{}: {text}", file.display());
        thread::sleep(Duration::from_millis(10));
    }
}

/// As subidas em milissegundos, a partir da primeira.
fn boots(folder: &TempFolder, count: usize) -> Vec<u64> {
    let text = wait_for(&folder.path().join("subidas"), |text| text.lines().count() >= count);
    let times: Vec<u64> = text.lines().map(|line| line.parse().unwrap()).collect();

    times.iter().map(|time| (time - times[0]) / 1_000_000).collect()
}

#[test]
fn stop_signal_lets_the_worker_and_the_request_finish() {
    let folder = app("paralelo", &format!("{}threads = 2\n", worker("fila.php")));
    fs::write(
        folder.path().join("routes/web.php"),
        "<?php Canivete\\Route::get('/', function () { usleep(700_000); return 'terminou'; });",
    )
    .unwrap();
    let mut server = serve(&folder);
    let file = folder.path().join("fila");
    let running = "vendas de centro\nvendas de centro\n";
    wait_for(&file, |text| text == running);
    let address = server.address();
    let request = thread::spawn(move || get(address, "/"));
    thread::sleep(Duration::from_millis(200));

    server.signal("TERM");

    // O worker para logo, sem esperar o pedido.
    wait_for(&file, |text| text == format!("{running}parou\nparou\n"));
    assert!(!request.is_finished());
    let response = request.join().unwrap();
    assert_eq!((response.status, response.text().as_str()), (200, "terminou"));
    assert_eq!(server.wait(Duration::from_secs(2)).code(), Some(0));
}

#[test]
fn worker_that_ends_or_fails_comes_back_waiting_longer_each_time() {
    for fails in [false, true] {
        let folder = app("paralelo", &worker("termina.php"));
        if fails {
            fs::write(folder.path().join("falhar"), "").unwrap();
        }
        let mut server = serve(&folder);

        let times = boots(&folder, 5);

        let waits: Vec<u64> = times.windows(2).map(|pair| pair[1] - pair[0]).take(4).collect();
        for (wait, least) in waits.iter().zip([100, 200, 400, 800]) {
            assert!(*wait >= least, "falha: {fails}, esperas: {waits:?}");
        }
        assert_eq!(server.get("/vazio").status, 200, "o servidor não sente");
    }
}

#[test]
fn worker_that_ignores_the_signal_is_interrupted_at_the_limit() {
    let folder = app("paralelo", &worker("surdo.php"));
    let mut server = serve(&folder);
    let file = folder.path().join("surdo");
    wait_for(&file, |text| text == "rodando");

    let start = Instant::now();
    server.signal("TERM");

    assert_eq!(server.wait(Duration::from_secs(4)).code(), Some(1));
    assert!(start.elapsed() >= Duration::from_secs(2), "{:?}", start.elapsed());
    assert_eq!(fs::read_to_string(file).unwrap(), "interrompido", "as funções de encerramento rodam");
}

/// O framework tomaria os nomes dos ajudantes do Laravel.
#[test]
fn classic_mode_runs_the_script_without_the_framework() {
    let folder = app("paralelo", &format!("mode = \"classic\"\n{}", worker("classico.php")));
    fs::create_dir(folder.path().join("public")).unwrap();
    fs::write(folder.path().join("public/index.php"), "<?php echo 'ok';").unwrap();
    let mut server = serve(&folder);
    let file = folder.path().join("classico");
    wait_for(&file, |text| text == "sem framework");

    server.signal("TERM");

    assert_eq!(server.wait(Duration::from_secs(4)).code(), Some(0));
    assert_eq!(fs::read_to_string(file).unwrap(), "sem framework, parou");
}

#[test]
fn missing_script_stops_the_start_with_its_name() {
    let folder = app("paralelo", &worker("nenhum.php"));
    let cache = TempFolder::new();
    let port = port(PORT).to_string();

    let output = command(&canivete(), folder.path(), &cache).args(["serve", "--port", &port]).output().unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output).contains("workers/nenhum.php"), "{}", text(&output));
}

/// Cola o trecho do worker de fundo como está na página, num projeto recém-criado.
#[test]
fn worker_shown_on_the_page_runs_in_a_new_project() {
    let folder = TempFolder::new();
    let cache = TempFolder::new();
    let output = command(&canivete(), folder.path(), &cache).args(["new", "loja"]).output().unwrap();
    assert!(output.status.success(), "{}", text(&output));
    let project = folder.path().join("loja");
    let page = include_str!("../site/index.html");
    let (_, rest) = page.split_once(r#"aria-label="Script do worker de fundo"><code>"#).unwrap();
    let script = rest.split_once("</code>").unwrap().0.replace("&lt;", "<").replace("&gt;", ">");
    fs::create_dir_all(project.join("workers")).unwrap();
    fs::write(project.join("workers/batimento.php"), script).unwrap();
    let config = fs::read_to_string(project.join("canivete.toml")).unwrap();
    let declared = "\n[[worker]]\nname = \"batimento\"\nscript = \"workers/batimento.php\"\n";
    fs::write(project.join("canivete.toml"), config + declared).unwrap();

    let _server = Server::start(&canivete(), &project, &["serve"], port(PORT)).unwrap();

    wait_for(&project.join("storage/batimento.txt"), |time| time.parse::<u64>().is_ok());
}
