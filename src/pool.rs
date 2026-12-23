//! Núcleo: fila limitada, threads supervisionadas e prazo por trabalho. Não conhece PHP nem HTTP.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::log;

/// O PHP conta com a pilha da thread principal do sistema; o padrão do Rust é 2 MB.
pub const STACK_SIZE: usize = 8 * 1024 * 1024;

/// Espera antes de subir de novo quem caiu sem pegar trabalho; dobra até o teto.
const RESTART_MIN: Duration = Duration::from_millis(100);
const RESTART_MAX: Duration = Duration::from_secs(5);
/// Depois do prazo, a interrupção é refeita até o trabalho acabar: o código de encerramento também trava.
const INSIST: Duration = Duration::from_secs(1);
/// Quem não devolve o trabalho neste tempo depois da interrupção está parado no sistema.
const STUCK_AFTER: Duration = Duration::from_millis(200);

#[derive(Debug, Default)]
pub struct Job {
    pub method: String,
    pub uri: String,
    /// `HTTP/1.1`
    pub protocol: String,
    pub local: Option<SocketAddr>,
    pub remote: Option<SocketAddr>,
    pub headers: Vec<(String, Vec<u8>)>,
    pub body: Vec<u8>,
    /// No lugar do prazo do pool, e contado também na fila.
    pub deadline: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, Vec<u8>)>,
    pub body: Vec<u8>,
}

/// O fim de um trabalho aceito. Quem enviou recebe exatamente um.
#[derive(Debug)]
pub enum Outcome {
    Done(Reply),
    /// O prazo venceu, rodando ou na fila.
    TimedOut,
    /// Não sobrou thread para o trabalho que estava na fila.
    Busy,
    /// A thread caiu antes de terminar, ou a aplicação não sobe.
    Failed,
}

type OnDone = Box<dyn FnOnce(Outcome) + Send>;

/// Trabalho com o caminho de volta. Descartar sem `finish` avisa a falha.
pub struct Work {
    pub job: Job,
    /// Quando a thread será interrompida.
    pub deadline: Option<Instant>,
    shared: Arc<Shared>,
    thread: usize,
    number: u64,
}

impl Work {
    pub fn finish(self, reply: Reply) {
        self.shared.release(self.thread, self.number, Outcome::Done(reply));
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        // Depois de `finish` não há mais nada registrado e a chamada não faz nada.
        self.shared.release(self.thread, self.number, Outcome::Failed);
    }
}

#[derive(Debug, PartialEq)]
pub enum Exit {
    /// A caixa de entrada não entrega mais nada: o pool fechou ou a thread vai reciclar ou se aposentar.
    Closed,
    Crashed(String),
}

pub trait Runner {
    /// Roda até a caixa de entrada fechar ou o script terminar.
    fn run(&mut self, inbox: &Inbox) -> Exit;

    /// Aborta o que a thread estiver executando. O pool só chama enquanto o `Runner` existe.
    fn interrupter(&self) -> Box<dyn Fn() + Send> {
        Box::new(|| {})
    }
}

#[derive(Clone, Copy)]
pub struct PoolConfig {
    pub threads: usize,
    pub queue: usize,
    /// Trabalhos até o `Runner` reciclar; 0 = sem reciclagem.
    pub max_jobs: u32,
    /// Prazo de um trabalho, contado de quando a thread o pega (ou de quando entra na fila sem ser pego).
    pub timeout: Option<Duration>,
    /// As threads só nascem quando há trabalho para elas.
    pub lazy: bool,
    /// Quantas threads presas ganham substituta. O total nunca passa de `threads + max_stuck`.
    pub max_stuck: usize,
}

/// A fila está cheia ou não há thread para pegar o trabalho.
#[derive(Debug, PartialEq)]
pub struct Busy;

#[derive(Debug, PartialEq)]
pub struct Stats {
    pub threads: usize,
    pub busy: usize,
    pub stuck: usize,
    /// Quantas vezes um `Runner` começou a rodar.
    pub boots: u64,
    /// Há thread no rodízio com a aplicação de pé, ou ainda subindo pela primeira vez.
    pub ready: bool,
}

struct Pending {
    job: Job,
    on_done: OnDone,
    deadline: Option<Instant>,
}

struct Running {
    number: u64,
    /// `None` depois que o prazo venceu e a resposta já saiu.
    on_done: Option<OnDone>,
    /// Próxima interrupção; `None` sem prazo.
    interrupt_at: Option<Instant>,
    stuck_at: Option<Instant>,
}

#[derive(Default)]
struct Slot {
    interrupt: Option<Box<dyn Fn() + Send>>,
    running: Option<Running>,
    stuck: bool,
    retiring: bool,
    /// A última subida caiu antes de pegar trabalho.
    broken: bool,
}

#[derive(Default)]
struct State {
    pending: VecDeque<Pending>,
    slots: HashMap<usize, Slot>,
    next_thread: usize,
    next_number: u64,
    idle: usize,
    boots: u64,
    closed: bool,
    limit_logged: bool,
    /// Até quando o vigia dorme.
    alarm: Option<Instant>,
}

impl State {
    /// As threads que ainda pegam trabalho: nem presas, nem de saída.
    fn rotation(&self) -> impl Iterator<Item = &Slot> {
        self.slots.values().filter(|slot| !slot.stuck && !slot.retiring)
    }

    fn busy(&self) -> usize {
        self.slots.values().filter(|slot| slot.running.is_some()).count()
    }

    fn stuck(&self) -> usize {
        self.slots.values().filter(|slot| slot.stuck).count()
    }

    fn all_broken(&self) -> bool {
        self.rotation().next().is_some() && self.rotation().all(|slot| slot.broken)
    }

    fn drain(&mut self) -> Vec<OnDone> {
        self.pending.drain(..).map(|pending| pending.on_done).collect()
    }
}

struct Shared {
    config: PoolConfig,
    make: Box<dyn Fn() -> Box<dyn Runner> + Send + Sync>,
    state: Mutex<State>,
    /// Acorda as threads paradas esperando trabalho.
    ready: Condvar,
    /// Todo o resto: vigia, reinício com espera e encerramento.
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn deadline(&self) -> Option<Instant> {
        self.config.timeout.and_then(|timeout| Instant::now().checked_add(timeout))
    }

    fn release(&self, thread: usize, number: u64, outcome: Outcome) {
        let mut state = self.lock();
        let in_rotation = state.rotation().count();
        let Some(slot) = state.slots.get_mut(&thread) else {
            return;
        };
        let Some(running) = slot.running.take_if(|running| running.number == number) else {
            return;
        };
        if slot.stuck {
            slot.stuck = false;
            // A substituta já ocupou o lugar: quem voltou se aposenta.
            slot.retiring = in_rotation >= self.config.threads;
            self.changed.notify_all();
        }
        drop(state);
        if let Some(on_done) = running.on_done {
            on_done(outcome);
        }
    }

    /// Cria threads até o rodízio ter o tamanho pedido, sem passar do teto de presas.
    fn fill(self: &Arc<Shared>, state: &mut State) -> io::Result<()> {
        let PoolConfig { threads, max_stuck, lazy, .. } = self.config;
        loop {
            let rotation = state.rotation().count();
            // Preguiçoso: só quando há mais trabalho esperando do que threads livres ou subindo.
            let working = state.rotation().filter(|slot| slot.running.is_some()).count();
            let needed = !lazy || state.pending.len() > rotation - working;
            if state.closed || !needed || rotation >= threads || state.slots.len() >= threads + max_stuck {
                return Ok(());
            }
            let id = state.next_thread;
            let shared = Arc::clone(self);
            thread::Builder::new()
                .name(format!("worker-{id}"))
                .stack_size(STACK_SIZE)
                .spawn(move || supervise(&shared, id))?;
            state.next_thread += 1;
            state.slots.insert(id, Slot::default());
        }
    }
}

pub struct Inbox {
    shared: Arc<Shared>,
    thread: usize,
    taken: Cell<u32>,
}

impl Inbox {
    /// Bloqueia até chegar trabalho. `None` quando é hora de o script terminar.
    pub fn next(&self) -> Option<Work> {
        let shared = &self.shared;
        let max_jobs = shared.config.max_jobs;
        let mut state = shared.lock();
        let slot = state.slots.get_mut(&self.thread)?;
        slot.broken = false;
        if slot.retiring || (max_jobs > 0 && self.taken.get() >= max_jobs) {
            return None;
        }
        state.idle += 1;
        let mut state = shared
            .ready
            .wait_while(state, |state| state.pending.is_empty() && !state.closed)
            .unwrap_or_else(PoisonError::into_inner);
        state.idle -= 1;
        let pending = state.pending.pop_front()?;
        self.taken.set(self.taken.get().saturating_add(1));
        state.next_number += 1;
        let number = state.next_number;
        let deadline = pending.job.deadline.or_else(|| shared.deadline());
        let running = Running { number, on_done: Some(pending.on_done), interrupt_at: deadline, stuck_at: None };
        state.slots.get_mut(&self.thread)?.running = Some(running);
        drop(state);

        Some(Work { job: pending.job, deadline, shared: Arc::clone(shared), thread: self.thread, number })
    }

    pub fn is_closed(&self) -> bool {
        self.shared.lock().closed
    }
}

pub struct Pool {
    shared: Arc<Shared>,
}

impl Pool {
    /// `make` roda dentro de cada thread: o `Runner` pode guardar estado preso a ela.
    pub fn start<F>(config: PoolConfig, make: F) -> io::Result<Pool>
    where
        F: Fn() -> Box<dyn Runner> + Send + Sync + 'static,
    {
        let shared = Arc::new(Shared {
            config,
            make: Box::new(make),
            state: Mutex::default(),
            ready: Condvar::new(),
            changed: Condvar::new(),
        });
        let watched = Arc::clone(&shared);
        thread::Builder::new().name("supervisor".into()).spawn(move || watch(&watched))?;
        let pool = Pool { shared };
        pool.shared.fill(&mut pool.shared.lock())?;

        Ok(pool)
    }

    pub fn submit(&self, job: Job, on_done: impl FnOnce(Outcome) + Send + 'static) -> Result<(), Busy> {
        let shared = &self.shared;
        let PoolConfig { threads, queue, lazy, max_stuck, .. } = shared.config;
        let mut state = shared.lock();
        let at_limit = state.slots.len() >= threads + max_stuck;
        if state.closed || (state.rotation().next().is_none() && (!lazy || at_limit)) {
            return Err(Busy);
        }
        // A aplicação não sobe: responder já é melhor do que esperar a próxima tentativa.
        if state.all_broken() {
            drop(state);
            on_done(Outcome::Failed);
            return Ok(());
        }
        let free = if lazy { threads.saturating_sub(state.busy()) } else { state.idle };
        if state.pending.len() >= queue.saturating_add(free) {
            return Err(Busy);
        }
        if let Some(deadline) = job.deadline
            && state.alarm.is_none_or(|alarm| deadline < alarm)
        {
            state.alarm = Some(deadline);
            shared.changed.notify_all();
        }
        let deadline = job.deadline.or_else(|| shared.deadline());
        state.pending.push_back(Pending { job, on_done: Box::new(on_done), deadline });
        shared.ready.notify_one();
        if lazy && let Err(error) = shared.fill(&mut state) {
            log::line(format_args!("canivete: não consegui criar uma thread: {error}"));
        }

        Ok(())
    }

    /// Não aceita mais trabalho, termina o que está na fila e espera as threads saírem por até `grace`.
    /// Quem passar disso é interrompido e ainda pode encerrar o script. Devolve quantas passaram.
    pub fn shutdown(&self, grace: Duration) -> usize {
        let shared = &self.shared;
        self.close();
        let state = shared.lock();
        let running = |state: &mut State| !state.slots.is_empty();
        let (state, _) =
            shared.changed.wait_timeout_while(state, grace, running).unwrap_or_else(PoisonError::into_inner);
        let late = state.slots.len();
        if late > 0 {
            state.slots.values().filter_map(|slot| slot.interrupt.as_ref()).for_each(|interrupt| interrupt());
            // O retorno não muda: quem para agora também passou do prazo.
            let _ = shared.changed.wait_timeout_while(state, STUCK_AFTER, running);
        }

        late
    }

    pub fn stats(&self) -> Stats {
        let state = self.shared.lock();

        Stats {
            threads: state.slots.len(),
            busy: state.busy(),
            stuck: state.stuck(),
            boots: state.boots,
            ready: !state.closed && state.rotation().any(|slot| !slot.broken),
        }
    }

    /// Os scripts passam a saber que é hora de parar.
    pub fn close(&self) {
        self.shared.lock().closed = true;
        self.shared.ready.notify_all();
        self.shared.changed.notify_all();
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.close();
    }
}

/// Tira a thread do registro quando ela sai, inclusive por panic.
struct Seat<'a> {
    shared: &'a Shared,
    thread: usize,
}

impl Drop for Seat<'_> {
    fn drop(&mut self) {
        self.shared.lock().slots.remove(&self.thread);
        self.shared.changed.notify_all();
    }
}

/// Tira a interrupção do registro antes de o `Runner` soltar a thread do PHP: ela aponta para lá.
struct Interruptible<'a>(&'a Shared, usize);

impl Drop for Interruptible<'_> {
    fn drop(&mut self) {
        if let Some(slot) = self.0.lock().slots.get_mut(&self.1) {
            slot.interrupt = None;
        }
    }
}

/// Mantém o `Runner` rodando: recicla, reinicia quem caiu e sai quando a thread não é mais necessária.
fn supervise(shared: &Arc<Shared>, thread: usize) {
    let _seat = Seat { shared, thread };
    let mut runner = (shared.make)();
    if let Some(slot) = shared.lock().slots.get_mut(&thread) {
        slot.interrupt = Some(runner.interrupter());
    }
    let _interruptible = Interruptible(shared, thread);
    let mut delay = RESTART_MIN;
    loop {
        shared.lock().boots += 1;
        let inbox = Inbox { shared: Arc::clone(shared), thread, taken: Cell::new(0) };
        let started = Instant::now();
        let exit = runner.run(&inbox);
        if let Exit::Crashed(reason) = &exit {
            log::line(format_args!("canivete: worker reiniciado: {reason}"));
        }

        let mut state = shared.lock();
        let retiring = state.slots.get(&thread).is_none_or(|slot| slot.retiring);
        if retiring || (state.closed && state.pending.is_empty()) {
            return;
        }
        if exit == Exit::Closed || inbox.taken.get() > 0 {
            delay = RESTART_MIN;
            continue;
        }

        // Caiu antes de pegar trabalho: a aplicação não subiu, ou é um worker de fundo, que não pega
        // nenhum. Quem ficou de pé mais que a maior espera recomeça da menor.
        if started.elapsed() > RESTART_MAX {
            delay = RESTART_MIN;
        }
        if let Some(slot) = state.slots.get_mut(&thread) {
            slot.broken = true;
        }
        let failed = if state.all_broken() || state.closed { state.drain() } else { Vec::new() };
        drop(state);
        failed.into_iter().for_each(|on_done| on_done(Outcome::Failed));

        let state = shared.lock();
        let (state, _) = shared
            .changed
            .wait_timeout_while(state, delay, |state| !state.closed)
            .unwrap_or_else(PoisonError::into_inner);
        if state.closed {
            return;
        }
        delay = (delay * 2).min(RESTART_MAX);
    }
}

/// Uma thread por pool: vence prazos, interrompe, declara presas e repõe o rodízio.
///
/// Ela nunca dorme mais que um prazo do pool, e um trabalho registrado depois que ela dormiu vence
/// depois que ela acorda. Só um trabalho com prazo próprio, e mais curto, a acorda ao chegar.
fn watch(shared: &Arc<Shared>) {
    let mut state = shared.lock();
    while !(state.closed && state.slots.is_empty()) {
        let now = Instant::now();
        let mut next = shared.deadline();
        let mut expired = Vec::new();
        let late = |pending: &Pending| pending.deadline.is_some_and(|at| at <= now);
        while let Some(index) = state.pending.iter().position(late) {
            expired.extend(state.pending.remove(index).map(|pending| (pending.on_done, Outcome::TimedOut)));
        }
        next = earliest(next, state.pending.iter().filter_map(|pending| pending.deadline).min());

        let mut newly_stuck = false;
        for slot in state.slots.values_mut() {
            let Some(running) = &mut slot.running else {
                continue;
            };
            // A marca é feita com a trava presa e só no trabalho que venceu: quem o devolve precisa da
            // mesma trava e só depois limpa as marcas da própria thread.
            if running.interrupt_at.is_some_and(|at| at <= now) {
                if let Some(on_done) = running.on_done.take() {
                    expired.push((on_done, Outcome::TimedOut));
                    running.stuck_at = Some(now + STUCK_AFTER);
                }
                if let Some(interrupt) = &slot.interrupt {
                    interrupt();
                }
                running.interrupt_at = Some(now + INSIST);
            }
            if !slot.stuck && running.stuck_at.is_some_and(|at| at <= now) {
                slot.stuck = true;
                newly_stuck = true;
            }
            next = earliest(next, running.interrupt_at);
            if !slot.stuck {
                next = earliest(next, running.stuck_at);
            }
        }

        if let Err(error) = shared.fill(&mut state) {
            log::line(format_args!("canivete: não consegui criar uma thread: {error}"));
            next = earliest(next, now.checked_add(RESTART_MIN));
        }
        if newly_stuck {
            let stuck = state.stuck();
            if stuck > shared.config.max_stuck && !state.limit_logged {
                log::line(format_args!(
                    "canivete: teto de {} threads presas; nenhuma outra será criada",
                    shared.config.max_stuck
                ));
                state.limit_logged = true;
            }
            if state.rotation().next().is_none() {
                expired.extend(state.drain().into_iter().map(|on_done| (on_done, Outcome::Busy)));
            }
        }
        if state.stuck() == 0 {
            state.limit_logged = false;
        }

        if !expired.is_empty() {
            drop(state);
            expired.into_iter().for_each(|(on_done, outcome)| on_done(outcome));
            state = shared.lock();
            continue;
        }
        state.alarm = next;
        state = match next {
            Some(at) => {
                let wait = shared.changed.wait_timeout(state, at.saturating_duration_since(now));
                wait.unwrap_or_else(PoisonError::into_inner).0
            }
            None => shared.changed.wait(state).unwrap_or_else(PoisonError::into_inner),
        };
    }
}

fn earliest(left: Option<Instant>, right: Option<Instant>) -> Option<Instant> {
    left.into_iter().chain(right).min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, channel};

    type Script = Arc<dyn Fn(&Inbox) -> Exit + Send + Sync>;

    struct Scripted {
        script: Script,
        interrupted: Arc<AtomicBool>,
    }

    impl Runner for Scripted {
        fn run(&mut self, inbox: &Inbox) -> Exit {
            (self.script)(inbox)
        }

        fn interrupter(&self) -> Box<dyn Fn() + Send> {
            let interrupted = Arc::clone(&self.interrupted);
            Box::new(move || interrupted.store(true, Ordering::SeqCst))
        }
    }

    fn config(threads: usize, queue: usize) -> PoolConfig {
        PoolConfig { threads, queue, max_jobs: 0, timeout: None, lazy: false, max_stuck: threads }
    }

    fn start(config: PoolConfig, script: impl Fn(&Inbox) -> Exit + Send + Sync + 'static) -> Pool {
        let script: Script = Arc::new(script);
        let interrupted = Arc::default();
        let make = move || -> Box<dyn Runner> {
            Box::new(Scripted { script: Arc::clone(&script), interrupted: Arc::clone(&interrupted) })
        };

        Pool::start(config, make).unwrap()
    }

    fn send(pool: &Pool, uri: &str) -> Result<Receiver<Outcome>, Busy> {
        let (sender, receiver) = channel();
        let job = Job { uri: uri.into(), ..Job::default() };
        pool.submit(job, move |outcome| {
            let _ = sender.send(outcome);
        })?;

        Ok(receiver)
    }

    fn outcome(receiver: &Receiver<Outcome>) -> Outcome {
        receiver.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    fn body(receiver: &Receiver<Outcome>) -> Vec<u8> {
        match outcome(receiver) {
            Outcome::Done(reply) => reply.body,
            other => panic!("{other:?}"),
        }
    }

    fn done(work: Work) {
        let body = work.job.uri.clone().into_bytes();
        work.finish(Reply { status: 200, body, ..Reply::default() });
    }

    fn until(what: &str, condition: impl Fn() -> bool) {
        let start = Instant::now();
        while !condition() {
            assert!(start.elapsed() < Duration::from_secs(5), "não aconteceu: {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn echo(inbox: &Inbox) -> Exit {
        while let Some(work) = inbox.next() {
            if work.job.uri == "/cai" {
                return Exit::Crashed("pedido derrubou o script".into());
            }
            if work.job.uri == "/lento" {
                thread::sleep(Duration::from_millis(300));
            }
            done(work);
        }
        Exit::Closed
    }

    /// Todo trabalho fica parado até o portão abrir, sem olhar a interrupção: é uma chamada do sistema.
    fn blocked(config: PoolConfig) -> (Pool, Arc<AtomicBool>) {
        let gate = Arc::new(AtomicBool::new(false));
        let waiting = Arc::clone(&gate);
        let pool = start(config, move |inbox| {
            while let Some(work) = inbox.next() {
                while !waiting.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(5));
                }
                done(work);
            }
            Exit::Closed
        });

        (pool, gate)
    }

    #[test]
    fn crash_fails_only_the_current_job() {
        let pool = start(config(1, 4), echo);
        let crashed = send(&pool, "/cai").unwrap();
        let next = send(&pool, "/depois").unwrap();
        assert!(matches!(outcome(&crashed), Outcome::Failed));
        assert_eq!(body(&next), b"/depois");
    }

    #[test]
    fn full_queue_is_refused() {
        let pool = start(config(1, 1), echo);
        let mut accepted = vec![];
        for _ in 0..5 {
            accepted.extend(send(&pool, "/lento"));
        }
        assert!((1..=2).contains(&accepted.len()), "aceitou {}", accepted.len());
        for receiver in accepted {
            assert_eq!(body(&receiver), b"/lento");
        }
    }

    #[test]
    fn application_that_never_boots_fails_the_job() {
        let pool = start(config(1, 4), |_| Exit::Crashed("não subiu".into()));
        assert!(matches!(outcome(&send(&pool, "/").unwrap()), Outcome::Failed));
        assert!(matches!(outcome(&send(&pool, "/").unwrap()), Outcome::Failed));
        assert!(!pool.stats().ready);
    }

    #[test]
    fn application_that_never_boots_does_not_spin() {
        let pool = start(config(1, 4), |_| Exit::Crashed("não subiu".into()));
        thread::sleep(Duration::from_secs(1));
        let boots = pool.stats().boots;
        assert!((2..=6).contains(&boots), "{boots} tentativas em 1 s");
    }

    #[test]
    fn runner_is_recycled_after_max_jobs() {
        let pool = start(PoolConfig { max_jobs: 100, ..config(1, 4) }, echo);
        for _ in 0..999 {
            body(&send(&pool, "/").unwrap());
        }
        assert_eq!(pool.stats().boots, 10);
    }

    #[test]
    fn job_past_the_deadline_times_out_and_the_thread_is_interrupted() {
        let interrupted = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&interrupted);
        let make = move || -> Box<dyn Runner> {
            let flag = Arc::clone(&seen);
            let script: Script = Arc::new(move |inbox: &Inbox| {
                while let Some(work) = inbox.next() {
                    if work.job.uri == "/laco" {
                        while !flag.swap(false, Ordering::SeqCst) {
                            thread::sleep(Duration::from_millis(1));
                        }
                        return Exit::Crashed("interrompido".into());
                    }
                    done(work);
                }
                Exit::Closed
            });
            Box::new(Scripted { script, interrupted: Arc::clone(&seen) })
        };
        let config = PoolConfig { timeout: Some(Duration::from_millis(100)), ..config(1, 4) };
        let pool = Pool::start(config, make).unwrap();

        let start = Instant::now();
        assert!(matches!(outcome(&send(&pool, "/laco").unwrap()), Outcome::TimedOut));
        assert!(start.elapsed() >= Duration::from_millis(100), "{:?}", start.elapsed());

        assert_eq!(body(&send(&pool, "/").unwrap()), b"/");
        let stats = pool.stats();
        assert_eq!((stats.threads, stats.stuck), (1, 0));
    }

    #[test]
    fn job_with_its_own_deadline_times_out_running_and_waiting() {
        let (pool, gate) = blocked(PoolConfig { lazy: true, ..config(1, 4) });
        // O vigia já dorme sem hora para acordar.
        thread::sleep(Duration::from_millis(50));
        let send = |milliseconds| {
            let (sender, receiver) = channel();
            let deadline = Some(Instant::now() + Duration::from_millis(milliseconds));
            let job = Job { deadline, ..Job::default() };
            pool.submit(job, move |outcome| sender.send(outcome).unwrap()).unwrap();
            receiver
        };
        let start = Instant::now();
        let (running, waiting) = (send(300), send(100));

        assert!(matches!(outcome(&waiting), Outcome::TimedOut));
        assert!(start.elapsed() < Duration::from_millis(300), "{:?}", start.elapsed());
        assert!(matches!(outcome(&running), Outcome::TimedOut));
        assert!(start.elapsed() >= Duration::from_millis(300), "{:?}", start.elapsed());
        gate.store(true, Ordering::SeqCst);
    }

    #[test]
    fn shutdown_interrupts_who_passed_the_limit() {
        let flag = Arc::new(AtomicBool::new(false));
        let make = move || -> Box<dyn Runner> {
            let seen = Arc::clone(&flag);
            let script: Script = Arc::new(move |_: &Inbox| {
                while !seen.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(1));
                }
                Exit::Closed
            });
            Box::new(Scripted { script, interrupted: Arc::clone(&flag) })
        };
        let pool = Pool::start(config(1, 0), make).unwrap();
        until("rodando", || pool.stats().boots == 1);

        assert_eq!(pool.shutdown(Duration::from_millis(50)), 1);
        assert_eq!(pool.stats().threads, 0, "a interrompida ainda encerrou");
    }

    #[test]
    fn stuck_threads_are_replaced_up_to_the_limit() {
        let (pool, gate) = blocked(PoolConfig { timeout: Some(Duration::from_millis(100)), ..config(4, 16) });

        let first: Vec<_> = (0..4).map(|_| send(&pool, "/").unwrap()).collect();
        for receiver in first {
            assert!(matches!(outcome(&receiver), Outcome::TimedOut));
        }
        until("substitutas", || pool.stats().threads == 8);

        let second: Vec<_> = (0..4).map(|_| send(&pool, "/").unwrap()).collect();
        for receiver in second {
            assert!(matches!(outcome(&receiver), Outcome::TimedOut));
        }
        until("todas presas", || pool.stats().stuck == 8);
        assert_eq!(pool.stats().threads, 8);
        assert!(matches!(send(&pool, "/"), Err(Busy)));

        gate.store(true, Ordering::SeqCst);
        until("de volta ao tamanho", || {
            let stats = pool.stats();
            (stats.threads, stats.stuck, stats.busy) == (4, 0, 0)
        });
        assert_eq!(body(&send(&pool, "/volta").unwrap()), b"/volta");
    }

    #[test]
    fn queued_job_is_refused_when_no_thread_is_left() {
        let limit = PoolConfig { timeout: Some(Duration::from_millis(600)), max_stuck: 0, ..config(1, 4) };
        let (pool, gate) = blocked(limit);
        let running = send(&pool, "/").unwrap();
        thread::sleep(Duration::from_millis(400));
        let queued = send(&pool, "/").unwrap();

        assert!(matches!(outcome(&running), Outcome::TimedOut));
        assert!(matches!(outcome(&queued), Outcome::Busy));
        gate.store(true, Ordering::SeqCst);
    }

    #[test]
    fn lazy_threads_are_born_with_the_work() {
        let started = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&started);
        let pool = start(PoolConfig { lazy: true, ..config(3, 8) }, move |inbox| {
            count.fetch_add(1, Ordering::SeqCst);
            echo(inbox)
        });
        assert_eq!(pool.stats().threads, 0);

        body(&send(&pool, "/").unwrap());
        assert_eq!(pool.stats().threads, 1);

        let slow: Vec<_> = (0..6).map(|_| send(&pool, "/lento").unwrap()).collect();
        for receiver in slow {
            body(&receiver);
        }
        assert_eq!((pool.stats().threads, started.load(Ordering::SeqCst)), (3, 3));
    }

    #[test]
    fn shutdown_finishes_the_queue_and_counts_who_stayed() {
        let pool = start(config(1, 4), echo);
        let slow = send(&pool, "/lento").unwrap();
        let queued = send(&pool, "/fila").unwrap();
        assert_eq!(pool.shutdown(Duration::from_secs(5)), 0);
        assert_eq!((body(&slow), body(&queued)), (b"/lento".to_vec(), b"/fila".to_vec()));
        assert!(matches!(send(&pool, "/"), Err(Busy)));

        let (pool, gate) = blocked(config(1, 4));
        let _running = send(&pool, "/").unwrap();
        assert_eq!(pool.shutdown(Duration::from_millis(100)), 1);
        gate.store(true, Ordering::SeqCst);
    }
}
