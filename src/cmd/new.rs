use std::path::Path;

use crate::{Result, bundle};

pub fn run(target: &Path) -> Result<()> {
    bundle::write_template(target)?;
    println!("Projeto criado em {0}. Agora: cd {0} && canivete serve", target.display());

    Ok(())
}
