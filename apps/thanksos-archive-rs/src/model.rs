//! The archive as a folder tree, plus the text the viewer shows (sizes, ratio, breadcrumb,
//! status line). Nothing here touches X, so all of it is unit-tested.

use std::collections::HashMap;

use thanksos_archive_core::job::Listing;
use thanksos_archive_core::path_guard;
use thanksos_archive_core::ArchiveFormat;
use thanksos_common_rs::i18n;

/// English or Ukrainian, following the active locale.
pub fn tl(en: &'static str, uk: &'static str) -> &'static str {
    tl_in(i18n::current_locale(), en, uk)
}

/// English or Ukrainian for `loc`.
pub fn tl_in(loc: &str, en: &'static str, uk: &'static str) -> &'static str {
    if loc == "uk" {
        uk
    } else {
        en
    }
}

/// One file or folder of the archive.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Node {
    pub name: String,
    /// Clean member path (`a/b/c`), empty for the root.
    pub path: String,
    pub is_dir: bool,
    pub is_link: bool,
    pub encrypted: bool,
    pub size: u64,
    pub packed: u64,
    pub mtime: i64,
    pub parent: usize,
    /// Indices of the children, folders first, then by name.
    pub children: Vec<usize>,
}

/// The whole archive as a tree. Node 0 is the root (the archive itself).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub format: ArchiveFormat,
    /// Number of files (not folders).
    pub files: usize,
    pub folders: usize,
    /// Uncompressed bytes of all files.
    pub total: u64,
    /// Size of the archive file.
    pub archive_size: u64,
    /// Members whose names would leave the destination (left out of the tree).
    pub rejected: usize,
    pub encrypted: bool,
}

pub const ROOT: usize = 0;

fn sort_key(n: &Node) -> (bool, String) {
    (!n.is_dir, n.name.to_lowercase())
}

impl Tree {
    /// Build the tree from a listing. Unsafe names (`..`, absolute paths, NULs) are counted
    /// and left out; missing parent folders are made up.
    pub fn build(listing: &Listing, archive_name: &str, archive_size: u64) -> Self {
        let mut nodes = vec![Node { name: archive_name.to_string(), is_dir: true, ..Default::default() }];
        let mut by_path: HashMap<String, usize> = HashMap::new();
        let mut rejected = 0;
        for e in &listing.entries {
            let clean = match path_guard::safe_archive_member_path(&e.name) {
                Ok(c) => path_guard::sanitize_controls(&c).0,
                Err(_) => {
                    rejected += 1;
                    continue;
                }
            };
            // Make sure every parent folder exists.
            let mut parent = ROOT;
            let parts: Vec<&str> = clean.split('/').collect();
            let mut under_file = false;
            for depth in 0..parts.len() - 1 {
                let p = parts[..=depth].join("/");
                parent = match by_path.get(&p) {
                    Some(&i) if nodes[i].is_dir => i,
                    // A member below a file cannot be extracted either.
                    Some(_) => {
                        under_file = true;
                        break;
                    }
                    None => {
                        let i = nodes.len();
                        nodes.push(Node { name: parts[depth].to_string(), path: p.clone(), is_dir: true, parent, ..Default::default() });
                        nodes[parent].children.push(i);
                        by_path.insert(p, i);
                        i
                    }
                };
            }
            if under_file {
                rejected += 1;
                continue;
            }
            let name = parts[parts.len() - 1].to_string();
            match by_path.get(&clean) {
                // A folder seen first as a parent, then listed itself: keep its details.
                Some(&i) if nodes[i].is_dir && e.is_dir => {
                    nodes[i].mtime = e.mtime;
                }
                // The same name twice: the later member wins, like extraction does.
                Some(&i) if nodes[i].is_dir == e.is_dir => {
                    let n = &mut nodes[i];
                    n.size = e.size;
                    n.packed = e.packed;
                    n.mtime = e.mtime;
                    n.is_link = e.is_link;
                    n.encrypted = e.encrypted;
                }
                Some(_) => rejected += 1,
                None => {
                    let i = nodes.len();
                    nodes.push(Node {
                        name,
                        path: clean.clone(),
                        is_dir: e.is_dir,
                        is_link: e.is_link,
                        encrypted: e.encrypted,
                        size: if e.is_dir { 0 } else { e.size },
                        packed: e.packed,
                        mtime: e.mtime,
                        parent,
                        children: Vec::new(),
                    });
                    nodes[parent].children.push(i);
                    by_path.insert(clean, i);
                }
            }
        }
        for i in 0..nodes.len() {
            let mut kids = std::mem::take(&mut nodes[i].children);
            kids.sort_by_cached_key(|&k| sort_key(&nodes[k]));
            nodes[i].children = kids;
        }
        let files = nodes.iter().skip(1).filter(|n| !n.is_dir).count();
        Self {
            folders: nodes.len() - 1 - files,
            files,
            total: nodes.iter().filter(|n| !n.is_dir).map(|n| n.size).sum(),
            encrypted: listing.encrypted(),
            nodes,
            format: listing.format,
            archive_size,
            rejected,
        }
    }

    /// `archive.tar.zst › src › ui`.
    pub fn breadcrumb(&self, at: usize) -> String {
        let mut parts = Vec::new();
        let mut i = at;
        loop {
            parts.push(self.nodes[i].name.as_str());
            if i == ROOT {
                break;
            }
            i = self.nodes[i].parent;
        }
        parts.reverse();
        parts.join(" \u{203a} ")
    }

    /// Children of `at` whose name contains `filter` (case-insensitive; empty = all).
    pub fn visible(&self, at: usize, filter: &str) -> Vec<usize> {
        let f = filter.trim().to_lowercase();
        self.nodes[at].children.iter().copied().filter(|&i| f.is_empty() || self.nodes[i].name.to_lowercase().contains(&f)).collect()
    }

    pub fn depth(&self, mut at: usize) -> usize {
        let mut d = 0;
        while at != ROOT {
            at = self.nodes[at].parent;
            d += 1;
        }
        d
    }

    pub fn has_subfolders(&self, at: usize) -> bool {
        self.nodes[at].children.iter().any(|&c| self.nodes[c].is_dir)
    }

    /// Folder rows of the left tree: each folder whose parents are all expanded.
    pub fn tree_rows(&self, expanded: &dyn Fn(usize) -> bool) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![ROOT];
        while let Some(i) = stack.pop() {
            out.push(i);
            if expanded(i) {
                for &c in self.nodes[i].children.iter().rev() {
                    if self.nodes[c].is_dir {
                        stack.push(c);
                    }
                }
            }
        }
        out
    }

    /// Folders above `at`, nearest first.
    pub fn ancestors(&self, mut at: usize) -> Vec<usize> {
        let mut v = Vec::new();
        while at != ROOT {
            at = self.nodes[at].parent;
            v.push(at);
        }
        v
    }
}

/// `0 B`, `512 B`, `1.5 KB`, `12 MB`, `3.4 GB` (1024-based), in the active language.
pub fn format_size(n: u64) -> String {
    format_size_in(i18n::current_locale(), n)
}

/// [`format_size`] for `loc`.
pub fn format_size_in(loc: &str, n: u64) -> String {
    let uk = loc == "uk";
    let units = if uk { ["Б", "КБ", "МБ", "ГБ", "ТБ"] } else { ["B", "KB", "MB", "GB", "TB"] };
    if n < 1024 {
        return format!("{n} {}", units[0]);
    }
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let s = if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    let s = if uk { s.replace('.', ",") } else { s };
    format!("{s} {}", units[i])
}

/// How much space the archive saves against its contents, in whole percent: `Some(75)` when
/// the archive is a quarter of the unpacked size. Never 0 or 100 for a real saving (`1..=99`,
/// so a tiny saving is not shown as none and a huge one not as all), `Some(0)` when the
/// archive is not smaller (small files, stored members, headers), `None` when the unpacked
/// size is unknown or zero.
pub fn savings_percent(unpacked: u64, packed: u64) -> Option<u64> {
    if unpacked == 0 {
        return None;
    }
    if packed >= unpacked {
        return Some(0);
    }
    let saved = (unpacked - packed) as f64 / unpacked as f64 * 100.0;
    Some((saved.round() as u64).clamp(1, 99))
}

/// `saves 75%` (`<1%` and `>99%` at the ends), `no space saved`, or nothing when the
/// unpacked size is unknown.
pub fn savings_text(unpacked: u64, packed: u64) -> Option<String> {
    savings_text_in(i18n::current_locale(), unpacked, packed)
}

/// [`savings_text`] for `loc`.
pub fn savings_text_in(loc: &str, unpacked: u64, packed: u64) -> Option<String> {
    let pct = savings_percent(unpacked, packed)?;
    if pct == 0 {
        return Some(tl_in(loc, "no space saved", "без економії місця").to_string());
    }
    let saved = (unpacked - packed) as f64 / unpacked as f64 * 100.0;
    let n = match pct {
        1 if saved < 0.5 => "<1".to_string(),
        99 if saved >= 99.5 => ">99".to_string(),
        n => n.to_string(),
    };
    Some(format!("{} {n}%", tl_in(loc, "saves", "економія")))
}

/// `3 files · 1.2 MB → 300 KB (25%) · tar.zst`.
pub fn status_line(t: &Tree) -> String {
    let files = if i18n::current_locale() == "uk" {
        format!("{} {}", t.files, uk_files(t.files))
    } else if t.files == 1 {
        "1 file".to_string()
    } else {
        format!("{} files", t.files)
    };
    let ratio = savings_text(t.total, t.archive_size).map(|r| format!(" ({r})")).unwrap_or_default();
    format!("{files} \u{b7} {} \u{2192} {}{ratio} \u{b7} {}", format_size(t.total), format_size(t.archive_size), t.format.extension())
}

fn uk_files(n: usize) -> &'static str {
    let (d, h) = (n % 10, n % 100);
    if d == 1 && h != 11 {
        "файл"
    } else if (2..=4).contains(&d) && !(12..=14).contains(&h) {
        "файли"
    } else {
        "файлів"
    }
}

/// `12 files extracted to /home/me/Photos` for the completion message.
pub fn extracted_line(files: usize, dest: &str) -> String {
    extracted_line_in(i18n::current_locale(), files, dest)
}

fn extracted_line_in(loc: &str, files: usize, dest: &str) -> String {
    match files {
        // "Label: N" reads right for every number.
        n if loc == "uk" => format!("Видобуто файлів: {n}. Тека: {dest}"),
        1 => format!("1 file extracted to {dest}"),
        n => format!("{n} files extracted to {dest}"),
    }
}

/// Archive-core sentences this viewer shows that the shared Ukrainian table does not know
/// yet, `(English, Українська)`.
const UK_ERRORS: &[(&str, &str)] = &[
    ("it is a named pipe, not a file", "це іменований канал, а не файл"),
    ("it is a socket, not a file", "це сокет, а не файл"),
    ("it is a device, not a file", "це пристрій, а не файл"),
    ("it is a folder, not a file", "це тека, а не файл"),
    ("it is not a regular file", "це не звичайний файл"),
    ("not an absolute path", "шлях не абсолютний"),
    ("the path is not valid UTF-8", "шлях не є коректним UTF-8"),
];

/// A job or listing error in the active language (see [`localize_error_in`]).
pub fn localize_error(msg: &str) -> String {
    localize_error_in(i18n::current_locale(), msg)
}

/// `msg` with the sentences of [`UK_ERRORS`] and the free-space refusal translated in the
/// Ukrainian locale (sizes get Ukrainian units and a decimal comma). Anything else, and every
/// other locale, stays as it is.
pub fn localize_error_in(loc: &str, msg: &str) -> String {
    if loc != "uk" {
        return msg.to_string();
    }
    let mut out = msg.to_string();
    for (en, uk) in UK_ERRORS {
        out = out.replace(en, uk);
    }
    const HEAD: &str = "Not enough free space: ";
    if let Some(at) = out.find(HEAD) {
        let rest = &out[at + HEAD.len()..];
        if let Some((need, tail)) = rest.split_once(" needed, ") {
            if let Some((free, after)) = tail.split_once(" free.") {
                let uk = format!("Недостатньо вільного місця: потрібно {}, вільно {}.", uk_size(need), uk_size(free));
                out = format!("{}{uk}{after}", &out[..at]);
            }
        }
    }
    out
}

/// `1.5 GB` as `1,5 ГБ` (the archive core writes sizes in English).
fn uk_size(s: &str) -> String {
    let Some((num, unit)) = s.rsplit_once(' ') else { return s.to_string() };
    let unit = match unit {
        "B" => "Б",
        "KB" => "КБ",
        "MB" => "МБ",
        "GB" => "ГБ",
        "TB" => "ТБ",
        _ => return s.to_string(),
    };
    format!("{} {unit}", num.replace('.', ","))
}

/// `N unsafe entries left out` (empty when none were).
pub fn rejected_line(n: usize) -> String {
    rejected_line_in(i18n::current_locale(), n)
}

fn rejected_line_in(loc: &str, n: usize) -> String {
    match n {
        0 => String::new(),
        // "Label: N" reads right for every number.
        n if loc == "uk" => format!("Пропущено небезпечних записів: {n}"),
        1 => "1 unsafe entry left out".to_string(),
        n => format!("{n} unsafe entries left out"),
    }
}

/// `2026-12-10 14:05` in local time (empty for 0).
pub fn format_mtime(t: i64) -> String {
    if t <= 0 {
        return String::new();
    }
    let tt = t as libc::time_t;
    // SAFETY: localtime_r writes only into `tm`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&tt, &mut tm) }.is_null() {
        return String::new();
    }
    format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}

/// Text listing of the whole archive, one member per line, for `--list` and tests.
pub fn headless_text(t: &Tree) -> String {
    let mut out = String::new();
    let mut stack = vec![ROOT];
    while let Some(i) = stack.pop() {
        if i != ROOT {
            let n = &t.nodes[i];
            let size = if n.is_dir { String::new() } else { format_size(n.size) };
            let lock = if n.encrypted { "\t[locked]" } else { "" };
            out.push_str(&format!("{}{}\t{size}{lock}\n", n.path, if n.is_dir { "/" } else { "" }));
        }
        stack.extend(t.nodes[i].children.iter().rev());
    }
    out.push_str(&status_line(t));
    out.push('\n');
    let rej = rejected_line(t.rejected);
    if !rej.is_empty() {
        out.push_str(&rej);
        out.push('\n');
    }
    out
}

#[cfg(test)]
#[path = "../tests/unit/src/model__tests.rs"]
mod tests;
