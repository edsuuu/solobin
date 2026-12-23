//! Vigia de tempo: uma thread para o processo inteiro, com relógio de parede.
//!
//! O alarme do próprio PHP é um sinal do processo; no macOS com threads ele mata o servidor.

use std::ffi::c_void;
use std::io;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Depois do prazo, a marca é refeita até a execução terminar: uma função de encerramento também pode travar.
const INSIST: Duration = Duration::from_secs(1);

/// Espelho de `cv_thread` em `shim.h`.
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct Interrupter {
    vm_interrupt: *mut c_void,
    timed_out: *mut c_void,
}

// SAFETY: o shim só usa os dois ponteiros com operações atômicas.
unsafe impl Send for Interrupter {}

unsafe extern "C" {
    fn cv_interrupt(thread: *const Interrupter);
}

impl Interrupter {
    /// Aborta o que a thread estiver executando, na próxima instrução do PHP.
    ///
    /// # Safety
    /// A thread do PHP dona dos ponteiros ainda não chamou `cv_thread_detach`.
    pub unsafe fn interrupt(&self) {
        // SAFETY: garantido por quem chama.
        unsafe { cv_interrupt(self) };
    }
}

struct Watched {
    thread: Interrupter,
    deadline: Instant,
}

// ponytail: uma trava para todas as threads; cada pedido a segura por nanossegundos. Se pesar, uma por thread.
static WATCHED: Mutex<Vec<Watched>> = Mutex::new(Vec::new());
static CHANGED: Condvar = Condvar::new();

fn watched() -> MutexGuard<'static, Vec<Watched>> {
    WATCHED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Uma vez por processo.
pub fn start() -> io::Result<()> {
    thread::Builder::new().name("vigia".into()).spawn(watch)?;

    Ok(())
}

/// Conta o prazo a partir de agora, no lugar do anterior. Zero ou menos tira o prazo, como no PHP.
pub fn arm(thread: Interrupter, seconds: i64) {
    let limit = u64::try_from(seconds).ok().filter(|seconds| *seconds > 0).map(Duration::from_secs);
    let deadline = limit.and_then(|limit| Instant::now().checked_add(limit));
    let mut watched = watched();
    watched.retain(|entry| entry.thread != thread);
    if let Some(deadline) = deadline {
        watched.push(Watched { thread, deadline });
        CHANGED.notify_one();
    }
}

/// Quando retorna, o vigia não marca mais a thread; uma marca já feita ainda precisa de `cv_clear_interrupt`.
pub fn disarm(thread: Interrupter) {
    watched().retain(|entry| entry.thread != thread);
}

/// Quando a thread será marcada, se houver prazo.
pub fn deadline(thread: Interrupter) -> Option<Instant> {
    watched().iter().find(|entry| entry.thread == thread).map(|entry| entry.deadline)
}

fn watch() {
    let mut watched = watched();
    loop {
        let now = Instant::now();
        for entry in watched.iter_mut().filter(|entry| entry.deadline <= now) {
            // SAFETY: a thread sai da lista antes do `cv_thread_detach`, e a lista está travada.
            unsafe { entry.thread.interrupt() };
            entry.deadline = now + INSIST;
        }
        let next = watched.iter().map(|entry| entry.deadline).min();
        watched = match next {
            Some(deadline) => {
                let wait = CHANGED.wait_timeout(watched, deadline.saturating_duration_since(now));
                wait.unwrap_or_else(PoisonError::into_inner).0
            }
            None => CHANGED.wait(watched).unwrap_or_else(PoisonError::into_inner),
        };
    }
}
