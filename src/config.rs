//! `canivete.toml`, com padrões. Chave desconhecida é erro.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr};
use std::num::{NonZeroU32, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer};

use crate::Result;
use crate::bundle::is_inside;

const ROUTES: &str = "routes/web.php";
const FRONT_CONTROLLER: &str = "public/index.php";
const LONGEST_TIMEOUT: u64 = 365 * 24 * 60 * 60;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    mode: Option<Mode>,
    pub server: ServerConfig,
    php: PhpConfig,
    pub tasks: TasksConfig,
    #[serde(rename = "worker")]
    pub background: Vec<BackgroundWorker>,
    pub build: BuildConfig,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BuildConfig {
    /// Arquivos e pastas a mais que ficam fora do executável, a partir da raiz do projeto.
    #[serde(deserialize_with = "project_paths")]
    pub exclude: Vec<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct TasksConfig {
    /// 0 = uma por núcleo.
    pub threads: usize,
}

/// `[[worker]]`: script que o runtime mantém rodando.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundWorker {
    pub name: String,
    pub script: PathBuf,
    #[serde(default = "one")]
    pub threads: NonZeroUsize,
}

fn one() -> NonZeroUsize {
    NonZeroUsize::MIN
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// `routes/web.php` sobe uma vez por thread.
    Worker,
    /// `public/index.php` roda do zero a cada pedido.
    Classic,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ServerConfig {
    pub listen: SocketAddr,
    /// 0 = um por núcleo.
    pub workers: usize,
    pub queue: usize,
    /// 0 = sem reciclagem.
    pub max_requests: u32,
    #[serde(deserialize_with = "seconds")]
    request_timeout: Duration,
    #[serde(deserialize_with = "seconds")]
    header_timeout: Duration,
    #[serde(deserialize_with = "seconds")]
    pub shutdown_timeout: Duration,
    max_body_mb: NonZeroU32,
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            listen: (Ipv4Addr::LOCALHOST, 8000).into(),
            workers: 0,
            queue: 128,
            max_requests: 500,
            request_timeout: Duration::from_secs(30),
            header_timeout: Duration::from_secs(10),
            shutdown_timeout: Duration::from_secs(10),
            max_body_mb: const { NonZeroU32::new(8).unwrap() },
        }
    }
}

impl ServerConfig {
    pub fn max_body(&self) -> usize {
        self.max_body_mb.get() as usize * 1024 * 1024
    }

    /// `None` quando o arquivo pede 0: sem prazo.
    pub fn request_timeout(&self) -> Option<Duration> {
        Some(self.request_timeout).filter(|limit| !limit.is_zero())
    }

    pub fn header_timeout(&self) -> Option<Duration> {
        Some(self.header_timeout).filter(|limit| !limit.is_zero())
    }
}

/// Segundos, com fração.
fn seconds<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Duration, D::Error> {
    let value = f64::deserialize(deserializer)?;

    Duration::try_from_secs_f64(value)
        .ok()
        .filter(|limit| limit.as_secs() <= LONGEST_TIMEOUT)
        .ok_or_else(|| D::Error::custom("o prazo é em segundos, de 0 (sem prazo) até um ano"))
}

/// Um padrão com `*` ou um caminho de fora não excluiria nada, e o arquivo iria junto sem aviso.
fn project_paths<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Vec<PathBuf>, D::Error> {
    let paths = Vec::<PathBuf>::deserialize(deserializer)?;
    if let Some(path) = paths.iter().find(|path| !is_inside(path) || path.to_string_lossy().contains('*')) {
        return Err(D::Error::custom(format!(
            "{} não é aceito em exclude: use o caminho de um arquivo ou pasta do projeto, sem * nem ..",
            path.display()
        )));
    }

    Ok(paths)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct PhpConfig {
    memory_limit: String,
    ini: BTreeMap<String, String>,
}

impl Default for PhpConfig {
    fn default() -> Self {
        PhpConfig { memory_limit: "128M".into(), ini: BTreeMap::new() }
    }
}

impl Config {
    pub fn load(root: &Path) -> Result<Config> {
        let path = root.join("canivete.toml");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Config::default()),
            Err(error) => return Err(format!("não consegui ler {}: {error}", path.display()).into()),
        };

        toml::from_str(&text).map_err(|error| format!("{}: {error}", path.display()).into())
    }

    /// Sem `mode`, um `public/index.php` pede o modo clássico: o Laravel também tem `routes/web.php`.
    pub fn mode(&self, root: &Path) -> Result<Mode> {
        let classic = root.join(FRONT_CONTROLLER).is_file();
        let mode = self.mode.unwrap_or(if classic { Mode::Classic } else { Mode::Worker });
        let entry = match mode {
            Mode::Worker => ROUTES,
            Mode::Classic => FRONT_CONTROLLER,
        };
        if !root.join(entry).is_file() {
            return Err(format!("não achei {entry} em {}; rode na raiz do projeto", root.display()).into());
        }

        Ok(mode)
    }

    /// Diretivas do PHP, uma por linha. O que veio em `[php].ini` fica por último e vence.
    pub fn ini(&self) -> String {
        let limit = self.server.max_body_mb;
        let memory = &self.php.memory_limit;
        let mut ini = format!("post_max_size={limit}M\nupload_max_filesize={limit}M\nmemory_limit={memory}\n");
        for (name, value) in &self.php.ini {
            let _ = writeln!(ini, "{name}={value}");
        }

        ini
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> std::result::Result<Config, toml::de::Error> {
        toml::from_str(text)
    }

    #[test]
    fn every_key_of_the_file_is_read() {
        let config = parse(
            r#"mode = "worker"
[server]
listen = "0.0.0.0:80"
workers = 3
queue = 0
max_requests = 0
request_timeout = 0.5
header_timeout = 2
shutdown_timeout = 0
max_body_mb = 50
[php]
memory_limit = "64M"
ini = { "date.timezone" = "UTC" }
[tasks]
threads = 2
[[worker]]
name = "fila"
script = "workers/fila.php"
[build]
exclude = ["docs/", "notas.txt"]
"#,
        )
        .unwrap();

        let server = &config.server;
        assert_eq!((server.workers, server.queue, server.max_requests, server.max_body()), (3, 0, 0, 50 << 20));
        assert_eq!(server.request_timeout(), Some(Duration::from_millis(500)));
        assert_eq!(server.header_timeout(), Some(Duration::from_secs(2)));
        assert_eq!(server.shutdown_timeout, Duration::ZERO);
        assert_eq!((config.tasks.threads, config.background[0].threads.get()), (2, 1));
        assert_eq!(config.build.exclude, [Path::new("docs"), Path::new("notas.txt")]);
    }

    #[test]
    fn missing_file_keeps_the_defaults() {
        let server = Config::default().server;
        assert_eq!((server.queue, server.max_requests), (128, 500));
        assert_eq!(server.request_timeout(), Some(Duration::from_secs(30)));
        assert_eq!(server.header_timeout(), Some(Duration::from_secs(10)));
        assert_eq!(server.shutdown_timeout, Duration::from_secs(10));
    }

    #[test]
    fn unknown_key_and_impossible_value_say_what_is_wrong() {
        for (text, part) in [
            ("[server]\nworker = 1", "worker"),
            ("[tasks]\nthread = 1", "thread"),
            ("[server]\nrequest_timeout = -1", "em segundos"),
            ("[server]\nheader_timeout = nan", "em segundos"),
            ("[server]\nshutdown_timeout = 1e30", "em segundos"),
            ("[build]\nexclude = ['*.log']", "*.log não é aceito"),
            ("[build]\nexclude = ['../fora']", "../fora não é aceito"),
            ("[build]\nexclude = ['/etc']", "/etc não é aceito"),
        ] {
            let error = parse(text).unwrap_err().to_string();
            assert!(error.contains(part), "{text}: {error}");
        }
    }
}
