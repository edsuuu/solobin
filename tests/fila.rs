//! Fila cheia: todo pedido recebe resposta, e quem não coube recebe 503.

mod comum;

use std::thread;

use comum::{Response, Server, TempFolder, app, canivete, get, port};

const PORT: u16 = 4235;

fn serve(folder: &TempFolder) -> Server {
    Server::start(&canivete(), folder.path(), &["serve"], port(PORT)).unwrap()
}

fn together(server: &Server, count: usize, uri: &'static str) -> Vec<Response> {
    let address = server.address();
    let requests: Vec<_> = (0..count).map(|_| thread::spawn(move || get(address, uri))).collect();

    requests.into_iter().map(|request| request.join().unwrap()).collect()
}

#[test]
fn full_queue_refuses_with_503_and_answers_everyone() {
    let folder = app("nucleo", "[server]\nworkers = 1\nqueue = 2\n");
    let mut server = serve(&folder);
    server.get("/");

    let responses = together(&server, 10, "/dormir/300");

    let answered = responses.iter().filter(|response| response.status == 200).count();
    let refused: Vec<_> = responses.iter().filter(|response| response.status == 503).collect();
    assert_eq!((answered, refused.len()), (3, 7), "um rodando, dois na fila");
    for response in refused {
        assert!(response.head.contains("retry-after: 1"), "{}", response.head);
    }
    assert_eq!(server.get("/").text(), "ok");
}

#[test]
fn waiting_in_the_queue_also_has_a_deadline() {
    let folder = app("nucleo", "[server]\nworkers = 1\nrequest_timeout = 1\n");
    let mut server = serve(&folder);
    server.get("/");

    let responses = together(&server, 3, "/dormir/700");

    let mut statuses: Vec<_> = responses.iter().map(|response| response.status).collect();
    statuses.sort_unstable();
    // O prazo conta de quando a thread pega o pedido: o segundo, que esperou 700 ms, ainda tem o dele.
    assert_eq!(statuses, [200, 200, 504], "o terceiro vence na fila");
    assert_eq!(server.get("/").text(), "ok");
}
