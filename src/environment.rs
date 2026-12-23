//! Pasta de trabalho, `.env` e pasta de dados, antes de o PHP subir.

use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{self, Path, PathBuf};
use std::process;

use crate::bundle::{self, Bundle};
use crate::{Result, dotenv, log};

/// Pasta que a aplicação pode gravar. O runtime sempre a define; `storage_path()` lê daqui.
const DATA: &str = "CANIVETE_DATA";
const LARAVEL_STORAGE: &str = "LARAVEL_STORAGE_PATH";
/// O `storage/` de um projeto Laravel novo.
const LARAVEL_FOLDERS: [&str; 8] = [
    "app/private",
    "app/public",
    "framework/cache/data",
    "framework/cache/locks",
    "framework/sessions",
    "framework/testing",
    "framework/views",
    "logs",
];

/// Carrega o `.env` e vai para a raiz da aplicação. No executável empacotado, o `.env` e a pasta de
/// dados ficam ao lado dele, e a raiz é a pasta extraída, que troca a cada `build`.
///
/// # Safety
/// Nenhuma outra thread pode estar em execução: o ambiente do processo não tem trava.
pub unsafe fn enter(bundle: Option<&Bundle>, data: Option<PathBuf>) -> Result<()> {
    let Some(bundle) = bundle else {
        if data.is_some() {
            return Err("--data só vale no executável gerado por canivete build; no projeto, os dados ficam em \
                        storage/"
                .into());
        }
        let root = env::current_dir()?;
        // SAFETY: garantido por quem chama, aqui e abaixo.
        unsafe {
            dotenv::load(&root)?;
            env::set_var(DATA, root.join("storage"));
        }
        return Ok(());
    };

    let executable = env::current_exe()?.canonicalize()?;
    let folder = executable.parent().ok_or("o executável não está em uma pasta")?;
    // SAFETY: ver acima.
    unsafe { dotenv::load(folder)? };
    let data = data_folder(data.map(path::absolute).transpose()?, env::var_os(DATA), &executable);
    prepare_data(&data)?;
    let root = bundle.extract(&executable, &data)?;
    // SAFETY: ver acima.
    unsafe {
        env::set_var(DATA, &data);
        if is_laravel(&root) {
            keep_laravel_data(&data)?;
        }
    }
    env::set_current_dir(root)?;

    Ok(())
}

pub fn is_laravel(root: &Path) -> bool {
    root.join("artisan").is_file()
}

/// Depois de `enter`: onde o Laravel desta aplicação grava.
pub fn laravel_storage(root: &Path) -> PathBuf {
    env::var_os(LARAVEL_STORAGE).map_or_else(|| root.join("storage"), PathBuf::from)
}

/// Depois de `enter`: a pasta de dados, quando ela não é a do projeto.
pub fn separate_data(root: &Path) -> Option<PathBuf> {
    env::var_os(DATA).map(PathBuf::from).filter(|data| *data != root.join("storage"))
}

/// Nada depende de onde o comando foi chamado: caminho relativo na variável parte da pasta do executável.
fn data_folder(option: Option<PathBuf>, variable: Option<OsString>, executable: &Path) -> PathBuf {
    let chosen = option.or_else(|| variable.filter(|folder| !folder.is_empty()).map(PathBuf::from));
    let folder = chosen.unwrap_or_else(|| bundle::data_beside(executable));

    // Caminho absoluto não é alterado por `join`.
    executable.parent().unwrap_or(executable).join(folder)
}

/// Descobre agora, e não no primeiro pedido, que os dados não teriam onde ficar, e marca a pasta para que
/// nenhum `build` a leve.
fn prepare_data(data: &Path) -> Result<()> {
    let probe = data.join(format!(".canivete-{}", process::id()));
    let marker = data.join(bundle::DATA_MARKER);
    let prepared = bundle::private_folder(data).and_then(|()| File::create(&probe)).and_then(|_| {
        // Pode ser de outro usuário, que não deixa abri-la para gravar.
        if marker.exists() { Ok(()) } else { File::create(&marker).map(drop) }
    });
    prepared.map_err(|error| {
        format!("não consigo gravar em {}: {error}; escolha outra pasta com --data", data.display())
    })?;
    // Outra instância com o mesmo número de processo, em outro contêiner, pode ter apagado antes.
    let _ = fs::remove_file(probe);

    Ok(())
}

/// Por padrão o Laravel gravaria banco, sessões e uploads dentro da pasta extraída.
///
/// # Safety
/// Nenhuma outra thread pode estar em execução: o ambiente do processo não tem trava.
unsafe fn keep_laravel_data(data: &Path) -> Result<()> {
    if env::var_os(LARAVEL_STORAGE).is_none() {
        // SAFETY: garantido por quem chama, aqui e abaixo.
        unsafe { env::set_var(LARAVEL_STORAGE, data) };
    }
    let storage = laravel_storage(data);
    // Relativo, cairia na pasta do código, e o próximo `build` deixaria os uploads para trás.
    if storage.is_relative() {
        return Err(format!("{LARAVEL_STORAGE} precisa ser um caminho absoluto: {}", storage.display()).into());
    }
    for folder in LARAVEL_FOLDERS {
        let folder = storage.join(folder);
        bundle::private_folder(&folder).map_err(|error| format!("não consegui criar {}: {error}", folder.display()))?;
    }

    if env::var_os("DB_CONNECTION").is_some_and(|connection| connection != "sqlite") {
        return Ok(());
    }
    match env::var_os("DB_DATABASE").map(PathBuf::from) {
        // SAFETY: ver acima.
        None => unsafe { env::set_var("DB_DATABASE", data.join("database.sqlite")) },
        Some(database) if database.is_relative() && database != Path::new(":memory:") => {
            log::line(format_args!(
                "canivete: DB_DATABASE={} fica na pasta do código, que o próximo build troca; use um caminho absoluto",
                database.display()
            ));
        }
        Some(_) => {}
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_folder_follows_option_then_variable_then_executable() {
        let folder = |option: Option<&str>, variable: Option<&str>| {
            data_folder(option.map(PathBuf::from), variable.map(OsString::from), Path::new("/srv/loja"))
        };

        assert_eq!(folder(Some("/a"), Some("/b")), Path::new("/a"));
        assert_eq!(folder(None, Some("/b")), Path::new("/b"));
        assert_eq!(folder(None, Some("b")), Path::new("/srv/b"));
        assert_eq!(folder(None, Some("")), Path::new("/srv/loja-dados"));
        assert_eq!(folder(None, None), Path::new("/srv/loja-dados"));
    }
}
