//! Leitor de `.env`, com as regras do `vlucas/phpdotenv` que o Laravel usa.

use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use crate::Result;

/// Põe as variáveis de `folder/.env` no ambiente do processo. A que já existe não muda.
///
/// # Safety
/// Nenhuma outra thread pode estar em execução: o ambiente do processo não tem trava.
pub unsafe fn load(folder: &Path) -> Result<()> {
    let path = folder.join(".env");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("não consegui ler {}: {error}", path.display()).into()),
    };
    let variables = parse(&text, |name| env::var(name).ok())
        .map_err(|(line, reason)| format!("{}, linha {line}: {reason}", path.display()))?;
    for (name, value) in variables {
        if env::var_os(&name).is_none() {
            // SAFETY: garantido por quem chama. `parse` não deixa passar nome inválido nem NUL.
            unsafe { env::set_var(name, value) };
        }
    }

    Ok(())
}

/// Nome repetido fica com o último valor. O erro traz o número da linha.
// ponytail: valor em várias linhas é erro; para aceitar, `quoted` teria de receber o resto do arquivo.
fn parse(
    text: &str,
    real: impl Fn(&str) -> Option<String>,
) -> std::result::Result<Vec<(String, String)>, (usize, &'static str)> {
    let mut variables: Vec<(String, String)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lookup = |name: &str| {
            real(name).or_else(|| variables.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone()))
        };
        let (name, value) = parse_line(line, lookup).map_err(|reason| (index + 1, reason))?;
        variables.retain(|(known, _)| *known != name);
        variables.push((name, value));
    }

    Ok(variables)
}

fn parse_line(
    line: &str,
    lookup: impl Fn(&str) -> Option<String>,
) -> std::result::Result<(String, String), &'static str> {
    let (name, value) = line.split_once('=').ok_or("falta o sinal de igual")?;
    let name = name.trim();
    let name = name.strip_prefix("export ").unwrap_or(name).trim_start();
    if name.is_empty() || !name.chars().all(|letter| letter.is_ascii_alphanumeric() || "_.".contains(letter)) {
        return Err("nome de variável inválido");
    }
    if value.contains('\0') {
        return Err("o valor tem um byte nulo");
    }

    let value = value.trim_start();
    let value = if let Some(quoted) = value.strip_prefix('\'') {
        let (value, rest) = quoted.split_once('\'').ok_or("aspas sem fechar; valor em várias linhas não é aceito")?;
        only_comment(rest)?;
        value.to_owned()
    } else if let Some(quoted) = value.strip_prefix('"') {
        double_quoted(quoted, lookup)?
    } else {
        let value = value.split('#').next().unwrap_or_default().trim_end();
        if value.contains(char::is_whitespace) {
            return Err("valor com espaço precisa de aspas");
        }
        expand(value, lookup)
    };

    Ok((name.to_owned(), value))
}

fn only_comment(rest: &str) -> std::result::Result<(), &'static str> {
    let rest = rest.trim_start();
    if rest.is_empty() || rest.starts_with('#') {
        return Ok(());
    }

    Err("há texto depois das aspas")
}

fn double_quoted(text: &str, lookup: impl Fn(&str) -> Option<String>) -> std::result::Result<String, &'static str> {
    let mut value = String::new();
    // Trecho ainda sem escape: só nele `${NOME}` é trocado.
    let mut plain = String::new();
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter == '"' {
            only_comment(letters.as_str())?;
            return Ok(value + &expand(&plain, lookup));
        }
        if letter != '\\' {
            plain.push(letter);
            continue;
        }
        value += &expand(&std::mem::take(&mut plain), &lookup);
        value.push(match letters.next() {
            Some(same @ ('"' | '\\' | '$')) => same,
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('f') => '\x0c',
            Some('v') => '\x0b',
            _ => return Err("escape desconhecido entre aspas duplas"),
        });
    }

    Err("aspas sem fechar; valor em várias linhas não é aceito")
}

/// Troca `${NOME}` pelo valor. Nome sem valor fica como está.
fn expand(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut expanded = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("${") {
        expanded += before;
        let Some((name, after)) = after.split_once('}') else {
            return expanded + "${" + after;
        };
        expanded += &lookup(name).unwrap_or_else(|| format!("${{{name}}}"));
        rest = after;
    }

    expanded + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> std::result::Result<Vec<(String, String)>, (usize, &'static str)> {
        parse(text, |name| (name == "REAL").then(|| "ambiente".to_owned()))
    }

    #[test]
    fn values_follow_the_dotenv_rules() {
        for (line, expected) in [
            ("A=1", "1"),
            ("A=", ""),
            ("  export A = valor  ", "valor"),
            ("A=valor # nota", "valor"),
            ("A=valor#nota", "valor"),
            ("A=\"com espaço # e jogo da velha\" # nota", "com espaço # e jogo da velha"),
            ("A='sem $troca ${REAL} \\n'", "sem $troca ${REAL} \\n"),
            (r#"A="linha\n\"aspas\" \$5 \\""#, "linha\n\"aspas\" $5 \\"),
            (r#"A="\${REAL} ${REAL}""#, "${REAL} ambiente"),
            ("A=${REAL}/x", "ambiente/x"),
            ("A=${NADA}-${aberto", "${NADA}-${aberto"),
            ("A=base64:abc+/==", "base64:abc+/=="),
        ] {
            assert_eq!(read(line), Ok(vec![("A".to_owned(), expected.to_owned())]), "{line}");
        }
    }

    #[test]
    fn earlier_names_are_available_and_the_last_value_wins() {
        let variables = read("# topo\r\n\r\nA=1\r\nREAL=arquivo\r\nB=${A}${REAL}\r\nA=2\r\n").unwrap();
        let expected = [("REAL", "arquivo"), ("B", "1ambiente"), ("A", "2")];
        assert_eq!(variables, expected.map(|(name, value)| (name.to_owned(), value.to_owned())));
    }

    #[test]
    fn invalid_lines_say_where() {
        for text in
            ["\nSEM_IGUAL", "\nA B=1", "\n=1", "\nA=\"abre", "\nA='abre", "\nA=\"a\" b", "\nA=a b", "\nA=\"\\q\""]
        {
            assert_eq!(read(text).unwrap_err().0, 2, "{text}");
        }
    }
}
