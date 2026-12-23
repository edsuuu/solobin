use std::env;
use std::error::Error;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let php = env::var_os("PHP_ROOT").map_or_else(|| manifest.join(".php/minimo"), PathBuf::from);
    let library = php.join("lib/libphp.a");
    if !library.exists() {
        return Err(format!("não achei {}; rode scripts/php-minimo.sh ou defina PHP_ROOT", library.display()).into());
    }

    let mut shim = cc::Build::new();
    shim.file("src/php/shim.c")
        .define("CANIVETE_VERSION", format!("\"{}\"", env::var("CARGO_PKG_VERSION")?).as_str())
        .flag_if_supported("-Wno-unused-parameter");
    for include in php_config(&php, "--includes")? {
        shim.flag(include);
    }
    shim.compile("shim");

    println!("cargo:rustc-link-search=native={}", php.join("lib").display());
    println!("cargo:rustc-link-lib=static=php");
    link_system_libraries(&php)?;
    if env::var("CARGO_CFG_TARGET_OS")? == "macos" {
        // Lugar para o comando que a libsui acrescenta: sem ele, `canivete build` escreve sobre o código.
        println!("cargo:rustc-link-arg-bins=-Wl,-headerpad,0x1000");
    }

    for folder in ["php", "templates/novo", "licenses"] {
        let name = folder.replace('/', "-") + ".tar";
        pack(&manifest.join(folder), &out.join(name))?;
        println!("cargo:rerun-if-changed={folder}");
    }

    println!("cargo:rerun-if-changed=src/php/shim.c");
    println!("cargo:rerun-if-changed=src/php/shim.h");
    println!("cargo:rerun-if-changed={}", library.display());
    println!("cargo:rerun-if-env-changed=PHP_ROOT");

    Ok(())
}

fn php_config(php: &Path, option: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let output = Command::new(php.join("bin/php-config")).arg(option).output()?;
    if !output.status.success() {
        return Err(format!("php-config {option} falhou").into());
    }

    Ok(String::from_utf8(output.stdout)?.split_whitespace().map(str::to_owned).collect())
}

fn link_system_libraries(php: &Path) -> Result<(), Box<dyn Error>> {
    let mut flags = php_config(php, "--ldflags")?;
    flags.extend(php_config(php, "--libs")?);

    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        if let Some(name) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={name}");
        } else if let Some(folder) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={folder}");
        } else if flag == "-framework" {
            let name = flags.next().ok_or("php-config: -framework sem nome")?;
            println!("cargo:rustc-link-lib=framework={name}");
        } else {
            println!("cargo:rustc-link-arg={flag}");
        }
    }

    Ok(())
}

fn pack(folder: &Path, target: &Path) -> Result<(), Box<dyn Error>> {
    let mut archive = tar::Builder::new(File::create(target)?);
    archive.mode(tar::HeaderMode::Deterministic);
    archive.append_dir_all("", folder)?;
    archive.finish()?;

    Ok(())
}
