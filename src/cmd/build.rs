use std::env;
use std::path::{self, PathBuf};
use std::time::Instant;

use crate::bundle::{self, Bundle};
use crate::cmd::check;
use crate::config::Config;
use crate::{Result, log};

/// `stub`: runtime de outro sistema que recebe o projeto no lugar deste executável.
pub fn run(output: Option<PathBuf>, stub: Option<PathBuf>) -> Result<()> {
    if Bundle::open()?.is_some() {
        return Err("este executável já tem uma aplicação dentro; rode o build com o canivete original".into());
    }
    let project = env::current_dir()?;
    let config = Config::load(&project)?;
    config.mode(&project)?;
    let name = project.file_name().ok_or("a pasta do projeto não tem nome")?;
    let output = path::absolute(output.unwrap_or_else(|| name.into()))?;
    if output.is_dir() {
        return Err(format!("{} é uma pasta; escolha outro nome com -o", output.display()).into());
    }
    if check::run(stub.is_none())? != 0 {
        return Err("corrija os erros acima; nenhum executável foi gerado".into());
    }

    let start = Instant::now();
    let runtime = stub.as_deref().map_or_else(env::current_exe, |stub| Ok(stub.to_owned()))?;
    let built = bundle::build(&project, &runtime, &output, &config.build.exclude)?;
    let megabytes = output.metadata()?.len() as f64 / 1_000_000.0;
    println!(
        "{} ({megabytes:.1} MB em {} ms), gerado para {}",
        output.display(),
        start.elapsed().as_millis(),
        built.target,
    );
    if !built.left_out.is_empty() {
        println!("Ficou de fora:");
        built.left_out.iter().for_each(|path| println!("  {}", path.display()));
    }
    if stub.is_some() {
        log::line(format_args!("canivete: as extensões do PHP em {} não foram conferidas", runtime.display()));
    }

    Ok(())
}
