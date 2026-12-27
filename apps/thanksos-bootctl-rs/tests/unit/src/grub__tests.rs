// Tests moved from src/grub.rs (module `tests`). Compiled only in test builds.
use super::*;

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_string).collect()
}

fn input() -> RouterInput {
    RouterInput {
        esp_uuid: Some("1A2B-3C4D".into()),
        sb_kernels: vec![SbKernel { kver: "7.0.0-48-generic".into() }, SbKernel { kver: "7.0.0-45-generic".into() }],
        sb_thanksos: false,
        cmdline_sb: words("root=UUID=0f0e rootflags=subvol=@ ro quiet loglevel=3"),
        snapshots: vec![SnapshotRoute {
            id: "20261209T140200".into(),
            title: "Before apt upgrade (09.12.2026 14:02) it's fine".into(),
            kver: "7.0.0-45-generic".into(),
            cmdline: words("root=UUID=0f0e rootflags=subvol=@restore/20261209T140200 ro quiet thanksos.snapshot=20261209T140200"),
        }],
        sdboot: true,
        orig: true,
    }
}

fn check(text: &str) {
    match script_check(text) {
        Some(Ok(())) => {}
        Some(Err(e)) => panic!("grub-script-check rejected:\n{text}\n{e}"),
        None => eprintln!("grub-script-check not installed: syntax check skipped"),
    }
}

/// Top-level menu entry ids in order (what GRUB's numeric `default` / `fallback` index).
fn top_ids(t: &str) -> Vec<String> {
    t.lines()
        .filter(|l| l.starts_with("menuentry ") || l.starts_with("submenu "))
        .map(|l| l.split(" --id ").nth(1).unwrap().split(' ').next().unwrap().to_string())
        .collect()
}

/// `(default, fallback)` of the Secure Boot (`true`) or the plain branch.
fn branch(t: &str, secure: bool) -> (String, Vec<String>) {
    let body: &str = if secure { t.split("then\n\tset default=").nth(1).unwrap() } else { t.split("else\n\tset default=").nth(1).unwrap() };
    let ids = top_ids(t);
    let def = body.lines().next().unwrap();
    let fb = body.lines().nth(1).unwrap().trim().trim_start_matches("set fallback=").trim_matches('"');
    let name = |n: &str| n.parse::<usize>().map(|i| ids[i].clone()).unwrap_or_else(|_| n.to_string());
    (name(def), fb.split_whitespace().map(name).collect())
}

#[test]
fn router_sb_on_and_off_paths() {
    let t = render_router(&input()).unwrap();
    check(&t);
    assert!(t.starts_with(ROUTER_HEADER));
    assert_eq!(top_ids(&t), ["sdboot", "generic", "generic-prev", "snapshots", "orig", "fw"]);
    assert_eq!(branch(&t, false), ("sdboot".into(), vec!["generic".into(), "generic-prev".into(), "orig".into(), "fw".into()]));
    assert_eq!(branch(&t, true), ("generic".into(), vec!["generic-prev".into(), "orig".into(), "fw".into()]));
    assert!(t.contains("if [ \"$lockdown\" = \"y\" ]; then set thanksos_sb=y; fi\n"));
    assert!(t.contains("if [ \"$shim_lock\" = \"y\" ]; then set thanksos_sb=y; fi\n"));
    // every load is guarded: a missing file returns to the fallback chain, never to grub>
    assert!(t.contains("\tif [ -f \"($esp)/EFI/systemd/systemd-bootx64.efi\" ]; then\n\t\tchainloader \"($esp)/EFI/systemd/systemd-bootx64.efi\"\n\tfi\n"));
    assert!(t.contains("search --no-floppy --fs-uuid --set=esp 1A2B-3C4D\n"));
    assert!(t.contains("--id generic {\n\tif [ -f \"($esp)/thanksos/7.0.0-48-generic/linux\" ]; then\n\t\tif [ -f \"($esp)/thanksos/7.0.0-48-generic/initrd\" ]; then\n\t\t\tlinux \"($esp)/thanksos/7.0.0-48-generic/linux\" root=UUID=0f0e rootflags=subvol=@ ro quiet loglevel=3\n"));
    for l in t.lines().filter(|l| l.trim_start().starts_with("linux ") || l.trim_start().starts_with("initrd ") || l.trim_start().starts_with("chainloader ") || l.trim_start().starts_with("configfile ")) {
        let indent = l.len() - l.trim_start().len();
        assert!(indent >= 2, "unguarded load: {l}");
    }
    assert!(t.contains("configfile \"($esp)/EFI/debian/grub.cfg.orig\""), "grub-install's menu stays reachable");
    assert!(t.contains("submenu 'Boot previous working snapshot' --id snapshots {"));
    assert!(t.contains("'Before apt upgrade (09.12.2026 14:02) it'\\''s fine'"));
    assert!(t.contains("rootflags=subvol=@restore/20261209T140200"));
    assert!(t.contains("fwsetup"));
    assert!(t.contains("set timeout=0\n"));
    assert!(!t.contains("thanksos.boot="));
    assert_eq!(t, render_router(&input()).unwrap(), "deterministic");
}

#[test]
fn router_without_signed_kernel_never_chainloads_under_secure_boot() {
    let r = RouterInput { sb_kernels: vec![], snapshots: vec![], esp_uuid: None, ..input() };
    let t = render_router(&r).unwrap();
    check(&t);
    assert_eq!(branch(&t, true), ("orig".into(), vec!["fw".into()]), "Secure Boot: grub-install's menu from /boot");
    assert_eq!(branch(&t, false), ("sdboot".into(), vec!["orig".into(), "fw".into()]));
    assert!(!t.contains("--id generic"));
    assert!(!t.contains("search "));
    // nothing signed and no GRUB menu either: show the menu (firmware settings) and wait
    let r = RouterInput { orig: false, ..r };
    let t = render_router(&r).unwrap();
    check(&t);
    assert_eq!(branch(&t, true), ("fw".into(), vec![]));
    assert!(t.contains("\tset timeout_style=menu\n\tset timeout=-1\n"));
}

#[test]
fn router_without_systemd_boot_starts_the_signed_kernel() {
    let r = RouterInput { sdboot: false, ..input() };
    let t = render_router(&r).unwrap();
    check(&t);
    assert!(!t.contains("chainloader"));
    assert_eq!(branch(&t, false), ("generic".into(), vec!["generic-prev".into(), "orig".into(), "fw".into()]));
    let r = RouterInput { sdboot: false, sb_kernels: vec![], snapshots: vec![], ..input() };
    let t = render_router(&r).unwrap();
    assert_eq!(branch(&t, false), ("orig".into(), vec!["fw".into()]));
}

#[test]
fn router_thanksos_secure_boot_kernel_opt_in() {
    let r = RouterInput { sb_kernels: vec![SbKernel { kver: "7.3.8-thanksos2".into() }], sb_thanksos: true, snapshots: vec![], ..input() };
    let t = render_router(&r).unwrap();
    check(&t);
    assert_eq!(branch(&t, true).0, "secure");
    assert!(t.contains("linux \"($esp)/thanksos/7.3.8-thanksos2/linux\""));
}

#[test]
fn router_refuses_injection() {
    let mut r = input();
    r.cmdline_sb.push("x;reboot".into());
    assert!(render_router(&r).is_err());
    let mut r = input();
    r.sb_kernels[0].kver = "7.0}/../x".into();
    assert!(render_router(&r).is_err());
    let mut r = input();
    r.esp_uuid = Some("x y".into());
    assert!(render_router(&r).is_err());
}

#[test]
fn defaults_keys_are_set_in_place() {
    let before = "GRUB_DEFAULT=0\nGRUB_TIMEOUT=5\n#GRUB_GFXPAYLOAD_LINUX=text\nGRUB_CMDLINE_LINUX_DEFAULT=\"quiet\"\nGRUB_TIMEOUT=7\n";
    let after = set_keys(before, &fast_grub_keys(false, 0, false));
    assert_eq!(
        after,
        "GRUB_DEFAULT=0\nGRUB_TIMEOUT=0\nGRUB_GFXPAYLOAD_LINUX=keep\nGRUB_CMDLINE_LINUX_DEFAULT=\"quiet\"\nGRUB_RECORDFAIL_TIMEOUT=5\nGRUB_TIMEOUT_STYLE=hidden\n"
    );
    // dual boot keeps the visible menu
    let dual = set_keys(before, &fast_grub_keys(true, 0, true));
    assert!(dual.contains("GRUB_TIMEOUT=5\n"));
    assert!(!dual.contains("GRUB_TIMEOUT_STYLE"));
    assert!(dual.contains("GRUB_BACKGROUND=/boot/grub/thanksos-3x3.png\n"));
    // idempotent
    assert_eq!(set_keys(&after, &fast_grub_keys(false, 0, false)), after);
}

#[test]
fn shipped_grub_d_router_script_output_is_valid_grub() {
    // the text 01_thanksos_sb_router prints, with a sample id
    let id = "gnulinux-advanced-0f0e>gnulinux-7.0.0-48-generic-advanced-0f0e";
    let t = format!(
        "if [ \"$lockdown\" = \"y\" ]; then set default=\"{id}\"; fi\nif [ \"$shim_lock\" = \"y\" ]; then set default=\"{id}\"; fi\n"
    );
    check(&t);
}
