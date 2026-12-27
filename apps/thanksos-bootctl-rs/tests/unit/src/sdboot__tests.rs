// Tests moved from src/sdboot.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn loader_conf_is_instant_and_locked() {
    let t = render_loader_conf(0, "thanksos-*");
    for l in ["timeout 0", "default thanksos-*", "editor no", "auto-entries no", "console-mode keep", "reboot-on-error yes"] {
        assert!(t.lines().any(|x| x == l), "{l}");
    }
}

#[test]
fn entries_render() {
    let g = Type1 {
        title: "ThanksOS (Canonical kernel 7.0.0-48-generic)".into(),
        sort_key: "thanksos-z-generic".into(),
        version: "7.0.0-48-generic".into(),
        payload: Payload::Kernel { linux: "/thanksos/7.0.0-48-generic/linux".into(), initrd: "/thanksos/7.0.0-48-generic/initrd".into() },
        options: vec!["root=UUID=x".into(), "quiet".into()],
    };
    let t = render_entry(&g);
    assert!(t.contains("\nlinux      /thanksos/7.0.0-48-generic/linux\n"));
    assert!(t.contains("\noptions    root=UUID=x quiet\n"));
    assert_eq!(entry_field(&t, "sort-key").as_deref(), Some("thanksos-z-generic"));
    let u = Type1 { payload: Payload::Uki("/EFI/Linux/thanksos-7.3.8-thanksos2.efi".into()), title: "a\nb".into(), ..g };
    let t = render_entry(&u);
    assert!(t.contains("\nuki        /EFI/Linux/thanksos-7.3.8-thanksos2.efi\n"));
    assert!(t.contains("title      ab\n"), "control characters stripped");
}

#[test]
fn snapshot_record_round_trip_and_cmdline() {
    let s = Snapshot {
        id: "20261209T140200".into(),
        title: "Before apt upgrade".into(),
        subvol: "@restore/20261209T140200".into(),
        kver: "7.3.8-thanksos2".into(),
        sb_kver: Some("7.0.0-48-generic".into()),
    };
    assert_eq!(Snapshot::parse(&s.render()).unwrap(), s);
    let base: Vec<String> = "root=UUID=0f rootflags=subvol=@ ro quiet thanksos.boot=lean".split(' ').map(String::from).collect();
    assert_eq!(
        s.cmdline(&base),
        ["root=UUID=0f", "rootflags=subvol=@restore/20261209T140200", "ro", "quiet", "thanksos.snapshot=20261209T140200"]
    );
    assert!(Snapshot::parse("id=x\nsubvol=../etc\nkver=1").is_err());
    assert!(Snapshot::parse("id=a b\nsubvol=@\nkver=1").is_err());
    assert!(valid_subvol("@restore/1"));
    assert!(!valid_subvol("@restore/../@"));
    assert!(!valid_subvol("/abs"));
}
