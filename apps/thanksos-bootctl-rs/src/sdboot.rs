//! systemd-boot side: `loader/loader.conf`, Type #1 entries, and the restore-snapshot registry.

use std::fmt::Write as _;

pub const SDBOOT_REL: &str = "EFI/systemd/systemd-bootx64.efi";
pub const LOADER_CONF_REL: &str = "loader/loader.conf";
pub const ENTRIES_REL: &str = "loader/entries";
pub const UKI_DIR_REL: &str = "EFI/Linux";
/// Kernels copied byte-exact for the Secure Boot path and for Type #1 entries.
pub const KERNEL_DIR_REL: &str = "thanksos";
/// Snapshot registry (one file per snapshot) inside the root.
pub const SNAPSHOT_DIR: &str = "/var/lib/thanksos-boot/snapshots";

pub fn render_loader_conf(timeout: u32, default_pattern: &str) -> String {
    format!(
        "# ThanksOS (thanksos-bootctl)\ntimeout {timeout}\ndefault {default_pattern}\neditor no\nauto-entries no\nauto-firmware yes\nconsole-mode keep\nreboot-on-error yes\n"
    )
}

/// The `linux` + `initrd` or `uki` part of an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    Kernel { linux: String, initrd: String },
    Uki(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Type1 {
    pub title: String,
    pub sort_key: String,
    pub version: String,
    pub payload: Payload,
    pub options: Vec<String>,
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

pub fn render_entry(e: &Type1) -> String {
    let mut s = String::from("# ThanksOS (thanksos-bootctl)\n");
    let _ = writeln!(s, "title      {}", clean(&e.title));
    let _ = writeln!(s, "sort-key   {}", clean(&e.sort_key));
    let _ = writeln!(s, "version    {}", clean(&e.version));
    match &e.payload {
        Payload::Kernel { linux, initrd } => {
            let _ = writeln!(s, "linux      {linux}");
            let _ = writeln!(s, "initrd     {initrd}");
        }
        Payload::Uki(p) => {
            let _ = writeln!(s, "uki        {p}");
        }
    }
    if !e.options.is_empty() {
        let _ = writeln!(s, "options    {}", e.options.join(" "));
    }
    s
}

/// `title` / `version` / `sort-key` of an entry file (for status listings).
pub fn entry_field(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.trim().split_once(char::is_whitespace)?;
        (k == key).then(|| v.trim().to_string())
    })
}

/// One restore snapshot that can be booted (registered by the restore tool).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// `20261209T140200`
    pub id: String,
    pub title: String,
    /// Btrfs subvolume of the snapshot's root (`@restore/20261209T140200`).
    pub subvol: String,
    /// THANKSOS kernel inside the snapshot (booted via its UKI when Secure Boot is off).
    pub kver: String,
    /// Signed kernel inside the snapshot (Secure Boot path), if any.
    pub sb_kver: Option<String>,
}

pub fn valid_snapshot_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub fn valid_subvol(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && !s.split('/').any(|p| p.is_empty() || p == "." || p == "..")
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._-/".contains(&b))
}

impl Snapshot {
    pub fn render(&self) -> String {
        let mut s = String::from("# ThanksOS restore snapshot boot record (thanksos-bootctl)\n");
        let _ = writeln!(s, "id={}", self.id);
        let _ = writeln!(s, "title={}", clean(&self.title));
        let _ = writeln!(s, "subvol={}", self.subvol);
        let _ = writeln!(s, "kver={}", self.kver);
        if let Some(k) = &self.sb_kver {
            let _ = writeln!(s, "sb_kver={k}");
        }
        s
    }

    pub fn parse(text: &str) -> Result<Snapshot, String> {
        let get = |k: &str| {
            text.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('=')).map(|v| v.trim().to_string()))
        };
        let id = get("id").ok_or("snapshot record without id")?;
        let subvol = get("subvol").ok_or("snapshot record without subvol")?;
        let kver = get("kver").ok_or("snapshot record without kver")?;
        let sb_kver = get("sb_kver").filter(|s| !s.is_empty());
        if !valid_snapshot_id(&id) || !valid_subvol(&subvol) || !crate::valid_kver(&kver) || sb_kver.as_deref().is_some_and(|k| !crate::valid_kver(k)) {
            return Err(format!("snapshot record {id:?} has invalid fields"));
        }
        Ok(Snapshot { title: get("title").unwrap_or_else(|| format!("Snapshot {id}")), id, subvol, kver, sb_kver })
    }

    /// Kernel command line for booting this snapshot: the normal line with `rootflags=` pointing
    /// at the snapshot subvolume and the snapshot marker added.
    pub fn cmdline(&self, base: &[String]) -> Vec<String> {
        let mut out: Vec<String> = base
            .iter()
            .filter(|w| !w.starts_with("rootflags=") && !w.starts_with("thanksos.snapshot=") && !w.starts_with("thanksos.boot="))
            .cloned()
            .collect();
        let pos = out.iter().position(|w| w.starts_with("root=")).map_or(0, |p| p + 1);
        out.insert(pos, format!("rootflags=subvol={}", self.subvol));
        out.push(format!("thanksos.snapshot={}", self.id));
        out
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/sdboot__tests.rs"]
mod tests;
