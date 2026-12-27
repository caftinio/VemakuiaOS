//! GRUB side: the ESP router (systemd-boot mode), `/etc/default/grub` keys for the GRUB modes,
//! and a `grub-script-check` wrapper.

use std::fmt::Write as _;
use std::path::Path;

/// Router path on the ESP (next to the signed `grubx64.efi`, read via `$cmdpath`).
pub const ROUTER_REL: &str = "EFI/debian/grub.cfg";
pub const ROUTER_HEADER: &str = "# ThanksOS boot router (thanksos-bootctl).";
/// BIOS / GRUB-lean background picture.
pub const GRUB_BACKGROUND: &str = "/boot/grub/thanksos-3x3.png";

/// One Secure Boot kernel on the ESP (`$esp/thanksos/<kver>/{linux,initrd}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbKernel {
    pub kver: String,
}

/// A restore snapshot reachable under Secure Boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotRoute {
    pub id: String,
    pub title: String,
    /// Signed kernel inside that snapshot (its files are kept on the ESP).
    pub kver: String,
    pub cmdline: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterInput {
    /// FAT volume id of the ESP (`ABCD-1234`); `None` keeps GRUB's own `$root`.
    pub esp_uuid: Option<String>,
    /// Kernels for Secure Boot, newest first (at most two are listed).
    pub sb_kernels: Vec<SbKernel>,
    /// `true` when the Secure Boot kernels are the MOK-signed THANKSOS ones.
    pub sb_thanksos: bool,
    pub cmdline_sb: Vec<String>,
    pub snapshots: Vec<SnapshotRoute>,
    /// systemd-boot is on the ESP with something to start (the non-Secure-Boot default).
    pub sdboot: bool,
    /// grub-install's own `EFI/debian/grub.cfg.orig` is on the ESP (the GRUB menu from `/boot`).
    pub orig: bool,
}

/// grub-install's config, kept next to the router and reachable from it.
pub const ORIG_REL: &str = "EFI/debian/grub.cfg.orig";

/// GRUB single-quoted string.
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn safe_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}

fn fat_uuid_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// The ESP router: hidden and instant; Shift shows the menu. Secure Boot (`$lockdown` /
/// `$shim_lock`, exported by the signed GRUB) picks the signed kernel; otherwise GRUB chainloads
/// systemd-boot, which starts the THANKSOS UKI.
///
/// GRUB never ends at a `grub>` prompt: every entry checks its files (`[ -f ]`) before loading
/// them, and a numeric `fallback` chain follows the default (another signed kernel, grub-install's
/// own menu from `/boot`, firmware settings). An entry that loads nothing returns, and GRUB moves
/// to the next fallback.
pub fn render_router(r: &RouterInput) -> Result<String, String> {
    for k in &r.sb_kernels {
        if !crate::valid_kver(&k.kver) {
            return Err(format!("bad kernel version {:?}", k.kver));
        }
    }
    for w in r.cmdline_sb.iter().chain(r.snapshots.iter().flat_map(|s| s.cmdline.iter())) {
        if !crate::config::safe_word(w) {
            return Err(format!("unsupported kernel argument {w:?}"));
        }
    }
    if let Some(u) = &r.esp_uuid {
        if !fat_uuid_ok(u) {
            return Err(format!("bad ESP volume id {u:?}"));
        }
    }
    let (sb_id, sb_label) = if r.sb_thanksos { ("secure", "THANKSOS kernel") } else { ("generic", "Canonical kernel") };
    let snaps: Vec<&SnapshotRoute> = r.snapshots.iter().filter(|x| safe_id(&x.id) && crate::valid_kver(&x.kver)).collect();
    let sb: Vec<&SbKernel> = r.sb_kernels.iter().take(2).collect();

    // top-level entries in menu order (index = position; the snapshot submenu counts as one)
    let mut order: Vec<&str> = Vec::new();
    if r.sdboot {
        order.push("sdboot");
    }
    let sb_ids: Vec<String> = (0..sb.len()).map(|i| if i == 0 { sb_id.to_string() } else { format!("{sb_id}-prev") }).collect();
    order.extend(sb_ids.iter().map(String::as_str));
    if !snaps.is_empty() {
        order.push("snapshots");
    }
    if r.orig {
        order.push("orig");
    }
    order.push("fw");
    let idx = |id: &str| order.iter().position(|o| *o == id).map(|i| i.to_string());
    let chain = |ids: &[&str]| -> (String, String) {
        let v: Vec<String> = ids.iter().filter_map(|i| idx(i)).collect();
        (v.first().cloned().unwrap_or_else(|| "fw".into()), v[1.min(v.len())..].join(" "))
    };
    let sb_chain: Vec<&str> = sb_ids.iter().map(String::as_str).chain(["orig", "fw"]).collect();
    let plain_chain: Vec<&str> = ["sdboot"].into_iter().chain(sb_ids.iter().map(String::as_str)).chain(["orig", "fw"]).collect();
    let (sb_default, sb_fallback) = chain(&sb_chain);
    let (default, fallback) = chain(&plain_chain);

    let mut s = String::new();
    let _ = writeln!(s, "{ROUTER_HEADER} Rewritten on every kernel, start-up image, grub or shim change.");
    s.push_str("set timeout_style=hidden\nset timeout=0\n");
    s.push_str("if keystatus --shift; then set timeout_style=menu; set timeout=-1; fi\n");
    s.push_str("set gfxpayload=keep\n");
    s.push_str("set esp=\"$root\"\n");
    if let Some(u) = &r.esp_uuid {
        let _ = writeln!(s, "search --no-floppy --fs-uuid --set=esp {u}");
    }
    s.push_str("set thanksos_sb=n\n");
    s.push_str("if [ \"$lockdown\" = \"y\" ]; then set thanksos_sb=y; fi\n");
    s.push_str("if [ \"$shim_lock\" = \"y\" ]; then set thanksos_sb=y; fi\n");
    let _ = writeln!(s, "if [ \"$thanksos_sb\" = \"y\" ]; then");
    let _ = writeln!(s, "\tset default={sb_default}\n\tset fallback=\"{sb_fallback}\"");
    if sb.is_empty() && !r.orig {
        // nothing signed to start: show the menu instead of waiting at a blank screen
        s.push_str("\tset timeout_style=menu\n\tset timeout=-1\n");
    }
    let _ = writeln!(s, "else\n\tset default={default}\n\tset fallback=\"{fallback}\"\nfi");
    if r.sdboot {
        s.push_str("menuentry 'ThanksOS' --id sdboot {\n\tif [ -f \"($esp)/EFI/systemd/systemd-bootx64.efi\" ]; then\n\t\tchainloader \"($esp)/EFI/systemd/systemd-bootx64.efi\"\n\tfi\n}\n");
    }
    let args = r.cmdline_sb.join(" ");
    let linux_body = |k: &str, args: &str, tab: &str| {
        format!(
            "{tab}if [ -f \"($esp)/thanksos/{k}/linux\" ]; then\n{tab}\tif [ -f \"($esp)/thanksos/{k}/initrd\" ]; then\n{tab}\t\tlinux \"($esp)/thanksos/{k}/linux\" {args}\n{tab}\t\tinitrd \"($esp)/thanksos/{k}/initrd\"\n{tab}\tfi\n{tab}fi\n"
        )
    };
    for (k, id) in sb.iter().zip(&sb_ids) {
        let title = format!("ThanksOS (Secure Boot, {sb_label} {})", k.kver);
        let _ = write!(s, "menuentry {} --id {id} {{\n{}}}\n", quote(&title), linux_body(&k.kver, &args, "\t"));
    }
    if !snaps.is_empty() {
        s.push_str("submenu 'Boot previous working snapshot' --id snapshots {\n");
        for sn in snaps {
            let _ = write!(s, "\tmenuentry {} --id snap-{} {{\n{}\t}}\n", quote(&sn.title), sn.id, linux_body(&sn.kver, &sn.cmdline.join(" "), "\t\t"));
        }
        s.push_str("}\n");
    }
    if r.orig {
        let _ = write!(s, "menuentry 'GRUB menu (all installed kernels)' --id orig {{\n\tif [ -f \"($esp)/{ORIG_REL}\" ]; then\n\t\tconfigfile \"($esp)/{ORIG_REL}\"\n\tfi\n}}\n");
    }
    s.push_str("menuentry 'Firmware settings' --id fw {\n\tfwsetup\n}\n");
    Ok(s)
}

/// Replace (or append) `KEY=value` lines in a shell-style defaults file; a commented-out
/// `#KEY=` line is replaced in place. Other lines are kept byte for byte.
pub fn set_keys(existing: &str, keys: &[(&str, String)]) -> String {
    let mut done = vec![false; keys.len()];
    let mut out = String::new();
    for line in existing.lines() {
        let t = line.trim_start();
        let bare = t.trim_start_matches('#').trim_start();
        let key = bare.split('=').next().unwrap_or("").trim();
        if bare.contains('=') {
            if let Some(i) = keys.iter().position(|(k, _)| *k == key) {
                let commented = t.starts_with('#');
                if !done[i] {
                    let _ = writeln!(out, "{}={}", keys[i].0, keys[i].1);
                    done[i] = true;
                    continue;
                } else if !commented {
                    continue; // later duplicate of a key we just set
                }
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    for (i, (k, v)) in keys.iter().enumerate() {
        if !done[i] {
            let _ = writeln!(out, "{k}={v}");
        }
    }
    out
}

/// `/etc/default/grub` keys for a fast GRUB start (GRUB-lean and BIOS modes). A dual-boot
/// computer keeps its visible menu and os-prober.
pub fn fast_grub_keys(dual_boot: bool, timeout: u32, bios_background: bool) -> Vec<(&'static str, String)> {
    let mut k: Vec<(&'static str, String)> = vec![("GRUB_GFXPAYLOAD_LINUX", "keep".into()), ("GRUB_RECORDFAIL_TIMEOUT", "5".into())];
    if !dual_boot {
        if timeout == 0 {
            k.push(("GRUB_TIMEOUT_STYLE", "hidden".into()));
        } else {
            k.push(("GRUB_TIMEOUT_STYLE", "menu".into()));
        }
        k.push(("GRUB_TIMEOUT", timeout.to_string()));
    }
    if bios_background {
        k.push(("GRUB_BACKGROUND", GRUB_BACKGROUND.into()));
    }
    k
}

/// Run `grub-script-check` on a script. `None` when the tool is not installed.
pub fn script_check(text: &str) -> Option<Result<(), String>> {
    let tool = ["/usr/bin/grub-script-check", "/usr/sbin/grub-script-check"].into_iter().find(|p| Path::new(p).exists())?;
    let tmp = std::env::temp_dir().join(format!("thanksos-bootctl-check-{}-{}.cfg", std::process::id(), crate::unique()));
    if let Err(e) = std::fs::write(&tmp, text) {
        return Some(Err(e.to_string()));
    }
    let out = std::process::Command::new(tool).arg(&tmp).output();
    let _ = std::fs::remove_file(&tmp);
    Some(match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))),
        Err(e) => Err(e.to_string()),
    })
}

#[cfg(test)]
#[path = "../tests/unit/src/grub__tests.rs"]
mod tests;
