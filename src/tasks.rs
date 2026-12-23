//! Corretor do `parallel()`: entrega um lote às threads de tarefa e espera todas as respostas.

use std::io;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use crate::pool::{Job, Outcome, Pool, PoolConfig, Runner};

/// Fatia do tempo restante que fica com quem chamou, para ele ainda responder depois de um estouro.
const RESERVED_FRACTION: u32 = 10;
const MAX_RESERVED: Duration = Duration::from_secs(1);
/// No encerramento só resta tarefa que ninguém mais espera.
const CLOSE_GRACE: Duration = Duration::from_millis(200);

pub struct Tasks {
    pool: Pool,
}

impl Tasks {
    /// As threads sobem sob demanda. `max_jobs` recicla cada uma, como nos workers HTTP.
    pub fn start<F>(threads: usize, max_jobs: u32, make: F) -> io::Result<Tasks>
    where
        F: Fn() -> Box<dyn Runner> + Send + Sync + 'static,
    {
        // Sem limite de fila: quem chama fica parado até a resposta, então ela não cresce sozinha.
        let config = PoolConfig { threads, queue: usize::MAX, max_jobs, timeout: None, lazy: true, max_stuck: threads };

        Ok(Tasks { pool: Pool::start(config, make)? })
    }

    /// Bloqueia até cada tarefa terminar, falhar ou passar do prazo. A ordem é a dos `payloads`.
    pub fn run(&self, payloads: Vec<Vec<u8>>, caller_deadline: Option<Instant>) -> Vec<Outcome> {
        let deadline = caller_deadline.map(before);
        let mut outcomes: Vec<_> = payloads.iter().map(|_| Outcome::Failed).collect();
        let (sender, receiver) = channel();
        for (index, body) in payloads.into_iter().enumerate() {
            let sender = sender.clone();
            let submitted = self.pool.submit(Job { body, deadline, ..Job::default() }, move |outcome| {
                // Quem recebe só sai depois do último envio.
                let _ = sender.send((index, outcome));
            });
            if submitted.is_err() {
                outcomes[index] = Outcome::Busy;
            }
        }
        drop(sender);
        for (index, outcome) in receiver {
            outcomes[index] = outcome;
        }

        outcomes
    }

    /// Chamar depois que ninguém mais usa `run`.
    pub fn shutdown(&self) {
        self.pool.shutdown(CLOSE_GRACE);
    }
}

fn before(deadline: Instant) -> Instant {
    let left = deadline.saturating_duration_since(Instant::now());

    deadline - (left / RESERVED_FRACTION).min(MAX_RESERVED)
}
