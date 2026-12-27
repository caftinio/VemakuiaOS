//! Boot counting file names (`name+LEFT-DONE.efi`) and the systemd-boot entry order, modelled
//! here so the fallback rules (bad entries last, newest good kernel first) are unit-tested.

use std::cmp::Ordering;

/// Tries a freshly installed kernel or start-up image gets before it is considered bad.
pub const INITIAL_TRIES: u32 = 3;

/// A file name with an optional boot counter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counted {
    /// File name without counter and extension (`thanksos-7.3.8-thanksos2`).
    pub stem: String,
    /// `.efi` or `.conf`.
    pub ext: String,
    /// Tries left / tries done; `None` = no boot counting (blessed or never counted).
    pub left: Option<u32>,
    pub done: u32,
}

impl Counted {
    pub fn parse(file: &str) -> Option<Counted> {
        let (base, ext) = match file.strip_suffix(".efi") {
            Some(b) => (b, ".efi"),
            None => (file.strip_suffix(".conf")?, ".conf"),
        };
        if let Some((stem, tail)) = base.rsplit_once('+') {
            let (l, d) = match tail.split_once('-') {
                Some((l, d)) => (l, Some(d)),
                None => (tail, None),
            };
            let num = |s: &str| (!s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u32>().ok()).flatten();
            if let (Some(left), Some(done)) = (num(l), d.map_or(Some(0), num)) {
                if !stem.is_empty() {
                    return Some(Counted { stem: stem.into(), ext: ext.into(), left: Some(left), done });
                }
            }
        }
        (!base.is_empty()).then(|| Counted { stem: base.into(), ext: ext.into(), left: None, done: 0 })
    }

    pub fn file_name(&self) -> String {
        match self.left {
            Some(l) => format!("{}+{}-{}{}", self.stem, l, self.done, self.ext),
            None => format!("{}{}", self.stem, self.ext),
        }
    }

    /// The entry identifier (counter removed), as the boot loader matches it.
    pub fn id(&self) -> String {
        format!("{}{}", self.stem, self.ext)
    }

    /// What the boot loader does when it starts a counted entry.
    pub fn after_attempt(&self) -> Counted {
        match self.left {
            Some(l) if l > 0 => Counted { left: Some(l - 1), done: self.done + 1, ..self.clone() },
            _ => self.clone(),
        }
    }

    /// No tries left: the loader sorts it last.
    pub fn is_bad(&self) -> bool {
        self.left == Some(0)
    }

    pub fn blessed(&self) -> Counted {
        Counted { left: None, done: 0, ..self.clone() }
    }
}

/// Which start-up image a UKI carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    Lean,
    Full,
}

/// `thanksos-<kver>.efi` / `thanksos-<kver>-full.efi` (counter included when given).
pub fn uki_file(kver: &str, flavor: Flavor, left: Option<u32>) -> String {
    let stem = match flavor {
        Flavor::Lean => format!("thanksos-{kver}"),
        Flavor::Full => format!("thanksos-{kver}-full"),
    };
    Counted { stem, ext: ".efi".into(), left, done: 0 }.file_name()
}

/// Parse one of our UKI file names into `(kver, flavor, counter)`.
pub fn parse_uki(file: &str) -> Option<(String, Flavor, Counted)> {
    let c = Counted::parse(file)?;
    if c.ext != ".efi" {
        return None;
    }
    let rest = c.stem.strip_prefix("thanksos-")?;
    let (kver, flavor) = match rest.strip_suffix("-full") {
        Some(k) => (k, Flavor::Full),
        None => (rest, Flavor::Lean),
    };
    let kver = kver.to_string();
    (!kver.is_empty() && crate::valid_kver(&kver)).then_some((kver, flavor, c))
}

/// Version comparison in the spirit of systemd's `strverscmp_improved`: digit runs compare
/// numerically, letters lexically, `~` sorts before everything (also before the end).
pub fn vercmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    loop {
        // skip separators that are not '~'
        while i < a.len() && !a[i].is_ascii_alphanumeric() && a[i] != b'~' {
            i += 1;
        }
        while j < b.len() && !b[j].is_ascii_alphanumeric() && b[j] != b'~' {
            j += 1;
        }
        let ta = a.get(i).copied();
        let tb = b.get(j).copied();
        match (ta, tb) {
            (Some(b'~'), Some(b'~')) => {
                i += 1;
                j += 1;
                continue;
            }
            (Some(b'~'), _) => return Ordering::Less,
            (_, Some(b'~')) => return Ordering::Greater,
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            _ => {}
        }
        let da = a[i].is_ascii_digit();
        let db = b[j].is_ascii_digit();
        if da != db {
            // digits sort after letters
            return if da { Ordering::Greater } else { Ordering::Less };
        }
        let take = |s: &[u8], mut k: usize, digit: bool| {
            let st = k;
            while k < s.len() && (if digit { s[k].is_ascii_digit() } else { s[k].is_ascii_alphabetic() }) {
                k += 1;
            }
            (st, k)
        };
        let (sa, ea) = take(a, i, da);
        let (sb, eb) = take(b, j, db);
        let (ra, rb) = (&a[sa..ea], &b[sb..eb]);
        let ord = if da {
            let za = ra.iter().position(|&c| c != b'0').map_or(&ra[ra.len()..], |p| &ra[p..]);
            let zb = rb.iter().position(|&c| c != b'0').map_or(&rb[rb.len()..], |p| &rb[p..]);
            za.len().cmp(&zb.len()).then_with(|| za.cmp(zb))
        } else {
            ra.cmp(rb)
        };
        if ord != Ordering::Equal {
            return ord;
        }
        i = ea;
        j = eb;
    }
}

/// A boot loader menu entry, as far as ordering goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Entry identifier (file name without counter).
    pub id: String,
    pub sort_key: Option<String>,
    pub version: Option<String>,
    pub tries_left: Option<u32>,
    pub tries_done: u32,
}

/// systemd-boot's `boot_entry_compare`.
pub fn compare(a: &Entry, b: &Entry) -> Ordering {
    let bad = |e: &Entry| e.tries_left == Some(0);
    bad(a)
        .cmp(&bad(b))
        .then_with(|| a.sort_key.is_none().cmp(&b.sort_key.is_none()))
        .then_with(|| match (&a.sort_key, &b.sort_key) {
            (Some(x), Some(y)) => x
                .cmp(y)
                .then_with(|| vercmp(a.version.as_deref().unwrap_or(""), b.version.as_deref().unwrap_or("")).reverse()),
            _ => Ordering::Equal,
        })
        .then_with(|| vercmp(&a.id, &b.id).reverse())
        .then_with(|| match (a.tries_left, b.tries_left) {
            (Some(x), Some(y)) => y.cmp(&x).then_with(|| a.tries_done.cmp(&b.tries_done)),
            _ => Ordering::Equal,
        })
}

/// `*` / `?` glob match (the loader's `efi_fnmatch` without character classes).
pub fn glob(pattern: &str, s: &str) -> bool {
    fn rec(p: &[u8], s: &[u8]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some(b'*') => (0..=s.len()).any(|k| rec(&p[1..], &s[k..])),
            Some(b'?') => !s.is_empty() && rec(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && rec(&p[1..], &s[1..]),
        }
    }
    rec(pattern.as_bytes(), s.as_bytes())
}

/// The entry the loader boots: the one-shot entry when set and present, else the first entry
/// (in loader order) matching the default pattern, else the first entry.
pub fn select<'a>(entries: &'a [Entry], default_pattern: &str, oneshot: Option<&str>) -> Option<&'a Entry> {
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by(|a, b| compare(a, b));
    if let Some(o) = oneshot {
        if let Some(e) = sorted.iter().find(|e| e.id == o) {
            return Some(e);
        }
    }
    sorted.iter().find(|e| glob(default_pattern, &e.id)).or(sorted.first()).copied()
}

#[cfg(test)]
#[path = "../tests/unit/src/counter__tests.rs"]
mod tests;
