use std::io::{self, ErrorKind, Write};

use crate::Result;

/// O aviso e as licenças de tudo que vai dentro do executável, inclusive no empacotado.
pub fn run() -> Result<()> {
    match print(&mut io::stdout().lock()) {
        // Quem lia já viu o que queria, como em `canivete licenses | head`.
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => Ok(result?),
    }
}

fn print(output: &mut impl Write) -> io::Result<()> {
    static LICENSES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/licenses.tar"));
    output.write_all(include_bytes!("../../NOTICE"))?;
    for entry in tar::Archive::new(LICENSES).entries()? {
        let mut entry = entry?;
        if entry.header().entry_type().is_file() {
            write!(output, "\n==== licenses/{} ====\n\n", entry.path()?.display())?;
            io::copy(&mut entry, output)?;
        }
    }

    output.flush()
}
