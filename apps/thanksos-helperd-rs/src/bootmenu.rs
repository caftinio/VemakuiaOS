//! The boot menu side of snapshots ("Boot previous working snapshot").
//!
//! * The ESP environment block `ESP/EFI/thanksos/grubenv` (1024 bytes on FAT, the only place GRUB can
//!   save to): the failed-start counter `thanksos_tries` and the one-time entry `thanksos_next`.
//! * `/boot/grub/thanksos-snapshots.cfg`, sourced by `/etc/grub.d/41_thanksos_snapshots`: the counter script
//!   and one entry per snapshot. It is rewritten after every package run, so `update-grub` is never
//!   needed to refresh the entries.
//!
//! Snapshot entries start a snapshot as a **trial** by default: the read-only snapshot under a tmpfs
//! overlay, so the boot menu never changes the disk by itself. Only the explicit "restore it now"
//! entry promotes, and it is never chosen automatically.

use crate::error::{HelperError, Kind as ErrorKind, Result};
use crate::points::{self, Kind, Points};
use crate::runner::{Runner, Tool};
use crate::{read_optional, safety, store, Config};
use thanksos_btrfs::bootcount;
use thanksos_btrfs::grubenv::{self, Env};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const GRUB_CFG: &str = "/boot/grub/thanksos-snapshots.cfg";
pub const ESP: &str = "/boot/efi";
/// The initramfs script that turns a snapshot start into a read-only overlay trial.
pub const OVERLAY_HOOK: &str = "scripts/local-bottom/thanksos-snapshot-overlay";
pub const FEATURE_OVERLAY: &str = "overlay-initrd-v1";
/// Kernel parameters a snapshot entry never takes over from the recorded command line.
const DENY: &[&str] = &["BOOT_IMAGE=", "root=", "rootflags=", "initrd=", "thanksos.snapshot", "thanksos-restore.skip"];
const GOOD_BOOTS_KEPT: usize = 20;

// ---------------------------------------------------------------------------------------------
// ESP environment block
// ---------------------------------------------------------------------------------------------

/// The ESP block path; `None` without an EFI system partition (BIOS installs have no counter). The
/// ESP must really be mounted there (a FAT filesystem), never a plain folder of the root.
pub fn esp_env_path(cfg: &Config) -> Option<PathBuf> {
    let mounted = safety::mounts(cfg).unwrap_or_default().iter().rev().find(|m| m.point == ESP).is_some_and(|m| m.fstype == "vfat");
    if !mounted {
        return None;
    }
    let esp = cfg.path(ESP);
    fs::symlink_metadata(esp.join("EFI")).ok().filter(|m| m.is_dir())?;
    Some(esp.join(grubenv::ESP_REL))
}

/// Change the ESP block. `create` makes it (and `EFI/thanksos`) when missing; otherwise a missing block
/// is left alone. A damaged block is replaced only when `create` is set.
pub fn esp_update(
    cfg: &Config,
    create: bool,
    change: impl FnOnce(&mut Env) -> std::result::Result<(), grubenv::EnvError>,
) -> Result<Option<Env>> {
    let Some(path) = esp_env_path(cfg) else { return Ok(None) };
    if !create && fs::symlink_metadata(&path).is_err() {
        return Ok(None);
    }
    if let Some(dir) = path.parent() {
        store::ensure_dir(dir, 0o755).map_err(|e| HelperError::failed(format!("{}: {e}", dir.display())))?;
    }
    grubenv::update(&path, create, change)
        .map(Some)
        .map_err(|e| HelperError::failed(format!("the boot environment block {} was not written: {e}", path.display())))
}

pub fn esp_env(cfg: &Config) -> Option<Env> {
    grubenv::read(&esp_env_path(cfg)?).ok()
}

/// This start is healthy: the counter goes back to 0.
pub fn esp_bless(cfg: &Config) -> Result<Option<Env>> {
    esp_update(cfg, true, bootcount::bless)
}

/// After a promote, or "go back to the current system": no counter, no one-time entry.
pub fn esp_reset(cfg: &Config) -> Result<Option<Env>> {
    esp_update(cfg, false, bootcount::reset)
}

/// The next start runs `entry` once. BIOS installs have no block: `NotSupported`.
pub fn esp_boot_once(cfg: &Config, entry: &str) -> Result<Env> {
    match esp_update(cfg, true, |e| bootcount::boot_once(e, entry))? {
        Some(e) => Ok(e),
        None => Err(HelperError::new(ErrorKind::NotSupported, "this computer starts without an EFI system partition; a one-time start needs it")),
    }
}

// ---------------------------------------------------------------------------------------------
// Good starts
// ---------------------------------------------------------------------------------------------

/// Record this start as good in `<store>/.thanksos/good-boots.json` (last 20).
pub fn record_good_boot(p: &Points) -> Result<Value> {
    let read = |f: &str| fs::read_to_string(p.config().path(f)).unwrap_or_default().trim().to_string();
    let boot_id = read("/proc/sys/kernel/random/boot_id");
    if boot_id.is_empty() {
        return Err(HelperError::failed("the id of this start could not be read"));
    }
    let store = p.store()?;
    let dir = store.join(".thanksos");
    store::ensure_dir(&dir, 0o700).map_err(|e| HelperError::failed(e.to_string()))?;
    let mut boots = p.good_boots();
    boots.retain(|b| b["boot_id"] != boot_id.as_str());
    // The package state this start ran with: only snapshots of exactly this state count as known good.
    let dpkg = Points::dpkg_hash(&p.config().path("/"));
    let row = json!({"boot_id": boot_id, "kernel": read("/proc/sys/kernel/osrelease"), "time": store::unix_now_f64(), "dpkg_status_hash": dpkg});
    boots.push(row.clone());
    let skip = boots.len().saturating_sub(GOOD_BOOTS_KEPT);
    let boots: Vec<Value> = boots.into_iter().skip(skip).collect();
    points::write_json(&dir.join("good-boots.json"), &json!({"boots": boots}), 0o600)?;
    Ok(row)
}

// ---------------------------------------------------------------------------------------------
// GRUB entries
// ---------------------------------------------------------------------------------------------

/// One plain line for a menu: no quote, backslash, `$`, backtick or control character; 100 chars.
/// Letters of any script stay (GRUB's unicode font has Cyrillic).
pub fn sanitize_label(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !matches!(c, '\'' | '"' | '\\' | '$' | '`' | '{' | '}' | ';'))
        .collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect()
}

/// A kernel version that is safe inside a GRUB path.
pub fn plain_kernel(k: &str) -> bool {
    (1..=64).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || b".+_-".contains(&b))
}

/// The kernel command line of a snapshot entry: the recorded (known good) line without root, initrd
/// and snapshot words, then the snapshot's own root and mode.
pub fn snapshot_cmdline(recorded: &str, fs_uuid: &str, subvol: &str, id: &str, mode: &str) -> String {
    let safe = |w: &str| w.bytes().all(|b| b.is_ascii_alphanumeric() || b"._,:=/+@-".contains(&b));
    let mut words: Vec<&str> = recorded
        .split_whitespace()
        .filter(|w| !DENY.iter().any(|d| w.starts_with(d)) && !matches!(*w, "ro" | "rw") && safe(w))
        .take(64)
        .collect();
    words.dedup();
    let fs_uuid: String = fs_uuid.chars().filter(|c| c.is_ascii_hexdigit() || *c == '-').collect();
    let mut out = format!("root=UUID={fs_uuid} rootflags=subvol={subvol} ro thanksos.snapshot={id} thanksos.snapshot.mode={mode}");
    for w in words {
        out.push(' ');
        out.push_str(w);
    }
    out
}

/// One snapshot as the menu shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuSnap {
    pub id: String,
    /// `2026-12-09 21:14`.
    pub when: String,
    pub description: String,
    /// Below the top level: `@snapshots/<id>/snapshot`.
    pub subvol: String,
    /// (version, signed), in the order to offer.
    pub kernels: Vec<(String, bool)>,
    /// The recorded command line of the start the snapshot was taken in.
    pub cmdline: String,
    pub known_good: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuInput {
    pub esp_uuid: Option<String>,
    pub fs_uuid: String,
    pub secure_boot: bool,
    pub ukrainian: bool,
    pub prev: Option<MenuSnap>,
    pub all: Vec<MenuSnap>,
    /// GRUB can write its own `grubenv` in `/boot` (a separate ext2/3/4 `/boot`; never on btrfs).
    pub boot_env_writable: bool,
    /// Why this computer gets no snapshot entries at all (said in Describe and BootOnce).
    pub unsupported: Option<String>,
}

/// Snapshot entries need the kernels inside the snapshot (`/boot` in the system subvolume).
pub const SEPARATE_BOOT: &str = "a trial start from the boot menu needs /boot inside the system subvolume; \
this computer has a separate /boot partition (restore points still work: Restore & Reboot)";

struct Words {
    prev: &'static str,
    all: &'static str,
    promote: &'static str,
    sb_off: &'static str,
    unverified: &'static str,
}

const EN: Words = Words {
    prev: "ThanksOS: previous working snapshot",
    all: "ThanksOS: all snapshots",
    promote: "restore it now (keeps the current system as undo)",
    sb_off: "(Secure Boot off)",
    unverified: "(not verified)",
};
const UK: Words = Words {
    prev: "ThanksOS: попередній робочий знімок",
    all: "ThanksOS: усі знімки",
    promote: "відновити зараз (поточна система лишається для скасування)",
    sb_off: "(Secure Boot вимкнено)",
    unverified: "(не перевірено)",
};

/// The kernel order for a snapshot: with Secure Boot on, signed ones first.
fn ordered(kernels: &[(String, bool)], secure_boot: bool) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = kernels.iter().filter(|(k, _)| plain_kernel(k)).cloned().collect();
    if secure_boot {
        v.sort_by_key(|(_, signed)| !*signed);
    }
    v
}

fn entry(label: &str, id: &str, fs_uuid: &str, snap: &MenuSnap, kernel: &str, mode: &str, indent: &str) -> String {
    let cmd = snapshot_cmdline(&snap.cmdline, fs_uuid, &snap.subvol, &snap.id, mode);
    let base = format!("/{}/boot", snap.subvol);
    // The previous-working entry says when the boot guard (not a person) chose it.
    let (tag_set, tag) = if id == bootcount::PREV_ENTRY {
        (
            format!("{indent}  set thanksos_tag=\n{indent}  if [ \"$thanksos_auto\" = \"1\" ]; then set thanksos_tag=\"{}\"; fi\n", bootcount::AUTO_PARAM),
            " $thanksos_tag",
        )
    } else {
        (String::new(), "")
    };
    format!(
        "{indent}menuentry '{}' --class thanksos --id {id} {{\n\
         {indent}  insmod part_gpt\n\
         {indent}  insmod btrfs\n\
         {indent}  search --no-floppy --fs-uuid --set=root {fs_uuid}\n\
         {tag_set}\
         {indent}  linux  {base}/vmlinuz-{kernel} {cmd}{tag}\n\
         {indent}  initrd {base}/initrd.img-{kernel}\n\
         {indent}}}\n",
        sanitize_label(label)
    )
}

/// The trial entry ids of the snapshot submenu (the only one-time choices).
pub fn trial_ids(m: &MenuInput) -> Vec<String> {
    let mut v = Vec::new();
    for s in &m.all {
        for n in 0..ordered(&s.kernels, m.secure_boot).len() {
            v.push(if n == 0 { format!("thanksos-snap-{}", s.id) } else { format!("thanksos-snap-{}-k{n}", s.id) });
        }
    }
    v
}

/// The whole `thanksos-snapshots.cfg`.
pub fn grub_cfg(m: &MenuInput) -> String {
    let w = if m.ukrainian { &UK } else { &EN };
    let fs_uuid: String = m.fs_uuid.chars().filter(|c| c.is_ascii_hexdigit() || *c == '-').collect();
    let mut out = String::from("# Written by thanksos-snapshot (ThanksOS). Do not edit: rewritten after every package run.\n");
    let prev_kernel = m.prev.as_ref().and_then(|p| {
        let ks = ordered(&p.kernels, m.secure_boot);
        let k = if m.secure_boot { ks.iter().find(|k| k.1) } else { ks.first() };
        k.map(|k| (p, k.0.clone()))
    });
    if let Some(esp) = &m.esp_uuid {
        out.push_str(&bootcount::grub_script(esp, prev_kernel.is_some(), &trial_ids(m), m.boot_env_writable));
    }
    if let Some(why) = &m.unsupported {
        out.push_str(&format!("# No snapshot entries: {}\n", sanitize_label(why)));
        return out;
    }
    if fs_uuid.is_empty() {
        return out;
    }
    if let Some((p, k)) = &prev_kernel {
        let mark = if p.known_good { String::new() } else { format!(" {}", w.unverified) };
        let label = format!("{} ({}, {}){mark}", w.prev, p.when, p.description);
        out.push_str(&entry(&label, bootcount::PREV_ENTRY, &fs_uuid, p, k, "trial", ""));
    }
    if m.all.is_empty() {
        return out;
    }
    out.push_str(&format!("submenu '{}' --id thanksos-snapshots {{\n", sanitize_label(w.all)));
    for s in &m.all {
        let ks = ordered(&s.kernels, m.secure_boot);
        for (n, (k, signed)) in ks.iter().enumerate() {
            let id = if n == 0 { format!("thanksos-snap-{}", s.id) } else { format!("thanksos-snap-{}-k{n}", s.id) };
            let sb = if m.secure_boot && !signed { format!(" {}", w.sb_off) } else { String::new() };
            let label = format!("{} · {} · {k}{sb}", s.when, s.description);
            out.push_str(&entry(&label, &id, &fs_uuid, s, k, "trial", "  "));
        }
        if let Some((k, _)) = ks.first() {
            let label = format!("{} · {}", s.when, w.promote);
            out.push_str(&entry(&label, &format!("thanksos-snap-{}-r", s.id), &fs_uuid, s, k, "promote", "  "));
        }
    }
    out.push_str("}\n");
    out
}

/// `blkid -s UUID -o value DEV`.
fn uuid_of(runner: &Arc<dyn Runner>, dev: &str) -> Option<String> {
    if !dev.starts_with("/dev/") {
        return None;
    }
    let out = runner.run(Tool::Blkid, &["-s", "UUID", "-o", "value", dev]).ok().filter(|o| o.ok)?;
    let u = out.stdout.trim().to_string();
    (!u.is_empty() && u.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).then_some(u)
}

/// The initramfs of a kernel can start a snapshot as a trial (it has our overlay script). Asked with
/// `lsinitramfs` once per initrd file, the answer kept in `<store>/.thanksos/initrd-cache.json`.
fn overlay_ready(p: &Points, runner: &Arc<dyn Runner>, initrd: &Path, cache: &mut serde_json::Map<String, Value>) -> bool {
    let Ok(m) = fs::metadata(initrd) else { return false };
    let key = format!("{}|{}|{}", initrd.display(), m.len(), m.mtime());
    if let Some(v) = cache.get(&key).and_then(Value::as_bool) {
        return v;
    }
    let _ = p;
    let ok = runner
        .run(Tool::Lsinitramfs, &[&initrd.to_string_lossy()])
        .ok()
        .filter(|o| o.ok)
        .is_some_and(|o| o.stdout.lines().any(|l| l.trim().trim_start_matches("./").ends_with(OVERLAY_HOOK)));
    cache.insert(key, ok.into());
    ok
}

/// Whether the `lsinitramfs` answers are saved (`<store>/.thanksos/initrd-cache.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cache {
    /// The authorized paths that rewrite the menu.
    Save,
    /// Open queries (`Describe`): read the cache, write nothing.
    ReadOnly,
}

/// The menu as it should be now (answers saved).
pub fn menu_input(p: &Points, runner: &Arc<dyn Runner>) -> Result<MenuInput> {
    menu_input_with(p, runner, Cache::Save)
}

/// The menu as it should be now.
pub fn menu_input_with(p: &Points, runner: &Arc<dyn Runner>, cache_mode: Cache) -> Result<MenuInput> {
    let cfg = p.config();
    let mounts = safety::mounts(cfg).unwrap_or_default();
    let esp_uuid = esp_env_path(cfg)
        .and_then(|_| mounts.iter().rev().find(|m| m.point == ESP).and_then(|m| uuid_of(runner, &m.source)));
    let ukrainian = read_optional(&cfg.path("/etc/default/locale"))
        .ok()
        .flatten()
        .is_some_and(|t| t.lines().any(|l| l.trim_start_matches("LANG=").trim_matches('"').starts_with("uk")));
    let boot_env_writable = mounts.iter().rev().find(|m| m.point == "/boot").is_some_and(|m| matches!(m.fstype.as_str(), "ext2" | "ext3" | "ext4"));
    let mut m = MenuInput {
        esp_uuid,
        fs_uuid: String::new(),
        secure_boot: points::secure_boot(cfg),
        ukrainian,
        prev: None,
        all: Vec::new(),
        boot_env_writable,
        unsupported: None,
    };
    if p.kind != Kind::Btrfs || !p.flag("boot_entries") || p.layout == points::Layout::None {
        return Ok(m);
    }
    if p.separate_boot() {
        m.unsupported = Some(SEPARATE_BOOT.into());
        return Ok(m);
    }
    m.fs_uuid = uuid_of(runner, &p.btrfs_device()).unwrap_or_default();
    let store = p.store()?;
    let cache_path = store.join(".thanksos/initrd-cache.json");
    let mut cache = points::read_json(&cache_path).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let store_sub = p.layout.store_subvol();
    let snap = |meta: &Value, cache: &mut serde_json::Map<String, Value>| -> Option<MenuSnap> {
        let id = meta["id"].as_str().filter(|i| points::is_id(i))?;
        if Points::entry_in(&store, id) != Some(points::Entry::Nested) {
            return None;
        }
        let tree = store.join(id).join("snapshot");
        let mut kernels: Vec<(String, bool)> = meta["kernels_detail"]
            .as_array()?
            .iter()
            .filter(|k| k["modules"] == true)
            .filter_map(|k| Some((k["version"].as_str()?.to_string(), k["signed"] == true)))
            .filter(|(k, _)| plain_kernel(k))
            .filter(|(k, _)| overlay_ready(p, runner, &tree.join("boot").join(format!("initrd.img-{k}")), cache))
            .collect();
        if kernels.is_empty() {
            return None;
        }
        // The kernel the snapshot's start ran on first, then the newest by Debian version order
        // (never the oldest name first).
        let running = meta["boot"]["running_kernel"].as_str().unwrap_or("");
        kernels.sort_by(|a, b| (b.0 == running).cmp(&(a.0 == running)).then_with(|| crate::debver::compare(&b.0, &a.0)));
        let created = meta["created"].as_str().unwrap_or("");
        let when = created.replacen('T', " ", 1).chars().take(16).collect();
        Some(MenuSnap {
            id: id.to_string(),
            when,
            description: meta["description"].as_str().unwrap_or("").to_string(),
            subvol: format!("{store_sub}/{id}/snapshot"),
            kernels,
            cmdline: meta["boot"]["cmdline"].as_str().unwrap_or("").to_string(),
            known_good: meta["boot"]["known_good"] == true,
        })
    };
    if let Some(prev) = p.previous_working() {
        m.prev = snap(&prev, &mut cache);
    }
    let count = p.number("boot_entries_count").clamp(1, 10) as usize;
    let mut all: Vec<Value> = p.all();
    all.retain(|v| v["type"] != "Undo");
    for meta in all.iter().rev() {
        if m.all.len() >= count {
            break;
        }
        if let Some(s) = snap(meta, &mut cache) {
            m.all.push(s);
        }
    }
    if cache_mode == Cache::Save {
        let _ = store::ensure_dir(&store.join(".thanksos"), 0o700);
        let _ = points::write_json(&cache_path, &Value::Object(cache), 0o600);
    }
    Ok(m)
}

/// Rewrite `/boot/grub/thanksos-snapshots.cfg`. Without GRUB (`/boot/grub` missing) nothing is written.
pub fn refresh(p: &Points, runner: &Arc<dyn Runner>) -> Result<Value> {
    let cfg = p.config();
    let grub = cfg.path("/boot/grub");
    if !grub.is_dir() {
        return Ok(json!({"written": null, "why": "no GRUB on this computer"}));
    }
    if p.trial.is_some() {
        return Ok(json!({"written": null, "why": "a snapshot is running as a trial"}));
    }
    let m = menu_input(p, runner)?;
    let text = grub_cfg(&m);
    let path = cfg.path(GRUB_CFG);
    store::write_atomic(&path, text.as_bytes(), 0o644)
        .map_err(|e| HelperError::failed(format!("{} was not written: {e}", path.display())))?;
    Ok(json!({
        "written": GRUB_CFG, "entries": m.all.len(), "prev": m.prev.as_ref().map(|s| s.id.clone()),
        "counter": m.esp_uuid.is_some(),
    }))
}

#[cfg(test)]
#[path = "../tests/unit/src/bootmenu__tests.rs"]
mod tests;


