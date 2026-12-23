//! Pacote dentro do executável: `CNVT1` + SHA-256 do tar.gz + tamanho (u64 LE) + tar.gz.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};

use crate::{Result, log, target};

const SECTION: &str = "__canivete";
const MAGIC: &[u8; 5] = b"CNVT1";
const HEADER_LENGTH: usize = 5 + 32 + 8;
const DATA_SUFFIX: &str = "-dados";
/// Arquivo vazio que o runtime deixa na pasta de dados, para um `build` reconhecê-la em qualquer lugar.
pub const DATA_MARKER: &str = ".canivete-dados";

static FRAMEWORK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/php.tar"));

/// Aplicação encontrada dentro do executável em uso.
pub struct Bundle {
    sha: [u8; 32],
    archive: &'static [u8],
}

impl Bundle {
    pub fn open() -> Result<Option<Bundle>> {
        let Some(section) = libsui::find_section(SECTION)? else {
            return Ok(None);
        };

        parse(section).map(Some)
    }

    /// Extrai para o cache na primeira vez. A soma do pacote não é refeita.
    ///
    /// Cada instalação tem a sua cópia, porque a aplicação também grava na pasta do código: o Laravel guarda em
    /// `bootstrap/cache` a chave, as senhas e o caminho do banco, e a de homologação usaria os de produção.
    /// Antes de extrair, avisa: em um Laravel são segundos sem porta aberta.
    pub fn extract(&self, executable: &Path, data: &Path) -> Result<PathBuf> {
        let name = executable.file_name().unwrap_or_default().to_string_lossy();
        let mut key = Sha256::new_with_prefix(self.sha);
        for path in [executable, data] {
            key.update(path.as_os_str().as_bytes());
            key.update([0]);
        }

        let target = cache_entry(&name, &key.finalize().into())?;
        if !target.is_dir() {
            log::line(format_args!("canivete: extraindo a aplicação em {}, só na primeira vez", target.display()));
        }

        extract(target, GzDecoder::new(self.archive))
    }
}

fn parse(section: &'static [u8]) -> Result<Bundle> {
    let damaged = "o pacote dentro do executável está danificado";
    let (head, archive) = section.split_at_checked(HEADER_LENGTH).ok_or(damaged)?;
    let (magic, head) = head.split_at(MAGIC.len());
    let (sha, length) = head.split_at(32);
    if magic != MAGIC {
        return Err(damaged.into());
    }
    let length = usize::try_from(u64::from_le_bytes(length.try_into()?))?;
    // A seção pode vir com preenchimento no fim.
    let archive = archive.get(..length).ok_or(damaged)?;

    Ok(Bundle { sha: sha.try_into()?, archive })
}

/// Pasta com o framework em PHP que viaja dentro do runtime.
pub fn framework() -> Result<PathBuf> {
    extract(cache_entry("runtime", &Sha256::digest(FRAMEWORK).into())?, FRAMEWORK)
}

fn cache_entry(name: &str, key: &[u8; 32]) -> Result<PathBuf> {
    let key: String = key[..6].iter().map(|byte| format!("{byte:02x}")).collect();

    Ok(cache_folder()?.join(format!("{name}-{key}")))
}

/// Extrai em uma pasta temporária e renomeia: ninguém vê pasta pela metade.
// ponytail: não há limpeza; cada `build` deixa uma pasta por instalação, que pode ser apagada com o binário parado.
fn extract(target: PathBuf, archive: impl Read) -> Result<PathBuf> {
    if target.is_dir() {
        return Ok(target);
    }

    let mut prefix = target.clone().into_os_string();
    prefix.push(".tmp-");
    let mut temporary = prefix.clone();
    temporary.push(process::id().to_string());
    let temporary = PathBuf::from(temporary);
    let extracted = lock_cache(&target, &prefix).and_then(|_lock| {
        // Quem estava com a trava pode ter extraído enquanto este processo esperava.
        if target.is_dir() {
            return Ok(());
        }
        unpack(archive, &temporary).and_then(|()| publish(&temporary, &target))
    });
    if let Err(error) = extracted {
        // A falha que importa é a da extração, relatada abaixo.
        let _ = fs::remove_dir_all(&temporary);
        return Err(format!(
            "não consegui extrair em {}: {error}; CANIVETE_CACHE escolhe outra pasta",
            target.display()
        )
        .into());
    }

    Ok(target)
}

/// Um processo extrai por vez. Com a trava, toda pasta que começa com `prefix` é de um que foi morto no meio, e
/// sai daqui. O sistema solta a trava de quem morre.
fn lock_cache(target: &Path, prefix: &OsStr) -> Result<Option<File>> {
    let cache = target.parent().ok_or("a pasta do cache não tem nome")?;
    private_folder(cache)?;
    let folder = File::open(cache)?;
    // Sem trava (NFS, por exemplo) as extrações são independentes, e não dá para saber o que é sobra.
    if folder.lock().is_err() {
        return Ok(None);
    }
    for entry in fs::read_dir(cache)? {
        let path = entry?.path();
        if path.as_os_str().as_bytes().starts_with(prefix.as_bytes()) {
            fs::remove_dir_all(path)?;
        }
    }

    Ok(Some(folder))
}

/// Só arquivo e pasta, e nada que saia de `folder`.
fn unpack(archive: impl Read, folder: &Path) -> Result<()> {
    private_folder(folder)?;
    let mut archive = tar::Archive::new(archive);
    // No pacote a data é sempre a mesma. Com a da extração, o ETag de `public/` muda a cada versão.
    archive.set_preserve_mtime(false);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let kind = entry.header().entry_type();
        if !(kind.is_file() || kind.is_dir()) || !is_inside(&path) {
            return Err(format!("o pacote tem uma entrada que não é aceita: {}", path.display()).into());
        }
        entry.unpack_in(folder)?;
    }

    Ok(())
}

fn publish(temporary: &Path, target: &Path) -> Result<()> {
    match fs::rename(temporary, target) {
        // Outra instância terminou antes; a pasta dela tem o mesmo conteúdo.
        Err(_) if target.is_dir() => Ok(fs::remove_dir_all(temporary)?),
        result => Ok(result?),
    }
}

/// Caminho relativo sem `..`.
pub fn is_inside(path: &Path) -> bool {
    path.components().all(|part| matches!(part, Component::Normal(_)))
}

/// Cria a pasta, e as que faltarem até ela, só para este usuário.
pub fn private_folder(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

fn cache_folder() -> Result<PathBuf> {
    // SAFETY: a chamada não tem pré-condição e nunca falha.
    let user = unsafe { libc::geteuid() };
    let shared = PathBuf::from(format!("/tmp/canivete-{user}"));
    // Sem HOME, `home_dir` consulta o cadastro do usuário no sistema.
    let folder = choose_cache(env::var_os("CANIVETE_CACHE"), env::home_dir(), &shared)?;
    if folder == shared {
        private_folder(&shared)?;
        ensure_private(&shared, user)?;
    }

    Ok(folder)
}

/// `CANIVETE_CACHE`, a pasta do usuário ou, para quem não tem nenhuma, `shared`.
fn choose_cache(variable: Option<OsString>, home: Option<PathBuf>, shared: &Path) -> Result<PathBuf> {
    if let Some(folder) = variable.filter(|folder| !folder.is_empty()).map(PathBuf::from) {
        // Relativo, mudaria no meio do caminho: o executável troca de pasta ao iniciar.
        if folder.is_relative() {
            return Err(format!("CANIVETE_CACHE precisa ser um caminho absoluto: {}", folder.display()).into());
        }
        return Ok(folder);
    }
    let folder = if cfg!(target_os = "macos") { "Library/Caches/canivete" } else { ".cache/canivete" };

    Ok(home.filter(|home| home.is_absolute()).map_or_else(|| shared.to_owned(), |home| home.join(folder)))
}

/// Em `/tmp`, outro usuário pode ter criado a pasta antes, para pôr nela o código que vamos executar.
fn ensure_private(folder: &Path, user: u32) -> Result<()> {
    let found = fs::symlink_metadata(folder)?;
    if !found.is_dir() || found.uid() != user || found.mode() & 0o077 != 0 {
        return Err(format!("{} não é só deste usuário; defina CANIVETE_CACHE", folder.display()).into());
    }

    Ok(())
}

/// Onde o executável grava, quando ninguém escolhe outra pasta.
pub fn data_beside(executable: &Path) -> PathBuf {
    let mut folder = executable.as_os_str().to_owned();
    folder.push(DATA_SUFFIX);

    folder.into()
}

pub struct Built {
    /// Sistema e arquitetura em que o executável roda.
    pub target: &'static str,
    /// O que as regras deixaram de fora, a partir da raiz do projeto.
    pub left_out: Vec<PathBuf>,
}

/// Junta `runtime` com o projeto e grava em `output`.
pub fn build(project: &Path, runtime: &Path, output: &Path, exclude: &[PathBuf]) -> Result<Built> {
    let bytes = fs::read(runtime).map_err(|error| format!("não consegui ler {}: {error}", runtime.display()))?;
    let target = target::describe(&bytes).map_err(|reason| format!("{}: {reason}", runtime.display()))?;
    if project.join(DATA_MARKER).exists() {
        return Err(format!(
            "o projeto é também a pasta de dados de um executável, e o banco e as sessões iriam no pacote; tire-os \
             daqui e apague {DATA_MARKER}"
        )
        .into());
    }

    let mut packer = Packer {
        archive: tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default())),
        project,
        output,
        exclude,
        left_out: Vec::new(),
    };
    packer.archive.mode(tar::HeaderMode::Deterministic);
    packer.append_folder(Path::new(""))?;
    let archive = packer.archive.into_inner()?.finish()?;

    let mut section = Vec::with_capacity(HEADER_LENGTH + archive.len());
    section.extend_from_slice(MAGIC);
    section.extend_from_slice(&Sha256::digest(&archive));
    section.extend_from_slice(&(archive.len() as u64).to_le_bytes());
    section.extend_from_slice(&archive);

    let mut partial = output.as_os_str().to_owned();
    partial.push(format!(".tmp-{}", process::id()));
    let partial = PathBuf::from(partial);
    // Renomear no fim: trocar os bytes de um executável assinado em uso faz o macOS matá-lo.
    let written = write_executable(bytes, section, &partial).and_then(|()| Ok(fs::rename(&partial, output)?));
    if let Err(error) = written {
        // A falha que importa é a da gravação, relatada abaixo.
        let _ = fs::remove_file(&partial);
        return Err(format!("não consegui gravar {}: {error}", output.display()).into());
    }

    Ok(Built { target, left_out: packer.left_out })
}

fn write_executable(runtime: Vec<u8>, section: Vec<u8>, path: &Path) -> Result<()> {
    let mut file = File::create(path)?;
    if libsui::utils::is_macho(&runtime) {
        libsui::Macho::from(runtime)?.write_section(SECTION, section)?.build_and_sign(&mut file)?;
    } else {
        libsui::Elf::new(&runtime).append(SECTION, &section, &mut file)?;
    }
    file.flush()?;
    file.set_permissions(fs::Permissions::from_mode(0o755))?;

    Ok(())
}

struct Packer<'a> {
    archive: tar::Builder<GzEncoder<Vec<u8>>>,
    project: &'a Path,
    output: &'a Path,
    exclude: &'a [PathBuf],
    left_out: Vec<PathBuf>,
}

impl Packer<'_> {
    /// Em ordem alfabética e sem datas: o mesmo projeto gera sempre a mesma soma e a mesma pasta de cache.
    // ponytail: recusa todo link simbólico, também o que fica dentro do projeto; segui-lo pede cuidado com
    // ciclos e com link que dá outro nome a um segredo.
    fn append_folder(&mut self, folder: &Path) -> Result<()> {
        let mut names = Vec::new();
        for entry in fs::read_dir(self.project.join(folder))? {
            names.push(entry?.file_name());
        }
        names.sort();

        for name in names {
            let relative = folder.join(name);
            let path = self.project.join(&relative);
            if path == self.output {
                continue;
            }
            if is_excluded(&relative) || self.exclude.contains(&relative) || self.is_data(&path) {
                self.left_out.push(relative);
                continue;
            }
            let kind = fs::symlink_metadata(&path)?.file_type();
            if kind.is_dir() {
                self.archive.append_dir(&relative, &path)?;
                self.append_folder(&relative)?;
            } else if kind.is_file() {
                self.archive.append_path_with_name(&path, &relative)?;
            } else if is_storage_link(&relative, &path) {
                self.left_out.push(relative);
            } else {
                return Err(format!(
                    "{} é um link simbólico ou arquivo especial, que o pacote não aceita; troque por uma cópia ou \
                     acrescente em [build].exclude",
                    relative.display()
                )
                .into());
            }
        }

        Ok(())
    }

    /// Pasta de dados de um executável que rodou aqui dentro: tem banco e sessões de verdade. O nome cobre a
    /// que voltou de um backup sem os arquivos ocultos.
    fn is_data(&self, path: &Path) -> bool {
        if path.join(DATA_MARKER).exists() {
            return true;
        }
        let Some(executable) = path.to_str().and_then(|path| path.strip_suffix(DATA_SUFFIX)).map(Path::new) else {
            return false;
        };

        path.is_dir() && (executable == self.output || executable.is_file())
    }
}

/// Segredos e dados locais nunca vão dentro do executável distribuído.
fn is_excluded(relative: &Path) -> bool {
    // O macOS não diferencia maiúsculas: `.ENV` funciona como `.env`.
    let name = relative.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if name.starts_with(".env") || ["auth.json", ".git", "node_modules"].contains(&name.as_str()) {
        return true;
    }
    if relative == Path::new("tests") || relative == Path::new("storage") {
        return true;
    }

    (relative.starts_with("bootstrap/cache") && name.ends_with(".php"))
        || (relative.starts_with("database") && name.contains(".sqlite"))
}

/// O link de `artisan storage:link`. Quem serve `/storage` é o runtime, da pasta de dados.
fn is_storage_link(relative: &Path, path: &Path) -> bool {
    relative == Path::new("public/storage") && fs::read_link(path).is_ok_and(|to| to.ends_with("storage/app/public"))
}

/// Grava em `target` o projeto que `canivete new` entrega.
pub fn write_template(target: &Path) -> Result<()> {
    static TEMPLATE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/templates-novo.tar"));
    match fs::create_dir(target) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return Err(format!("{} já existe", target.display()).into());
        }
        result => result?,
    }
    tar::Archive::new(TEMPLATE).unpack(target)?;
    let name = target.file_name().ok_or("o projeto não tem nome")?;
    let mut ignore = File::options().append(true).open(target.join(".gitignore"))?;
    ignore.write_all(&ignored_output(name.as_bytes()))?;

    Ok(())
}

/// Linhas do `.gitignore` para o que `build` gera e o que o executável grava ao rodar ali mesmo.
fn ignored_output(name: &[u8]) -> Vec<u8> {
    let mut escaped = Vec::new();
    for byte in name {
        if b"\\*?[ ".contains(byte) {
            escaped.push(b'\\');
        }
        escaped.push(*byte);
    }
    let comment = "# O executável do canivete build e os dados dele. Uma pasta com o mesmo nome continua no Git.";

    [comment.as_bytes(), b"\n/", &escaped, b"\n!/", &escaped, b"/\n/", &escaped, DATA_SUFFIX.as_bytes(), b"/\n"]
        .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_folder() -> PathBuf {
        let output = process::Command::new("mktemp").args(["-d", "/tmp/canivete-XXXXXX"]).output().unwrap();

        String::from_utf8(output.stdout).unwrap().trim().into()
    }

    #[test]
    fn secrets_and_local_data_stay_out() {
        for path in [
            ".env",
            ".ENV",
            "vendor/pacote/.env.example",
            "auth.json",
            ".git",
            "node_modules",
            "tests",
            "storage",
            "bootstrap/cache/config.php",
            "database/database.sqlite",
            "database/database.sqlite-wal",
        ] {
            assert!(is_excluded(Path::new(path)), "{path} entrou");
        }
        for path in ["routes/web.php", "bootstrap/cache", "database/migrations", "app/storage", "vendor/a/tests"] {
            assert!(!is_excluded(Path::new(path)), "{path} ficou de fora");
        }
    }

    #[test]
    fn cache_is_chosen_without_touching_the_disk() {
        let shared = Path::new("/tmp/canivete-501");
        let choose = |variable: Option<&str>, home: Option<&str>| {
            choose_cache(variable.map(OsString::from), home.map(PathBuf::from), shared)
                .map_err(|error| error.to_string())
        };
        let personal =
            if cfg!(target_os = "macos") { "/casa/Library/Caches/canivete" } else { "/casa/.cache/canivete" };

        assert_eq!(choose(Some("/cache"), Some("/casa")), Ok("/cache".into()));
        assert_eq!(choose(Some(""), Some("/casa")), Ok(personal.into()));
        assert_eq!(choose(None, Some("/casa")), Ok(personal.into()));
        assert_eq!(choose(None, None), Ok(shared.into()));
        assert_eq!(choose(None, Some("")), Ok(shared.into()));
        assert!(choose(Some("cache"), None).unwrap_err().contains("absoluto"));
    }

    #[test]
    fn shared_cache_must_belong_only_to_the_user() {
        // SAFETY: a chamada não tem pré-condição e nunca falha.
        let user = unsafe { libc::geteuid() };
        let folder = temporary_folder();
        let mine = ensure_private(&folder, user).is_ok();
        let from_another = ensure_private(&folder, user + 1).is_ok();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        let open = ensure_private(&folder, user).is_ok();
        fs::remove_dir(&folder).unwrap();

        assert_eq!((mine, from_another, open), (true, false, false));
    }

    #[test]
    fn dangerous_entries_are_refused() {
        let base = temporary_folder();
        let folder = base.join("extraido");
        for (path, kind) in [
            ("../fora", tar::EntryType::Regular),
            ("a/../../fora", tar::EntryType::Regular),
            ("/etc/fora", tar::EntryType::Regular),
            ("atalho", tar::EntryType::Symlink),
            ("atalho", tar::EntryType::Link),
        ] {
            // `tar::Builder` se recusa a escrever estes nomes: o cabeçalho é montado à mão.
            let mut header = tar::Header::new_gnu();
            header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
            header.as_old_mut().linkname[..4].copy_from_slice(b"/etc");
            header.set_entry_type(kind);
            header.set_mode(0o644);
            header.set_size(0);
            header.set_cksum();
            let archive = [&header.as_bytes()[..], &[0; 1024]].concat();

            let error = unpack(&archive[..], &folder).unwrap_err().to_string();
            assert!(error.contains(path), "{path}: {error}");
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 0, "{path}");
        }
        assert_eq!(fs::read_dir(&base).unwrap().count(), 1);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn damaged_section_is_an_error() {
        assert!(parse(b"CNVT1").is_err());
        assert!(parse(&[0; 64]).is_err());
    }
}
