mod bundle;
mod cmd;
mod config;
mod dotenv;
mod environment;
mod http;
mod log;
mod php;
mod pool;
mod target;
mod tasks;

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use lexopt::Parser;
use lexopt::prelude::*;

use crate::bundle::Bundle;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const HELP: &str = "\
Uso: canivete <comando>

  new <nome>                 cria um projeto
  serve [--port N]           serve o projeto da pasta atual
  dev [--port N]             serve relendo o código a cada requisição, com os erros na tela
  run <arquivo.php> [args]   roda um script
  check                      confere a sintaxe dos .php do projeto e as extensões que ele pede
  build [-o arquivo]         gera um executável com o projeto dentro
        [--stub runtime]     usa o canivete de outro sistema no lugar deste
  version                    mostra as versões e as extensões do PHP
  licenses                   mostra as licenças do que vai dentro do executável

O executável gerado serve a aplicação quando chamado sem comando. serve e run aceitam nele
--data <pasta>, para gravar fora de <executável>-dados.";

fn main() -> ExitCode {
    match run() {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            log::line(format_args!("canivete: {error}"));
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<u8> {
    let mut arguments: Vec<OsString> = env::args_os().skip(1).collect();
    let bundle = Bundle::open()?;
    let starts_with_option = arguments.first().is_none_or(|first| first.to_string_lossy().starts_with('-'));
    let command = match (&bundle, starts_with_option) {
        (_, false) => arguments.remove(0).to_string_lossy().into_owned(),
        (Some(_), true) => "serve".to_owned(),
        (None, true) => String::new(),
    };
    let mut parser = Parser::from_args(arguments);

    match command.as_str() {
        "new" => {
            let name = single_value(&mut parser, "o nome do projeto")?;
            cmd::new::run(&name)?;
        }
        "serve" | "dev" => {
            let (mut port, mut data) = (None, None);
            while let Some(argument) = parser.next()? {
                match argument {
                    Long("port") => port = Some(parser.value()?.parse()?),
                    Long("data") => data = Some(parser.value()?.into()),
                    _ => return Err(argument.unexpected().into()),
                }
            }
            // SAFETY: nenhuma thread foi criada até aqui.
            unsafe { environment::enter(bundle.as_ref(), data)? };
            cmd::serve::run(port, command == "dev")?;
        }
        "run" => {
            let mut data = None;
            let script = loop {
                match parser.next()?.ok_or("informe o arquivo PHP")? {
                    Long("data") => data = Some(parser.value()?.into()),
                    Value(script) => break PathBuf::from(script),
                    argument => return Err(argument.unexpected().into()),
                }
            };
            // Daqui em diante, tudo é do script.
            let rest = parser.raw_args()?.collect();
            // SAFETY: nenhuma thread foi criada até aqui.
            unsafe { environment::enter(bundle.as_ref(), data)? };
            return cmd::run::run(&script, rest);
        }
        "build" => {
            let (mut output, mut stub) = (None, None);
            while let Some(argument) = parser.next()? {
                match argument {
                    Short('o') => output = Some(parser.value()?.into()),
                    Long("stub") => stub = Some(parser.value()?.into()),
                    _ => return Err(argument.unexpected().into()),
                }
            }
            cmd::build::run(output, stub)?;
        }
        "check" => {
            if let Some(argument) = parser.next()? {
                return Err(argument.unexpected().into());
            }
            return cmd::check::run(true);
        }
        "version" => return cmd::run::version(),
        "licenses" => cmd::licenses::run()?,
        "" | "help" => println!("{HELP}"),
        other => return Err(format!("comando desconhecido: {other}\n\n{HELP}").into()),
    }

    Ok(0)
}

fn single_value(parser: &mut Parser, what: &str) -> Result<PathBuf> {
    let value = match parser.next()? {
        Some(Value(value)) => PathBuf::from(value),
        Some(argument) => return Err(argument.unexpected().into()),
        None => return Err(format!("informe {what}").into()),
    };
    if let Some(argument) = parser.next()? {
        return Err(argument.unexpected().into());
    }

    Ok(value)
}
