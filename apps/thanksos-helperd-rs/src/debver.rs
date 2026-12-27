//! Debian version ordering: a port of dpkg's `verrevcmp` (epoch, then upstream, then revision).
//!
//! `~` sorts before everything, even the end of the string; letters sort before other characters;
//! runs of digits compare as numbers.

use std::cmp::Ordering;

/// `[epoch:]upstream[-revision]`.
pub struct Version<'a> {
    pub epoch: u64,
    pub upstream: &'a str,
    pub revision: &'a str,
}

/// Split a version; `None` when it is not one (bad epoch, empty upstream, characters dpkg refuses).
pub fn parse(v: &str) -> Option<Version<'_>> {
    let v = v.trim();
    if v.is_empty() || v.len() > 256 || v.contains(char::is_whitespace) {
        return None;
    }
    let (epoch, rest) = match v.split_once(':') {
        Some((e, r)) => (e.parse::<u64>().ok().filter(|_| e.bytes().all(|b| b.is_ascii_digit()))?, r),
        None => (0, v),
    };
    let (upstream, revision) = match rest.rsplit_once('-') {
        // `1.0-` names a revision and gives none: dpkg refuses it.
        Some((_, "")) => return None,
        Some((u, r)) => (u, r),
        None => (rest, ""),
    };
    let ok = |s: &str, extra: &[u8]| s.bytes().all(|b| b.is_ascii_alphanumeric() || extra.contains(&b));
    // The upstream part starts with a digit, as dpkg requires.
    if !upstream.as_bytes().first().is_some_and(u8::is_ascii_digit) || !ok(upstream, b".+~-:") || !ok(revision, b".+~") {
        return None;
    }
    Some(Version { epoch, upstream, revision })
}

fn order(c: Option<u8>) -> i32 {
    match c {
        None => 0,
        Some(b'~') => -1,
        Some(c) if c.is_ascii_digit() => 0,
        Some(c) if c.is_ascii_alphabetic() => i32::from(c),
        Some(c) => i32::from(c) + 256,
    }
}

/// dpkg's `verrevcmp`.
fn verrevcmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let mut first_diff = 0;
        while (i < a.len() && !a[i].is_ascii_digit()) || (j < b.len() && !b[j].is_ascii_digit()) {
            let ac = order(a.get(i).copied());
            let bc = order(b.get(j).copied());
            if ac != bc {
                return ac.cmp(&bc);
            }
            i += 1;
            j += 1;
        }
        while i < a.len() && a[i] == b'0' {
            i += 1;
        }
        while j < b.len() && b[j] == b'0' {
            j += 1;
        }
        while i < a.len() && a[i].is_ascii_digit() && j < b.len() && b[j].is_ascii_digit() {
            if first_diff == 0 {
                first_diff = i32::from(a[i]) - i32::from(b[j]);
            }
            i += 1;
            j += 1;
        }
        if i < a.len() && a[i].is_ascii_digit() {
            return Ordering::Greater;
        }
        if j < b.len() && b[j].is_ascii_digit() {
            return Ordering::Less;
        }
        if first_diff != 0 {
            return first_diff.cmp(&0);
        }
    }
    Ordering::Equal
}

/// Compare two versions the way dpkg does. Text that is not a version sorts before every version
/// (so a garbage version is never "the newest").
pub fn compare(a: &str, b: &str) -> Ordering {
    match (parse(a), parse(b)) {
        (Some(x), Some(y)) => x
            .epoch
            .cmp(&y.epoch)
            .then_with(|| verrevcmp(x.upstream, y.upstream))
            .then_with(|| verrevcmp(x.revision, y.revision)),
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (None, None) => a.cmp(b),
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/debver__tests.rs"]
mod tests;
