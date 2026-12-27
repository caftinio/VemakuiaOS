//! The GRUB environment block on the EFI system partition (`ESP/EFI/thanksos/grubenv`).
//!
//! GRUB cannot `save_env` on btrfs, so the failed-start counter lives on the FAT ESP, where GRUB can
//! rewrite a pre-allocated block. The block is exactly 1024 bytes: the header line, `key=value` lines,
//! then `#` padding. Anything else is treated as damaged and never half-trusted.
//!
//! Writes are atomic: a full 1024-byte temp file (a name of its own per writer) next to the target,
//! `fsync`, `rename` over the old one, `fsync` of the folder. The size never changes, which GRUB's
//! `save_env` needs. Every read-change-write of [`update`] holds an exclusive `flock` on the folder,
//! so two writers (the boot guard, a one-time start, a blessing) never lose each other's change.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub const SIZE: usize = 1024;
pub const HEADER: &str = "# GRUB Environment Block\n";
/// Where the block lives, relative to the ESP mount.
pub const ESP_REL: &str = "EFI/thanksos/grubenv";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvError {
    WrongSize(usize),
    NoHeader,
    BadLine(String),
    BadPadding,
    BadName(String),
    BadValue(String),
    TooBig(usize),
}

impl std::fmt::Display for EnvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EnvError::WrongSize(n) => write!(f, "the boot environment block has {n} bytes, not {SIZE}"),
            EnvError::NoHeader => write!(f, "the boot environment block has no GRUB header"),
            EnvError::BadLine(l) => write!(f, "the boot environment block has a damaged line: {l:?}"),
            EnvError::BadPadding => write!(f, "the boot environment block has damaged padding"),
            EnvError::BadName(n) => write!(f, "not a boot environment name: {n:?}"),
            EnvError::BadValue(v) => write!(f, "not a boot environment value: {v:?}"),
            EnvError::TooBig(n) => write!(f, "the boot environment needs {n} bytes, more than {SIZE}"),
        }
    }
}

impl std::error::Error for EnvError {}

impl From<EnvError> for io::Error {
    fn from(e: EnvError) -> Self {
        io::Error::new(io::ErrorKind::InvalidData, e.to_string())
    }
}

/// `[A-Za-z0-9_]`, starting with a letter or `_`, at most 64 bytes.
pub fn valid_name(n: &str) -> bool {
    (1..=64).contains(&n.len())
        && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !n.as_bytes()[0].is_ascii_digit()
}

/// Printable ASCII without `\` (GRUB would escape it), at most 256 bytes.
pub fn valid_value(v: &str) -> bool {
    v.len() <= 256 && v.bytes().all(|b| (0x20..0x7f).contains(&b) && b != b'\\')
}

/// The variables of one block, in file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Env {
    vars: Vec<(String, String)>,
}

impl Env {
    pub fn new() -> Self {
        Self::default()
    }

    /// Strict parse of a whole block.
    pub fn parse(bytes: &[u8]) -> Result<Self, EnvError> {
        if bytes.len() != SIZE {
            return Err(EnvError::WrongSize(bytes.len()));
        }
        let Some(mut rest) = bytes.strip_prefix(HEADER.as_bytes()) else { return Err(EnvError::NoHeader) };
        let mut env = Env::new();
        while let Some(&first) = rest.first() {
            if first == b'#' {
                break;
            }
            let Some(end) = rest.iter().position(|b| *b == b'\n') else {
                return Err(EnvError::BadLine(String::from_utf8_lossy(&rest[..rest.len().min(40)]).into_owned()));
            };
            let line = std::str::from_utf8(&rest[..end]).map_err(|_| EnvError::BadLine("not text".into()))?;
            let Some((k, v)) = line.split_once('=') else { return Err(EnvError::BadLine(line.chars().take(40).collect())) };
            if !valid_name(k) {
                return Err(EnvError::BadName(k.chars().take(40).collect()));
            }
            if !valid_value(v) {
                return Err(EnvError::BadValue(v.chars().take(40).collect()));
            }
            if env.get(k).is_some() {
                return Err(EnvError::BadLine(format!("{k} twice")));
            }
            env.vars.push((k.to_string(), v.to_string()));
            rest = &rest[end + 1..];
        }
        if !rest.iter().all(|b| *b == b'#') {
            return Err(EnvError::BadPadding);
        }
        Ok(env)
    }

    /// The exact 1024 bytes GRUB reads.
    pub fn encode(&self) -> Result<[u8; SIZE], EnvError> {
        let mut text = String::from(HEADER);
        for (k, v) in &self.vars {
            if !valid_name(k) {
                return Err(EnvError::BadName(k.clone()));
            }
            if !valid_value(v) {
                return Err(EnvError::BadValue(v.clone()));
            }
            text.push_str(k);
            text.push('=');
            text.push_str(v);
            text.push('\n');
        }
        if text.len() > SIZE {
            return Err(EnvError::TooBig(text.len()));
        }
        let mut out = [b'#'; SIZE];
        out[..text.len()].copy_from_slice(text.as_bytes());
        Ok(out)
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, k: &str, v: &str) -> Result<(), EnvError> {
        if !valid_name(k) {
            return Err(EnvError::BadName(k.into()));
        }
        if !valid_value(v) {
            return Err(EnvError::BadValue(v.into()));
        }
        match self.vars.iter_mut().find(|(n, _)| n == k) {
            Some(slot) => slot.1 = v.to_string(),
            None => self.vars.push((k.to_string(), v.to_string())),
        }
        Ok(())
    }

    pub fn remove(&mut self, k: &str) {
        self.vars.retain(|(n, _)| n != k);
    }

    pub fn vars(&self) -> &[(String, String)] {
        &self.vars
    }
}

/// Read and parse a block. A missing file is `NotFound`; a damaged one is `InvalidData`.
pub fn read(path: &Path) -> io::Result<Env> {
    let f = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC).open(path)?;
    let mut buf = Vec::with_capacity(SIZE + 1);
    f.take(SIZE as u64 + 1).read_to_end(&mut buf)?;
    Ok(Env::parse(&buf)?)
}

/// Write a block atomically (temp + fsync + rename + folder fsync).
pub fn write_atomic(path: &Path, env: &Env) -> io::Result<()> {
    let bytes = env.encode()?;
    let dir = path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent folder"))?;
    let name = path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let tmp = dir.join(format!(".{}.{}-{nanos}.thanksos-tmp", name.to_string_lossy(), std::process::id()));
    let done = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        File::open(dir)?.sync_all()
    })();
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// Read (a missing file counts as empty), change, write back. A damaged block is an error unless
/// `replace_damaged` is set, in which case it is rewritten from scratch.
pub fn update(path: &Path, replace_damaged: bool, change: impl FnOnce(&mut Env) -> Result<(), EnvError>) -> io::Result<Env> {
    let _lock = lock_folder(path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent folder"))?)?;
    let mut env = match read(path) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Env::new(),
        Err(e) if e.kind() == io::ErrorKind::InvalidData && replace_damaged => Env::new(),
        Err(e) => return Err(e),
    };
    change(&mut env)?;
    write_atomic(path, &env)?;
    Ok(env)
}

/// An exclusive `flock` on the block's folder (held until the file is dropped). Works on the FAT ESP
/// too; no lock file is left behind.
fn lock_folder(dir: &Path) -> io::Result<File> {
    use std::os::fd::AsRawFd;
    let d = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC).open(dir)?;
    loop {
        // SAFETY: `d` is open for the call.
        if unsafe { libc::flock(d.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(d);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/grubenv__tests.rs"]
mod tests;
