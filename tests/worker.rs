//! Worker persistente: quantas vezes a aplicação sobe, `/healthz` e encerramento.

mod comum;

use std::net::TcpStream;
use std::thread;
use std::time::Duration;

use comum::{KeepAlive, Server, TempFolder, app, canivete, get, port};

const PORT: u16 = 4233;

fn serve(folder: &TempFolder) -> Server {
    Server::start(&canivete(), folder.path(), &["serve"], port(PORT)).unwrap()
}

#[test]
fn without_recycling_each_worker_boots_once() {
    let folder = app("nucleo", "[server]\nworkers = 4\nmax_requests = 0\n");
    let mut server = serve(&folder);
    let address = server.address();

    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let mut connection = KeepAlive::open(address);
                for _ in 0..1250 {
                    assert_eq!(connection.get("/").text(), "ok");
                }
            });
        }
    });

    assert_eq!(server.get("/subidas").text(), "4");
}

#[test]
fn worker_is_recycled_after_max_requests() {
    let folder = app("nucleo", "[server]\nworkers = 1\nmax_requests = 100\n");
    let mut server = serve(&folder);
    let mut connection = KeepAlive::open(server.address());

    for index in 0..999 {
        assert_eq!(connection.get("/").status, 200, "pedido {index}");
    }

    assert_eq!(server.get("/subidas").text(), "10", "o pedido 1.000 ainda roda na décima subida");
}

#[test]
fn healthz_tells_the_state_of_the_workers() {
    let folder = app("nucleo", "[server]\nworkers = 2\n");
    let mut server = serve(&folder);
    server.get("/");

    let health = server.get("/healthz");

    assert_eq!(health.status, 200);
    assert!(health.head.contains("content-type: application/json"), "{}", health.head);
    assert!(health.text().starts_with(r#"{"threads":2,"busy":0,"stuck":0,"boots":"#), "{}", health.text());
}

#[test]
fn stop_signal_lets_the_request_finish_and_exits_with_zero() {
    for signal in ["TERM", "INT"] {
        let folder = app("nucleo", "[server]\nworkers = 1\nshutdown_timeout = 5\n");
        let mut server = serve(&folder);
        let address = server.address();
        // Conexões paradas não seguram o encerramento: uma já atendida e uma sem pedido.
        let mut served = KeepAlive::open(address);
        served.get("/");
        let _silent = TcpStream::connect(address).unwrap();
        let slow = thread::spawn(move || get(address, "/dormir/1000"));
        thread::sleep(Duration::from_millis(300));

        server.signal(signal);
        thread::sleep(Duration::from_millis(100));
        assert!(TcpStream::connect(address).is_err(), "{signal}: ainda aceita conexão");

        assert_eq!(slow.join().unwrap().text(), "acordou", "{signal}");
        assert_eq!(server.wait(Duration::from_secs(8)).code(), Some(0), "{signal}");
    }
}

#[test]
fn request_that_outlives_the_shutdown_timeout_ends_with_one() {
    let folder = app("nucleo", "[server]\nworkers = 1\nshutdown_timeout = 0.5\n");
    let mut server = serve(&folder);
    let address = server.address();
    let _stuck = thread::spawn(move || TcpStream::connect(address).map(|_| get(address, "/preso/6")));
    thread::sleep(Duration::from_millis(300));

    server.signal("TERM");

    assert_eq!(server.wait(Duration::from_secs(4)).code(), Some(1));
}
