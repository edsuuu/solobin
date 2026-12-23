//! Log no stderr.

use std::fmt;
use std::io::{self, Write};

/// `eprintln!` entra em panic quando quem lia o stderr já saiu, e o panic leva junto a thread. Aqui a
/// linha se perde e o resto continua.
pub fn line(message: fmt::Arguments) {
    let _ = writeln!(io::stderr(), "{message}");
}
