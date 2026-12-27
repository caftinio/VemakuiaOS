//! Removable USB storage discovery (read-only).
//!
//! This one file is compiled into both `thanksos-devices-rs` (`--removable`, `--eject`) and
//! `thanksos-taskbar-rs` (tray icon + flyout, by `#[path]`), so both always agree on what may be
//! ejected. A disk counts only when **all** of these hold:
//! - it is a SCSI-style disk (`sd*`): never NVMe, MMC, loop, zram, dm, md or optical;
//! - the kernel says `removable == 1` and its sysfs path runs through a USB bus;
//! - it has media (size above 0);
//! - nothing on it, also through LUKS / LVM holders, is a system mount or active swap.

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Test fixture root holding `sys/block`, `proc/mounts`, `proc/swaps` and `dev/disk/by-label`.
/// Honoured only inside a test harness.
pub const ENV_ROOT: &str = "THANKSOS_REMOVABLE_ROOT";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrivePartition {
    pub dev_name: String,
    pub dev_path: String,
    /// What is mounted: the partition itself or, for an unlocked volume, `/dev/mapper/...`.
    pub mounted_dev: String,
    pub mount_points: Vec<String>,
    pub label: String,
    /// An unlocked container sits on top, so it has to be locked before the power-off.
    pub unlocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovableDrive {
    pub dev_name: String,
    pub dev_path: String,
    pub name: String,
    pub size_bytes: u64,
    pub partitions: Vec<DrivePartition>,
}

impl RemovableDrive {
    /// `Stick Co Ultra (32 GB)`
    pub fn title(&self) -> String {
        format!("{} ({})", self.name, capacity_label(self.size_bytes))
    }

    /// Second line of a drive row: volume labels and where they are mounted.
    pub fn places(&self) -> String {
        if self.partitions.is_empty() {
            return self.dev_path.clone();
        }
        let rows: Vec<String> = self
            .partitions
            .iter()
            .map(|p| {
                let name = if p.label.is_empty() { &p.dev_name } else { &p.label };
                match (p.mount_points.first(), p.label.is_empty()) {
                    (Some(mp), true) => mp.clone(),
                    (Some(mp), false) => format!("{name} — {mp}"),
                    (None, _) => format!("{name} (not mounted)"),
                }
            })
            .collect();
        rows.join(", ")
    }

    pub fn to_json(&self) -> Value {
        json!({
            "dev": self.dev_path,
            "name": self.name,
            "title": self.title(),
            "size_bytes": self.size_bytes,
            "mounted": self.partitions.iter().any(|p| !p.mount_points.is_empty()),
            "partitions": self.partitions.iter().map(|p| json!({
                "dev": p.dev_path,
                "mounts": p.mount_points,
                "label": p.label,
            })).collect::<Vec<_>>(),
        })
    }
}

/// Capacity as printed on the stick: sizes a little below a standard size get that size's name.
pub fn capacity_label(bytes: u64) -> String {
    const GB: f64 = 1e9;
    let gb = bytes as f64 / GB;
    if gb < 0.9 {
        return format!("{:.0} MB", bytes as f64 / 1e6);
    }
    let nominal = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0]
        .into_iter()
        .find(|n| gb <= *n && gb >= *n * 0.94)
        .unwrap_or(gb);
    if nominal >= 950.0 {
        let tb = format!("{:.1}", nominal / 1000.0);
        format!("{} TB", tb.trim_end_matches(".0"))
    } else {
        format!("{nominal:.0} GB")
    }
}

/// Undo `\040` (proc) and `\x20` (udev) escapes; works on bytes so UTF-8 names survive.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            if let Some(d) = s.get(i + 1..i + 4) {
                let v = match d.strip_prefix('x') {
                    Some(hex) => u8::from_str_radix(hex, 16),
                    None => u8::from_str_radix(d, 8),
                };
                if let Ok(v) = v {
                    out.push(v);
                    i += 4;
                    continue;
                }
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_trimmed(path: &Path) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn parse_mounts(text: &str) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for line in text.lines() {
        let mut cols = line.split_whitespace();
        if let (Some(dev), Some(mnt)) = (cols.next(), cols.next()) {
            if dev.starts_with("/dev/") {
                map.entry(unescape(dev)).or_default().push(unescape(mnt));
            }
        }
    }
    map
}

fn is_system_mount(mp: &str) -> bool {
    const EXACT: &[&str] = &["/", "/home", "/usr", "/var", "/etc", "/opt", "/srv", "/root", "/efi"];
    EXACT.contains(&mp) || mp == "/boot" || mp.starts_with("/boot/")
}

/// True when a component of the real sysfs path is a USB root hub (`usb1`, `usb2`, ...).
fn on_usb_bus(canonical: &Path) -> bool {
    canonical.components().any(|c| match c {
        Component::Normal(n) => n
            .to_str()
            .and_then(|s| s.strip_prefix("usb"))
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())),
        _ => false,
    })
}

struct Scan {
    sys_block: PathBuf,
    mounts: HashMap<String, Vec<String>>,
    swaps: HashSet<String>,
    labels: HashMap<String, String>,
}

impl Scan {
    /// Device paths of everything stacked on `dir` (a disk or partition in sysfs): LUKS, LVM, RAID.
    fn stacked(&self, dir: &Path, depth: u8, out: &mut Vec<String>) {
        if depth == 0 {
            return;
        }
        for h in names_in(&dir.join("holders")) {
            let hdir = self.sys_block.join(&h);
            let dm = read_trimmed(&hdir.join("dm/name"));
            if !dm.is_empty() {
                out.push(format!("/dev/mapper/{dm}"));
            }
            out.push(format!("/dev/{h}"));
            self.stacked(&hdir, depth - 1, out);
        }
    }

    /// `None` when the volume belongs to the running system.
    fn volume(&self, name: &str, dir: &Path) -> Option<DrivePartition> {
        let dev_path = format!("/dev/{name}");
        let mut stacked = Vec::new();
        self.stacked(dir, 8, &mut stacked);
        let mut mounted_dev = dev_path.clone();
        let mut mount_points: Vec<String> = Vec::new();
        for dev in std::iter::once(&dev_path).chain(stacked.iter()) {
            if self.swaps.contains(dev) {
                return None;
            }
            if let Some(mps) = self.mounts.get(dev) {
                if mps.iter().any(|m| is_system_mount(m)) {
                    return None;
                }
                if mount_points.is_empty() {
                    mounted_dev = dev.clone();
                }
                mount_points.extend(mps.iter().cloned());
            }
        }
        Some(DrivePartition {
            dev_name: name.to_string(),
            label: self.labels.get(name).cloned().unwrap_or_default(),
            unlocked: !stacked.is_empty(),
            dev_path,
            mounted_dev,
            mount_points,
        })
    }

    fn drive(&self, name: &str) -> Option<RemovableDrive> {
        let dir = self.sys_block.join(name);
        if !name.starts_with("sd")
            || read_trimmed(&dir.join("removable")) != "1"
            || !on_usb_bus(&fs::canonicalize(&dir).ok()?)
        {
            return None;
        }
        let sectors: u64 = read_trimmed(&dir.join("size")).parse().unwrap_or(0);
        if sectors == 0 {
            return None;
        }
        // The whole disk is a volume too: a filesystem without a partition table.
        let whole = self.volume(name, &dir)?;
        let mut partitions = Vec::new();
        for part in names_in(&dir) {
            if part.starts_with(name) && dir.join(&part).join("partition").exists() {
                partitions.push(self.volume(&part, &dir.join(&part))?);
            }
        }
        if partitions.is_empty() && (!whole.mount_points.is_empty() || whole.unlocked) {
            partitions.push(whole);
        }
        let vendor = read_trimmed(&dir.join("device/vendor"));
        let model = read_trimmed(&dir.join("device/model"));
        let label = if model.to_lowercase().starts_with(&vendor.to_lowercase()) {
            model
        } else {
            format!("{vendor} {model}").trim().to_string()
        };
        Some(RemovableDrive {
            dev_name: name.to_string(),
            dev_path: format!("/dev/{name}"),
            name: if label.is_empty() { "USB drive".into() } else { label },
            size_bytes: sectors.saturating_mul(512),
            partitions,
        })
    }
}

/// Snapshot of `/proc/mounts`, `/proc/swaps`, `/dev/disk/by-label`, and `/sys/block`
/// captured once so callers scanning both USB disks and SD cards never re-read those tables.
pub(crate) struct SysBlockScan {
    pub(crate) drives: Vec<RemovableDrive>,
    #[cfg(feature = "scan_tables")]
    pub(crate) block_names: Vec<String>,
    #[cfg(feature = "scan_tables")]
    pub(crate) mounts: HashMap<String, Vec<String>>,
    #[cfg(feature = "scan_tables")]
    pub(crate) swaps: HashSet<String>,
    #[cfg(feature = "scan_tables")]
    pub(crate) labels: HashMap<String, String>,
}

/// Scan below `root` (`/` on a real machine), returning the shared sysfs/proc tables too.
pub(crate) fn scan_with_tables_in(root: &Path) -> Option<SysBlockScan> {
    let by_label = root.join("dev/disk/by-label");
    let labels = names_in(&by_label)
        .into_iter()
        .filter_map(|l| {
            let target = fs::read_link(by_label.join(&l)).ok()?;
            let dev = target.file_name()?.to_string_lossy().into_owned();
            Some((dev, unescape(&l)))
        })
        .collect();
    let swaps = fs::read_to_string(root.join("proc/swaps")).unwrap_or_default();
    // Without the mount table the system disk cannot be told apart: offer nothing.
    let mounts = fs::read_to_string(root.join("proc/mounts")).ok()?;
    let scan = Scan {
        sys_block: root.join("sys/block"),
        mounts: parse_mounts(&mounts),
        swaps: swaps
            .lines()
            .filter_map(|l| l.split_whitespace().next().map(unescape))
            .collect(),
        labels,
    };
    let block_names = names_in(&scan.sys_block);
    let drives = block_names
        .iter()
        .filter_map(|n| scan.drive(n))
        .collect();
    Some(SysBlockScan {
        drives,
        #[cfg(feature = "scan_tables")]
        block_names,
        #[cfg(feature = "scan_tables")]
        mounts: scan.mounts,
        #[cfg(feature = "scan_tables")]
        swaps: scan.swaps,
        #[cfg(feature = "scan_tables")]
        labels: scan.labels,
    })
}

/// Scan below `root` (`/` on a real machine).
pub fn scan_in(root: &Path) -> Vec<RemovableDrive> {
    scan_with_tables_in(root).map(|s| s.drives).unwrap_or_default()
}

pub fn scan() -> Vec<RemovableDrive> {
    let root = env::var_os(ENV_ROOT)
        .filter(|r| !r.is_empty() && thanksos_common_rs::paths::in_test())
        .map_or_else(|| PathBuf::from("/"), PathBuf::from);
    scan_in(&root)
}

#[cfg(test)]
#[path = "../tests/unit/src/removable__fixture.rs"]
pub mod fixture;

#[cfg(test)]
#[path = "../tests/unit/src/removable__tests.rs"]
mod tests;
