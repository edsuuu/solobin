//! Servidor de teste. Falha, em vez de passar, se a porta for de outro processo ou se o filho morrer.
#![allow(dead_code, reason = "cada arquivo de teste usa uma parte")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output};
use std::thread;
use std::time::{Duration, Instant};

const START_LIMIT: Duration = Duration::from_secs(20);

pub fn canivete() -> PathBuf {
    env!("CARGO_BIN_EXE_canivete").into()
}

/// Porta fixa do arquivo de teste, ou a de CANIVETE_TEST_PORT.
pub fn port(default: u16) -> u16 {
    std::env::var("CANIVETE_TEST_PORT").map_or(default, |port| port.parse().unwrap())
}

/// Pasta criada com `mktemp -d` e apagada no fim.
pub struct TempFolder(PathBuf);

impl TempFolder {
    pub fn new() -> TempFolder {
        let base = Path::new("/private/tmp");
        let base = if base.is_dir() { base } else { Path::new("/tmp") };
        let output = Command::new("mktemp").arg("-d").arg(base.join("canivete-XXXXXX")).output().unwrap();
        assert!(output.status.success());

        TempFolder(String::from_utf8(output.stdout).unwrap().trim().into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Comando com ambiente vazio e cache temporário: nada vem nem vai para a pasta pessoal.
pub fn command(executable: &Path, folder: &Path, cache: &TempFolder) -> Command {
    let mut command = Command::new(executable);
    command.current_dir(folder).env_clear().env("CANIVETE_CACHE", cache.path());

    command
}

/// Cópia de `tests/apps/<name>` em pasta temporária, com o `canivete.toml` dado.
pub fn app(name: &str, config: &str) -> TempFolder {
    let folder = TempFolder::new();
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/apps").join(name), folder.path());
    fs::write(folder.path().join("canivete.toml"), config).unwrap();

    folder
}

pub fn copy(source: &Path, target: &Path) {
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

pub fn text(output: &Output) -> String {
    [&output.stdout[..], &output.stderr[..]].map(String::from_utf8_lossy).concat()
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    /// Em minúsculas, para conferir cabeçalhos sem depender de como foram escritos.
    pub head: String,
    /// `nome=valor` de cada `Set-Cookie`, como veio.
    pub cookies: Vec<String>,
    pub body: Vec<u8>,
}

pub struct Server {
    child: Child,
    address: SocketAddr,
    _cache: TempFolder,
}

impl Server {
    /// `arguments` vem antes de `--port`; vazio para o executável empacotado.
    pub fn start(executable: &Path, folder: &Path, arguments: &[&str], port: u16) -> Result<Server, String> {
        Server::start_with(executable, folder, arguments, port, &[])
    }

    pub fn start_with(
        executable: &Path,
        folder: &Path,
        arguments: &[&str],
        port: u16,
        variables: &[(&str, &str)],
    ) -> Result<Server, String> {
        Server::launch(executable, folder, port, |command| {
            command.envs(variables.iter().copied()).args(arguments);
        })
    }

    /// Saída e log num pipe sem leitor, como `canivete serve 2>&1 | tee log` depois que o `tee` sai.
    pub fn start_without_log(
        executable: &Path,
        folder: &Path,
        arguments: &[&str],
        port: u16,
    ) -> Result<Server, String> {
        let (reader, writer) = std::io::pipe().map_err(|error| error.to_string())?;
        drop(reader);
        let output = writer.try_clone().map_err(|error| error.to_string())?;

        Server::launch(executable, folder, port, |command| {
            command.args(arguments).stdout(output).stderr(writer);
        })
    }

    fn launch(
        executable: &Path,
        folder: &Path,
        port: u16,
        prepare: impl FnOnce(&mut Command),
    ) -> Result<Server, String> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        if TcpStream::connect(address).is_ok() {
            return Err(format!("a porta {port} já está ocupada"));
        }

        let cache = TempFolder::new();
        let mut command = command(executable, folder, &cache);
        prepare(&mut command);
        let child = command.args(["--port", &port.to_string()]).spawn().map_err(|error| error.to_string())?;
        let mut server = Server { child, address, _cache: cache };
        let start = Instant::now();
        while TcpStream::connect(address).is_err() {
            server.check_alive()?;
            if start.elapsed() > START_LIMIT {
                return Err(format!("o servidor não abriu a porta {port} a tempo"));
            }
            thread::sleep(Duration::from_millis(20));
        }
        // Um processo que não conseguiu a porta ainda pode estar terminando.
        thread::sleep(Duration::from_millis(100));
        server.check_alive()?;

        Ok(server)
    }

    fn check_alive(&mut self) -> Result<(), String> {
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            other => Err(format!("o servidor terminou: {other:?}")),
        }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn get(&mut self, uri: &str) -> Response {
        self.send("GET", uri, &[], b"")
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Uma conexão por pedido, sem biblioteca. Confere que o filho está vivo antes e depois.
    pub fn send(&mut self, method: &str, uri: &str, headers: &[&str], body: &[u8]) -> Response {
        self.check_alive().unwrap();
        let response = exchange(self.address, method, uri, headers, body);
        self.check_alive().unwrap();

        response
    }

    /// Manda um sinal ao servidor, pelo PID.
    pub fn signal(&self, name: &str) {
        let status = Command::new("kill").args([format!("-{name}"), self.pid().to_string()]).status().unwrap();
        assert!(status.success());
    }

    /// Espera o servidor terminar sozinho.
    pub fn wait(&mut self, limit: Duration) -> ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(start.elapsed() < limit, "o servidor não terminou em {limit:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// `Content-Length` em `headers` substitui o calculado, para anunciar um corpo que não será enviado.
pub fn exchange(address: SocketAddr, method: &str, uri: &str, headers: &[&str], body: &[u8]) -> Response {
    let mut request = format!("{method} {uri} HTTP/1.1\r\nHost: teste\r\nConnection: close\r\n");
    for header in headers {
        request += &format!("{header}\r\n");
    }
    if !headers.iter().any(|header| header.starts_with("Content-Length:")) {
        request += &format!("Content-Length: {}\r\n", body.len());
    }
    request += "\r\n";

    let mut stream = connect(address);
    stream.write_all(request.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();

    let split = raw.windows(4).position(|bytes| bytes == b"\r\n\r\n").expect("resposta sem cabeçalho");

    Response::parse(&raw[..split], raw[split + 4..].to_vec())
}

pub fn get(address: SocketAddr, uri: &str) -> Response {
    exchange(address, "GET", uri, &[], b"")
}

fn connect(address: SocketAddr) -> TcpStream {
    let stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(START_LIMIT)).unwrap();

    stream
}

/// Conexão que fica aberta entre pedidos, para milhares deles não esgotarem as portas do sistema.
pub struct KeepAlive(BufReader<TcpStream>);

impl KeepAlive {
    pub fn open(address: SocketAddr) -> KeepAlive {
        KeepAlive(BufReader::new(connect(address)))
    }

    pub fn get(&mut self, uri: &str) -> Response {
        self.0.get_mut().write_all(format!("GET {uri} HTTP/1.1\r\nHost: teste\r\n\r\n").as_bytes()).unwrap();
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(self.0.read_line(&mut head).unwrap(), 0, "a conexão fechou: {head}");
        }
        let length = head.to_lowercase().lines().find_map(|line| line.strip_prefix("content-length: ")?.parse().ok());
        let mut body = vec![0; length.expect("resposta sem content-length")];
        self.0.read_exact(&mut body).unwrap();

        Response::parse(head.trim_end().as_bytes(), body)
    }
}

impl Response {
    fn parse(head: &[u8], body: Vec<u8>) -> Response {
        let head = String::from_utf8(head.to_vec()).unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();

        let cookies = head
            .lines()
            .filter_map(|line| line.split_once(": ").filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie")))
            .map(|(_, value)| value.split(';').next().unwrap_or_default().to_owned())
            .collect();

        Response { status, head: head.to_lowercase(), cookies, body }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
