//! Borda com o PHP. Único lugar que chama o shim em C.

mod request;
mod watchdog;

use std::ffi::{CStr, CString, OsString, c_char, c_int, c_long, c_void};
use std::io::{self, Write};
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::ptr;
use std::slice;
use std::sync::Arc;

use self::request::{OwnedRequest, RawRequest};
use self::watchdog::Interrupter;
use crate::Result;
use crate::log;
use crate::pool::{Exit, Inbox, Outcome, Reply, Runner, Work};
use crate::tasks::Tasks;

pub use self::request::Site;

unsafe extern "C" {
    fn cv_startup(name: *const c_char, ini_entries: *const c_char, dev: c_int) -> c_int;
    fn cv_thread_attach() -> Interrupter;
    fn cv_thread_detach();
    fn cv_execute(request: *const RawRequest, host: *mut c_void) -> c_int;
    fn cv_clear_interrupt();
}

const BASE_INI: &str = "max_execution_time=0\nvariables_order=EGPCS\nrequest_order=GP\nexpose_php=0\n\
    auto_globals_jit=0\nregister_argc_argv=0\nhtml_errors=0\n";

/// Código com que o PHP termina depois de um erro fatal.
const FATAL: c_int = 255;

/// O PHP subiu neste processo. Só existe por `Engine::start`, então quem tem um pode criar threads.
#[derive(Clone, Copy)]
pub struct Engine(());

impl Engine {
    /// Chamar uma vez por processo. `name` é o `PHP_SAPI`; `ini` tem uma diretiva por linha e vence os
    /// padrões; `dev` chega à aplicação por `canivete_info()`.
    pub fn start(name: &'static CStr, ini: &str, dev: bool) -> Result<Engine> {
        let ini = CString::new(format!("{BASE_INI}{ini}"))?;
        // SAFETY: primeira chamada ao PHP no processo; o PHP guarda o ponteiro, por isso `into_raw`.
        if unsafe { cv_startup(name.as_ptr(), ini.into_raw(), dev.into()) } != 0 {
            return Err("o PHP não iniciou".into());
        }
        watchdog::start()?;

        Ok(Engine(()))
    }

    /// Prende a thread atual ao PHP até o valor ser descartado.
    pub fn attach(self) -> PhpThread {
        // SAFETY: `Engine` prova que cv_startup terminou.
        let interrupter = unsafe { cv_thread_attach() };
        PhpThread { interrupter, _not_send: PhantomData }
    }
}

/// Não é `Send`: o estado do PHP pertence à thread que chamou `attach`.
pub struct PhpThread {
    interrupter: Interrupter,
    _not_send: PhantomData<*const ()>,
}

impl Drop for PhpThread {
    fn drop(&mut self) {
        // SAFETY: mesma thread do `attach`; nenhum script está em execução e `execute` já tirou o prazo.
        unsafe { cv_thread_detach() };
    }
}

impl PhpThread {
    /// Roda um script com a saída no terminal e devolve o código de saída.
    pub fn run_script(&self, script: &Path, arguments: Vec<OsString>) -> Result<u8> {
        let request = OwnedRequest::command(script, arguments)?;
        let status = self.execute(&request, &mut Host::new(self.interrupter, None));

        u8::try_from(status).map_err(|_| "o PHP não conseguiu iniciar a execução".into())
    }

    /// Aborta o que esta thread estiver executando.
    fn interrupt_hook(&self) -> Box<dyn Fn() + Send> {
        let interrupter = self.interrupter;
        // SAFETY: o pool só chama enquanto o `Runner`, dono da thread, existe: ela não foi solta do PHP.
        Box::new(move || unsafe { interrupter.interrupt() })
    }

    fn execute(&self, request: &OwnedRequest, host: &mut Host) -> c_int {
        // Uma marca feita entre o fim da execução anterior e a devolução do trabalho não vale para esta.
        // SAFETY: a thread está presa ao PHP e nenhum script está em execução.
        unsafe { cv_clear_interrupt() };
        // SAFETY: a thread está presa ao PHP; `request` e `host` vivem até o retorno, e o shim só
        // usa `host` para devolvê-lo às funções `cv_host_*`, sempre nesta thread.
        let status = unsafe { cv_execute(&request.raw(), ptr::from_mut(host).cast()) };
        watchdog::disarm(self.interrupter);
        // SAFETY: a thread está presa ao PHP e nenhum script está em execução.
        unsafe { cv_clear_interrupt() };

        status
    }
}

/// Sobe a aplicação uma vez e atende pedidos, ou tarefas de `parallel()`, até o script terminar.
pub struct Worker {
    thread: PhpThread,
    site: Arc<Site>,
    tasks: Option<Arc<Tasks>>,
    dev: bool,
}

impl Worker {
    /// Com `dev`, a aplicação só sobe quando o pedido chega, e um erro fatal aparece na resposta.
    pub fn new(engine: Engine, site: Arc<Site>, tasks: Option<Arc<Tasks>>, dev: bool) -> Worker {
        Worker { thread: engine.attach(), site, tasks, dev }
    }
}

impl Runner for Worker {
    fn run(&mut self, inbox: &Inbox) -> Exit {
        let mut waiting = None;
        if self.dev {
            // Subir antes do pedido serviria o código de quando o anterior terminou.
            let Some(work) = inbox.next() else {
                return Exit::Closed;
            };
            waiting = Some(Current::new(work));
        }
        let request = match OwnedRequest::boot(&self.site) {
            Ok(request) => request,
            Err(error) => return Exit::Crashed(error.to_string()),
        };
        let mut host = Host::new(self.thread.interrupter, Some((inbox, &self.site)));
        host.waiting = waiting;
        host.tasks = self.tasks.as_deref();

        let status = self.thread.execute(&request, &mut host);
        if host.closed {
            return Exit::Closed;
        }
        if self.dev
            && status == FATAL
            && let Some(current) = host.current.take().or_else(|| host.waiting.take())
        {
            current.show_fatal();
        }

        Exit::Crashed(format!("o script terminou com código {status}"))
    }

    fn interrupter(&self) -> Box<dyn Fn() + Send> {
        self.thread.interrupt_hook()
    }
}

/// Roda um script que não atende pedidos; quando ele termina, o pool o sobe de novo.
pub struct Background {
    thread: PhpThread,
    name: String,
    site: Arc<Site>,
    tasks: Option<Arc<Tasks>>,
}

impl Background {
    pub fn new(engine: Engine, name: String, site: Arc<Site>, tasks: Option<Arc<Tasks>>) -> Background {
        Background { thread: engine.attach(), name, site, tasks }
    }
}

impl Runner for Background {
    fn run(&mut self, inbox: &Inbox) -> Exit {
        let request = match OwnedRequest::boot(&self.site) {
            Ok(request) => request,
            Err(error) => return Exit::Crashed(error.to_string()),
        };
        let mut host = Host::new(self.thread.interrupter, Some((inbox, &self.site)));
        host.tasks = self.tasks.as_deref();

        let status = self.thread.execute(&request, &mut host);
        if inbox.is_closed() {
            return Exit::Closed;
        }

        Exit::Crashed(format!("o worker de fundo \"{}\" terminou com código {status}", self.name))
    }

    fn interrupter(&self) -> Box<dyn Fn() + Send> {
        self.thread.interrupt_hook()
    }
}

/// Roda o script do início ao fim a cada pedido, como o FPM.
pub struct Classic {
    thread: PhpThread,
    site: Arc<Site>,
}

impl Classic {
    pub fn new(engine: Engine, site: Arc<Site>) -> Classic {
        Classic { thread: engine.attach(), site }
    }

    /// Descartar `work` responde 500.
    fn handle(&self, work: Work) -> Result<()> {
        let request = OwnedRequest::http(&self.site, &work.job)?;
        let mut host = Host::new(self.thread.interrupter, None);
        host.current = Some(Current::new(work));

        let status = self.thread.execute(&request, &mut host);
        let Some(Current { work, mut reply, .. }) = host.current else {
            return Ok(());
        };
        if status < 0 || (status == FATAL && reply.body.is_empty()) {
            return Ok(());
        }
        // O PHP já tinha enviado 200 quando o erro fatal veio; aqui a resposta ainda não saiu.
        if status == FATAL && reply.status < 400 {
            reply.status = 500;
        }
        work.finish(reply);

        Ok(())
    }
}

impl Runner for Classic {
    fn run(&mut self, inbox: &Inbox) -> Exit {
        while let Some(work) = inbox.next() {
            if let Err(error) = self.handle(work) {
                log::line(format_args!("canivete: pedido recusado: {error}"));
            }
        }

        Exit::Closed
    }

    fn interrupter(&self) -> Box<dyn Fn() + Send> {
        self.thread.interrupt_hook()
    }
}

/// O que o PHP enxerga do lado de fora durante uma execução.
struct Host<'a> {
    interrupter: Interrupter,
    /// Só no modo worker, em que o próprio script pede o próximo trabalho.
    source: Option<(&'a Inbox, &'a Site)>,
    /// Fica até o pedido seguinte: o PHP ainda lê estes textos ao limpar o pedido que terminou.
    request: Option<OwnedRequest>,
    current: Option<Current>,
    /// Pedido que espera a aplicação subir, no modo de desenvolvimento.
    waiting: Option<Current>,
    closed: bool,
    /// Quem executa o `parallel()`; as próprias threads de tarefa não têm.
    tasks: Option<&'a Tasks>,
    /// As respostas do último `parallel()`, que o PHP ainda vai copiar.
    outcomes: Vec<Outcome>,
}

struct Current {
    work: Work,
    body_read: usize,
    reply: Reply,
}

impl Current {
    fn new(work: Work) -> Current {
        Current { work, body_read: 0, reply: Reply::default() }
    }

    /// Responde com o que o PHP escreveu ao morrer: mensagem, arquivo e linha.
    fn show_fatal(self) {
        let Current { work, mut reply, .. } = self;
        if reply.body.is_empty() {
            return;
        }
        reply.status = 500;
        reply.headers = vec![("Content-Type".to_owned(), b"text/plain; charset=utf-8".to_vec())];
        work.finish(reply);
    }
}

impl<'a> Host<'a> {
    fn new(interrupter: Interrupter, source: Option<(&'a Inbox, &'a Site)>) -> Host<'a> {
        Host {
            interrupter,
            source,
            request: None,
            current: None,
            waiting: None,
            closed: false,
            tasks: None,
            outcomes: Vec::new(),
        }
    }

    /// Saída fora de um pedido: no terminal em `run`; no log enquanto a aplicação sobe.
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        if let Some(current) = self.current.as_mut().or(self.waiting.as_mut()) {
            current.reply.body.extend_from_slice(data);
            return Ok(());
        }
        if self.source.is_some() {
            // Log perdido não é conexão cortada: o erro aqui faria o PHP abortar a subida.
            let _ = io::stderr().write_all(data);
            return Ok(());
        }
        // Sem guardar nada: o script também pode escrever pela constante STDOUT, que não passa por aqui.
        let mut output = io::stdout().lock();
        output.write_all(data)?;

        output.flush()
    }

    fn read_body(&mut self, buffer: &mut [u8]) -> usize {
        let Some(current) = &mut self.current else {
            return 0;
        };
        let rest = &current.work.job.body[current.body_read..];
        let length = rest.len().min(buffer.len());
        buffer[..length].copy_from_slice(&rest[..length]);
        current.body_read += length;

        length
    }

    fn header(&mut self, line: &[u8]) {
        let Some(current) = &mut self.current else {
            return;
        };
        let Some(colon) = line.iter().position(|byte| *byte == b':') else {
            return;
        };
        let name = String::from_utf8_lossy(&line[..colon]).trim().to_owned();
        current.reply.headers.push((name, line[colon + 1..].trim_ascii().to_vec()));
    }

    fn next_request(&mut self) -> Option<RawRequest> {
        watchdog::disarm(self.interrupter);
        self.request = None;
        self.outcomes.clear();
        let (_, site) = self.source?;
        loop {
            let current = self.next_work()?;
            match OwnedRequest::http(site, &current.work.job) {
                Ok(request) => {
                    self.current = Some(current);
                    return Some(self.request.insert(request).raw());
                }
                Err(error) => log::line(format_args!("canivete: pedido recusado: {error}")),
            }
        }
    }

    fn next_work(&mut self) -> Option<Current> {
        let (inbox, _) = self.source?;
        // O que a subida escreveu só interessa quando ela falha.
        let waiting = self.waiting.take().map(|mut current| {
            current.reply.body.clear();
            current
        });
        let next = waiting.or_else(|| inbox.next().map(Current::new));
        self.closed = next.is_none();

        next
    }

    fn next_task(&mut self) -> Option<RawTask> {
        watchdog::disarm(self.interrupter);
        let current = self.next_work()?;

        Some(RawTask::new(&self.current.insert(current).work.job.body))
    }

    fn finish_task(&mut self, result: &[u8]) {
        watchdog::disarm(self.interrupter);
        let Some(Current { work, reply, .. }) = self.current.take() else {
            return;
        };
        if !reply.body.is_empty() {
            log::line(format_args!("[tarefa] {}", String::from_utf8_lossy(&reply.body)));
        }
        work.finish(Reply { status: 200, body: result.to_vec(), ..Reply::default() });
    }

    fn parallel(&mut self, payloads: Vec<Vec<u8>>) -> Option<&[Outcome]> {
        let request = self.current.as_ref().and_then(|current| current.work.deadline);
        let deadline = request.into_iter().chain(watchdog::deadline(self.interrupter)).min();
        self.outcomes = self.tasks?.run(payloads, deadline);

        Some(&self.outcomes)
    }

    fn finish_request(&mut self) {
        watchdog::disarm(self.interrupter);
        if let Some(Current { work, reply, .. }) = self.current.take() {
            work.finish(reply);
        }
    }
}

/// Espelho de `cv_task` em `shim.h`.
#[repr(C)]
pub struct RawTask {
    data: *const c_char,
    length: usize,
    failure: c_int,
}

impl RawTask {
    fn new(data: &[u8]) -> RawTask {
        RawTask { data: data.as_ptr().cast(), length: data.len(), failure: 0 }
    }

    fn failed(failure: c_int) -> RawTask {
        RawTask { data: ptr::null(), length: 0, failure }
    }
}

impl From<&Outcome> for RawTask {
    fn from(outcome: &Outcome) -> RawTask {
        match outcome {
            Outcome::Done(reply) if reply.status == 200 => RawTask::new(&reply.body),
            Outcome::TimedOut => RawTask::failed(1),
            Outcome::Busy => RawTask::failed(2),
            // Em desenvolvimento, `Done` com 500 é a tela do erro fatal, que já está no log.
            Outcome::Done(_) | Outcome::Failed => RawTask::failed(3),
        }
    }
}

/// Entrada comum das funções chamadas pelo C. Panic não pode atravessar para o PHP: vira `fallback`.
///
/// # Safety
/// `host` é o ponteiro entregue por `PhpThread::execute`, ainda em execução nesta thread.
unsafe fn with_host<T>(host: *mut c_void, fallback: T, action: impl FnOnce(&mut Host) -> T) -> T {
    if host.is_null() {
        return fallback;
    }
    // SAFETY: garantido por quem chama; as funções `cv_host_*` não se aninham, então não há outro `&mut`.
    let host = unsafe { &mut *host.cast::<Host>() };

    catch_unwind(AssertUnwindSafe(|| action(host))).unwrap_or(fallback)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_write(host: *mut c_void, data: *const c_char, length: usize) -> usize {
    // SAFETY: o shim passa um trecho válido de `length` bytes.
    let data = unsafe { slice::from_raw_parts(data.cast(), length) };
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    unsafe { with_host(host, 0, |host| host.write(data).map_or(0, |()| length)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_read_body(host: *mut c_void, buffer: *mut c_char, length: usize) -> usize {
    // SAFETY: o shim passa um buffer gravável de `length` bytes, já inicializado ou só escrito aqui.
    let buffer = unsafe { slice::from_raw_parts_mut(buffer.cast(), length) };
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    unsafe { with_host(host, 0, |host| host.read_body(buffer)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_status(host: *mut c_void, status: c_int) {
    let set = |host: &mut Host| {
        if let Some(current) = &mut host.current {
            current.reply.status = u16::try_from(status).unwrap_or(500);
        }
    };
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    unsafe { with_host(host, (), set) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_header(host: *mut c_void, line: *const c_char, length: usize) {
    // SAFETY: o shim passa um trecho válido de `length` bytes.
    let line = unsafe { slice::from_raw_parts(line.cast(), length) };
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    unsafe { with_host(host, (), |host| host.header(line)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_next_request(host: *mut c_void, next: *mut RawRequest) -> c_int {
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    let Some(request) = (unsafe { with_host(host, None, |host| host.next_request()) }) else {
        return 0;
    };
    // SAFETY: `next` aponta para uma variável local do shim.
    unsafe { next.write(request) };

    1
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_finish_request(host: *mut c_void) {
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    unsafe { with_host(host, (), |host| host.finish_request()) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_next_task(host: *mut c_void, next: *mut RawTask) -> c_int {
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    let Some(task) = (unsafe { with_host(host, None, |host| host.next_task()) }) else {
        return 0;
    };
    // SAFETY: `next` aponta para uma variável local do shim.
    unsafe { next.write(task) };

    1
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_finish_task(host: *mut c_void, data: *const c_char, length: usize) {
    // SAFETY: o shim passa um trecho válido de `length` bytes.
    let data = unsafe { slice::from_raw_parts(data.cast(), length) };
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    unsafe { with_host(host, (), |host| host.finish_task(data)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_parallel(host: *mut c_void, tasks: *mut RawTask, count: usize) -> c_int {
    // SAFETY: o shim passa um vetor de `count` tarefas preenchidas, que só esta thread usa.
    let tasks = unsafe { slice::from_raw_parts_mut(tasks, count) };
    let run = |host: &mut Host| {
        // SAFETY: cada tarefa aponta para um texto do PHP que vive até o fim da chamada.
        let bytes = |task: &RawTask| unsafe { slice::from_raw_parts(task.data.cast::<u8>(), task.length) }.to_vec();
        let Some(outcomes) = host.parallel(tasks.iter().map(bytes).collect()) else {
            return 0;
        };
        for (task, outcome) in tasks.iter_mut().zip(outcomes) {
            *task = outcome.into();
        }

        1
    };
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    unsafe { with_host(host, 0, run) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_time_limit(host: *mut c_void, seconds: c_long) {
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    unsafe { with_host(host, (), |host| watchdog::arm(host.interrupter, seconds)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_stopping(host: *mut c_void) -> c_int {
    let stopping = |host: &mut Host| host.source.is_some_and(|(inbox, _)| inbox.is_closed());
    // SAFETY: contrato de `with_host`, cumprido pelo shim.
    c_int::from(unsafe { with_host(host, false, stopping) })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cv_host_log(message: *const c_char) {
    // SAFETY: o PHP entrega um texto terminado em NUL.
    let message = unsafe { CStr::from_ptr(message) };
    log::line(format_args!("[php] {}", message.to_string_lossy()));
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process;
    use std::sync::OnceLock;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use super::*;
    use crate::pool::{Job, Outcome, Pool, PoolConfig};

    const SCRIPT: &str = r#"<?php
$boot = uniqid();
$handler = function () use ($boot) {
    while ($_SERVER['REQUEST_URI'] === '/laco');
    while ($_SERVER['REQUEST_URI'] === '/espera' && !canivete_stopping());
    for ($index = 0; $index < 1000; $index++);
    echo $boot;
};
while (canivete_handle_request($handler)) {
    for ($index = 0; $index < 1000; $index++);
}
"#;

    /// O PHP só sobe uma vez por processo.
    fn engine() -> Engine {
        static ENGINE: OnceLock<Engine> = OnceLock::new();
        *ENGINE.get_or_init(|| Engine::start(c"canivete", "display_errors=0\n", false).unwrap())
    }

    /// Apagada no fim do teste, também quando ele falha.
    struct Folder(std::path::PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            // Sobrar uma pasta temporária não muda o resultado do teste.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Um worker de verdade e a chave para interromper a thread dele a qualquer momento.
    fn worker(name: &str) -> (Pool, Interrupter, Folder) {
        let folder = std::env::temp_dir().join(format!("canivete-{name}-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("worker.php"), SCRIPT).unwrap();
        let engine = engine();
        let site = Arc::new(Site::new(&folder.join("worker.php"), &folder).unwrap());
        let (sender, receiver) = channel();
        let config = PoolConfig { threads: 1, queue: 1, max_jobs: 0, timeout: None, lazy: false, max_stuck: 1 };
        let pool = Pool::start(config, move || {
            let worker = Worker::new(engine, Arc::clone(&site), None, false);
            sender.send(worker.thread.interrupter).unwrap();
            Box::new(worker)
        });

        (pool.unwrap(), receiver.recv().unwrap(), Folder(folder))
    }

    fn submit(pool: &Pool, uri: &str, on_done: impl FnOnce() + Send + 'static) -> Receiver<Vec<u8>> {
        let (sender, receiver) = channel();
        let job = Job { method: "GET".into(), uri: uri.into(), ..Job::default() };
        // Sem resposta, o remetente é descartado e quem espera recebe erro.
        let submitted = pool.submit(job, move |outcome| {
            if let Outcome::Done(reply) = outcome {
                on_done();
                sender.send(reply.body).unwrap();
            }
        });
        submitted.unwrap();

        receiver
    }

    #[test]
    fn late_interrupt_reaches_neither_the_next_job_nor_the_loop() {
        let (pool, interrupter, _folder) = worker("atrasada");
        let boot = submit(&pool, "/", || {}).recv().unwrap();
        for round in 0..200 {
            // `on_done` roda com o trabalho já encerrado e antes de o shim devolver o controle ao PHP.
            // SAFETY: a thread vive tanto quanto o pool.
            let late = move || unsafe { { interrupter }.interrupt() };
            assert_eq!(submit(&pool, "/", late).recv().as_ref(), Ok(&boot), "rodada {round}");
        }
    }

    #[test]
    fn script_learns_that_the_server_is_stopping() {
        let (pool, _, _folder) = worker("encerrando");
        let waiting = submit(&pool, "/espera", || {});
        assert!(waiting.recv_timeout(Duration::from_millis(200)).is_err());
        drop(pool);
        assert!(waiting.recv_timeout(Duration::from_secs(10)).is_ok());
    }

    #[test]
    fn interrupt_aborts_only_the_running_job() {
        let (pool, interrupter, _folder) = worker("laco");
        let boot = submit(&pool, "/", || {}).recv().unwrap();
        let looping = submit(&pool, "/laco", || {});
        assert!(looping.recv_timeout(Duration::from_millis(200)).is_err());
        // SAFETY: a thread vive tanto quanto o pool.
        unsafe { interrupter.interrupt() };
        assert!(looping.recv_timeout(Duration::from_secs(10)).is_err());

        assert_ne!(submit(&pool, "/", || {}).recv().unwrap(), boot, "a aplicação sobe de novo");
    }
}
