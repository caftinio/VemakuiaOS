//! Archives browsed as folders: listing, a cached directory tree, and safe extraction.
//!
//! - ZIP: own central-directory reader (ZIP64 and legacy DOS names included); deflate data goes
//!   through one `gzip` process, which also checks the CRC of every member.
//! - TAR: own header reader over the plain file or over `gzip`/`xz`/`bzip2`/`zstd`, picked by the
//!   file's signature, fed through stdin.
//! - 7z and RAR: `7z` (`unrar` as the fallback for RAR), never through a shell, `--` before paths.
//!
//! Every archive is listed once and kept as a tree keyed by path, time and size, so moving around
//! inside it costs nothing. Member names are checked before anything else sees them, and the files
//! are written by this module alone: no tool ever picks a place on the disk. Symbolic links are
//! listed but never created.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use thanksos_common_rs::paths::{self, XdgKind};

use crate::fs_ops::{self, DirEntryItem, FileJobHandle, JobKind, SortBy};

const MAX_ENTRIES: usize = 1_000_000;
const MAX_DEPTH: usize = 64;
const MAX_ZIP_DIRECTORY: u64 = 64 * 1024 * 1024;
/// Cumulative decompressed byte cap for TAR browsing/streaming (blocks tar bombs).
const MAX_TAR_DECOMPRESSED: u64 = 2 * 1024 * 1024 * 1024;
/// Long names and pax records of one tar member, all together; anything larger is an attack
/// or damage.
const MAX_TAR_META: u64 = 64 * 1024;
/// Extension headers in front of one tar member.
const MAX_TAR_META_HEADERS: u32 = 64;
const MAX_CACHED: usize = 8;
/// Previews up to this size may live in memory (`$XDG_RUNTIME_DIR`), larger ones go to the disk.
const MAX_RAM_STAGE: u64 = 256 * 1024 * 1024;
const STAGE_MAX_AGE: Duration = Duration::from_secs(24 * 3600);
/// How long opening an archive may hold the window before it continues in the background.
const OPEN_GRACE: Duration = if cfg!(test) { Duration::from_secs(30) } else { Duration::from_millis(150) };

// ---------------------------------------------------------------------------
// Kinds and names
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    Tar,
    SevenZip,
    Rar,
}

pub fn archive_kind(path: &Path) -> Option<ArchiveKind> {
    const TAR: [&str; 9] = [
        ".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.bz2", ".tbz2", ".tar.zst", ".tzst",
    ];
    let low = path.file_name()?.to_str()?.to_ascii_lowercase();
    if low.ends_with(".zip") {
        Some(ArchiveKind::Zip)
    } else if TAR.iter().any(|ext| low.ends_with(ext)) {
        Some(ArchiveKind::Tar)
    } else if low.ends_with(".7z") {
        Some(ArchiveKind::SevenZip)
    } else if low.ends_with(".rar") {
        Some(ArchiveKind::Rar)
    } else {
        None
    }
}

pub fn is_browsable_archive(path: &Path) -> bool {
    archive_kind(path).is_some()
}

/// Validate and normalize an archive member path, blocking all zip-slip / traversal attacks.
pub fn safe_archive_member_path(raw: &str) -> Result<String, String> {
    if raw.contains('\0') {
        return Err("Archive member contains NUL byte".into());
    }
    let norm = raw.replace('\\', "/");
    if norm.starts_with('/') {
        return Err(format!("Blocked absolute archive path: {raw}"));
    }
    let bytes = norm.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("Blocked drive-prefixed archive path: {raw}"));
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in norm.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!("Blocked directory traversal (..) in archive path: {raw}"));
        }
        if seg.len() > 255 {
            return Err(format!("Archive path segment too long: {seg}"));
        }
        parts.push(seg);
        if parts.len() > MAX_DEPTH {
            return Err("Archive path nesting exceeds safe depth limit".into());
        }
    }
    if parts.is_empty() {
        return Err("Empty archive member path".into());
    }
    Ok(parts.join("/"))
}

/// Normalize an inner directory string (no leading/trailing `/`).
pub fn normalize_inner_dir(inner_dir: &str) -> String {
    inner_dir
        .replace('\\', "/")
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// `("a/b", "c")` for `"a/b/c"`.
pub fn split_member(member: &str) -> (&str, &str) {
    member.rsplit_once('/').unwrap_or(("", member))
}

/// Split an address like `/home/x/bundle.zip/docs` into the archive file and the folder inside it.
pub fn resolve_address(path: &Path) -> Option<(PathBuf, String)> {
    let mut best: Option<(PathBuf, String)> = None;
    let mut best_len = 0;
    let known = nested().clone();
    for (file, _, _) in known {
        let shown = display_address(&file, "");
        let len = shown.components().count();
        if len > best_len {
            if let Ok(rest) = path.strip_prefix(&shown) {
                best = Some((file, rest.to_str()?.to_string()));
                best_len = len;
            }
        }
    }
    if best.is_some() {
        return best;
    }
    let file = path.ancestors().find(|p| fs::symlink_metadata(p).is_ok())?;
    if !file.is_file() || !is_browsable_archive(file) {
        return None;
    }
    let rest = path.strip_prefix(file).ok()?.to_str()?;
    Some((file.to_path_buf(), normalize_inner_dir(rest)))
}

// ---------------------------------------------------------------------------
// The tree of one archive
// ---------------------------------------------------------------------------

/// Where the bytes of a member are.
#[derive(Debug, Clone, PartialEq)]
enum Source {
    /// A folder, or something that has no content to extract.
    Nothing,
    Zip { header: u64, deflated: bool, crc: u32 },
    /// Position in the tar stream.
    Tar(usize),
    /// Name as `7z` knows it.
    SevenZip(String),
    Unrar(String),
    Unsupported(&'static str),
}

#[derive(Debug, Clone)]
pub struct ArchiveMember {
    /// Safe normalized relative path (`"sub/file.txt"`, no leading/trailing `/`).
    pub rel_path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub packed: u64,
    pub mtime: i64,
    pub encrypted: bool,
    executable: bool,
    source: Source,
}

impl ArchiveMember {
    fn dir(rel_path: String, mtime: i64) -> Self {
        Self {
            rel_path,
            is_dir: true,
            is_symlink: false,
            size: 0,
            packed: 0,
            mtime,
            encrypted: false,
            executable: false,
            source: Source::Nothing,
        }
    }
}

#[derive(Debug, Default)]
pub struct ArchiveIndex {
    /// Every file and folder, folders the archive does not name itself included.
    pub members: Vec<ArchiveMember>,
    by_path: HashMap<String, usize>,
    /// Folder (`""` = root) to its direct children.
    children: HashMap<String, Vec<usize>>,
    /// Entries left out because their path points outside the archive.
    pub rejected: usize,
}

impl ArchiveIndex {
    /// Add a member under its name in the archive. A later entry replaces an earlier one, and a
    /// folder always wins over a file of the same name.
    fn add(&mut self, raw_name: &str, mut m: ArchiveMember) -> Result<(), String> {
        match safe_archive_member_path(raw_name) {
            Ok(rel) => m.rel_path = rel,
            Err(_) => {
                // "./" is the archive's own root, not an attack.
                self.rejected += usize::from(!normalize_inner_dir(raw_name).is_empty() || raw_name.starts_with('/'));
                return Ok(());
            }
        }
        if self.members.len() >= MAX_ENTRIES {
            return Err("The archive has too many entries to browse".into());
        }
        self.ensure_dir(split_member(&m.rel_path).0, m.mtime);
        if let Some(&i) = self.by_path.get(&m.rel_path) {
            let old = &mut self.members[i];
            if m.is_dir || !old.is_dir {
                let turned = m.is_dir && !old.is_dir;
                *old = m;
                if turned {
                    let rel = self.members[i].rel_path.clone();
                    self.children.entry(rel).or_default();
                }
            }
            return Ok(());
        }
        self.push(m);
        Ok(())
    }

    fn push(&mut self, m: ArchiveMember) {
        let i = self.members.len();
        self.children.entry(split_member(&m.rel_path).0.to_string()).or_default().push(i);
        if m.is_dir {
            self.children.entry(m.rel_path.clone()).or_default();
        }
        self.by_path.insert(m.rel_path.clone(), i);
        self.members.push(m);
    }

    fn ensure_dir(&mut self, dir: &str, mtime: i64) {
        if dir.is_empty() {
            return;
        }
        match self.by_path.get(dir) {
            Some(&i) if self.members[i].is_dir => {}
            Some(&i) => {
                self.members[i] = ArchiveMember::dir(dir.to_string(), mtime);
                self.children.entry(dir.to_string()).or_default();
            }
            None => {
                self.ensure_dir(split_member(dir).0, mtime);
                self.push(ArchiveMember::dir(dir.to_string(), mtime));
            }
        }
    }

    pub fn find(&self, rel: &str) -> Option<&ArchiveMember> {
        self.by_path.get(rel).map(|&i| &self.members[i])
    }

    /// `i` and everything below it, parents first.
    fn walk(&self, i: usize, visit: &mut dyn FnMut(usize)) {
        visit(i);
        if self.members[i].is_dir {
            for &c in self.children.get(&self.members[i].rel_path).into_iter().flatten() {
                self.walk(c, visit);
            }
        }
    }

    /// Entries at the top of the archive.
    #[allow(dead_code)]
    pub fn root_count(&self) -> usize {
        self.children.get("").map_or(0, Vec::len)
    }

    /// Distinct top-level entry paths at the root of the archive.
    pub fn root_names(&self) -> Vec<String> {
        self.children
            .get("")
            .map(|kids| {
                kids.iter()
                    .map(|&i| self.members[i].rel_path.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn item(&self, archive: &Path, m: &ArchiveMember) -> DirEntryItem {
        let name = split_member(&m.rel_path).1.to_string();
        let path = archive.join(&m.rel_path);
        let ext = if m.is_dir { String::new() } else { fs_ops::ext_of(&name) };
        DirEntryItem {
            name_lower: name.to_lowercase(),
            is_dir: m.is_dir,
            is_symlink: m.is_symlink,
            is_appimage: ext == "appimage",
            is_archive: !m.is_dir && fs_ops::is_archive_name(&name),
            is_video: !m.is_dir && fs_ops::is_video_ext(&ext),
            is_image: !m.is_dir && fs_ops::is_image_ext(&ext),
            size: m.size,
            mtime: m.mtime,
            kind_label: fs_ops::type_name(&name, m.is_dir),
            icon_name: if m.is_dir { "folder".into() } else { fs_ops::icon_name_for(&path, &name, false) },
            trash_orig: None,
            trash_info: None,
            archive_member: Some(m.rel_path.clone()),
            name,
            path,
        }
    }

    /// Direct children of `inner_dir` ("" = archive root).
    pub fn list_dir(&self, archive: &Path, inner_dir: &str) -> Result<Vec<DirEntryItem>, String> {
        let dir = normalize_inner_dir(inner_dir);
        match self.children.get(&dir) {
            Some(kids) => Ok(kids.iter().map(|&i| self.item(archive, &self.members[i])).collect()),
            None if dir.is_empty() => Ok(Vec::new()),
            None => Err(format!("'{dir}' is not a folder in this archive.")),
        }
    }

    /// Everything below `inner_dir` whose name contains `query`.
    pub fn search(&self, archive: &Path, inner_dir: &str, query: &str) -> Vec<DirEntryItem> {
        let dir = normalize_inner_dir(inner_dir);
        let below = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let q = query.trim().to_lowercase();
        self.members
            .iter()
            .filter(|m| m.rel_path.starts_with(&below))
            .filter(|m| split_member(&m.rel_path).1.to_lowercase().contains(&q))
            .map(|m| self.item(archive, m))
            .collect()
    }
}

fn read_index(path: &Path) -> Result<ArchiveIndex, String> {
    let kind = archive_kind(path).ok_or_else(|| format!("Unsupported archive format: {}", path.display()))?;
    match kind {
        // 7z copes with a few odd ones.
        ArchiveKind::Zip => read_zip(path).or_else(|e| read_7z(path).map_err(|_| e)),
        ArchiveKind::Tar => read_tar(path),
        ArchiveKind::SevenZip => read_7z(path),
        ArchiveKind::Rar => read_7z(path).or_else(|e| read_unrar(path).map_err(|_| e)),
    }
}

// ---------------------------------------------------------------------------
// Cache, filled by background threads
// ---------------------------------------------------------------------------

type Stamp = (u64, u64, i64, i64, u64);
type IndexResult = Result<Arc<ArchiveIndex>, String>;

struct Cached {
    path: PathBuf,
    stamp: Stamp,
    /// `None` while a thread is still reading the archive.
    index: Option<IndexResult>,
}

static CACHE: Mutex<Vec<Cached>> = Mutex::new(Vec::new());
static CACHE_NEWS: Condvar = Condvar::new();

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn stamp_of(path: &Path) -> Result<Stamp, String> {
    let m = fs::metadata(path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => "The archive does not exist any more.".to_string(),
        _ => format!("The archive cannot be opened: {e}"),
    })?;
    if !m.is_file() {
        return Err("This is not an archive file.".into());
    }
    Ok((m.dev(), m.ino(), m.mtime(), m.mtime_nsec(), m.len()))
}

/// The tree of `path`, waiting for at most `grace`. `None`: still being read, ask again.
pub fn index_within(path: &Path, grace: Duration) -> Option<IndexResult> {
    let stamp = match stamp_of(path) {
        Ok(s) => s,
        Err(e) => return Some(Err(e)),
    };
    let until = Instant::now() + grace;
    let mut cache = lock(&CACHE);
    loop {
        let found = cache.iter().position(|c| c.path == path && c.stamp == stamp);
        let Some(i) = found else {
            cache.retain(|c| c.path != path);
            if cache.len() >= MAX_CACHED {
                // The oldest finished one goes; its users keep their own reference.
                if let Some(old) = cache.iter().position(|c| c.index.is_some()) {
                    cache.remove(old);
                }
            }
            cache.push(Cached { path: path.to_path_buf(), stamp, index: None });
            let file = path.to_path_buf();
            let started = std::thread::Builder::new().name("thanksos-archive".into()).spawn(move || {
                let res = std::panic::catch_unwind(|| read_index(&file))
                    .unwrap_or_else(|_| Err("The archive is damaged.".into()))
                    .map(Arc::new);
                let mut cache = lock(&CACHE);
                if let Some(c) = cache.iter_mut().find(|c| c.path == file && c.stamp == stamp) {
                    c.index = Some(res);
                }
                CACHE_NEWS.notify_all();
            });
            if let Err(e) = started {
                cache.pop();
                return Some(Err(e.to_string()));
            }
            continue;
        };
        if let Some(res) = cache[i].index.clone() {
            // Most recently used last.
            let used = cache.remove(i);
            cache.push(used);
            return Some(res);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        cache = CACHE_NEWS.wait_timeout(cache, left).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// The tree of `path`, however long it takes. Not for the window's own thread.
pub fn open_index(path: &Path) -> IndexResult {
    loop {
        if let Some(res) = index_within(path, Duration::from_secs(60)) {
            return res;
        }
    }
}

/// As [`index_within`] with the time a window may wait.
pub fn open_index_for_window(path: &Path) -> Option<IndexResult> {
    index_within(path, OPEN_GRACE)
}

/// A finished answer is waiting (or the archive is gone, which is an answer too).
pub fn is_index_ready(path: &Path) -> bool {
    index_within(path, Duration::ZERO).is_some()
}

/// Read the archive again next time, also when its stamp did not change.
pub fn forget_index(path: &Path) {
    lock(&CACHE).retain(|c| c.path != path || c.index.is_none());
}

// ---------------------------------------------------------------------------
// Archives inside archives
// ---------------------------------------------------------------------------

/// (extracted file, archive it came from, its member path there).
type Nested = (PathBuf, PathBuf, String);

static NESTED: Mutex<Vec<Nested>> = Mutex::new(Vec::new());

fn nested() -> MutexGuard<'static, Vec<Nested>> {
    lock(&NESTED)
}

/// Remember that `file` is a member of another archive, so Up, breadcrumbs and the address know.
pub fn register_nested(file: &Path, outer: &Path, member: &str) {
    let mut all = nested();
    all.retain(|(f, _, _)| f != file);
    all.push((file.to_path_buf(), outer.to_path_buf(), member.to_string()));
}

pub fn nested_origin(file: &Path) -> Option<(PathBuf, String)> {
    nested().iter().find(|(f, _, _)| f == file).map(|(_, outer, member)| (outer.clone(), member.clone()))
}

/// The archive on the user's own disk that holds `archive` (itself when it is not nested).
pub fn outermost(archive: &Path) -> PathBuf {
    let mut cur = archive.to_path_buf();
    while let Some((outer, _)) = nested_origin(&cur) {
        cur = outer;
    }
    cur
}

/// What the address bar shows: `/home/x/outer.zip/dir/inner.zip/sub`.
pub fn display_address(archive: &Path, inner_dir: &str) -> PathBuf {
    let base = match nested_origin(archive) {
        Some((outer, member)) => display_address(&outer, &member),
        None => archive.to_path_buf(),
    };
    if inner_dir.is_empty() {
        base
    } else {
        base.join(inner_dir)
    }
}

// ---------------------------------------------------------------------------
// ZIP listing
// ---------------------------------------------------------------------------

fn le16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from(le16(b, at)) | u32::from(le16(b, at + 2)) << 16
}

fn le64(b: &[u8], at: usize) -> u64 {
    u64::from(le32(b, at)) | u64::from(le32(b, at + 4)) << 32
}

fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|n| (0..8).fold(n as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }))
    });
    crc = !crc;
    for &b in bytes {
        crc = table[((crc ^ u32::from(b)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

/// Names written by old DOS tools: no encoding mark, not UTF-8.
fn decode_dos_name(bytes: &[u8]) -> String {
    const LATIN: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
    const CYRILLIC: &str = "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■\u{a0}";
    // Latin words have a few accents between plain letters; Cyrillic ones have no plain letters.
    let stem = &bytes[..bytes.iter().rposition(|&b| b == b'.').unwrap_or(bytes.len())];
    let high = stem.iter().filter(|b| **b >= 0x80).count();
    let plain = stem.iter().filter(|b| b.is_ascii_alphabetic()).count();
    let page: Vec<char> = if high > plain { CYRILLIC } else { LATIN }.chars().collect();
    bytes
        .iter()
        .map(|&b| if b < 0x80 { b as char } else { page.get(usize::from(b - 0x80)).copied().unwrap_or('_') })
        .collect()
}

/// Find `id` in a ZIP extra field.
fn zip_extra(extra: &[u8], id: u16) -> Option<&[u8]> {
    let mut at = 0;
    while at + 4 <= extra.len() {
        let len = usize::from(le16(extra, at + 2));
        let body = extra.get(at + 4..at + 4 + len)?;
        if le16(extra, at) == id {
            return Some(body);
        }
        at += 4 + len;
    }
    None
}

fn dos_datetime_to_unix(date: u16, time: u16) -> i64 {
    let (month, day) = (i32::from(date >> 5 & 0x0f), i32::from(date & 0x1f));
    if !(1..=12).contains(&month) || day == 0 {
        return 0;
    }
    ymd_hms_to_unix(
        i32::from(date >> 9) + 1980,
        month,
        day,
        i32::from(time >> 11),
        i32::from(time >> 5 & 0x3f),
        i32::from(time & 0x1f) * 2,
    )
}

fn ymd_hms_to_unix(year: i32, mon: i32, day: i32, hour: i32, min: i32, sec: i32) -> i64 {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = year - 1900;
    tm.tm_mon = (mon - 1).clamp(0, 11);
    tm.tm_mday = day.clamp(1, 31);
    tm.tm_hour = hour.clamp(0, 23);
    tm.tm_min = min.clamp(0, 59);
    tm.tm_sec = sec.clamp(0, 59);
    tm.tm_isdst = -1;
    unsafe { libc::mktime(&mut tm) }
}

/// `2026-12-03 11:54:17.6011838`, local time.
fn parse_datetime(s: &str) -> i64 {
    let n: Vec<i32> = s.split(['-', ' ', ':', '.', ',']).map_while(|p| p.parse().ok()).collect();
    match n[..] {
        [y, mo, d, h, mi, ..] => ymd_hms_to_unix(y, mo, d, h, mi, n.get(5).copied().unwrap_or(0)),
        _ => 0,
    }
}

fn read_zip(path: &Path) -> Result<ArchiveIndex, String> {
    const DAMAGED: &str = "The archive is damaged or incomplete.";
    let damaged = |_: io::Error| DAMAGED.to_string();
    let mut f = File::open(path).map_err(|e| format!("The archive cannot be opened: {e}"))?;
    let file_len = f.metadata().map_err(damaged)?.len();
    // End record, up to 64 KiB of comment, and the ZIP64 locator in front of it.
    let tail_len = file_len.min(65535 + 22 + 20);
    f.seek(SeekFrom::Start(file_len - tail_len)).map_err(damaged)?;
    let mut tail = vec![0u8; tail_len as usize];
    f.read_exact(&mut tail).map_err(damaged)?;
    let end = (0..(tail.len() + 1).saturating_sub(22))
        .rev()
        .find(|&i| tail[i..].starts_with(b"PK\x05\x06") && i + 22 + usize::from(le16(&tail, i + 20)) <= tail.len())
        .ok_or(DAMAGED)?;
    let mut cd_size = u64::from(le32(&tail, end + 12));
    let mut cd_start = u64::from(le32(&tail, end + 16));
    let mut cd_end = file_len - tail_len + end as u64;
    if end >= 20 && tail[end - 20..].starts_with(b"PK\x06\x07") {
        let at = le64(&tail, end - 20 + 8);
        let mut rec = [0u8; 56];
        f.seek(SeekFrom::Start(at)).map_err(damaged)?;
        f.read_exact(&mut rec).map_err(damaged)?;
        if !rec.starts_with(b"PK\x06\x06") {
            return Err(DAMAGED.into());
        }
        cd_size = le64(&rec, 40);
        cd_start = le64(&rec, 48);
        cd_end = at;
    }
    // Something may stand in front of the archive (a self-extractor): all offsets shift by it.
    let real_start = cd_end.checked_sub(cd_size).ok_or(DAMAGED)?;
    let shift = real_start.checked_sub(cd_start).ok_or(DAMAGED)?;
    if cd_size > MAX_ZIP_DIRECTORY {
        return Err("The archive has too many entries to browse".into());
    }
    f.seek(SeekFrom::Start(real_start)).map_err(damaged)?;
    let mut cd = Vec::new();
    f.take(cd_size).read_to_end(&mut cd).map_err(damaged)?;

    let mut idx = ArchiveIndex::default();
    let mut at = 0;
    while at < cd.len() {
        let h = &cd[at..];
        if h.starts_with(b"PK\x05\x05") {
            // A signature of the directory.
            break;
        }
        if !h.starts_with(b"PK\x01\x02") {
            return Err(DAMAGED.into());
        }
        let (name_len, extra_len, comment_len) =
            (usize::from(le16(h, 28)), usize::from(le16(h, 30)), usize::from(le16(h, 32)));
        let name = h.get(46..46 + name_len).ok_or(DAMAGED)?;
        let extra = h.get(46 + name_len..46 + name_len + extra_len).ok_or(DAMAGED)?;
        at += 46 + name_len + extra_len + comment_len;
        let flags = le16(h, 8);
        let method = le16(h, 10);

        let raw_name = match zip_extra(extra, 0x7075) {
            // Unicode path field, valid while it belongs to the plain name.
            Some(u) if u.len() > 5 && u[0] == 1 && le32(u, 1) == crc32_update(0, name) => {
                String::from_utf8_lossy(&u[5..]).into_owned()
            }
            _ => match std::str::from_utf8(name) {
                Ok(s) => s.to_string(),
                Err(_) => decode_dos_name(name),
            },
        };
        let mut size = u64::from(le32(h, 24));
        let mut packed = u64::from(le32(h, 20));
        let mut header = u64::from(le32(h, 42));
        if let Some(big) = zip_extra(extra, 1) {
            let mut pos = 0;
            for field in [&mut size, &mut packed, &mut header] {
                if *field == 0xffff_ffff && pos + 8 <= big.len() {
                    *field = le64(big, pos);
                    pos += 8;
                }
            }
        }
        let mtime = match zip_extra(extra, 0x5455) {
            Some(t) if t.len() >= 5 && t[0] & 1 == 1 => i64::from(le32(t, 1) as i32),
            _ => dos_datetime_to_unix(le16(h, 14), le16(h, 12)),
        };
        let mode = if le16(h, 4) >> 8 == 3 { le32(h, 38) >> 16 } else { 0 };
        let is_dir = raw_name.ends_with(['/', '\\']) || mode & 0o170000 == 0o040000;
        let is_symlink = mode & 0o170000 == 0o120000;
        let source = if is_dir || is_symlink {
            Source::Nothing
        } else if method == 0 || method == 8 {
            let crc = le32(h, 16);
            Source::Zip { header: header.saturating_add(shift), deflated: method == 8, crc }
        } else {
            Source::SevenZip(raw_name.clone())
        };
        let m = ArchiveMember {
            size: if is_dir { 0 } else { size },
            packed,
            is_dir,
            is_symlink,
            encrypted: flags & 1 != 0,
            executable: mode & 0o100 != 0,
            source,
            ..ArchiveMember::dir(String::new(), mtime)
        };
        idx.add(&raw_name, m)?;
    }
    Ok(idx)
}

// ---------------------------------------------------------------------------
// TAR reading
// ---------------------------------------------------------------------------

/// Ends and reaps the process when the reader is dropped early.
struct Reaped(Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

enum TarStreamKind {
    Plain(BufReader<File>),
    /// Decompressed in this process (gzip on zlib-rs, zstd / xz / bzip2 through the system
    /// libraries), no helper process.
    Packed(BufReader<Box<dyn Read + Send>>),
}

struct TarStream {
    kind: TarStreamKind,
    bytes_read: u64,
    limit: u64,
}

impl TarStream {
    fn open(path: &Path) -> Result<Self, String> {
        Self::open_with_limit(path, MAX_TAR_DECOMPRESSED)
    }

    fn open_with_limit(path: &Path, limit: u64) -> Result<Self, String> {
        let no = |e: io::Error| format!("The archive cannot be opened: {e}");
        let mut f = File::open(path).map_err(no)?;
        let mut magic = Vec::new();
        Read::by_ref(&mut f).take(6).read_to_end(&mut magic).map_err(no)?;
        f.seek(SeekFrom::Start(0)).map_err(no)?;
        let Some(codec) = thanksos_archive_core::codec::Codec::from_magic(&magic) else {
            return Ok(Self {
                kind: TarStreamKind::Plain(BufReader::new(f)),
                bytes_read: 0,
                limit,
            });
        };
        let dec = thanksos_archive_core::codec::decoder(codec, Box::new(f))
            .map_err(|e| format!("This archive cannot be unpacked ({}): {e}", codec.name()))?;
        Ok(Self {
            kind: TarStreamKind::Packed(BufReader::with_capacity(128 * 1024, dec)),
            bytes_read: 0,
            limit,
        })
    }

    fn account(&mut self, n: u64) -> io::Result<()> {
        let next = self.bytes_read.saturating_add(n);
        if next > self.limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Archive exceeds decompressed size limit",
            ));
        }
        self.bytes_read = next;
        Ok(())
    }

    fn skip(&mut self, n: u64) -> io::Result<()> {
        match &mut self.kind {
            TarStreamKind::Plain(f) => f.seek_relative(i64::try_from(n).map_err(io::Error::other)?),
            TarStreamKind::Packed(_) => {
                let mut left = n;
                let mut buf = [0u8; 32 * 1024];
                while left > 0 {
                    let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                    let got = self.read(&mut buf[..want])?;
                    if got == 0 {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    left -= got as u64;
                }
                Ok(())
            }
        }
    }

    /// Read what is left so the decompressor checks its own checksum: TAR has none for the
    /// data, so a damaged `.tar.gz` would otherwise give damaged files without a word.
    fn rest_is_sound(&mut self) -> bool {
        if matches!(self.kind, TarStreamKind::Plain(_)) {
            return true;
        }
        let mut buf = [0u8; 32 * 1024];
        loop {
            match self.read(&mut buf) {
                Ok(0) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
    }
}

impl Read for TarStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = match &mut self.kind {
            TarStreamKind::Plain(f) => f.read(buf)?,
            TarStreamKind::Packed(r) => {
                let rem = self.limit.saturating_sub(self.bytes_read);
                if rem == 0 {
                    // Check if stream has any extra byte beyond the cap
                    let mut probe = [0u8; 1];
                    return if r.read(&mut probe)? > 0 {
                        Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Archive exceeds decompressed size limit",
                        ))
                    } else {
                        Ok(0)
                    };
                }
                let want = buf.len().min(usize::try_from(rem).unwrap_or(usize::MAX));
                r.read(&mut buf[..want])?
            }
        };
        if matches!(self.kind, TarStreamKind::Packed(_)) && n > 0 {
            self.account(n as u64)?;
        }
        Ok(n)
    }
}

struct TarEntry {
    name: String,
    link: String,
    kind: u8,
    /// Bytes that follow in the stream.
    stored: u64,
    size: u64,
    mtime: i64,
    mode: u64,
    sparse: bool,
}

struct TarReader {
    src: TarStream,
    /// Bytes of the current entry not read yet, and the padding behind them.
    left: u64,
    pad: u64,
}

fn tar_text(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

fn tar_number(b: &[u8]) -> u64 {
    if b[0] & 0x80 != 0 {
        // Base 256 for values that do not fit the octal field. Negative ones become 0.
        if b[0] & 0x40 != 0 {
            return 0;
        }
        return b[1..].iter().fold(u64::from(b[0] & 0x3f), |n, &c| n.wrapping_shl(8) | u64::from(c));
    }
    b.iter()
        .skip_while(|c| **c == b' ')
        .take_while(|c| (b'0'..=b'7').contains(c))
        .fold(0, |n, &c| n.wrapping_shl(3) | u64::from(c - b'0'))
}

fn tar_damaged<E>(_: E) -> String {
    "The archive is damaged or incomplete.".into()
}

impl TarReader {
    fn open(path: &Path) -> Result<Self, String> {
        Ok(Self { src: TarStream::open(path)?, left: 0, pad: 0 })
    }

    fn block(&mut self) -> Result<Option<[u8; 512]>, String> {
        let mut b = [0u8; 512];
        let mut got = 0;
        while got < b.len() {
            match self.src.read(&mut b[got..]).map_err(tar_damaged)? {
                // The in-process decoder already failed the read if its checksum was wrong.
                0 if got == 0 => return Ok(None),
                0 => return Err(tar_damaged(())),
                n => got += n,
            }
        }
        Ok(Some(b))
    }

    fn skip_rest(&mut self) -> Result<(), String> {
        let n = self.left.checked_add(self.pad).ok_or_else(|| tar_damaged(()))?;
        (self.left, self.pad) = (0, 0);
        self.src.skip(n).map_err(tar_damaged)
    }

    fn set_data(&mut self, size: u64) {
        self.left = size;
        self.pad = (512 - size % 512) % 512;
    }

    /// The content of a long-name or pax entry; `used` counts every such record of the member.
    fn meta(&mut self, size: u64, used: &mut u64) -> Result<Vec<u8>, String> {
        *used = used.saturating_add(size);
        if *used > MAX_TAR_META {
            return Err(tar_damaged(()));
        }
        self.set_data(size);
        let mut v = vec![0; size as usize];
        self.src.read_exact(&mut v).map_err(tar_damaged)?;
        self.left = 0;
        self.skip_rest()?;
        Ok(v)
    }

    fn next(&mut self) -> Result<Option<TarEntry>, String> {
        self.skip_rest()?;
        let (mut long_name, mut long_link) = (None, None);
        let mut pax: HashMap<String, String> = HashMap::new();
        let (mut used, mut headers) = (0u64, 0u32);
        loop {
            let Some(b) = self.block()? else {
                return Ok(None);
            };
            if b.iter().all(|&c| c == 0) {
                return Ok(None);
            }
            let sum: u64 = b.iter().enumerate().map(|(i, &c)| u64::from(if (148..156).contains(&i) { b' ' } else { c })).sum();
            if sum != tar_number(&b[148..156]) {
                return Err(tar_damaged(()));
            }
            let size = tar_number(&b[124..136]);
            if matches!(b[156], b'L' | b'K' | b'x' | b'g') {
                headers += 1;
                if headers > MAX_TAR_META_HEADERS {
                    return Err(tar_damaged(()));
                }
            }
            match b[156] {
                b'L' => long_name = Some(tar_text(&self.meta(size, &mut used)?)),
                b'K' => long_link = Some(tar_text(&self.meta(size, &mut used)?)),
                b'x' => pax.extend(parse_pax(&self.meta(size, &mut used)?)),
                b'g' => {
                    self.meta(size, &mut used)?;
                }
                kind => {
                    let mut name = tar_text(&b[..100]);
                    if b[257..263] == *b"ustar\0" && b[345] != 0 {
                        name = format!("{}/{name}", tar_text(&b[345..500]));
                    }
                    let stored = pax.get("size").and_then(|s| s.parse().ok()).unwrap_or(size);
                    let mut real = stored;
                    let mut sparse = pax.keys().any(|k| k.starts_with("GNU.sparse."));
                    if let Some(n) = pax.get("GNU.sparse.realsize").or_else(|| pax.get("GNU.sparse.size")) {
                        real = n.parse().unwrap_or(stored);
                    }
                    if kind == b'S' {
                        sparse = true;
                        real = tar_number(&b[483..495]);
                        let mut more = b[482] != 0;
                        while more {
                            more = self.block()?.ok_or_else(|| tar_damaged(()))?[504] != 0;
                        }
                    }
                    // Links and folders have no data even when the header names a size.
                    let stored = if matches!(kind, b'1'..=b'6') { 0 } else { stored };
                    self.set_data(stored);
                    return Ok(Some(TarEntry {
                        name: pax.remove("GNU.sparse.name").or_else(|| pax.remove("path")).or(long_name).unwrap_or(name),
                        link: pax.remove("linkpath").or(long_link).unwrap_or_else(|| tar_text(&b[157..257])),
                        kind,
                        stored,
                        size: real,
                        mtime: pax
                            .get("mtime")
                            .and_then(|s| s.parse::<f64>().ok())
                            .map_or_else(|| tar_number(&b[136..148]) as i64, |t| t.floor() as i64),
                        mode: tar_number(&b[100..108]),
                        sparse,
                    }));
                }
            }
        }
    }
}

/// `"27 path=some/name\n"` records.
fn parse_pax(mut b: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    while let Some(sp) = b.iter().position(|&c| c == b' ') {
        let Some(len) = std::str::from_utf8(&b[..sp]).ok().and_then(|s| s.parse::<usize>().ok()) else {
            break;
        };
        let Some(rec) = b.get(sp + 1..len) else {
            break;
        };
        let rec = String::from_utf8_lossy(rec);
        if let Some((k, v)) = rec.strip_suffix('\n').unwrap_or(&rec).split_once('=') {
            out.push((k.to_string(), v.to_string()));
        }
        b = &b[len..];
    }
    out
}

fn read_tar(path: &Path) -> Result<ArchiveIndex, String> {
    let mut idx = ArchiveIndex::default();
    let mut tar = TarReader::open(path)?;
    let mut nth = 0;
    while let Some(e) = tar.next()? {
        let mut m = ArchiveMember {
            is_dir: e.kind == b'5' || (matches!(e.kind, 0 | b'0') && e.name.ends_with('/')),
            executable: e.mode & 0o100 != 0,
            ..ArchiveMember::dir(String::new(), e.mtime)
        };
        match e.kind {
            _ if m.is_dir => {}
            0 | b'0' | b'7' | b'S' => {
                m.size = e.size;
                m.source = if e.sparse { Source::Unsupported("a sparse file") } else { Source::Tar(nth) };
            }
            b'1' => {
                // A second name of an earlier file: same content.
                let Some(to) = safe_archive_member_path(&e.link).ok().and_then(|l| idx.find(&l)) else {
                    nth += 1;
                    continue;
                };
                (m.is_symlink, m.size, m.source) = (to.is_symlink, to.size, to.source.clone());
                m.executable = to.executable;
            }
            b'2' => m.is_symlink = true,
            // Devices, pipes, volume labels.
            _ => {
                nth += 1;
                continue;
            }
        }
        nth += 1;
        idx.add(&e.name, m)?;
    }
    Ok(idx)
}

// ---------------------------------------------------------------------------
// 7z and RAR listing
// ---------------------------------------------------------------------------

pub(crate) fn tool(bin: &Path) -> Command {
    let mut c = Command::new(bin);
    // Names come and go as UTF-8 whatever the session's language is.
    c.env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).stderr(Stdio::null());
    c
}

pub(crate) fn find_7z() -> Result<PathBuf, String> {
    fs_ops::find_thanksos_binary(&["7z", "7zz", "7za"]).ok_or_else(|| "This archive needs '7z', which is not installed.".into())
}

fn read_7z(path: &Path) -> Result<ArchiveIndex, String> {
    let out = tool(&find_7z()?)
        .args(["l", "-slt", "-ba", "-spd", "-sccUTF-8", "--"])
        .arg(path)
        .output()
        .map_err(|e| format!("7z: {e}"))?;
    if !out.status.success() {
        return Err("The archive is damaged, incomplete or locked with a password.".into());
    }
    let mut idx = ArchiveIndex::default();
    let text = String::from_utf8_lossy(&out.stdout);
    for block in text.split("\n\n") {
        let mut name = "";
        let mut m = ArchiveMember::dir(String::new(), 0);
        m.is_dir = false;
        for (k, v) in block.lines().filter_map(|l| l.split_once(" = ").or_else(|| Some((l.strip_suffix(" =")?, "")))) {
            match k {
                "Path" => name = v,
                "Folder" => m.is_dir |= v == "+",
                "Attributes" => {
                    m.is_dir |= v.starts_with(['D', 'd']);
                    let unix = v.split(' ').next_back().unwrap_or("");
                    m.is_symlink = unix.len() == 10 && unix.starts_with('l');
                    m.executable = unix.len() == 10 && unix.as_bytes()[3] == b'x';
                }
                "Symbolic Link" => m.is_symlink |= !v.is_empty(),
                "Size" => m.size = v.parse().unwrap_or(0),
                "Packed Size" => m.packed = v.parse().unwrap_or(0),
                "Modified" => m.mtime = parse_datetime(v),
                "Encrypted" => m.encrypted = v == "+",
                _ => {}
            }
        }
        if name.is_empty() {
            continue;
        }
        if m.is_dir {
            m.size = 0;
        } else if !m.is_symlink {
            m.source = Source::SevenZip(name.to_string());
        }
        idx.add(name, m)?;
    }
    Ok(idx)
}

fn read_unrar(path: &Path) -> Result<ArchiveIndex, String> {
    let bin = fs_ops::find_thanksos_binary(&["unrar"]).ok_or("unrar is not installed")?;
    let out = tool(&bin).args(["lt", "-p-", "--"]).arg(path).output().map_err(|e| format!("unrar: {e}"))?;
    if !out.status.success() {
        return Err("The archive is damaged or locked with a password.".into());
    }
    let mut idx = ArchiveIndex::default();
    let text = String::from_utf8_lossy(&out.stdout);
    for block in text.split("\n\n") {
        let mut name = "";
        let mut m = ArchiveMember::dir(String::new(), 0);
        m.is_dir = false;
        for (k, v) in block.lines().filter_map(|l| l.trim().split_once(": ")) {
            match k.trim() {
                "Name" => name = v,
                "Type" => {
                    m.is_dir = v.trim() == "Directory";
                    m.is_symlink = v.contains("link");
                }
                "Size" => m.size = v.trim().parse().unwrap_or(0),
                "Packed size" => m.packed = v.trim().parse().unwrap_or(0),
                "mtime" => m.mtime = parse_datetime(v.trim()),
                "Flags" => m.encrypted = v.contains("encrypted"),
                _ => {}
            }
        }
        if name.is_empty() {
            continue;
        }
        if !m.is_dir && !m.is_symlink {
            m.source = Source::Unrar(name.to_string());
        }
        idx.add(name, m)?;
    }
    Ok(idx)
}

// ---------------------------------------------------------------------------
// Writing to the disk
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extracted {
    /// One path per selected item.
    pub top: Vec<PathBuf>,
    pub files: usize,
    /// Symbolic links, which are never created.
    pub skipped: usize,
}

/// Creates files and folders below `root` only, and can take everything back.
struct OutTree<'a> {
    root: PathBuf,
    dirs: HashSet<PathBuf>,
    made: Vec<PathBuf>,
    job: &'a FileJobHandle,
    tick: (Instant, u64),
}

impl OutTree<'_> {
    /// Create the folder `rel`, refusing to walk through a link.
    fn dir(&mut self, rel: &str) -> Result<PathBuf, String> {
        let mut cur = self.root.clone();
        for seg in rel.split('/').filter(|s| !s.is_empty()) {
            cur.push(seg);
            if self.dirs.contains(&cur) {
                continue;
            }
            match fs::symlink_metadata(&cur) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => return Err(format!("Blocked: '{}' is not a real folder", cur.display())),
                Err(_) => {
                    fs::create_dir(&cur).map_err(|e| format!("{}: {e}", cur.display()))?;
                    self.made.push(cur.clone());
                }
            }
            self.dirs.insert(cur.clone());
        }
        Ok(cur)
    }

    /// Write exactly `m.size` bytes of `from` to `rel`.
    fn file(&mut self, rel: &str, m: &ArchiveMember, from: &mut dyn Read) -> Result<PathBuf, String> {
        let (dir, name) = split_member(rel);
        let target = self.dir(dir)?.join(name);
        if fs::symlink_metadata(&target).is_ok_and(|t| !t.is_file()) {
            return Err(format!("Blocked: '{}' is not a plain file", target.display()));
        }
        if let Ok(mut c) = self.job.current_file.lock() {
            *c = name.to_string();
        }
        static N: AtomicU64 = AtomicU64::new(0);
        let part = target.with_file_name(format!(".nfx-{}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let fail = |e: String| {
            let _ = fs::remove_file(&part);
            Err(e)
        };
        // `create_new` never follows a planted link.
        // Never preserve execute bits on extracted `.desktop` or `.AppImage` files.
        let strip_exec = target
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("desktop") || e.eq_ignore_ascii_case("appimage"));
        let mode = if m.executable && !strip_exec { 0o777 } else { 0o666 };
        let mut out = match OpenOptions::new().write(true).create_new(true).mode(mode).open(&part) {
            Ok(f) => f,
            Err(e) => return Err(format!("{}: {e}", target.display())),
        };
        if let Err(e) = self.pump(from, m.size, &mut out) {
            return fail(format!("{name}: {e}"));
        }
        if m.mtime > 0 {
            let _ = out.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(m.mtime as u64));
        }
        drop(out);
        let existed = target.exists();
        if let Err(e) = fs::rename(&part, &target) {
            return fail(format!("{}: {e}", target.display()));
        }
        if !existed {
            self.made.push(target.clone());
        }
        self.job.done_files.fetch_add(1, Ordering::Relaxed);
        Ok(target)
    }

    fn pump(&mut self, from: &mut dyn Read, size: u64, out: &mut File) -> Result<(), String> {
        let mut buf = vec![0u8; 128 * 1024];
        let mut left = size;
        while left > 0 {
            if !fs_ops::wait_if_paused(self.job).0 {
                return Err("cancelled".into());
            }
            let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let n = from.read(&mut buf[..want]).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("the archive is damaged or incomplete".into());
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            left -= n as u64;
            let done = self.job.done_bytes.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
            let dt = self.tick.0.elapsed().as_secs_f64();
            if dt >= 0.1 {
                let bps = (done.saturating_sub(self.tick.1) as f64 / dt) as u64;
                self.job.speed_bps.store(bps, Ordering::Relaxed);
                if let Ok(mut hist) = self.job.speed_samples.lock() {
                    hist.push_back(bps as f64);
                    if hist.len() > 80 {
                        hist.pop_front();
                    }
                }
                self.tick = (Instant::now(), done);
            }
        }
        Ok(())
    }

    fn undo(&self) {
        for p in self.made.iter().rev() {
            let _ = fs::remove_file(p).or_else(|_| fs::remove_dir(p));
        }
    }
}

/// Member to extract and the places its content goes to.
type Wanted<'a> = Vec<(&'a ArchiveMember, Vec<String>)>;

fn write_all_copies(
    tree: &mut OutTree,
    m: &ArchiveMember,
    outs: &[String],
    from: &mut dyn Read,
) -> Result<(), String> {
    let Some((first, more)) = outs.split_first() else {
        return Ok(());
    };
    let written = tree.file(first, m, from)?;
    for rel in more {
        let mut again = File::open(&written).map_err(|e| e.to_string())?;
        tree.file(rel, m, &mut again)?;
    }
    Ok(())
}

/// Counts and checks what comes out of a stored ZIP member.
struct Crc<R>(R, u32);

impl<R: Read> Read for Crc<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1 = crc32_update(self.1, &buf[..n]);
        Ok(n)
    }
}

/// The packed bytes of a ZIP member.
fn zip_data(f: &mut File, header: u64, packed: u64) -> io::Result<io::Take<&mut File>> {
    let mut h = [0u8; 30];
    f.seek(SeekFrom::Start(header))?;
    f.read_exact(&mut h)?;
    if !h.starts_with(b"PK\x03\x04") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let skip = u64::from(le16(&h, 26)) + u64::from(le16(&h, 28));
    f.seek(SeekFrom::Start(header + 30 + skip))?;
    Ok(f.take(packed))
}

fn extract_zip(archive: &Path, wanted: &Wanted, tree: &mut OutTree) -> Result<(), String> {
    let mut f = File::open(archive).map_err(|e| e.to_string())?;
    let mut deflated: Wanted = Vec::new();
    for (m, outs) in wanted {
        match m.source {
            Source::Zip { deflated: true, .. } => deflated.push((m, outs.clone())),
            Source::Zip { header, crc, .. } => {
                let mut r = Crc(zip_data(&mut f, header, m.packed).map_err(tar_damaged)?, 0);
                write_all_copies(tree, m, outs, &mut r)?;
                if r.1 != crc {
                    return Err(format!("{}: the archive is damaged", m.rel_path));
                }
            }
            _ => {}
        }
    }
    if deflated.is_empty() {
        return Ok(());
    }
    // Deflate runs in this process (zlib-rs); the CRC of every member is checked.
    for (m, outs) in &deflated {
        let Source::Zip { header, crc, .. } = m.source else { continue };
        let raw = zip_data(&mut f, header, m.packed).map_err(tar_damaged)?;
        let mut r = Crc(flate2::read::DeflateDecoder::new(raw).take(m.size), 0);
        write_all_copies(tree, m, outs, &mut r)?;
        if r.1 != crc {
            return Err(format!("{}: the archive is damaged", m.rel_path));
        }
    }
    Ok(())
}

fn extract_tar(archive: &Path, wanted: &Wanted, tree: &mut OutTree) -> Result<(), String> {
    let mut by_pos: HashMap<usize, (&ArchiveMember, &[String])> = wanted
        .iter()
        .filter_map(|(m, outs)| match m.source {
            Source::Tar(n) => Some((n, (*m, outs.as_slice()))),
            _ => None,
        })
        .collect();
    let mut tar = TarReader::open(archive)?;
    let mut nth = 0;
    while !by_pos.is_empty() {
        if !fs_ops::wait_if_paused(tree.job).0 {
            return Err("cancelled".into());
        }
        let e = tar.next()?.ok_or_else(|| tar_damaged(()))?;
        if let Some((m, outs)) = by_pos.remove(&nth) {
            if e.stored != m.size {
                return Err("The archive changed while it was read.".into());
            }
            write_all_copies(tree, m, outs, &mut tar.src)?;
            tar.left = 0;
        }
        nth += 1;
    }
    if tar.src.rest_is_sound() { Ok(()) } else { Err(tar_damaged(())) }
}

fn extract_7z(archive: &Path, wanted: &Wanted, tree: &mut OutTree) -> Result<(), String> {
    let mut names = String::new();
    for (m, _) in wanted {
        if let Source::SevenZip(n) = &m.source {
            names.push_str(n);
            names.push('\n');
        }
    }
    if names.is_empty() {
        return Ok(());
    }
    // The names go through a file: no limit on their number, none can look like an option.
    let list = stage_root(0)?.join(unique_name("names"));
    fs::write(&list, &names).map_err(|e| format!("{}: {e}", list.display()))?;
    let mut include = std::ffi::OsString::from("-i@");
    include.push(&list);
    let res = (|| {
        let mut child = tool(&find_7z()?)
            .args(["x", "-so", "-bd", "-spd", "-p-", "-scsUTF-8"])
            .arg(include)
            .arg("--")
            .arg(archive)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("7z: {e}"))?;
        let mut from = BufReader::with_capacity(128 * 1024, child.stdout.take().ok_or("no pipe")?);
        let mut child = Reaped(child);
        // 7z writes the members one after the other in archive order, as they were listed.
        for (m, outs) in wanted.iter().filter(|(m, _)| matches!(m.source, Source::SevenZip(_))) {
            write_all_copies(tree, m, outs, &mut from)?;
        }
        let rest = from.read(&mut [0u8; 1]).map_err(tar_damaged)?;
        drop(from);
        if rest == 0 && child.0.wait().is_ok_and(|st| st.success()) {
            Ok(())
        } else {
            Err(tar_damaged(()))
        }
    })();
    let _ = fs::remove_file(&list);
    res
}

fn extract_unrar(archive: &Path, wanted: &Wanted, tree: &mut OutTree) -> Result<(), String> {
    for (m, outs) in wanted {
        let Source::Unrar(name) = &m.source else { continue };
        let bin = fs_ops::find_thanksos_binary(&["unrar"]).ok_or("unrar is not installed")?;
        let mut child = tool(&bin)
            .args(["p", "-inul", "-p-", "--"])
            .arg(archive)
            .arg(name)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("unrar: {e}"))?;
        let mut from = child.stdout.take().ok_or("no pipe")?;
        let _child = Reaped(child);
        write_all_copies(tree, m, outs, &mut from)?;
    }
    Ok(())
}

/// Extract `members` (files or whole folders) into `dest`, each under its own last name.
///
/// Without `overwrite` an item whose name is taken becomes `name (2)`. When anything fails or is
/// cancelled, everything written so far is removed again.
pub fn extract_members(
    archive: &Path,
    members: &[String],
    dest: &Path,
    overwrite: bool,
    job: &FileJobHandle,
) -> Result<Extracted, String> {
    let idx = open_index(archive)?;
    let mut got = Extracted::default();
    let mut dirs: Vec<String> = Vec::new();
    // Keyed by position, so one pass through the archive is enough.
    let mut plan: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut tops: HashSet<String> = HashSet::new();
    for raw in members {
        let rel = safe_archive_member_path(raw)?;
        let &at = idx.by_path.get(&rel).ok_or_else(|| format!("'{rel}' is not in the archive"))?;
        let leaf = split_member(&rel).1;
        let mut top = leaf.to_string();
        let mut n = 2;
        while !overwrite && (tops.contains(&top) || fs::symlink_metadata(dest.join(&top)).is_ok()) {
            top = match leaf.rfind('.') {
                Some(i) if i > 0 && !idx.members[at].is_dir => format!("{} ({n}){}", &leaf[..i], &leaf[i..]),
                _ => format!("{leaf} ({n})"),
            };
            n += 1;
        }
        tops.insert(top.clone());
        let mut skipped_itself = false;
        idx.walk(at, &mut |i| {
            let m = &idx.members[i];
            let out = format!("{top}{}", &m.rel_path[rel.len()..]);
            if m.is_dir {
                dirs.push(out);
            } else if m.source == Source::Nothing {
                got.skipped += 1;
                skipped_itself |= i == at;
            } else {
                plan.entry(i).or_default().push(out);
            }
        });
        if !skipped_itself {
            got.top.push(dest.join(&top));
        }
    }
    if got.top.is_empty() {
        return Err("Symbolic links in archives are not followed or extracted.".into());
    }
    let mut wanted: Wanted = Vec::new();
    let mut tar_pos: HashMap<usize, usize> = HashMap::new();
    for (i, outs) in plan {
        let m = &idx.members[i];
        if m.encrypted {
            return Err(format!("'{}' is protected with a password.", m.rel_path));
        }
        if let Source::Unsupported(what) = m.source {
            return Err(format!("'{}' is {what}: use Extract all.", m.rel_path));
        }
        got.files += outs.len();
        // Several names of one tar file share its content.
        if let Source::Tar(n) = m.source {
            if let Some(&w) = tar_pos.get(&n) {
                wanted[w].1.extend(outs);
                continue;
            }
            tar_pos.insert(n, wanted.len());
        }
        wanted.push((m, outs));
    }

    let total = wanted.iter().map(|(m, o)| m.size.saturating_mul(o.len() as u64)).fold(0, u64::saturating_add);
    job.total_bytes.store(total, Ordering::Relaxed);
    job.total_files.store(got.files as u64, Ordering::Relaxed);
    job.scanning.store(false, Ordering::SeqCst);

    fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let root = fs::canonicalize(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    if fs_ops::statvfs_path(&root).is_some_and(|(_, free)| free < total) {
        return Err(format!("Not enough free space: {} needed.", fs_ops::fmt_size(total)));
    }
    let mut tree = OutTree { root, dirs: HashSet::new(), made: Vec::new(), job, tick: (Instant::now(), 0) };
    let res = dirs
        .iter()
        .try_for_each(|d| tree.dir(d).map(drop))
        .and_then(|()| extract_zip(archive, &wanted, &mut tree))
        .and_then(|()| if matches!(archive_kind(archive), Some(ArchiveKind::Tar)) { extract_tar(archive, &wanted, &mut tree) } else { Ok(()) })
        .and_then(|()| extract_7z(archive, &wanted, &mut tree))
        .and_then(|()| extract_unrar(archive, &wanted, &mut tree));
    if let Err(e) = res {
        tree.undo();
        return Err(e);
    }
    Ok(got)
}

// ---------------------------------------------------------------------------
// Staging: previews and the clipboard
// ---------------------------------------------------------------------------

pub(crate) fn unique_name(tag: &str) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!("{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

/// Create `dir` for this user alone. Refuses a link or somebody else's folder.
pub(crate) fn private_dir(dir: &Path) -> Result<(), String> {
    if let Some(up) = dir.parent() {
        fs::create_dir_all(up).map_err(|e| format!("{}: {e}", up.display()))?;
    }
    let _ = DirBuilder::new().mode(0o700).create(dir);
    let m = fs::symlink_metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if !m.is_dir() || m.uid() != unsafe { libc::getuid() } {
        return Err(format!("{} cannot be used", dir.display()));
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())
}

/// Tests stage here, never in the real session folders.
fn test_stage() -> PathBuf {
    PathBuf::from(format!("/tmp/thanksos-explorer-test-stage-{}", std::process::id()))
}

/// The session's private folder for `need` more bytes: in memory when small, else on the disk.
pub(crate) fn stage_root(need: u64) -> Result<PathBuf, String> {
    static PRUNED: OnceLock<()> = OnceLock::new();
    let (run, cache) = if cfg!(test) {
        (test_stage().join("run"), test_stage().join("cache"))
    } else {
        (paths::runtime_dir(), paths::xdg_base(XdgKind::Cache).join("thanksos"))
    };
    let ram = run.join("thanksos-explorer-archive-preview");
    let disk = cache.join("explorer-archive-preview");
    PRUNED.get_or_init(|| {
        prune_stage(&ram, STAGE_MAX_AGE);
        prune_stage(&disk, STAGE_MAX_AGE);
    });
    if need <= MAX_RAM_STAGE
        && private_dir(&ram).is_ok()
        && fs_ops::statvfs_path(&ram).is_none_or(|(_, free)| free / 2 >= need)
    {
        return Ok(ram);
    }
    private_dir(&disk)?;
    Ok(disk)
}

/// Remove what earlier windows left behind.
fn prune_stage(root: &Path, max_age: Duration) {
    if !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return;
    }
    for ent in fs::read_dir(root).into_iter().flatten().flatten() {
        let age = ent.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a >= max_age) {
            let _ = fs::remove_dir_all(ent.path()).or_else(|_| fs::remove_file(ent.path()));
        }
    }
}

fn total_size(idx: &ArchiveIndex, members: &[String]) -> u64 {
    let mut sum = 0u64;
    for at in members.iter().filter_map(|m| idx.by_path.get(m)) {
        idx.walk(*at, &mut |i| sum = sum.saturating_add(idx.members[i].size));
    }
    sum
}

/// Extract one file for viewing. It is read-only, because changes would not reach the archive,
/// and the same version of a member is extracted once.
pub fn extract_for_preview(archive: &Path, member: &str, job: &FileJobHandle) -> Result<PathBuf, String> {
    let member = safe_archive_member_path(member)?;
    let idx = open_index(archive)?;
    let m = idx.find(&member).ok_or_else(|| format!("'{member}' is not in the archive"))?;
    let mut h = DefaultHasher::new();
    (archive, stamp_of(archive)?, &member).hash(&mut h);
    let dir = stage_root(m.size)?.join(format!("{:016x}", h.finish()));
    private_dir(&dir)?;
    let file = dir.join(split_member(&member).1);
    if fs::symlink_metadata(&file).is_ok_and(|t| t.is_file() && t.len() == m.size) {
        return Ok(file);
    }
    extract_members(archive, &[member], &dir, true, job)?;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o400)).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Extract a selection to a fresh staging folder, for the clipboard.
pub fn extract_for_clipboard(archive: &Path, members: &[String], job: &FileJobHandle) -> Result<Extracted, String> {
    let idx = open_index(archive)?;
    let dir = stage_root(total_size(&idx, members))?.join(unique_name("clip"));
    private_dir(&dir)?;
    extract_members(archive, members, &dir, false, job).inspect_err(|_| {
        let _ = fs::remove_dir(&dir);
    })
}

/// Drop the staging folder of an earlier copy.
pub fn discard_clipboard_stage(top: &Path) {
    let Some(dir) = top.parent() else { return };
    let ours = format!("clip-{}-", std::process::id());
    if dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&ours)) {
        let _ = fs::remove_dir_all(dir);
    }
}

// ---------------------------------------------------------------------------
// Background jobs for the window
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum ArchiveTask {
    /// Extract one file and open it (an archive opens in the window).
    Open,
    /// Put the selection on the clipboard.
    Copy,
    ExtractTo(PathBuf),
    /// Copy these files into the folder `inner_dir`, each under the name at the same position in
    /// `names`; `cut` moves the originals to the Recycle Bin after.
    Add { inner_dir: String, sources: Vec<PathBuf>, names: Vec<String>, cut: bool },
    /// Remove the members.
    Delete,
    /// A new empty folder in `inner_dir`.
    NewFolder(String),
}

impl ArchiveTask {
    /// Changes the archive itself.
    pub fn writes(&self) -> bool {
        matches!(self, Self::Add { .. } | Self::Delete | Self::NewFolder(_))
    }
}

pub struct ArchiveJob {
    pub task: ArchiveTask,
    pub archive: PathBuf,
    pub members: Vec<String>,
    /// Progress and cancel, shown by the copy window.
    pub handle: Arc<FileJobHandle>,
    result: Arc<Mutex<Option<Result<Extracted, String>>>>,
}

impl ArchiveJob {
    pub fn start(task: ArchiveTask, archive: PathBuf, members: Vec<String>) -> Self {
        let dest = match &task {
            ArchiveTask::ExtractTo(d) => d.clone(),
            ArchiveTask::Open => PathBuf::from("a temporary folder"),
            ArchiveTask::Copy => PathBuf::from("the clipboard"),
            _ => archive.clone(),
        };
        let kind = match &task {
            ArchiveTask::Add { .. } | ArchiveTask::NewFolder(_) => JobKind::CompressZip,
            ArchiveTask::Delete => JobKind::Delete,
            _ => JobKind::Extract,
        };
        let shown = match &task {
            ArchiveTask::Add { sources, .. } => sources.clone(),
            _ => vec![archive.clone()],
        };
        let handle = Arc::new(FileJobHandle::new(kind, &shown, &dest));
        let result = Arc::new(Mutex::new(None));
        let (h, r, t, a, m) = (handle.clone(), result.clone(), task.clone(), archive.clone(), members.clone());
        std::thread::spawn(move || {
            let res = match &t {
                ArchiveTask::Open => m
                    .first()
                    .ok_or_else(|| "Nothing is selected.".to_string())
                    .and_then(|one| extract_for_preview(&a, one, &h))
                    .map(|p| Extracted { top: vec![p], files: 1, skipped: 0 }),
                ArchiveTask::Copy => extract_for_clipboard(&a, &m, &h),
                ArchiveTask::ExtractTo(dest) => extract_members(&a, &m, dest, false, &h),
                ArchiveTask::Add { inner_dir, sources, names, .. } => {
                    let items: Vec<(PathBuf, String)> = sources.iter().cloned().zip(names.iter().cloned()).collect();
                    crate::archive_write::add_to_archive(&a, inner_dir, &items, &h).map(changed)
                }
                ArchiveTask::Delete => crate::archive_write::delete_from_archive(&a, &m, &h)
                    .map(|n| Extracted { top: Vec::new(), files: n, skipped: 0 }),
                ArchiveTask::NewFolder(inner_dir) => {
                    crate::archive_write::new_folder_in_archive(&a, inner_dir, &h).map(|n| changed(vec![n]))
                }
            };
            if let Ok(mut slot) = r.lock() {
                *slot = Some(res);
            }
            h.active.store(false, Ordering::SeqCst);
        });
        Self { task, archive, members, handle, result }
    }

    /// The outcome once the job has ended; a cancelled one ends with `None` inside.
    pub fn take_result(&self) -> Option<Option<Result<Extracted, String>>> {
        if self.handle.active.load(Ordering::SeqCst) {
            return None;
        }
        let res = self.result.lock().ok().and_then(|mut r| r.take());
        Some(res.filter(|r| r.is_ok() || !self.handle.cancelled.load(Ordering::SeqCst)))
    }

    /// Give a small job the chance to finish without showing a progress window.
    pub fn wait_briefly(&self, limit: Duration) -> bool {
        let t0 = Instant::now();
        while self.handle.active.load(Ordering::SeqCst) {
            if t0.elapsed() >= limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        true
    }
}

/// The members a change produced, as `top` (paths relative to the archive).
fn changed(members: Vec<String>) -> Extracted {
    Extracted { files: members.len(), top: members.into_iter().map(PathBuf::from).collect(), skipped: 0 }
}

/// Sorted content of a folder inside an archive. `None`: still being read.
pub fn list_for_window(
    archive: &Path,
    inner_dir: &str,
    deep_query: Option<&str>,
    sort: SortBy,
    desc: bool,
    folders_first: bool,
) -> Option<Result<Vec<DirEntryItem>, String>> {
    let idx = match open_index_for_window(archive)? {
        Ok(idx) => idx,
        Err(e) => return Some(Err(e)),
    };
    let items = match deep_query {
        Some(q) => Ok(idx.search(archive, inner_dir, q)),
        None => idx.list_dir(archive, inner_dir),
    };
    Some(items.map(|mut items| {
        fs_ops::sort_entries(&mut items, sort, desc, folders_first);
        items
    }))
}

// ---------------------------------------------------------------------------
// Tests (fenced to /tmp/thanksos-explorer-test-*)
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/unit/src/archive_fs__tests.rs"]
mod tests;
