use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::thread;

use crate::config::Config;
use crate::php::Engine;
use crate::pool::STACK_SIZE;
use crate::{Result, bundle};

const INI: &str = "display_errors=1\nlog_errors=0\n";
/// Como no `php` da linha de comando: migração e fila não herdam o prazo de um pedido HTTP.
const NO_TIME_LIMIT: &str = "max_execution_time=0\n";

pub fn run(script: &Path, arguments: Vec<OsString>) -> Result<u8> {
    let config = Config::load(&env::current_dir()?)?;

    execute(&config, script, arguments)
}

pub fn version() -> Result<u8> {
    let script = bundle::framework()?.join("version.php");
    println!("Canivete {}", env!("CARGO_PKG_VERSION"));

    execute(&Config::default(), &script, Vec::new())
}

fn execute(config: &Config, script: &Path, arguments: Vec<OsString>) -> Result<u8> {
    if !script.is_file() {
        return Err(format!("não achei {}", script.display()).into());
    }
    let engine = Engine::start(c"cli", &format!("{INI}{}{NO_TIME_LIMIT}", config.ini()), false)?;
    let script = script.to_owned();
    let execution =
        thread::Builder::new().stack_size(STACK_SIZE).spawn(move || engine.attach().run_script(&script, arguments))?;

    execution.join().map_err(|_| "a execução do PHP foi interrompida")?
}
