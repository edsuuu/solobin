//! Falha contida: erro, laço, prazo e thread presa não levam o servidor junto.

mod comum;

use std::net::SocketAddr;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use comum::{Response, Server, TempFolder, app, canivete, get, port};

const PORT: u16 = 4234;

fn serve(folder: &TempFolder) -> Server {
    Server::start(&canivete(), folder.path(), &["serve"], port(PORT)).unwrap()
}

fn assert_health(server: &mut Server, expected: &str) {
    let start = Instant::now();
    loop {
        let health = server.get("/healthz").text();
        if health.contains(expected) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "esperava {expected}, veio {health}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn in_background(address: SocketAddr, uri: &'static str) -> JoinHandle<Response> {
    thread::spawn(move || get(address, uri))
}

#[test]
fn failure_stays_in_its_request() {
    let folder = app("nucleo", "[server]\nworkers = 1\n");
    let mut server = serve(&folder);
    let pid = server.pid();

    for uri in ["/excecao", "/inexistente", "/sair", "/memoria", "/recursao"] {
        assert_eq!(server.get(uri).status, 500, "{uri}");
        assert_eq!(server.get("/").text(), "ok", "depois de {uri}");
    }

    assert_eq!(server.pid(), pid);
}

#[test]
fn endless_loop_gets_504_and_the_worker_comes_back() {
    let folder = app("nucleo", "[server]\nworkers = 2\nrequest_timeout = 1\n");
    let mut server = serve(&folder);

    let start = Instant::now();
    let response = server.get("/laco");

    assert_eq!(response.status, 504, "{}", response.text());
    assert!((Duration::from_secs(1)..Duration::from_secs(2)).contains(&start.elapsed()), "{:?}", start.elapsed());
    assert_eq!(server.get("/").text(), "ok");
    assert_health(&mut server, r#""threads":2,"busy":0,"stuck":0,"#);
}

/// O pedido que termina junto do prazo pode levar 200 ou 504; o seguinte nunca paga por ele.
#[test]
fn request_ending_at_the_deadline_does_not_hurt_the_next_one() {
    let folder = app("nucleo", "[server]\nworkers = 1\nrequest_timeout = 0.2\n");
    let mut server = serve(&folder);
    let mut seen = [0, 0];

    for round in 0..200_u64 {
        // De 195 a 205 ms, em passos de meio milissegundo.
        let micros = 195_000 + (round % 21) * 500;
        let status = server.get(&format!("/ocupado/{micros}")).status;
        assert!(matches!(status, 200 | 504), "rodada {round}: {status}");
        seen[usize::from(status == 504)] += 1;
        assert_eq!(server.get("/").status, 200, "rodada {round}");
    }

    assert!(seen[0] > 0 && seen[1] > 0, "a janela não cruzou o prazo: {seen:?}");
    assert_health(&mut server, r#""threads":1,"busy":0,"stuck":0,"#);
}

#[test]
fn stuck_workers_never_exceed_twice_the_configured_number() {
    let folder = app("nucleo", "[server]\nworkers = 2\nrequest_timeout = 0.3\n");
    let mut server = serve(&folder);
    let address = server.address();

    let first: Vec<_> = (0..2).map(|_| in_background(address, "/preso/5")).collect();
    for response in first {
        assert_eq!(response.join().unwrap().status, 504);
    }
    assert_health(&mut server, r#""threads":4,"busy":2,"stuck":2,"#);
    assert_eq!(server.get("/").text(), "ok", "as substitutas atendem");

    let second: Vec<_> = (0..2).map(|_| in_background(address, "/preso/5")).collect();
    for response in second {
        assert_eq!(response.join().unwrap().status, 504);
    }
    assert_health(&mut server, r#""threads":4,"busy":4,"stuck":4,"#);

    let start = Instant::now();
    let refused = server.get("/");
    assert_eq!(refused.status, 503);
    assert!(refused.head.contains("retry-after: 1"), "{}", refused.head);
    assert!(start.elapsed() < Duration::from_millis(200), "{:?}", start.elapsed());
    assert_eq!(server.get("/healthz").status, 503);

    // As chamadas voltam e o pool retorna ao tamanho configurado.
    assert_health(&mut server, r#""threads":2,"busy":0,"stuck":0,"#);
    assert_eq!(server.get("/").text(), "ok");
}

/// Escrever no log falha em todos os pontos, e nada além do log se perde.
#[test]
fn closed_log_does_not_take_down_requests_or_the_pool() {
    let folder = app("nucleo", "[server]\nworkers = 1\nrequest_timeout = 0.5\n");
    let routes = folder.path().join("routes/web.php");
    // Saída na subida vai para o log.
    let printing = std::fs::read_to_string(&routes).unwrap() + "echo 'subindo';\n";
    std::fs::write(&routes, printing).unwrap();
    let mut server = Server::start_without_log(&canivete(), folder.path(), &["serve"], port(PORT)).unwrap();

    assert_eq!(server.get("/").text(), "ok");
    assert_eq!(server.get("/sair").status, 500);
    assert_eq!(server.get("/").text(), "ok", "depois de o worker reiniciar");

    // Uma thread presa e a substituta: o teto.
    for _ in 0..2 {
        assert_eq!(server.get("/preso/4").status, 504);
    }
    assert_health(&mut server, r#""threads":2,"busy":2,"stuck":2,"#);
    assert_health(&mut server, r#""threads":1,"busy":0,"stuck":0,"#);
    assert_eq!(server.get("/").text(), "ok");
}

#[test]
fn application_that_does_not_boot_answers_500_and_recovers() {
    let folder = app("nucleo", "[server]\nworkers = 2\n");
    let routes = folder.path().join("routes/web.php");
    let good = std::fs::read_to_string(&routes).unwrap();
    std::fs::write(&routes, "<?php throw new RuntimeException('segredo');").unwrap();
    let mut server = serve(&folder);

    for _ in 0..5 {
        let response = server.get("/");
        assert_eq!(response.status, 500);
        assert!(!response.text().contains("segredo"), "{}", response.text());
    }

    std::fs::write(&routes, good).unwrap();
    let start = Instant::now();
    while server.get("/").status != 200 {
        assert!(start.elapsed() < Duration::from_secs(12), "não voltou");
        thread::sleep(Duration::from_millis(100));
    }
}
