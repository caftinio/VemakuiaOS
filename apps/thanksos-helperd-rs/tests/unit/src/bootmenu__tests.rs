// Tests moved from src/bootmenu.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::temp_root;

fn snap(id: &str, kernels: &[(&str, bool)]) -> MenuSnap {
    MenuSnap {
        id: id.into(),
        when: "2026-12-09 21:14".into(),
        description: "Before updating nvidia-driver-595-open".into(),
        subvol: format!("@snapshots/{id}/snapshot"),
        kernels: kernels.iter().map(|(k, s)| (k.to_string(), *s)).collect(),
        cmdline: "BOOT_IMAGE=/@/boot/vmlinuz-7.3.8-thanksos2 root=UUID=x ro quiet splash loglevel=3 thanksos.snapshot=1 rootflags=subvol=@".into(),
        known_good: true,
    }
}

#[test]
fn labels_are_plain_lines() {
    assert_eq!(sanitize_label("a'b\"c$d`e\\f\ng{h};i"), "abcdef ghi");
    assert_eq!(sanitize_label("Перед оновленням 'драйвера'"), "Перед оновленням драйвера");
    assert_eq!(sanitize_label(&"x".repeat(300)).chars().count(), 100);
}

#[test]
fn cmdline_keeps_the_recorded_options_only() {
    let c = snapshot_cmdline(
        "BOOT_IMAGE=/@/boot/vmlinuz root=UUID=old rootflags=subvol=@ ro quiet splash thanksos.snapshot=x thanksos-restore.skip $(reboot) a;b",
        "5f0c-1",
        "@snapshots/20261209-211400/snapshot",
        "20261209-211400",
        "trial",
    );
    assert_eq!(
        c,
        "root=UUID=5f0c-1 rootflags=subvol=@snapshots/20261209-211400/snapshot ro thanksos.snapshot=20261209-211400 thanksos.snapshot.mode=trial quiet splash"
    );
}

#[test]
fn grub_cfg_golden() {
    let m = MenuInput {
        esp_uuid: Some("1A2B-3C4D".into()),
        fs_uuid: "5f0c0a1b-0000-4000-8000-00000000abcd".into(),
        secure_boot: false,
        ukrainian: false,
        prev: Some(snap("20261209-211400", &[("7.3.8-thanksos2", false), ("7.0.0-48-generic", true)])),
        all: vec![snap("20261209-211400", &[("7.3.8-thanksos2", false)])],
        boot_env_writable: false,
        unsupported: None,
    };
    let t = grub_cfg(&m);
    assert!(t.starts_with("# Written by thanksos-snapshot"));
    assert!(t.contains("set default=\"thanksos-snap-prev\""));
    assert!(t.contains("menuentry 'ThanksOS: previous working snapshot (2026-12-09 21:14, Before updating nvidia-driver-595-open)' --class thanksos --id thanksos-snap-prev {\n"));
    assert!(t.contains("  linux  /@snapshots/20261209-211400/snapshot/boot/vmlinuz-7.3.8-thanksos2 root=UUID=5f0c0a1b-0000-4000-8000-00000000abcd rootflags=subvol=@snapshots/20261209-211400/snapshot ro thanksos.snapshot=20261209-211400 thanksos.snapshot.mode=trial quiet splash loglevel=3\n"));
    assert!(t.contains("  initrd /@snapshots/20261209-211400/snapshot/boot/initrd.img-7.3.8-thanksos2\n"));
    assert!(t.contains("--id thanksos-snap-20261209-211400-r {"));
    // Only the promote entry carries mode=promote, and it is never the default.
    let promote_lines = t.lines().filter(|l| l.contains("mode=promote")).count();
    assert_eq!(promote_lines, 1);
    assert!(!t.contains("default=\"thanksos-snap-20261209-211400-r\""));
    assert_eq!(t.matches('{').count(), t.matches('}').count());
}

#[test]
fn secure_boot_orders_signed_kernels_first_and_marks_the_rest() {
    let m = MenuInput {
        esp_uuid: None,
        fs_uuid: "5f0c0a1b-0000-4000-8000-00000000abcd".into(),
        secure_boot: true,
        ukrainian: false,
        prev: Some(snap("20261209-211400", &[("7.3.8-thanksos2", false), ("7.0.0-48-generic", true)])),
        all: vec![snap("20261209-211400", &[("7.3.8-thanksos2", false), ("7.0.0-48-generic", true)])],
        boot_env_writable: false,
        unsupported: None,
    };
    let t = grub_cfg(&m);
    let prev = t.split("--id thanksos-snap-prev").nth(1).unwrap();
    assert!(prev.split('}').next().unwrap().contains("vmlinuz-7.0.0-48-generic"));
    let first = t.find("7.0.0-48-generic' --class").unwrap();
    let second = t.find("7.3.8-thanksos2 (Secure Boot off)").unwrap();
    assert!(first < second);
    // Without a signed kernel there is no automatic fallback under Secure Boot.
    let none = MenuInput { prev: Some(snap("20261209-211400", &[("7.3.8-thanksos2", false)])), ..m };
    assert!(!grub_cfg(&none).contains("thanksos-snap-prev"));
}

#[test]
fn ukrainian_labels_and_hostile_kernel_names() {
    let mut s = snap("20261209-211400", &[("7.3.8-thanksos2", false), ("x;reboot", false), ("../../etc", false)]);
    s.description = "Перед оновленням".into();
    let m = MenuInput { esp_uuid: None, fs_uuid: "5f0c0a1b-0000-4000-8000-00000000abcd".into(), secure_boot: false, ukrainian: true, prev: Some(s.clone()), all: vec![s], boot_env_writable: false, unsupported: None };
    let t = grub_cfg(&m);
    assert!(t.contains("ThanksOS: попередній робочий знімок"));
    assert!(t.contains("ThanksOS: усі знімки"));
    assert!(!t.contains("reboot") && !t.contains("../"));
}

#[test]
fn esp_block_lifecycle_in_a_fake_root() {
    let r = temp_root("bm-esp");
    let cfg = r.config();
    // BIOS: no ESP, no counter, one-time start not supported.
    assert!(esp_env_path(&cfg).is_none());
    assert_eq!(esp_boot_once(&cfg, "thanksos-snap-20261209-211400").unwrap_err().kind, ErrorKind::NotSupported);
    assert!(esp_bless(&cfg).unwrap().is_none());
    fs::create_dir_all(r.path("/boot/efi/EFI/ubuntu")).unwrap();
    // A plain folder of the root is not an ESP: nothing is written there.
    r.write("/proc/1/mountinfo", "1 0 0:20 /@ / rw - btrfs /dev/sda1 rw\n");
    assert!(esp_env_path(&cfg).is_none());
    assert!(esp_bless(&cfg).unwrap().is_none());
    r.write("/proc/1/mountinfo", "1 0 0:20 /@ / rw - btrfs /dev/sda1 rw\n2 1 8:2 / /boot/efi rw - vfat /dev/sda2 rw\n");
    // Reset does not create the block; bless does.
    assert!(esp_reset(&cfg).unwrap().is_none());
    let e = esp_bless(&cfg).unwrap().unwrap();
    assert_eq!(e.get("thanksos_tries"), Some("0"));
    let p = r.path("/boot/efi/EFI/thanksos/grubenv");
    assert_eq!(fs::metadata(&p).unwrap().len(), 1024);
    esp_boot_once(&cfg, "thanksos-snap-20261209-211400").unwrap();
    assert_eq!(esp_env(&cfg).unwrap().get("thanksos_next"), Some("thanksos-snap-20261209-211400"));
    // GRUB's side, then a reset after a promote.
    let (start, after) = bootcount::grub_start(&esp_env(&cfg).unwrap(), true, &["thanksos-snap-20261209-211400".into()], true);
    assert_eq!(start.choice, bootcount::Choice::OneShot("thanksos-snapshots>thanksos-snap-20261209-211400".into()));
    grubenv::write_atomic(&p, &after).unwrap();
    esp_reset(&cfg).unwrap();
    let e = esp_env(&cfg).unwrap();
    assert_eq!((e.get("thanksos_tries"), e.get("thanksos_next")), (Some("0"), Some("")));
    // A damaged block is replaced by bless (create) but left alone by reset.
    fs::write(&p, b"broken").unwrap();
    assert!(esp_reset(&cfg).is_err());
    assert_eq!(esp_bless(&cfg).unwrap().unwrap().get("thanksos_tries"), Some("0"));
}

/// A one-time start names its entry with the submenu path, and only entries of this menu.
#[test]
fn the_one_time_start_uses_the_submenu_path_of_a_real_trial_entry() {
    let m = MenuInput {
        esp_uuid: Some("1A2B-3C4D".into()),
        fs_uuid: "5f0c0a1b-0000-4000-8000-00000000abcd".into(),
        secure_boot: false,
        ukrainian: false,
        prev: None,
        all: vec![snap("20261209-211400", &[("7.3.8-thanksos2", false), ("7.0.0-48-generic", true)])],
        boot_env_writable: false,
        unsupported: None,
    };
    assert_eq!(trial_ids(&m), ["thanksos-snap-20261209-211400", "thanksos-snap-20261209-211400-k1"]);
    let t = grub_cfg(&m);
    assert!(t.contains("for thanksos_e in thanksos-snap-20261209-211400 thanksos-snap-20261209-211400-k1; do"));
    assert!(t.contains("set default=\"thanksos-snapshots>$thanksos_e\""));
    assert!(t.contains("submenu 'ThanksOS: all snapshots' --id thanksos-snapshots {"));
    // The promote entry is never a one-time choice.
    assert!(!t.contains("for thanksos_e in thanksos-snap-20261209-211400-r"));
}

/// The previous working entry starts the kernel the snapshot's start ran on, else the newest by
/// Debian version order, and is tagged when the boot guard chose it.
#[test]
fn the_fallback_starts_the_recorded_kernel_or_the_newest() {
    let r = temp_root("bm-order");
    r.write("/proc/1/mountinfo", "1 0 0:20 /@ / rw - btrfs /dev/sda1 rw\n5 1 0:20 /@snapshots /.snapshots rw - btrfs /dev/sda1 rw\n");
    r.write(crate::points::CONF, r#"{"enabled": true, "boot_entries": true, "boot_entries_count": 3}"#);
    r.write("/boot/grub/grub.cfg", "");
    let id = "20261209-211400";
    let kernels = ["7.0.0-42-generic", "7.0.0-48-generic", "7.3.8-thanksos1", "7.3.8-thanksos2"];
    for k in kernels {
        r.write(&format!("/.snapshots/{id}/snapshot/boot/initrd.img-{k}"), "i");
    }
    let detail: Vec<Value> = kernels.iter().map(|k| json!({"version": k, "signed": k.ends_with("generic"), "modules": true})).collect();
    let meta = |running: &str| {
        json!({"id": id, "complete": true, "engine": "btrfs", "type": "Update", "time": 1.0, "created": "2026-12-09T21:14:00",
               "description": "x", "kernels_detail": detail, "boot": {"running_kernel": running, "known_good": true, "cmdline": "quiet"},
               "dpkg": {"status_sha256": "aa"}})
    };
    let run: Arc<dyn Runner> = crate::testing::MockRunner::new(|t, _| match t {
        Tool::Lsinitramfs => crate::testing::ok("scripts/local-bottom/thanksos-snapshot-overlay\n"),
        Tool::Blkid => crate::testing::ok("5f0c0a1b-0000-4000-8000-00000000abcd\n"),
        _ => crate::testing::ok(""),
    });
    let put = |m: Value| {
        r.write(&format!("/var/lib/thanksos-restore/points/{id}/point.json"), &m.to_string());
        r.write(&format!("/.snapshots/{id}/info.json"), &m.to_string());
    };
    put(meta("7.3.8-thanksos1"));
    let p = Points::new(&r.config(), run.clone(), Arc::new(|| Ok((1 << 40, 1 << 39))));
    let m = menu_input(&p, &run).unwrap();
    let ks: Vec<&str> = m.prev.as_ref().unwrap().kernels.iter().map(|k| k.0.as_str()).collect();
    assert_eq!(ks, ["7.3.8-thanksos1", "7.3.8-thanksos2", "7.0.0-48-generic", "7.0.0-42-generic"]);
    let cfg = grub_cfg(&m);
    let prev = cfg.split("--id thanksos-snap-prev").nth(1).unwrap().split("\n}").next().unwrap().to_string();
    assert!(prev.contains("vmlinuz-7.3.8-thanksos1"), "{prev}");
    assert!(prev.contains("if [ \"$thanksos_auto\" = \"1\" ]; then set thanksos_tag=\"thanksos.snapshot.auto=1\"; fi") && prev.contains(" $thanksos_tag\n"));
    // No recorded kernel: the newest, never the alphabetically first.
    put(meta(""));
    let m = menu_input(&p, &run).unwrap();
    assert_eq!(m.prev.as_ref().unwrap().kernels[0].0, "7.3.8-thanksos2");
}

/// A separate /boot: no snapshot entries, and the reason is said.
#[test]
fn a_separate_boot_partition_is_reported_not_offered() {
    let r = temp_root("bm-sepboot");
    r.write("/proc/1/mountinfo", "1 0 0:20 /@ / rw - btrfs /dev/sda1 rw\n2 1 8:3 / /boot rw - ext4 /dev/sda3 rw\n5 1 0:20 /@snapshots /.snapshots rw - btrfs /dev/sda1 rw\n");
    r.write(crate::points::CONF, r#"{"enabled": true, "boot_entries": true}"#);
    let run: Arc<dyn Runner> = crate::testing::MockRunner::new(|_, _| crate::testing::ok(""));
    let p = Points::new(&r.config(), run.clone(), Arc::new(|| Ok((1 << 40, 1 << 39))));
    let m = menu_input(&p, &run).unwrap();
    assert_eq!(m.unsupported.as_deref(), Some(SEPARATE_BOOT));
    assert!(m.all.is_empty() && m.prev.is_none());
    assert!(m.boot_env_writable, "GRUB can save its own grubenv on an ext4 /boot");
    assert!(grub_cfg(&m).contains("# No snapshot entries:"));
}

/// GRUB's own parser accepts the whole generated file (every variant), and the shipped shell
/// scripts pass `sh -n` (each skipped where the tool is missing).
#[test]
fn grub_script_check_and_sh_n_accept_the_shipped_scripts() {
    let dir = temp_root("bm-check");
    if Path::new("/usr/bin/grub-script-check").is_file() {
        let full = MenuInput {
            esp_uuid: Some("1A2B-3C4D".into()),
            fs_uuid: "5f0c0a1b-0000-4000-8000-00000000abcd".into(),
            secure_boot: true,
            ukrainian: true,
            prev: Some(snap("20261209-211400", &[("7.3.8-thanksos2", false), ("7.0.0-48-generic", true)])),
            all: vec![snap("20261209-211400", &[("7.3.8-thanksos2", false), ("7.0.0-48-generic", true)]), snap("20261208-100000", &[("7.3.8-thanksos1", false)])],
            boot_env_writable: true,
            unsupported: None,
        };
        let none = MenuInput { prev: None, all: vec![], boot_env_writable: false, ..full.clone() };
        let sep = MenuInput { unsupported: Some(SEPARATE_BOOT.into()), ..none.clone() };
        for (n, m) in [full, none, sep].iter().enumerate() {
            let f = dir.path(&format!("/cfg{n}"));
            fs::write(&f, grub_cfg(m)).unwrap();
            let out = std::process::Command::new("/usr/bin/grub-script-check").arg(&f).output().unwrap();
            assert!(out.status.success(), "{n}: {}\n{}", String::from_utf8_lossy(&out.stderr), grub_cfg(m));
        }
    }
    if Path::new("/bin/sh").is_file() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/snapshot");
        for f in ["etc/grub.d/41_thanksos_snapshots", "usr/share/initramfs-tools/hooks/thanksos-snapshot", "usr/share/initramfs-tools/scripts/local-bottom/thanksos-snapshot-overlay"] {
            let out = std::process::Command::new("/bin/sh").arg("-n").arg(base.join(f)).output().unwrap();
            assert!(out.status.success(), "{f}: {}", String::from_utf8_lossy(&out.stderr));
        }
    }
}
