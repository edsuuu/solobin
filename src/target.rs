//! Cabeçalho do runtime que recebe o pacote. A `libsui` confia no arquivo que recebe: um download pela
//! metade a derruba, e um Mach-O sem folga sai com o código estragado, sem aviso.

const LC_SEGMENT_64: usize = 0x19;
const PT_NOTE: usize = 4;
/// O que a `libsui` acrescenta ao cabeçalho Mach-O arm64: um segmento de 72 bytes e uma seção de 80.
const NEW_COMMAND: usize = 72 + 80;

const DAMAGED: &str = "o executável está incompleto ou danificado";
const PACKED: &str = "o executável já tem uma aplicação dentro; use o canivete original";
const UNSUPPORTED: &str = "não é um executável de macOS ou Linux, de 64 bits, arm64 ou x86_64";

/// Sistema e arquitetura, como `macOS arm64`. O erro diz por que o arquivo não pode receber o pacote.
pub fn describe(runtime: &[u8]) -> Result<&'static str, &'static str> {
    if libsui::utils::is_macho(runtime) {
        return macho(runtime).ok_or(DAMAGED)?;
    }
    if libsui::utils::is_elf(runtime) {
        return elf(runtime).ok_or(DAMAGED)?;
    }

    Err(UNSUPPORTED)
}

/// `None` quando um campo aponta para fora do arquivo.
fn macho(bytes: &[u8]) -> Option<Result<&'static str, &'static str>> {
    let name = match number(bytes, 4, 4)? {
        0x0100_000c => "macOS arm64",
        0x0100_0007 => "macOS x86_64",
        _ => return Some(Err(UNSUPPORTED)),
    };
    let commands_end = 32 + number(bytes, 20, 4)?;
    let mut first_section = bytes.len();
    let mut at = 32;
    for _ in 0..number(bytes, 16, 4)? {
        let length = number(bytes, at + 4, 4)?;
        if length < 8 {
            return None;
        }
        if number(bytes, at, 4)? == LC_SEGMENT_64 {
            if bytes.get(at + 8..at + 24)?.starts_with(b"__SUI\0") {
                return Some(Err(PACKED));
            }
            contains(bytes, number(bytes, at + 40, 8)?, number(bytes, at + 48, 8)?)?;
            for section in 0..number(bytes, at + 64, 4)? {
                let offset = number(bytes, at + 72 + section * 80 + 48, 4)?;
                // Seção que só existe na memória tem 0 aqui.
                if offset > 0 {
                    first_section = first_section.min(offset);
                }
            }
        }
        at += length;
    }
    if commands_end + NEW_COMMAND > first_section {
        return Some(Err("o cabeçalho do executável não tem espaço para o pacote; compile-o com -headerpad"));
    }

    Some(Ok(name))
}

/// `None` quando um campo aponta para fora do arquivo.
fn elf(bytes: &[u8]) -> Option<Result<&'static str, &'static str>> {
    let name = match (bytes.get(4..6)?, number(bytes, 18, 2)?) {
        ([2, 1], 62) => "Linux x86_64",
        ([2, 1], 183) => "Linux arm64",
        _ => return Some(Err(UNSUPPORTED)),
    };
    // A tabela de seções costuma ser o fim do arquivo.
    contains(bytes, number(bytes, 40, 8)?, number(bytes, 58, 2)? * number(bytes, 60, 2)?)?;
    let (table, size) = (number(bytes, 32, 8)?, number(bytes, 54, 2)?);
    for index in 0..number(bytes, 56, 2)? {
        let at = table.checked_add(index * size)?;
        let offset = number(bytes, at.checked_add(8)?, 8)?;
        let content = contains(bytes, offset, number(bytes, at.checked_add(32)?, 8)?)?;
        if number(bytes, at, 4)? == PT_NOTE && content.get(12..16) == Some(b"SUI\0") {
            return Some(Err(PACKED));
        }
    }

    Some(Ok(name))
}

fn contains(bytes: &[u8], offset: usize, length: usize) -> Option<&[u8]> {
    bytes.get(offset..offset.checked_add(length)?)
}

/// Inteiro em little-endian, a ordem de todos os alvos aceitos.
fn number(bytes: &[u8], offset: usize, length: usize) -> Option<usize> {
    let field = contains(bytes, offset, length)?;

    usize::try_from(field.iter().rev().fold(0_u64, |total, byte| total << 8 | u64::from(*byte))).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um segmento com uma seção que começa em `code`.
    fn macho_file(code: u32) -> Vec<u8> {
        let mut file = vec![0; 4096];
        let mut put = |at: usize, value: u32| file[at..at + 4].copy_from_slice(&value.to_le_bytes());
        put(0, 0xfeed_facf);
        put(4, 0x0100_000c);
        put(16, 1);
        put(20, 152);
        put(32, 0x19);
        put(36, 152);
        put(80, 4096);
        put(96, 1);
        put(32 + 72 + 48, code);

        file
    }

    #[test]
    fn mach_o_needs_room_for_one_more_command() {
        assert_eq!(describe(&macho_file(32 + 152 + 152)), Ok("macOS arm64"));
        assert!(describe(&macho_file(32 + 152 + 151)).unwrap_err().contains("headerpad"));
    }

    #[test]
    fn truncated_and_unknown_files_are_refused() {
        let whole = macho_file(1024);
        for length in [4, 20, 40, 150, 4095] {
            assert_eq!(describe(&whole[..length]), Err(DAMAGED), "{length}");
        }
        for length in [4, 19, 40] {
            let mut elf = [&b"\x7fELF\x02\x01"[..], &[0; 58]].concat();
            elf[18] = 62;
            assert_eq!(describe(&elf[..length]), Err(DAMAGED), "{length}");
        }
        for bytes in
            [&b""[..], b"MZ", b"#!/bin/sh", b"\xca\xfe\xba\xbe", b"\x7fELF\x01\x01\0\0\0\0\0\0\0\0\0\0\0\0\x03\0"]
        {
            assert_eq!(describe(bytes), Err(UNSUPPORTED));
        }
    }
}
