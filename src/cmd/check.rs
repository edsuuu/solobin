use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::thread;

use crate::config::Config;
use crate::php::Engine;
use crate::pool::STACK_SIZE;
use crate::{Result, bundle, log};

/// Sem `opcache.enable_cli`, a linha de comando não tem `opcache_compile_file`.
const INI: &str = "display_errors=stderr\nlog_errors=0\nopcache.enable_cli=1\n";

/// Compila cada `.php` do projeto, sem executar, e com `extensions` confere se este PHP tem as que ele
/// pede. Devolve 1 se houver erro de sintaxe; extensão que falta é erro, porque não se corrige no código.
pub fn run(extensions: bool) -> Result<u8> {
    let root = env::current_dir()?;
    let config = Config::load(&root)?;
    let mut files = Vec::new();
    collect(&root, Path::new(""), &mut files)?;
    files.sort();
    let framework = bundle::framework()?;
    let engine = Engine::start(c"cli", &format!("{INI}{}", config.ini()), false)?;

    let execution = thread::Builder::new().stack_size(STACK_SIZE).spawn(move || -> Result<u8> {
        let php = engine.attach();
        let total = files.len();
        let mut failed = 0;
        for file in files {
            if php.run_script(&framework.join("check.php"), vec![file])? != 0 {
                failed += 1;
            }
        }
        if failed == 0 {
            println!("{total} arquivo(s) sem erro de sintaxe");
        }
        let supported = !extensions || php.run_script(&framework.join("extensions.php"), Vec::new())? == 0;
        if failed > 0 {
            log::line(format_args!("canivete: {failed} de {total} arquivo(s) com erro"));
            return Ok(1);
        }
        if !supported {
            return Err("faltam extensões no PHP deste canivete".into());
        }

        Ok(0)
    })?;

    execution.join().map_err(|_| "a execução do PHP foi interrompida")?
}

/// Caminhos relativos à raiz. Ficam de fora dependências e pastas ocultas; link simbólico não é seguido.
fn collect(root: &Path, folder: &Path, files: &mut Vec<OsString>) -> Result<()> {
    for entry in fs::read_dir(root.join(folder))? {
        let entry = entry?;
        let name = entry.file_name();
        let relative = folder.join(&name);
        let kind = entry.file_type()?;
        if kind.is_file() && relative.extension().is_some_and(|extension| extension == "php") {
            files.push(relative.into_os_string());
            continue;
        }
        let skipped = name == "vendor" || name == "node_modules" || name.as_encoded_bytes().starts_with(b".");
        if kind.is_dir() && !skipped {
            collect(root, &relative, files)?;
        }
    }

    Ok(())
}
