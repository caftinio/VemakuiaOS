//! Member names: decoding old DOS code pages and checking names before they are written.

use crate::{Error, Result};

/// Code page 437 (Western DOS), bytes 0x80..=0xFF.
const CP437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

/// Code page 866 (Cyrillic DOS, with the Ukrainian letters), bytes 0x80..=0xFF.
const CP866: &str = "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■\u{a0}";

/// A name with no encoding mark that is not UTF-8: CP437, or CP866 when it looks Cyrillic.
/// Latin words have a few accents between plain letters; Cyrillic ones have no plain letters.
pub fn decode_dos(bytes: &[u8]) -> String {
    let stem = &bytes[..bytes.iter().rposition(|&b| b == b'.').unwrap_or(bytes.len())];
    let high = stem.iter().filter(|b| **b >= 0x80).count();
    let plain = stem.iter().filter(|b| b.is_ascii_alphabetic()).count();
    let page = if high > plain { CP866 } else { CP437 };
    let table: Vec<char> = page.chars().collect();
    bytes
        .iter()
        .map(|&b| if b < 0x80 { b as char } else { table.get(usize::from(b - 0x80)).copied().unwrap_or('_') })
        .collect()
}

/// Decode a stored name. `unicode` is the body of an Info-ZIP unicode path field (0x7075).
pub fn decode(raw: &[u8], utf8_flag: bool, unicode: Option<&[u8]>) -> String {
    if utf8_flag {
        return String::from_utf8_lossy(raw).into_owned();
    }
    if let Some(u) = unicode {
        // Version 1, CRC32 of the plain name, then the UTF-8 name; ignored when stale.
        if u.len() > 5 && u[0] == 1 && u32::from_le_bytes([u[1], u[2], u[3], u[4]]) == crc32fast::hash(raw) {
            if let Ok(s) = std::str::from_utf8(&u[5..]) {
                return s.to_string();
            }
        }
    }
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => decode_dos(raw),
    }
}

/// A name may be written when it is relative, `/`-separated, without `..` and without NUL.
pub fn check(name: &str) -> Result<()> {
    let refuse = |why: &str| Err(Error::Refused(format!("the name \"{}\" cannot be stored: {why}", name.escape_debug())));
    if name.is_empty() || name == "/" {
        return refuse("it is empty");
    }
    if name.starts_with('/') {
        return refuse("it is an absolute path");
    }
    if name.contains('\0') {
        return refuse("it holds a NUL byte");
    }
    if name.split('/').any(|seg| seg == "..") {
        return refuse("it climbs out with \"..\"");
    }
    if name.len() > 0xfff0 {
        return refuse("it is too long");
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/src/zip/names__tests.rs"]
mod tests;
