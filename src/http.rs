//! HTTP/1.1 na frente do pool: limites, `public/`, prazo e encerramento. Corpo e resposta da
//! aplicação vão inteiros em memória.

use std::convert::Infallible;
use std::ffi::OsStr;
use std::future::{Future, poll_fn};
use std::io;
use std::net::SocketAddr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::{Duration, Instant};

use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use hyper::body::{Body as _, Bytes, Incoming};
use hyper::header::{self, HeaderMap, HeaderName, HeaderValue};
use hyper::http::request::Parts;
use hyper::http::uri::PathAndQuery;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::oneshot;
use tower_http::services::ServeFile;

use crate::config::ServerConfig;
use crate::pool::{Job, Outcome, Pool, Reply, Stats};
use crate::{Result, log};

const ACCEPT_RETRY: Duration = Duration::from_millis(50);
const DISCARD_TIME: Duration = Duration::from_secs(30);
/// Silêncio depois do qual um corpo recusado deixa de ser esperado.
const DISCARD_IDLE: Duration = Duration::from_secs(2);
/// Teto do que é lido e jogado fora de um corpo recusado.
const DISCARD_AT_LEAST: usize = 64 * 1024 * 1024;
/// Caminho reservado: o estado das threads, para quem monitora.
const HEALTH: &str = "/healthz";

type Body = UnsyncBoxBody<Bytes, io::Error>;

/// De onde saem os arquivos entregues sem passar pela aplicação.
pub struct Folders {
    pub public: PathBuf,
    /// O que o Laravel publica em `/storage`, no lugar do link `public/storage`.
    pub uploads: Option<PathBuf>,
}

struct Shared {
    pool: Pool,
    folders: Folders,
    max_body: usize,
    /// Quanto tempo um corpo recusado ainda pode chegar.
    discard_time: Duration,
}

/// As duas pontas de uma conexão.
#[derive(Clone, Copy)]
struct Peers {
    local: Option<SocketAddr>,
    remote: SocketAddr,
}

/// Passa a escutar SIGTERM e SIGINT na hora; o futuro termina no primeiro que chegar.
pub fn stop_signal() -> io::Result<impl Future<Output = ()>> {
    let mut signals = [signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?];

    Ok(poll_fn(move |context| {
        if signals.iter_mut().any(|signal| signal.poll_recv(context).is_ready()) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }))
}

/// Atende até `stop`. Depois para de aceitar e espera os pedidos em andamento por até
/// `shutdown_timeout`; o que passar disso é erro.
pub async fn serve(
    listener: TcpListener,
    pool: Pool,
    folders: Folders,
    config: &ServerConfig,
    stop: impl Future<Output = ()>,
) -> Result<()> {
    let discard_time = config.request_timeout().unwrap_or(DISCARD_TIME);
    let shared = Arc::new(Shared { pool, folders, max_body: config.max_body(), discard_time });
    let mut builder = http1::Builder::new();
    builder.timer(TokioTimer::new()).header_read_timeout(config.header_timeout());
    let graceful = GracefulShutdown::new();
    let mut stop = pin!(stop);
    loop {
        let accepted = poll_fn(|context| {
            if stop.as_mut().poll(context).is_ready() {
                return Poll::Ready(None);
            }
            listener.poll_accept(context).map(Some)
        });
        let Some(accepted) = accepted.await else {
            break;
        };
        let (stream, remote) = match accepted {
            Ok(accepted) => accepted,
            Err(error) => {
                log::line(format_args!("canivete: conexão não aceita: {error}"));
                tokio::time::sleep(ACCEPT_RETRY).await;
                continue;
            }
        };
        let peers = Peers { local: stream.local_addr().ok(), remote };
        let shared = Arc::clone(&shared);
        let service = service_fn(move |request| handle(request, peers, Arc::clone(&shared)));
        let connection = graceful.watch(builder.serve_connection(TokioIo::new(stream), service));
        tokio::spawn(async move {
            // O erro aqui é do cliente (conexão cortada, HTTP inválido) e o hyper já respondeu se podia.
            let _ = connection.await;
        });
    }
    drop(listener);

    let deadline = Instant::now() + config.shutdown_timeout;
    let open = tokio::time::timeout(config.shutdown_timeout, graceful.shutdown()).await.is_err();
    let running = shared.pool.shutdown(deadline.saturating_duration_since(Instant::now()));
    if open || running > 0 {
        return Err(format!(
            "o prazo de encerramento (shutdown_timeout) acabou com {running} thread(s) do PHP ainda ocupadas"
        )
        .into());
    }

    Ok(())
}

async fn handle(
    request: Request<Incoming>,
    peers: Peers,
    shared: Arc<Shared>,
) -> std::result::Result<Response<Body>, Infallible> {
    let (parts, mut body) = request.into_parts();
    let reading = matches!(parts.method, Method::GET | Method::HEAD);
    let path = parts.uri.path();
    if reading && path == HEALTH {
        return Ok(health(&shared.pool.stats()));
    }
    match target(&shared.folders, path) {
        Target::Forbidden => return Ok(message(StatusCode::NOT_FOUND, "Página não encontrada")),
        Target::File(file) if reading => return Ok(static_file(&file, parts).await),
        Target::File(_) | Target::Application => {}
    }

    let declared_too_large = body.size_hint().lower() > shared.max_body as u64;
    let received =
        if declared_too_large { None } else { Some(Limited::new(&mut body, shared.max_body).collect().await) };
    let body = match received {
        Some(Ok(received)) => received.to_bytes().into(),
        Some(Err(error)) if !error.is::<LengthLimitError>() => {
            return Ok(message(StatusCode::BAD_REQUEST, "Corpo incompleto"));
        }
        None | Some(Err(_)) => {
            // Quem pediu `100-continue` ainda não enviou o corpo e vai ler a recusa antes de enviar.
            if !parts.headers.contains_key(header::EXPECT) {
                discard(body, shared.max_body.saturating_mul(2).max(DISCARD_AT_LEAST), shared.discard_time);
            }
            return Ok(message(StatusCode::PAYLOAD_TOO_LARGE, "Corpo grande demais"));
        }
    };

    let job = Job {
        method: parts.method.to_string(),
        uri: parts.uri.path_and_query().map_or("/", PathAndQuery::as_str).to_owned(),
        protocol: format!("{:?}", parts.version),
        local: peers.local,
        remote: Some(peers.remote),
        headers: join_headers(&parts.headers),
        body,
        deadline: None,
    };
    let (sender, receiver) = oneshot::channel();
    let submitted = shared.pool.submit(job, move |outcome| {
        // Cliente que desconectou não espera mais a resposta.
        let _ = sender.send(outcome);
    });
    if submitted.is_err() {
        return Ok(busy());
    }

    Ok(match receiver.await {
        Ok(Outcome::Done(reply)) => into_response(reply),
        Ok(Outcome::TimedOut) => {
            log::line(format_args!("canivete: 504 em {} {}: passou de request_timeout", parts.method, parts.uri));
            message(StatusCode::GATEWAY_TIMEOUT, "Tempo esgotado")
        }
        Ok(Outcome::Busy) => busy(),
        Ok(Outcome::Failed) | Err(_) => message(StatusCode::INTERNAL_SERVER_ERROR, "Erro interno"),
    })
}

/// Fechar a conexão com o envio pela metade faz o cliente receber um corte no lugar do 413: o resto
/// é lido e jogado fora, até um teto de bytes e de tempo, ou até o cliente parar de enviar.
fn discard(mut body: Incoming, limit: usize, time: Duration) {
    let drain = async move {
        let mut left = limit;
        while let Ok(Some(Ok(frame))) = tokio::time::timeout(DISCARD_IDLE, body.frame()).await {
            let Some(rest) = left.checked_sub(frame.data_ref().map_or(0, Bytes::len)) else {
                return;
            };
            left = rest;
        }
    };
    // Estourar o tempo só quer dizer que a conexão fecha.
    tokio::spawn(tokio::time::timeout(time, drain));
}

/// O que um caminho pede.
#[derive(Debug, PartialEq)]
enum Target {
    /// Não é arquivo: rota da aplicação.
    Application,
    /// Arquivo que pode ser entregue.
    File(PathBuf),
    /// Script, arquivo oculto ou fora da pasta: 404 sem entregar nem executar.
    Forbidden,
}

fn target(folders: &Folders, uri_path: &str) -> Target {
    let mut relative = PathBuf::new();
    let mut last: &[u8] = b"";
    let decoded = percent_decode(uri_path);
    for segment in decoded.split(|byte| *byte == b'/') {
        match segment {
            b"" | b"." => {}
            b".." => return Target::Forbidden,
            _ => {
                relative.push(OsStr::from_bytes(segment));
                last = segment;
            }
        }
    }
    if decoded.contains(&0) || is_php(last) {
        return Target::Forbidden;
    }
    if let (Some(uploads), Ok(rest)) = (&folders.uploads, relative.strip_prefix("storage")) {
        let found = find(uploads, rest);
        if found != Target::Application {
            return found;
        }
    }

    find(&folders.public, &relative)
}

/// O caminho canônico é conferido, então um link simbólico não leva para fora de `folder` nem
/// disfarça um arquivo proibido.
// ponytail: consulta o disco dentro da thread de rede; são duas chamadas rápidas por pedido.
fn find(folder: &Path, relative: &Path) -> Target {
    let file = folder.join(relative);
    if !file.is_file() {
        return Target::Application;
    }
    let (Ok(folder), Ok(file)) = (folder.canonicalize(), file.canonicalize()) else {
        return Target::Forbidden;
    };
    let Ok(inside) = file.strip_prefix(&folder) else {
        return Target::Forbidden;
    };
    let hidden = inside.iter().any(|segment| segment.as_bytes().starts_with(b"."));
    if hidden || is_php(inside.as_os_str().as_bytes()) {
        return Target::Forbidden;
    }

    Target::File(file)
}

/// Sem diferenciar maiúsculas: o sistema de arquivos do macOS também não diferencia.
fn is_php(path: &[u8]) -> bool {
    path.len() >= 4 && path[path.len() - 4..].eq_ignore_ascii_case(b".php")
}

/// `%XX` vira o byte; o que não for isso fica como veio.
fn percent_decode(text: &str) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let escaped = match (first, tail) {
            (b'%', [high, low, ..]) if high.is_ascii_hexdigit() && low.is_ascii_hexdigit() => {
                let digit = |byte: u8| (byte as char).to_digit(16).unwrap_or_default() as u8;
                Some(digit(*high) * 16 + digit(*low))
            }
            _ => None,
        };
        decoded.push(escaped.unwrap_or(first));
        rest = if escaped.is_some() { &tail[2..] } else { tail };
    }

    decoded
}

/// Tipo pelo nome, `Range`, `HEAD` e `ETag` ficam com o `tower-http`.
///
/// O navegador guarda o arquivo, mas pergunta antes de usar: o nome é o mesmo de uma versão para a outra. Só o
/// `ETag` responde se mudou. A data não serve, porque voltar para um executável antigo traz arquivos mais velhos.
async fn static_file(file: &Path, mut parts: Parts) -> Response<Body> {
    parts.headers.remove(header::IF_MODIFIED_SINCE);
    match ServeFile::new(file).try_call(Request::from_parts(parts, ())).await {
        Ok(mut response) => {
            response.headers_mut().remove(header::LAST_MODIFIED);
            response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));

            response.map(BodyExt::boxed_unsync)
        }
        Err(error) => {
            log::line(format_args!("canivete: não consegui ler {}: {error}", file.display()));
            message(StatusCode::INTERNAL_SERVER_ERROR, "Erro interno")
        }
    }
}

fn health(stats: &Stats) -> Response<Body> {
    let Stats { threads, busy, stuck, boots, ready } = stats;
    let status = if *ready { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    let body = format!(r#"{{"threads":{threads},"busy":{busy},"stuck":{stuck},"boots":{boots}}}"#);
    let mut response = Response::new(full(body));
    *response.status_mut() = status;
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));

    response
}

/// O PHP guarda um valor por nome: cabeçalho repetido chega junto, como manda a RFC 9110.
fn join_headers(headers: &HeaderMap) -> Vec<(String, Vec<u8>)> {
    let mut joined = Vec::with_capacity(headers.keys_len());
    for name in headers.keys() {
        let separator: &[u8] = if name == header::COOKIE { b"; " } else { b", " };
        let values: Vec<_> = headers.get_all(name).iter().map(HeaderValue::as_bytes).collect();
        joined.push((name.to_string(), values.join(separator)));
    }

    joined
}

fn into_response(reply: Reply) -> Response<Body> {
    let Ok(status) = StatusCode::from_u16(reply.status) else {
        log::line(format_args!("canivete: a aplicação devolveu o status inválido {}", reply.status));
        return message(StatusCode::INTERNAL_SERVER_ERROR, "Erro interno");
    };
    let mut response = Response::new(full(reply.body));
    *response.status_mut() = status;
    for (name, value) in reply.headers {
        let (Ok(name), Ok(value)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_bytes(&value)) else {
            log::line(format_args!("canivete: cabeçalho inválido descartado: {name}"));
            continue;
        };
        // O tamanho e a conexão são do servidor: um valor errado da aplicação corromperia a resposta.
        if [header::CONTENT_LENGTH, header::TRANSFER_ENCODING, header::CONNECTION].contains(&name) {
            continue;
        }
        response.headers_mut().append(name, value);
    }

    response
}

fn full(body: impl Into<Bytes>) -> Body {
    Full::new(body.into()).map_err(|never| match never {}).boxed_unsync()
}

fn message(status: StatusCode, text: &'static str) -> Response<Body> {
    let mut response = Response::new(full(text));
    *response.status_mut() = status;
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));

    response
}

fn busy() -> Response<Body> {
    let mut response = message(StatusCode::SERVICE_UNAVAILABLE, "Servidor ocupado");
    response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("1"));

    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_sequences_become_bytes_and_the_rest_stays() {
        for (text, bytes) in
            [("/a%20b", &b"/a b"[..]), ("/%2e%2E/x", b"/../x"), ("/100%", b"/100%"), ("/%+f%zz%4", b"/%+f%zz%4")]
        {
            assert_eq!(percent_decode(text), bytes, "{text}");
        }
    }

    #[test]
    fn scripts_and_parent_folders_are_forbidden_even_when_missing() {
        let folders = Folders { public: "/nao-existe".into(), uploads: Some("/nem-esta".into()) };
        for path in ["/a.php", "/A.PhP", "/a%2ephp", "/a.php/", "/storage/a.php", "/../a", "/b/%2e%2e/a", "/a%00"] {
            assert_eq!(target(&folders, path), Target::Forbidden, "{path}");
        }
        for path in ["/", "/usuarios/ana", "/.well-known/x", "/a.phpx", "/php", "/storage/a"] {
            assert_eq!(target(&folders, path), Target::Application, "{path}");
        }
    }
}
