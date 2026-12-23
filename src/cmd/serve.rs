use std::cell::Cell;
use std::env;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use tokio::net::TcpListener;
use tokio::runtime::Builder;

use crate::config::{BackgroundWorker, Config, Mode};
use crate::http::Folders;
use crate::php::{Background, Classic, Engine, Site, Worker};
use crate::pool::{Pool, PoolConfig};
use crate::tasks::Tasks;
use crate::{Result, bundle, environment, http, log};

const NETWORK_THREADS: usize = 2;
const INI: &str = "display_errors=0\nlog_errors=1\n";
/// Erros na resposta e o opcache conferindo cada arquivo a cada vez.
const DEV_INI: &str = "display_errors=1\nlog_errors=1\nopcache.validate_timestamps=1\nopcache.revalidate_freq=0\n";

/// Serve a aplicação da pasta atual. A porta é aberta antes do PHP: ocupada, falha na hora.
pub fn run(port: Option<u16>, dev: bool) -> Result<()> {
    let root = env::current_dir()?;
    let mut config = Config::load(&root)?;
    let mode = config.mode(&root)?;
    if let Some(port) = port {
        config.server.listen.set_port(port);
    }
    let server = &config.server;
    let threads = or_cores(server.workers)?;
    let task_threads = or_cores(config.tasks.threads)?;
    let max_jobs = if dev { 1 } else { server.max_requests };
    let public = root.join("public");
    let framework = bundle::framework()?;
    let script = match mode {
        Mode::Worker => framework.join("worker.php"),
        Mode::Classic => public.join("index.php"),
    };
    let site = Arc::new(Site::new(&script, &public)?);
    let task_site = Arc::new(Site::new(&framework.join("task_worker.php"), &public)?);
    let background_sites = config
        .background
        .iter()
        .map(|worker| background_site(worker, mode, &root, &framework))
        .collect::<Result<Vec<_>>>()?;
    let limits = PoolConfig {
        threads,
        queue: server.queue,
        max_jobs,
        timeout: server.request_timeout(),
        lazy: false,
        max_stuck: threads,
    };

    let runtime = Builder::new_multi_thread().worker_threads(NETWORK_THREADS).enable_all().build()?;
    runtime.block_on(async {
        let listener = TcpListener::bind(server.listen)
            .await
            .map_err(|error| format!("não consegui abrir {}: {error}", server.listen))?;
        let ini = if dev { DEV_INI } else { INI };
        let engine = Engine::start(c"canivete", &format!("{ini}{}", config.ini()), dev)?;
        // `parallel()` é do framework, que o modo clássico não carrega.
        let tasks = match mode {
            Mode::Worker => Some(Arc::new(Tasks::start(task_threads, max_jobs, move || {
                Box::new(Worker::new(engine, Arc::clone(&task_site), None, dev))
            })?)),
            Mode::Classic => None,
        };
        let request_tasks = tasks.clone();
        let pool = Pool::start(limits, move || match mode {
            Mode::Worker => Box::new(Worker::new(engine, Arc::clone(&site), request_tasks.clone(), dev)),
            Mode::Classic => Box::new(Classic::new(engine, Arc::clone(&site))),
        })?;
        let mut background = Vec::new();
        for (worker, site) in config.background.iter().zip(background_sites) {
            background.push((&worker.name, start_background(engine, worker, site, tasks.clone())?));
        }
        let stop = http::stop_signal()?;
        // Os workers de fundo sabem do encerramento na hora, sem esperar os pedidos em andamento.
        let stopped_at = Cell::new(Instant::now());
        let stop = async {
            stop.await;
            stopped_at.set(Instant::now());
            background.iter().for_each(|(_, pool)| pool.close());
        };
        // Sem `println!`: ele derruba o servidor se quem lia a saída já saiu.
        let mut output = io::stdout();
        let _ = writeln!(output, "Servindo em http://{}", listener.local_addr()?);
        match environment::separate_data(&root) {
            Some(data) => {
                let _ = writeln!(output, "Dados em {}", data.display());
            }
            // No executável a pasta de dados já existe; no projeto, `storage_path()` precisa dela.
            // Sem poder criar (projeto só de leitura), o servidor sobe assim mesmo.
            None => {
                if let Err(error) = bundle::private_folder(&root.join("storage")) {
                    log::line(format_args!("canivete: não consegui criar storage/: {error}"));
                }
            }
        }
        if dev {
            let _ = writeln!(output, "Modo de desenvolvimento: o código é relido a cada requisição.");
            let _ = writeln!(output, "Mudou o .env, o canivete.toml ou um worker de fundo? Reinicie.");
        }

        let uploads = environment::is_laravel(&root).then(|| environment::laravel_storage(&root).join("app/public"));
        let folders = Folders { public, uploads };
        let served = http::serve(listener, pool, folders, server, stop).await;
        let deadline = stopped_at.get() + server.shutdown_timeout;
        let mut late = false;
        for (name, pool) in &background {
            if pool.shutdown(deadline.saturating_duration_since(Instant::now())) > 0 {
                log::line(format_args!("canivete: o worker de fundo \"{name}\" não parou a tempo e foi interrompido"));
                late = true;
            }
        }
        // Por último: até aqui um pedido ou um worker de fundo ainda podia chamar `parallel()`.
        if let Some(tasks) = tasks {
            tasks.shutdown();
        }
        served?;
        if late {
            return Err("o prazo de encerramento (shutdown_timeout) acabou com worker de fundo ainda rodando".into());
        }

        Ok(())
    })
}

/// 0 no `canivete.toml` = um por núcleo.
fn or_cores(threads: usize) -> io::Result<usize> {
    if threads > 0 {
        return Ok(threads);
    }

    Ok(thread::available_parallelism()?.get())
}

/// No modo clássico o script roda sem o framework, que tomaria os nomes dos ajudantes do Laravel.
fn background_site(worker: &BackgroundWorker, mode: Mode, root: &Path, framework: &Path) -> Result<Arc<Site>> {
    let script = root.join(&worker.script);
    if !script.is_file() {
        return Err(format!("não achei {}, do worker de fundo \"{}\"", script.display(), worker.name).into());
    }
    let public = root.join("public");

    Ok(Arc::new(match mode {
        Mode::Worker => Site::new(&framework.join("background.php"), &public)?.including(&script),
        Mode::Classic => Site::new(&script, &public)?,
    }))
}

fn start_background(
    engine: Engine,
    worker: &BackgroundWorker,
    site: Arc<Site>,
    tasks: Option<Arc<Tasks>>,
) -> io::Result<Pool> {
    // Sem trabalho nem prazo: o pool só mantém os scripts de pé.
    let config =
        PoolConfig { threads: worker.threads.get(), queue: 0, max_jobs: 0, timeout: None, lazy: false, max_stuck: 0 };
    let name = worker.name.clone();

    Pool::start(config, move || Box::new(Background::new(engine, name.clone(), Arc::clone(&site), tasks.clone())))
}
