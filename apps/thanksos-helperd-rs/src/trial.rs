//! Starting a snapshot as a read-only **trial** from the initramfs (`local-bottom` script).
//!
//! The kernel mounted the read-only snapshot subvolume at `${rootmnt}`. This moves it to
//! `/run/thanksos-snap/lower`, puts a tmpfs upper layer on top and mounts an overlay back at `${rootmnt}`.
//! Nothing on disk changes; everything written to the system is lost at the next start. The shared
//! data mounts of the snapshot's fstab (`/home`, `/var/log`, `/var/cache`, ...) are the real data:
//! they are mounted read-only with their own memory layer on top, so a trial program can write as
//! usual but never migrate or change the real data. Only the mounts needed to leave or finish a
//! trial (`/boot`, the EFI system partition, the snapshot store) stay as they are. initramfs-tools
//! moves `/run` into the real root, so the mounts and `active.json` survive `switch_root`.
//!
//! Any failure makes the shell script call `initrd-fallback`, which mounts the normal `@` instead.

use crate::dirfd::Dir;
use crate::points::{self, IDENTITY};
use crate::{read_optional, Config};
use serde_json::{json, Value};
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub const RUN_DIR: &str = "/run/thanksos-snap";

/// The mount calls of the trial start (a stand-in in the tests).
pub trait Mounter {
    fn mount(&self, src: &str, target: &Path, fstype: Option<&str>, flags: libc::c_ulong, data: &str) -> io::Result<()>;
    fn umount(&self, target: &Path) -> io::Result<()>;
    /// (on btrfs, read-only subvolume, tree id, uuid) of the folder.
    fn root_facts(&self, dir: &Path) -> io::Result<(bool, bool, u64, String)>;
}

/// The real system calls.
pub struct SysMounter;

fn cstr(s: &str) -> io::Result<std::ffi::CString> {
    std::ffi::CString::new(s).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in a mount argument"))
}

impl Mounter for SysMounter {
    fn mount(&self, src: &str, target: &Path, fstype: Option<&str>, flags: libc::c_ulong, data: &str) -> io::Result<()> {
        let (s, t, d) = (cstr(src)?, cstr(&target.to_string_lossy())?, cstr(data)?);
        let f = fstype.map(cstr).transpose()?;
        let fptr = f.as_ref().map_or(std::ptr::null(), |f| f.as_ptr());
        let dptr = if data.is_empty() { std::ptr::null() } else { d.as_ptr().cast() };
        // SAFETY: every pointer is a valid C string (or null) for the whole call.
        let rc = unsafe { libc::mount(s.as_ptr(), t.as_ptr(), fptr, flags, dptr) };
        if rc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    fn umount(&self, target: &Path) -> io::Result<()> {
        let t = cstr(&target.to_string_lossy())?;
        // SAFETY: a valid C string for the call.
        let rc = unsafe { libc::umount2(t.as_ptr(), libc::MNT_DETACH) };
        if rc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    fn root_facts(&self, dir: &Path) -> io::Result<(bool, bool, u64, String)> {
        let d = thanksos_btrfs::open_dir(dir)?;
        let btrfs = thanksos_btrfs::is_btrfs(&d)?;
        if !btrfs {
            return Ok((false, false, 0, String::new()));
        }
        let i = thanksos_btrfs::subvol_info(&d)?;
        Ok((true, i.readonly, i.treeid, i.uuid_text()))
    }
}

/// What the boot entry asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    /// `trial` or `promote`.
    pub mode: String,
    pub subvol: String,
    /// `UUID=...` of `root=`, for the fallback.
    pub root: String,
}

/// `thanksos.snapshot=<id> thanksos.snapshot.mode=<m> rootflags=...subvol=<p>...` with `<p>` exactly the
/// snapshot of that id in one of the known stores.
pub fn parse_cmdline(text: &str) -> Result<Request, String> {
    let mut id = None;
    let mut mode = "trial".to_string();
    let mut subvol = None;
    let mut root = String::new();
    for w in text.split_whitespace() {
        if let Some(v) = w.strip_prefix("thanksos.snapshot=") {
            id = Some(v.to_string());
        } else if let Some(v) = w.strip_prefix("thanksos.snapshot.mode=") {
            mode = v.to_string();
        } else if let Some(v) = w.strip_prefix("rootflags=") {
            subvol = v.split(',').find_map(|o| o.strip_prefix("subvol=")).map(|s| s.trim_start_matches('/').to_string());
        } else if let Some(v) = w.strip_prefix("root=") {
            root = v.to_string();
        }
    }
    let id = id.filter(|i| points::is_id(i)).ok_or("no valid thanksos.snapshot= id on the kernel command line")?;
    if !matches!(mode.as_str(), "trial" | "promote") {
        return Err(format!("unknown snapshot mode {mode:?}"));
    }
    let subvol = subvol.ok_or("no rootflags=subvol= on the kernel command line")?;
    let allowed = [
        format!("@snapshots/{id}/snapshot"),
        format!("@restore/{id}/snapshot"),
        format!("@restore/{id}"),
        format!("@thanksos-restore/{id}/snapshot"),
        format!("@thanksos-restore/{id}"),
    ];
    if !allowed.contains(&subvol) {
        return Err(format!("subvolume {subvol:?} is not snapshot {id}"));
    }
    Ok(Request { id, mode, subvol, root })
}

/// Mounts a trial may change for real: what is needed to leave or finish it (the boot files, the EFI
/// system partition, the snapshot store for "Restore & Reboot").
pub const RECOVERY_MOUNTS: &[&str] = &["/boot", "/boot/efi", "/efi", "/.snapshots", "/var/lib/thanksos-restore/snapshots"];
/// Filesystems a shared mount is put under a memory layer for (anything else is mounted read-only).
const OVERLAY_FS: &[&str] = &["btrfs", "ext4", "ext3", "ext2", "xfs", "f2fs"];
/// Where the real data of a shared mount sits read-only during a trial.
pub const SHARED_DIR: &str = "/run/thanksos-snap/shared";

/// A shared mount of the trial fstab that gets a memory layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
    pub n: usize,
    pub point: String,
}

fn options_ro(opts: &str) -> String {
    let mut v: Vec<&str> = opts.split(',').filter(|o| !o.is_empty() && *o != "rw" && *o != "ro").collect();
    v.push("ro");
    v.join(",")
}

/// The snapshot's fstab for a trial start. The `/` line goes (the overlay root is already mounted).
/// Every other data mount (`/home`, `/var/log`, `/var/cache`, ...) is the real, shared data: it is
/// mounted read-only below `SHARED_DIR` with a memory layer on top at its usual place, so a trial can
/// write as usual but never changes the real data. Network and other mounts are read-only. Swap and
/// the recovery mounts stay as they are.
pub fn trial_fstab(text: &str) -> (String, Vec<Shared>) {
    let mut out = String::new();
    let mut shared = Vec::new();
    for l in text.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 3 || f[0].starts_with('#') {
            out.push_str(l);
            out.push('\n');
            continue;
        }
        let (dev, point, fstype) = (f[0], f[1], f[2]);
        let opts = f.get(3).copied().unwrap_or("defaults");
        let dump = f.get(4).copied().unwrap_or("0");
        if point == "/" {
            out.push_str("# (trial start of a snapshot: / is a read-only overlay)\n");
            continue;
        }
        let plain = point.starts_with('/') && !point.contains(['\\', ',', '=']);
        if fstype == "swap" || point == "none" || !plain || RECOVERY_MOUNTS.contains(&point) {
            out.push_str(l);
            out.push('\n');
            continue;
        }
        if OVERLAY_FS.contains(&fstype) {
            let n = shared.len();
            let lower = format!("{SHARED_DIR}/{n}");
            let rw = format!("{RUN_DIR}/rw/shared/{n}");
            out.push_str(&format!("# (trial start of a snapshot: {point} is the real data, read-only, under a memory layer)\n"));
            out.push_str(&format!("{dev} {lower} {fstype} {} {dump} 0\n", options_ro(opts)));
            out.push_str(&format!(
                "overlay {point} overlay lowerdir={lower},upperdir={rw}/upper,workdir={rw}/work,x-systemd.requires-mounts-for={lower} 0 0\n"
            ));
            shared.push(Shared { n, point: point.to_string() });
        } else {
            out.push_str(&format!("# (trial start of a snapshot: {point} is read-only)\n"));
            out.push_str(&format!("{dev} {point} {fstype} {} {dump} 0\n", options_ro(opts)));
        }
    }
    (out, shared)
}

/// The device a folder is mounted from (`/proc/mounts`).
fn source_of(cfg: &Config, dir: &Path) -> Option<String> {
    let text = fs::read_to_string(cfg.path("/proc/mounts")).ok()?;
    let want = dir.to_string_lossy();
    text.lines().rev().find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() >= 3 && f[1] == want).then(|| f[0].to_string())
    })
}

fn step(what: &str, e: impl std::fmt::Display) -> String {
    format!("{what}: {e}")
}

/// Turn the mounted read-only snapshot at `rootmnt` into a trial overlay root.
pub fn overlay(cfg: &Config, rootmnt: &Path, m: &dyn Mounter, cmdline: &str) -> Result<Value, String> {
    let req = parse_cmdline(cmdline)?;
    let (btrfs, ro, treeid, uuid) = m.root_facts(rootmnt).map_err(|e| step("the snapshot could not be checked", e))?;
    if !btrfs || !ro {
        return Err("the mounted root is not a read-only btrfs snapshot".into());
    }
    let device = source_of(cfg, rootmnt).filter(|d| d.starts_with("/dev/")).unwrap_or_default();
    let run = cfg.path(RUN_DIR);
    let (lower, rw) = (run.join("lower"), run.join("rw"));
    for d in [&run, &lower, &rw] {
        fs::create_dir_all(d).map_err(|e| step("no folder in /run", e))?;
        fs::set_permissions(d, fs::Permissions::from_mode(0o700)).map_err(|e| step("no folder in /run", e))?;
    }
    m.mount(&rootmnt.to_string_lossy(), &lower, None, libc::MS_MOVE, "").map_err(|e| step("the snapshot could not be moved", e))?;
    m.mount("tmpfs", &rw, Some("tmpfs"), libc::MS_NOSUID | libc::MS_NODEV, "mode=0755,size=25%")
        .map_err(|e| step("no memory layer", e))?;
    let (upper, work) = (rw.join("upper"), rw.join("work"));
    for d in [&upper, &work] {
        fs::create_dir_all(d).map_err(|e| step("no memory layer folder", e))?;
    }
    fs::set_permissions(&upper, fs::Permissions::from_mode(0o755)).map_err(|e| step("memory layer", e))?;
    let (lower_dir, upper_dir) = (
        Dir::open(&lower).map_err(|e| step("the snapshot", e))?,
        Dir::open(&upper).map_err(|e| step("the memory layer", e))?,
    );
    let fstab = fs::read_to_string(lower.join("etc/fstab")).unwrap_or_default();
    let (fstab, shared) = trial_fstab(&fstab);
    // Folders made in the memory layer show the snapshot's own owner and mode, never root's 0755.
    let etc = upper_dir.mkdirs_like(&[&lower_dir], "etc").map_err(|e| step("memory layer /etc", e))?;
    let _ = etc.unlink(std::ffi::OsStr::new("fstab"));
    let mut f = etc.create_new(std::ffi::OsStr::new("fstab"), 0o644).map_err(|e| step("trial fstab", e))?;
    std::io::Write::write_all(&mut f, fstab.as_bytes()).map_err(|e| step("trial fstab", e))?;
    let _ = f.set_permissions(fs::Permissions::from_mode(0o644));
    // The memory layers of the shared mounts, made now on the tmpfs (it moves into the real /run).
    for sh in &shared {
        let model = lower_dir.below(sh.point.trim_start_matches('/')).ok().and_then(|d| d.stat().ok());
        let base = rw.join("shared").join(sh.n.to_string());
        for d in [base.join("upper"), base.join("work"), cfg.path(SHARED_DIR).join(sh.n.to_string())] {
            fs::create_dir_all(&d).map_err(|e| step("no folder for a shared mount", e))?;
        }
        // The mount's top folder looks as it does in the snapshot.
        if let Some(st) = model {
            let up = base.join("upper");
            let _ = fs::set_permissions(&up, fs::Permissions::from_mode(st.st_mode & 0o7777));
            let _ = std::os::unix::fs::chown(&up, Some(st.st_uid), Some(st.st_gid));
        }
    }
    let mut identity = Vec::new();
    let mut identity_failed: Vec<String> = Vec::new();
    let settings: Value = read_optional(&lower.join("etc/thanksos-restore/restore.json"))
        .ok()
        .flatten()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    if settings["keep_identity"] != false && !device.is_empty() {
        // Today's accounts, so the trial accepts today's password (best-effort).
        let top = run.join("top");
        if fs::create_dir_all(&top).is_ok() && m.mount(&device, &top, Some("btrfs"), libc::MS_RDONLY, "subvolid=5").is_ok() {
            match Dir::open(&top).and_then(|t| t.sub(std::ffi::OsStr::new("@"))) {
                Ok(today) => {
                    let (ok, failed) = copy_identity(&today, &lower_dir, &upper_dir);
                    identity = ok;
                    identity_failed = failed;
                }
                Err(e) => identity_failed.push(format!("the current system: {e}")),
            }
            let _ = m.umount(&top);
        }
    }
    let data = format!(
        "lowerdir={},upperdir={},workdir={},redirect_dir=off,index=off,metacopy=off",
        lower.display(),
        upper.display(),
        work.display()
    );
    m.mount("overlay", rootmnt, Some("overlay"), 0, &data).map_err(|e| step("the overlay could not be mounted", e))?;
    let active = json!({
        "id": req.id, "mode": req.mode, "subvol": req.subvol, "device": device, "treeid": treeid, "uuid": uuid,
        "started": crate::store::unix_now_f64(), "identity": identity, "identity_failed": identity_failed,
        "shared": shared.iter().map(|s| s.point.clone()).collect::<Vec<_>>(),
    });
    let text = serde_json::to_string_pretty(&active).unwrap_or_default() + "\n";
    crate::store::write_atomic(&run.join("active.json"), text.as_bytes(), 0o644).map_err(|e| step("active.json", e))?;
    Ok(active)
}

/// The account files go together: a trial never gets today's passwd without today's shadow.
const ACCOUNTS: &[&str] = &["/etc/passwd", "/etc/shadow", "/etc/group", "/etc/gshadow", "/etc/subuid", "/etc/subgid"];

/// Today's identity (accounts, pairings) into the memory layer, descriptor-relative and never through
/// a link; parent folders get the snapshot's owner and mode. Each copy's owner and mode are checked.
/// Returns what was copied and what was not (with why). The accounts are all or nothing.
pub fn copy_identity(today: &Dir, lower: &Dir, upper: &Dir) -> (Vec<&'static str>, Vec<String>) {
    let (mut ok, mut failed) = (Vec::new(), Vec::new());
    let split = |rel: &str| {
        let p = Path::new(rel);
        (p.parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default(), p.file_name().map(|n| n.to_os_string()).unwrap_or_default())
    };
    let remove = |rel: &str| {
        let (parent, name) = split(rel);
        let d = if parent.is_empty() { upper.dup() } else { upper.below(&parent) };
        if let Ok(d) = d {
            d.remove_tree(&name);
        }
    };
    for f in IDENTITY {
        let rel = f.trim_start_matches('/');
        let (parent, name) = split(rel);
        let there = if parent.is_empty() { today.dup() } else { today.below(&parent) };
        if !there.is_ok_and(|d| d.exists(&name).unwrap_or(false)) {
            continue;
        }
        let made = if parent.is_empty() { Ok(()) } else { upper.mkdirs_like(&[lower, today], &parent).map(drop) };
        match made.and_then(|()| upper.copy_confined_from(today, rel)) {
            Ok(()) => ok.push(*f),
            Err(e) => {
                remove(rel);
                failed.push(format!("{f}: {e}"));
            }
        }
    }
    if ACCOUNTS.iter().any(|a| failed.iter().any(|f| f.starts_with(&format!("{a}:")))) {
        for a in ACCOUNTS.iter().filter(|a| ok.contains(a)) {
            remove(a.trim_start_matches('/'));
        }
        ok.retain(|f| !ACCOUNTS.contains(f));
        failed.push("the account files were left as the snapshot has them (all or nothing)".into());
    }
    (ok, failed)
}

/// The snapshot could not be started: whatever was mounted goes, the normal `@` is mounted instead.
pub fn fallback(cfg: &Config, rootmnt: &Path, m: &dyn Mounter, cmdline: &str, why: &str) -> Result<Value, String> {
    let run = cfg.path(RUN_DIR);
    for d in [rootmnt.to_path_buf(), run.join("rw"), run.join("top"), run.join("lower")] {
        let _ = m.umount(&d);
    }
    let root = cmdline
        .split_whitespace()
        .find_map(|w| w.strip_prefix("root="))
        .ok_or("no root= on the kernel command line")?;
    let dev: PathBuf = match root.strip_prefix("UUID=") {
        Some(u) if u.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') && !u.is_empty() => {
            PathBuf::from(format!("/dev/disk/by-uuid/{u}"))
        }
        _ if root.starts_with("/dev/") && !root.contains("..") => PathBuf::from(root),
        _ => return Err(format!("root={root:?} is not a device")),
    };
    m.mount(&dev.to_string_lossy(), rootmnt, Some("btrfs"), libc::MS_RDONLY, "subvol=@")
        .map_err(|e| step("the current system could not be mounted either", e))?;
    let failed = json!({"why": why, "time": crate::store::unix_now_f64()});
    let _ = fs::create_dir_all(&run);
    let _ = crate::store::write_atomic(&run.join("failed.json"), (failed.to_string() + "\n").as_bytes(), 0o644);
    let _ = fs::remove_file(run.join("active.json"));
    Ok(failed)
}

#[cfg(test)]
#[path = "../tests/unit/src/trial__tests.rs"]
mod tests;
