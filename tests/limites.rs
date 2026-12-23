//! Limites de entrada: tamanho do corpo e cabeçalhos lentos.

mod comum;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use comum::{Server, TempFolder, app, canivete, port};

const PORT: u16 = 4235;
const MULTIPART: &str = "Content-Type: multipart/form-data; boundary=corte";

fn serve(folder: &TempFolder) -> Server {
    Server::start(&canivete(), folder.path(), &["serve"], port(PORT)).unwrap()
}

fn multipart(content: &[u8]) -> Vec<u8> {
    let head = "--corte\r\nContent-Disposition: form-data; name=\"campo\"\r\n\r\nola\r\n--corte\r\n\
        Content-Disposition: form-data; name=\"arquivo\"; filename=\"dados.bin\"\r\n\r\n";

    [head.as_bytes(), content, b"\r\n--corte--\r\n"].concat()
}

#[test]
fn upload_within_the_limit_arrives_whole_and_above_it_gets_413() {
    let folder = app("nucleo", "[server]\nworkers = 1\nmax_body_mb = 50\n");
    let mut server = serve(&folder);
    let content: Vec<u8> = (0..20 << 20).map(|index: usize| (index * 31 + index / 251) as u8).collect();
    let sum: String = Sha256::digest(&content).iter().map(|byte| format!("{byte:02x}")).collect();

    let response = server.send("POST", "/upload", &[MULTIPART], &multipart(&content));
    assert_eq!(response.text(), format!(r#"[0,{},"{sum}","ola"]"#, content.len()));

    // O corpo vai inteiro: quem envia sem esperar também precisa receber o 413, não uma conexão cortada.
    let response = server.send("POST", "/upload", &[MULTIPART], &multipart(&vec![0; 51 << 20]));
    assert_eq!(response.status, 413, "{}", response.text());
    assert_eq!(server.get("/envios").text(), "1", "o PHP não foi acordado");
}

#[test]
fn slow_headers_close_the_connection() {
    let folder = app("nucleo", "[server]\nworkers = 1\nheader_timeout = 1\n");
    let mut server = serve(&folder);

    let start = Instant::now();
    let mut stream = TcpStream::connect(server.address()).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    stream.write_all(b"GET / HTTP/1.1\r\nHost: teste\r\nX-Lento: ").unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();

    assert!((Duration::from_secs(1)..Duration::from_secs(2)).contains(&start.elapsed()), "{:?}", start.elapsed());
    assert!(!answer.starts_with(b"HTTP/1.1 200"), "{}", String::from_utf8_lossy(&answer));
    assert_eq!(server.get("/").text(), "ok");
}
