//! Strict input checks, and the hard blocks of the full-control rule: everything may be changed
//! with a warning, except what would break the running session at once (the display GPU and the
//! path to the system disk).

use crate::error::{HelperError, Result};
use crate::Config;
use std::collections::BTreeSet;
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

fn bad<T>(m: impl Into<String>) -> Result<T> {
    Err(HelperError::invalid(m))
}

fn shown(s: &str) -> String {
    format!("{:?}", s.chars().take(40).collect::<String>())
}

// ---------------------------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------------------------

/// Distribution package name (optionally `name:arch`).
pub fn check_package(name: &str) -> Result<()> {
    let (pkg, arch) = name.split_once(':').map(|(p, a)| (p, Some(a))).unwrap_or((name, None));
    let ok = (2..=128).contains(&pkg.len())
        && pkg.as_bytes()[0].is_ascii_alphanumeric()
        && pkg.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+-.".contains(&b))
        && arch.is_none_or(|a| {
            (2..=16).contains(&a.len())
                && a.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        });
    if ok { Ok(()) } else { bad(format!("not a package name: {}", shown(name))) }
}

/// Dotted sysctl key (`kernel.kexec_load_disabled`).
pub fn check_sysctl_key(key: &str) -> Result<()> {
    let parts: Vec<&str> = key.split('.').collect();
    let ok = key.len() <= 128
        && parts.len() >= 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        });
    if ok { Ok(()) } else { bad(format!("not a kernel setting name: {}", shown(key))) }
}

/// The boot loader settings this helper may write.
pub const GRUB_KEYS: &[&str] = &[
    "GRUB_DEFAULT",
    "GRUB_TIMEOUT_STYLE",
    "GRUB_TIMEOUT",
    "GRUB_RECORDFAIL_TIMEOUT",
    "GRUB_DISABLE_OS_PROBER",
];

pub fn check_grub(key: &str, value: &str) -> Result<()> {
    if !GRUB_KEYS.contains(&key) {
        return bad(format!("this boot loader setting cannot be changed here: {}", shown(key)));
    }
    // /etc/default/grub is sourced by a shell as root: nothing that means something to it.
    let forbidden = |c: char| c.is_control() || matches!(c, '"' | '\'' | '\\' | '`' | '$' | '!');
    if value.is_empty() || value.len() > 512 || value.chars().any(forbidden) {
        return bad(format!("the value for {key} is not allowed: {}", shown(value)));
    }
    Ok(())
}

pub fn check_hostname(name: &str) -> Result<()> {
    let b = name.as_bytes();
    let ok = (1..=63).contains(&b.len())
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
        && b[0] != b'-'
        && b[b.len() - 1] != b'-'
        && !b.iter().all(u8::is_ascii_digit);
    if ok {
        Ok(())
    } else {
        bad(format!(
            "the computer name {} is not allowed: 1 to 63 letters, digits and hyphens, not starting or ending with a hyphen, not only digits",
            shown(name)
        ))
    }
}

// ---------------------------------------------------------------------------------------------
// System environment variables
// ---------------------------------------------------------------------------------------------

pub fn check_env_name(name: &str) -> Result<()> {
    let b = name.as_bytes();
    let ok = (1..=128).contains(&b.len())
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
    if ok { Ok(()) } else { bad(format!("not a variable name: {}", shown(name))) }
}

pub fn check_env_value(name: &str, value: &str) -> Result<()> {
    if value.len() > 8192 {
        return bad(format!("the value of {name} is longer than 8192 characters"));
    }
    if value.chars().any(|c| c.is_control() || matches!(c, '$' | '"' | '\'' | '\\' | '`')) {
        return bad(format!(
            "the value of {name} has characters a system variable cannot hold (quotes, backslash, $, ` or control characters)"
        ));
    }
    Ok(())
}

const SESSION_NAMES: &[&str] =
    &["DISPLAY", "XAUTHORITY", "HOME", "USER", "LOGNAME", "SHELL", "PWD", "SESSION_MANAGER"];
const LOADER_NAMES: &[&str] = &[
    "PYTHONPATH", "PYTHONHOME", "PYTHONSTARTUP", "PYTHONUSERBASE", "BASH_ENV", "ENV",
    "GTK_MODULES", "GTK3_MODULES", "GTK_PATH", "GIO_EXTRA_MODULES", "QT_PLUGIN_PATH",
    "QT_QPA_PLATFORM_PLUGIN_PATH", "GCONV_PATH", "PERL5LIB", "PERLLIB", "PERL5OPT", "RUBYLIB",
    "RUBYOPT", "NODE_OPTIONS", "JAVA_TOOL_OPTIONS", "JAVA_HOME", "EDITOR", "VISUAL", "PAGER",
];
const SAFE_ENV_NAMES: &[&str] = &["LANG", "TZ", "TERM", "COLORTERM", "NO_COLOR"];
const SYSTEM_PATH_DIRS: &[&str] =
    &["/usr/local/sbin", "/usr/local/bin", "/usr/sbin", "/usr/bin", "/sbin", "/bin"];

/// Data-only names: these may use the polkit tier that remembers the password.
pub fn env_is_plain(name: &str) -> bool {
    SAFE_ENV_NAMES.contains(&name)
        || name.strip_prefix("LC_").is_some_and(|r| {
            !r.is_empty() && r.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
        })
}

/// Why this change needs the red warning and the client's `confirmed` entry. `None` = it does not.
pub fn env_risk(name: &str, value: Option<&str>) -> Option<&'static str> {
    let Some(value) = value else {
        return (name == "PATH").then_some("every command is found through PATH");
    };
    if SESSION_NAMES.contains(&name) || name.starts_with("DBUS_") || name.starts_with("XDG_") {
        return Some("it is set by the sign-in itself");
    }
    if LOADER_NAMES.contains(&name) || name.starts_with("LD_") {
        return Some("it makes programs load extra code");
    }
    if name == "PATH" {
        let parts: Vec<&str> = value
            .split(':')
            .map(|p| if p.len() > 1 { p.trim_end_matches('/') } else { p })
            .collect();
        let first = parts.iter().position(|p| *p == "/usr/bin" || *p == "/bin");
        let complete = ["/usr/bin", "/bin"].iter().all(|e| parts.contains(e));
        let foreign_first = parts
            .iter()
            .take(first.unwrap_or(parts.len()))
            .any(|p| !SYSTEM_PATH_DIRS.contains(p));
        if !complete || foreign_first || parts.iter().any(|p| !p.starts_with('/')) {
            return Some("commands would be missing, or other folders would come before the system's own");
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Firewall rules
// ---------------------------------------------------------------------------------------------

/// Words `ufw` reads as syntax: an interface with such a name could change a rule's meaning.
const UFW_WORDS: &[&str] = &[
    "in", "out", "on", "from", "to", "any", "port", "proto", "app", "log", "log-all", "comment",
    "allow", "deny", "reject", "limit", "route", "delete", "insert", "prepend",
];

pub fn check_protocol(p: &str) -> Result<()> {
    match p {
        "any" | "tcp" | "udp" => Ok(()),
        _ => bad(format!("the protocol must be tcp, udp or any, not {}", shown(p))),
    }
}

/// Normalised port list: `80`, `80,443`, `6000:6010`. Empty = any port.
pub fn check_ports(raw: &str, proto: &str) -> Result<String> {
    let s: String = raw.chars().filter(|c| *c != ' ').collect();
    if s.is_empty() || s.eq_ignore_ascii_case("any") {
        return Ok(String::new());
    }
    let port = |t: &str| -> Result<u32> {
        let digits = (1..=5).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
        match t.parse::<u32>() {
            Ok(n) if digits && (1..=65535).contains(&n) => Ok(n),
            _ => bad(format!("ports run from 1 to 65535: {}", shown(t))),
        }
    };
    let mut out = Vec::new();
    let mut count = 0;
    for part in s.replace('-', ":").split(',') {
        if let Some((a, b)) = part.split_once(':') {
            let (a, b) = (port(a)?, port(b)?);
            if a >= b {
                return bad(format!("a port range must go up: {}", shown(part)));
            }
            count += 2;
            out.push(format!("{a}:{b}"));
        } else {
            count += 1;
            out.push(port(part)?.to_string());
        }
    }
    if count > 15 {
        return bad("at most 15 ports in one rule (a range counts as 2)");
    }
    if count > 1 && proto == "any" {
        return bad("several ports or a range need the protocol tcp or udp");
    }
    Ok(out.join(","))
}

/// Normalised IP address or network; `None` = any address (`""`, `"any"`, `"0.0.0.0/0"`, `"::/0"`).
pub fn check_address(raw: &str) -> Result<Option<String>> {
    Ok(check_address_preserve_zero(raw)?.filter(|a| a != "0.0.0.0/0" && a != "::/0"))
}

/// Like `check_address`, but preserves `"0.0.0.0/0"` and `"::/0"` so callers can retain IP family.
pub fn check_address_preserve_zero(raw: &str) -> Result<Option<String>> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("any") {
        return Ok(None);
    }
    let (ip_s, prefix) = s.split_once('/').map(|(a, b)| (a, Some(b))).unwrap_or((s, None));
    let Ok(ip) = ip_s.parse::<IpAddr>() else {
        return bad(format!("not an IP address or network: {}", shown(s)));
    };
    let max = if ip.is_ipv4() { 32 } else { 128 };
    let Some(prefix) = prefix else { return Ok(Some(ip.to_string())) };
    let digits = (1..=3).contains(&prefix.len()) && prefix.bytes().all(|b| b.is_ascii_digit());
    match prefix.parse::<u32>() {
        Ok(p) if digits && p <= max => Ok(match p {
            0 => Some(if ip.is_ipv4() { "0.0.0.0/0".into() } else { "::/0".into() }),
            p if p == max => Some(ip.to_string()),
            p => Some(match ip {
                IpAddr::V4(v) => {
                    format!("{}/{p}", std::net::Ipv4Addr::from(u32::from(v) & (!0u32 << (32 - p))))
                }
                IpAddr::V6(v) => {
                    format!("{}/{p}", std::net::Ipv6Addr::from(u128::from(v) & (!0u128 << (128 - p))))
                }
            }),
        }),
        _ => bad(format!("wrong network size: {}", shown(s))),
    }
}

pub fn check_iface(name: &str) -> Result<()> {
    let b = name.as_bytes();
    let ok = (1..=15).contains(&b.len())
        && (b[0].is_ascii_alphanumeric() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(c))
        && !UFW_WORDS.contains(&name.to_ascii_lowercase().as_str());
    if ok { Ok(()) } else { bad(format!("not a network interface name: {}", shown(name))) }
}

/// Interface name allowing a trailing `+` or `*` wildcard.
/// Linux `IFNAMSIZ` is 16 bytes including NUL (max 15 chars total), so wildcard prefixes are
/// capped at 14 characters (`base + "*"` <= 15).
pub fn check_iface_wildcard(name: &str) -> Result<(&str, bool)> {
    let (base, wildcard) = match name.strip_suffix('+').or_else(|| name.strip_suffix('*')) {
        Some(b) => (b, true),
        None => (name, false),
    };
    check_iface(base)?;
    if wildcard && !(1..=14).contains(&base.len()) {
        return bad(format!("wildcard interface prefix is at most 14 characters: {}", shown(name)));
    }
    Ok((base, wildcard))
}

/// A rule name or an application profile name.
pub fn check_rule_name(name: &str) -> Result<()> {
    let ok = !name.trim().is_empty()
        && name.trim() == name
        && name.chars().count() <= 80
        && !name.starts_with('-')
        && !name.chars().any(|c| c.is_control() || matches!(c, '\'' | '"' | '\\'));
    if ok {
        Ok(())
    } else {
        bad("a rule needs a name of 1 to 80 characters, without quotes, backslashes or control characters")
    }
}

/// Free text that is only stored and shown.
pub fn check_note(text: &str, what: &str, max: usize) -> Result<()> {
    if text.chars().count() > max || text.chars().any(char::is_control) {
        return bad(format!("the {what} is too long or has control characters"));
    }
    Ok(())
}

/// A name of a backup made by `store::backup` (digits and one hyphen): never a path.
pub fn check_backup_name(name: &str) -> Result<()> {
    if !name.is_empty() && name.len() <= 32 && name.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        Ok(())
    } else {
        bad(format!("not a backup name: {}", shown(name)))
    }
}

// ---------------------------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------------------------

/// Turn a requested path into the real device path (`/devices/...`). Links are resolved and the
/// result must still be below `/sys/devices` of the configured root.
pub fn device_path(cfg: &Config, raw: &str) -> Result<String> {
    let d = raw.strip_prefix("/sys").unwrap_or(raw);
    let clean = d.len() <= 1024
        && d.starts_with("/devices/")
        && d.split('/').skip(1).all(|seg| !matches!(seg, "" | "." | ".."))
        && d.bytes().all(|b| b.is_ascii_alphanumeric() || b"/:._+@-".contains(&b));
    if !clean {
        return bad(format!("not a device path below /sys/devices: {}", shown(raw)));
    }
    let Some(real) = sys_real(cfg, &cfg.path(&format!("/sys{d}"))) else {
        return bad(format!("no such device: {}", shown(raw)));
    };
    if !cfg.path(&format!("/sys{real}")).join("uevent").is_file() {
        return bad(format!("this folder is not a device: {}", shown(raw)));
    }
    Ok(real)
}

/// `/devices/...` form of an existing path, or `None` when it leads outside `/sys/devices`.
pub fn sys_real(cfg: &Config, path: &Path) -> Option<String> {
    let sys = fs::canonicalize(cfg.path("/sys")).ok()?;
    let real = fs::canonicalize(path).ok()?;
    let rel = real.strip_prefix(&sys).ok()?.to_str()?;
    (rel.starts_with("devices/") && real.is_dir()).then(|| format!("/{rel}"))
}

pub fn attr(cfg: &Config, dev: &str, name: &str) -> Option<String> {
    fs::read_to_string(cfg.path(&format!("/sys{dev}/{name}"))).ok().map(|s| s.trim().to_string())
}

/// Last part of a link such as `driver` or `subsystem`.
pub fn link_name(cfg: &Config, dev: &str, name: &str) -> Option<String> {
    let t = fs::read_link(cfg.path(&format!("/sys{dev}/{name}"))).ok()?;
    Some(t.file_name()?.to_str()?.to_string())
}

pub fn list(path: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> =
        fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub point: String,
    /// Folder of the file system that is mounted (the subvolume on btrfs).
    pub root: String,
    pub majmin: String,
    pub source: String,
    pub fstype: String,
}

pub fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let oct = b.get(i + 1..i + 4).filter(|_| b[i] == b'\\');
        match oct.and_then(|o| std::str::from_utf8(o).ok()).and_then(|o| u8::from_str_radix(o, 8).ok()) {
            Some(c) => {
                out.push(c);
                i += 4;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Mounts as the init process sees them (the helper may run in its own mount namespace).
pub fn mounts(cfg: &Config) -> Result<Vec<Mount>> {
    let text = fs::read_to_string(cfg.path("/proc/1/mountinfo"))
        .or_else(|_| fs::read_to_string(cfg.path("/proc/self/mountinfo")))
        .map_err(|e| HelperError::blocked(format!("the list of mounted drives could not be read: {e}")))?;
    Ok(text
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            let dash = f.iter().position(|t| *t == "-")?;
            Some(Mount {
                point: unescape(f.get(4)?),
                root: unescape(f.get(3)?),
                majmin: f.get(2)?.to_string(),
                source: unescape(f.get(dash + 2)?),
                fstype: f.get(dash + 1)?.to_string(),
            })
        })
        .collect())
}

/// Hardware devices behind a block device, through device-mapper / RAID layers and multipath
/// NVMe. Empty = could not be told.
fn backing(cfg: &Config, dev: &str, depth: usize) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if !dev.contains("/virtual/") {
        out.insert(dev.to_string());
        return out;
    }
    if depth == 0 {
        return out;
    }
    if let Some((head, tail)) = dev.split_once("/nvme-subsystem/") {
        let subsys = tail.split('/').next().unwrap_or("");
        for p in list(&cfg.path(&format!("/sys{head}/nvme-subsystem/{subsys}"))) {
            if let Some(r) = sys_real(cfg, &p).filter(|r| !r.contains("/virtual/")) {
                out.insert(r);
            }
        }
        return out;
    }
    // A partition of a layered device (an array's p1) has its slaves on the parent.
    for d in [dev, dev.rsplit_once('/').map(|x| x.0).unwrap_or(dev)] {
        let slaves = list(&cfg.path(&format!("/sys{d}/slaves")));
        if slaves.is_empty() {
            continue;
        }
        for s in slaves {
            let found = sys_real(cfg, &s).map(|r| backing(cfg, &r, depth - 1)).unwrap_or_default();
            if found.is_empty() {
                return BTreeSet::new();
            }
            out.extend(found);
        }
        break;
    }
    out
}

/// Resolve a `/dev/...` path (including `/dev/disk/by-*` symlinks) under `cfg.root` to a
/// block device name relative to `/dev/` (e.g. `nvme0n1p2`, `dm-0`, `mapper/cryptroot`).
pub fn resolve_dev_name(cfg: &Config, raw_source: &str) -> Option<String> {
    let cleaned = raw_source.trim().trim_matches(['"', '\'']);
    if !cleaned.starts_with("/dev/") || cleaned.contains("..") {
        return None;
    }
    let dev_root = cfg.path("/dev");
    let full = cfg.path(cleaned);
    // Try canonicalization inside cfg.root/dev first.
    if let (Ok(canon_dev), Ok(canon_target)) = (fs::canonicalize(&dev_root), fs::canonicalize(&full)) {
        if let Ok(rel) = canon_target.strip_prefix(&canon_dev) {
            if let Some(s) = rel.to_str().filter(|s| !s.is_empty() && !s.contains("..")) {
                return Some(s.to_string());
            }
        }
    }
    // Under test roots, `/dev/disk/by-uuid/...` may be a relative symlink like `../../nvme0n1p2`
    // whose target `/dev/nvme0n1p2` device node does not exist as a file. Resolve symlink lexically.
    if let Ok(link) = fs::read_link(&full) {
        if let Some(name) = link.file_name().and_then(|n| n.to_str()) {
            if !name.is_empty() && !matches!(name, "." | "..") {
                return Some(name.to_string());
            }
        }
    }
    cleaned.strip_prefix("/dev/").filter(|s| !s.is_empty()).map(str::to_string)
}

/// Resolve an fstab/device spec (`UUID=`, `PARTUUID=`, `LABEL=`, `/dev/...`, stripping quotes)
/// to a block device name under `/dev/` (e.g. `nvme0n1p2`, `dm-0`, `mapper/cryptroot`).
pub fn resolve_spec_to_dev(cfg: &Config, spec: &str) -> Option<String> {
    let s = unescape(spec.trim()).trim_matches(['"', '\'']).to_string();
    if let Some((k, v)) = s.split_once('=') {
        let val = v.trim_matches(['"', '\'']);
        if val.is_empty() || val.contains('/') || val.contains("..") {
            return None;
        }
        let (subdir, case_insensitive) = if k.eq_ignore_ascii_case("UUID") {
            ("/dev/disk/by-uuid", true)
        } else if k.eq_ignore_ascii_case("PARTUUID") {
            ("/dev/disk/by-partuuid", true)
        } else if k.eq_ignore_ascii_case("LABEL") {
            ("/dev/disk/by-label", false)
        } else if k.eq_ignore_ascii_case("PARTLABEL") {
            ("/dev/disk/by-partlabel", false)
        } else {
            return None;
        };
        let dir = cfg.path(subdir);
        let rd = fs::read_dir(&dir).ok()?;
        let hit = rd.flatten().find(|e| {
            e.file_name().to_str().is_some_and(|n| {
                if case_insensitive {
                    n.eq_ignore_ascii_case(val)
                } else {
                    n == val || unescape(&n.replace("\\x20", "\\040")) == val
                }
            })
        })?;
        let rel = format!("{subdir}/{}", hit.file_name().to_string_lossy());
        return resolve_dev_name(cfg, &rel);
    }
    resolve_dev_name(cfg, &s)
}

/// Hardware devices a mount lives on.
pub fn mount_devices(cfg: &Config, m: &Mount) -> BTreeSet<String> {
    let raw_name = m.source.strip_prefix("/dev/").unwrap_or("");
    let resolved_name = resolve_dev_name(cfg, &m.source);
    let mut starts = Vec::new();
    starts.extend(sys_real(cfg, &cfg.path(&format!("/sys/dev/block/{}", m.majmin))));
    for candidate in [resolved_name.as_deref(), (!raw_name.is_empty()).then_some(raw_name)]
        .into_iter()
        .flatten()
    {
        if !starts.is_empty() {
            break;
        }
        if candidate.contains("..") {
            continue;
        }
        starts.extend(sys_real(cfg, &cfg.path(&format!("/sys/class/block/{candidate}"))));
        // /dev/mapper/NAME is only a link: find it by its device-mapper name.
        if let Some(dm) = candidate.strip_prefix("mapper/") {
            for b in list(&cfg.path("/sys/class/block")) {
                if fs::read_to_string(b.join("dm/name")).is_ok_and(|n| n.trim() == dm) {
                    starts.extend(sys_real(cfg, &b));
                }
            }
        }
    }
    if m.fstype == "btrfs" {
        // A file system over several drives: every member counts.
        for fs_dir in list(&cfg.path("/sys/fs/btrfs")) {
            let members: Vec<String> =
                list(&fs_dir.join("devices")).iter().filter_map(|p| sys_real(cfg, p)).collect();
            if members.iter().any(|x| starts.contains(x)) {
                starts = members;
                break;
            }
        }
    }
    let mut out = BTreeSet::new();
    for s in starts {
        let found = backing(cfg, &s, 8);
        if found.is_empty() {
            return BTreeSet::new();
        }
        out.extend(found);
    }
    out
}

const SYSTEM_MOUNTS: &[&str] = &[
    "/",
    "/boot",
    "/boot/efi",
    "/efi",
    "/home",
    "/usr",
    "/var",
    "/var/log",
    "/var/lib/thanksos-restore/snapshots",
    "/opt",
    "/srv",
    "/nix",
];

fn fstab_entries(cfg: &Config) -> Vec<(String, String, String)> {
    let Ok(text) = fs::read_to_string(cfg.path("/etc/fstab")) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let l = line.trim();
            if l.is_empty() || l.starts_with('#') {
                return None;
            }
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 2 {
                return None;
            }
            let src = unescape(f[0]);
            let mp = unescape(f[1]);
            let fstype = f.get(2).copied().unwrap_or("auto").to_string();
            Some((src, mp, fstype))
        })
        .collect()
}

/// A device this session needs, and why.
pub type Critical = (String, String);

/// Devices that must keep working: system drives, active swap, the display GPU.
/// An error means they could not be told apart, so nothing may be switched off.
pub fn critical_devices(cfg: &Config) -> Result<Vec<Critical>> {
    let mut out: Vec<Critical> = Vec::new();
    let mounted = mounts(cfg)?;
    if !mounted.iter().any(|m| m.point == "/") {
        return Err(HelperError::blocked("the system drive could not be found"));
    }
    let fstab = fstab_entries(cfg);
    for m in mounted.iter().filter(|m| SYSTEM_MOUNTS.contains(&m.point.as_str())) {
        if m.fstype == "autofs" {
            // x-systemd.automount placeholder: resolve backing device from /etc/fstab (fail-closed!).
            let fstab_spec = fstab
                .iter()
                .find(|(_, mp, _)| mp == &m.point)
                .map(|(src, _, fstype)| (src.as_str(), fstype.as_str()));
            let devs = fstab_spec
                .and_then(|(src, fstype)| {
                    resolve_spec_to_dev(cfg, src).map(|dev_name| {
                        mount_devices(
                            cfg,
                            &Mount {
                                point: m.point.clone(),
                                root: String::new(),
                                majmin: "none".into(),
                                source: format!("/dev/{dev_name}"),
                                fstype: fstype.to_string(),
                            },
                        )
                    })
                })
                .unwrap_or_default();
            if devs.is_empty() {
                return Err(HelperError::blocked(format!(
                    "the drive behind automounted {} could not be found, so no device can be switched off safely",
                    m.point
                )));
            }
            out.extend(devs.into_iter().map(|d| (d, format!("it holds {}", m.point))));
            continue;
        }
        let devs = mount_devices(cfg, m);
        if devs.is_empty() && (m.point == "/" || m.source.starts_with("/dev/")) {
            return Err(HelperError::blocked(format!(
                "the drive behind {} could not be found, so no device can be switched off safely",
                m.point
            )));
        }
        out.extend(devs.into_iter().map(|d| (d, format!("it holds {}", m.point))));
    }
    // Also protect hardware backing /etc/fstab system mounts (e.g. unmounted /efi or /boot/efi).
    for (src, mp, fstype) in &fstab {
        if !SYSTEM_MOUNTS.contains(&mp.as_str()) {
            continue;
        }
        if let Some(dev_name) = resolve_spec_to_dev(cfg, src) {
            let devs = mount_devices(
                cfg,
                &Mount {
                    point: mp.clone(),
                    root: String::new(),
                    majmin: "none".into(),
                    source: format!("/dev/{dev_name}"),
                    fstype: fstype.clone(),
                },
            );
            if devs.is_empty() {
                return Err(HelperError::blocked(format!(
                    "the drive behind fstab entry {mp} could not be found, so no device can be switched off safely"
                )));
            }
            out.extend(devs.into_iter().map(|d| (d, format!("it holds {mp} (in /etc/fstab)"))));
        }
    }
    let swaps = fs::read_to_string(cfg.path("/proc/swaps")).unwrap_or_default();
    for name in swaps.lines().skip(1).filter_map(|l| l.split_whitespace().next()) {
        let name = unescape(name);
        let on = if let Some(dev) = name.strip_prefix("/dev/") {
            // zram is memory, not a drive.
            if dev.starts_with("zram") {
                continue;
            }
            mount_devices(cfg, &Mount {
                point: String::new(),
                root: String::new(),
                majmin: "none".into(),
                source: name.clone(),
                fstype: "swap".into(),
            })
        } else {
            mounted
                .iter()
                .filter(|m| Path::new(&name).starts_with(&m.point))
                .max_by_key(|m| m.point.len())
                .map(|m| mount_devices(cfg, m))
                .unwrap_or_default()
        };
        if on.is_empty() {
            return Err(HelperError::blocked(format!("the drive behind the swap {name} could not be found")));
        }
        out.extend(on.into_iter().map(|d| (d, format!("it holds the active swap {name}"))));
    }
    let gpu_why = "it drives the screen";
    for conn in list(&cfg.path("/sys/class/drm")) {
        let Some(d) = sys_real(cfg, &conn) else { continue };
        if attr(cfg, &d, "status").as_deref() != Some("connected") {
            continue;
        }
        // .../<gpu>/drm/card0/card0-HDMI-A-1
        if let Some((gpu, _)) = d.rsplit_once("/drm/") {
            out.push((gpu.to_string(), gpu_why.into()));
        }
    }
    for p in list(&cfg.path("/sys/bus/pci/devices")) {
        if let Some(d) = sys_real(cfg, &p) {
            if attr(cfg, &d, "boot_vga").as_deref() == Some("1") {
                out.push((d, gpu_why.into()));
            }
        }
    }
    Ok(out)
}

const CORE_BUSES: &[&str] = &[
    "cpu", "memory", "node", "acpi", "machinecheck", "event_source", "clockevents", "clocksource",
    "container", "workqueue", "nvmem", "soc", "virtual", "msr", "cpuid",
];

/// Refuse what would break the running session. `dev` must come from `device_path`.
pub fn hard_block(cfg: &Config, dev: &str) -> Result<()> {
    if dev.contains("/virtual/") {
        return Err(HelperError::blocked("this is a virtual device made by the kernel"));
    }
    let bus = link_name(cfg, dev, "subsystem").unwrap_or_default();
    if bus.is_empty() || CORE_BUSES.contains(&bus.as_str()) {
        return Err(HelperError::blocked("this is a core system device"));
    }
    if bus == "pci" {
        let class = attr(cfg, dev, "class").unwrap_or_default().to_ascii_lowercase();
        if class.is_empty() || class.starts_with("0x06") || class.starts_with("0x0806") {
            return Err(HelperError::blocked(
                "this is part of the computer's core: the devices behind it depend on it",
            ));
        }
    }
    let below = format!("{dev}/");
    for (c, why) in critical_devices(cfg)? {
        if c == dev || c.starts_with(&below) {
            return Err(HelperError::blocked(format!(
                "this device cannot be disabled, the running session needs it: {why}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/src/safety__tests.rs"]
mod tests;
