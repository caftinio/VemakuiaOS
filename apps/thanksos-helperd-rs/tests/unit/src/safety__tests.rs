// Tests moved from src/safety.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::error::Kind;
use crate::testing::{fake_pc, temp_root, DISK_PCI, GPU, NIC, USB_KBD, USB_STICK};

#[test]
fn package_names() {
    for ok in ["bash", "libc6:amd64", "g++", "0ad", "python3.14-venv"] {
        assert!(check_package(ok).is_ok(), "{ok}");
    }
    for no in ["", "a", "-y", "--purge", "Bash", "a b", "a;b", "../x", "x:", "x:amd/64", "a/b"] {
        assert!(check_package(no).is_err(), "{no}");
    }
}

#[test]
fn sysctl_and_grub_keys() {
    assert!(check_sysctl_key("kernel.kexec_load_disabled").is_ok());
    for no in ["", "kernel", "kernel..x", "../kernel.x", "kernel/x.y", "a.b c", "a.b=1"] {
        assert!(check_sysctl_key(no).is_err(), "{no}");
    }
    assert!(check_grub("GRUB_DEFAULT", "gnulinux-advanced-1234>gnulinux-5678").is_ok());
    assert!(check_grub("GRUB_CMDLINE_LINUX", "quiet").is_err());
    for no in ["", "$(id)", "`id`", "a\"b", "a'b", "a\\b", "a\nGRUB_X=1", "!!"] {
        assert!(check_grub("GRUB_DEFAULT", no).is_err(), "{no}");
    }
}

#[test]
fn hostnames() {
    for ok in ["pc", "my-pc-2", "a", &"x".repeat(63)] {
        assert!(check_hostname(ok).is_ok(), "{ok}");
    }
    for no in ["", "-a", "a-", "123", "a.b", "a b", "a\nb", "a/b", &"x".repeat(64)] {
        assert!(check_hostname(no).is_err(), "{no}");
    }
}

#[test]
fn environment_names_values_and_risks() {
    assert!(check_env_name("MY_VAR2").is_ok());
    for no in ["", "2A", "A-B", "A=B", "A\nB", "A B"] {
        assert!(check_env_name(no).is_err(), "{no}");
    }
    assert!(check_env_value("A", "/opt/x:/y z").is_ok());
    for no in ["$HOME", "a\"b", "a'b", "a\\b", "a`b", "a\nLD_PRELOAD=/x"] {
        assert!(check_env_value("A", no).is_err(), "{no}");
    }
    assert!(env_risk("LD_PRELOAD", Some("/x.so")).is_some());
    assert!(env_risk("XDG_DATA_DIRS", Some("/x")).is_some());
    assert!(env_risk("PATH", None).is_some());
    assert!(env_risk("PATH", Some("/usr/bin:/bin:/opt/x")).is_none());
    for no in ["/opt/x:/usr/bin:/bin", "/usr/bin", "/usr/bin:/bin:", "/usr/bin:/bin:rel"] {
        assert!(env_risk("PATH", Some(no)).is_some(), "{no}");
    }
    for risky_var in ["EDITOR", "VISUAL", "PAGER", "JAVA_HOME"] {
        assert!(env_risk(risky_var, Some("/tmp/x")).is_some(), "{risky_var}");
        assert!(!env_is_plain(risky_var), "{risky_var}");
    }
    assert!(env_risk("TZ", Some("UTC")).is_none());
    assert!(env_is_plain("LANG") && env_is_plain("LC_ALL") && env_is_plain("TZ"));
    assert!(!env_is_plain("LC_") && !env_is_plain("MY_VAR") && !env_is_plain("LD_PRELOAD"));
}

#[test]
fn firewall_fields() {
    assert_eq!(check_ports("80, 443", "tcp").unwrap(), "80,443");
    assert_eq!(check_ports("6000-6010", "udp").unwrap(), "6000:6010");
    assert_eq!(check_ports("any", "any").unwrap(), "");
    assert_eq!(check_ports("53", "any").unwrap(), "53");
    for (p, proto) in [
        ("0", "tcp"), ("65536", "tcp"), ("+80", "tcp"), ("80;x", "tcp"), ("10:5", "tcp"),
        ("80,", "tcp"), ("80,443", "any"), ("1:2", "any"), ("22 to any", "tcp"),
    ] {
        assert!(check_ports(p, proto).is_err(), "{p}");
    }
    assert_eq!(check_address("10.1.2.3/8").unwrap().as_deref(), Some("10.0.0.0/8"));
    assert_eq!(check_address("10.1.2.3/32").unwrap().as_deref(), Some("10.1.2.3"));
    assert_eq!(check_address("fe80::1/64").unwrap().as_deref(), Some("fe80::/64"));
    assert_eq!(check_address("0.0.0.0/0").unwrap(), None);
    assert_eq!(check_address("::/0").unwrap(), None);
    assert_eq!(check_address_preserve_zero("0.0.0.0/0").unwrap().as_deref(), Some("0.0.0.0/0"));
    assert_eq!(check_address_preserve_zero("::/0").unwrap().as_deref(), Some("::/0"));
    assert_eq!(check_address_preserve_zero("any").unwrap(), None);
    for no in ["host.example", "10.0.0.1/33", "10.0.0.1/-1", "1.2.3", "10.0.0.1 port 22", "-f"] {
        assert!(check_address(no).is_err(), "{no}");
    }
    assert!(check_iface("enp1s0").is_ok());
    assert_eq!(check_iface_wildcard("abcdefghijklmn*").unwrap(), ("abcdefghijklmn", true));
    assert_eq!(check_iface_wildcard("abcdefghijklmn+").unwrap(), ("abcdefghijklmn", true));
    assert_eq!(check_iface_wildcard("abcdefghijklmno").unwrap(), ("abcdefghijklmno", false));
    assert!(check_iface_wildcard("abcdefghijklmno*").is_err(), "15-char base + wildcard exceeds IFNAMSIZ");
    assert!(check_iface_wildcard("abcdefghijklmno+").is_err(), "15-char base + wildcard exceeds IFNAMSIZ");
    assert!(check_iface_wildcard("*").is_err());
    assert!(check_iface_wildcard("+").is_err());
    for no in ["", "any", "ON", "-x", "a b", "eth0;x", "abcdefghijklmnop"] {
        assert!(check_iface(no).is_err(), "{no}");
    }
    assert!(check_rule_name("Web server (LAN)").is_ok());
    for no in ["", " ", "-force", "a'b", "a\nb", " x"] {
        assert!(check_rule_name(no).is_err(), "{no}");
    }
}

#[test]
fn backup_names_are_never_paths() {
    assert!(check_backup_name("1790000000-001").is_ok());
    for no in ["", "..", "../../etc", "a", "1/2"] {
        assert!(check_backup_name(no).is_err(), "{no}");
    }
}

#[test]
fn device_paths_cannot_traverse_or_escape() {
    let r = fake_pc("devpath");
    let cfg = r.config();
    assert_eq!(device_path(&cfg, NIC).unwrap(), NIC);
    assert_eq!(device_path(&cfg, &format!("/sys{NIC}")).unwrap(), NIC);
    for no in [
        "", "/", "/devices", "/devices/../../etc", "/devices/pci0000:00/../../../etc",
        "/devices/./x", "/devices//x", "/etc/passwd", "/sys/kernel", "devices/x",
        "/devices/pci0000:00/none", "/devices/a b", "/devices/a\nb", "/devices/a*",
    ] {
        assert_eq!(device_path(&cfg, no).unwrap_err().kind, Kind::Invalid, "{no}");
    }
    // A link below /sys/devices that leads elsewhere.
    r.write("/outside/uevent", "");
    r.link("/sys/devices/pci0000:00/escape", r.path("/outside").to_str().unwrap());
    assert!(device_path(&cfg, "/devices/pci0000:00/escape").is_err());
    r.write("/sys/kernel/thing/uevent", "");
    r.link("/sys/devices/pci0000:00/escape2", "../../kernel/thing");
    assert!(device_path(&cfg, "/devices/pci0000:00/escape2").is_err());
    // A plain folder is not a device.
    r.write(&format!("/sys{NIC}/power/control"), "on");
    assert!(device_path(&cfg, &format!("{NIC}/power")).is_err());
}

#[test]
fn hard_blocks_protect_screen_and_system_drive() {
    let r = fake_pc("blocks");
    let cfg = r.config();
    for dev in [GPU, DISK_PCI, "/devices/pci0000:00/0000:00:01.0"] {
        assert_eq!(hard_block(&cfg, dev).unwrap_err().kind, Kind::Blocked, "{dev}");
    }
    for dev in [NIC, USB_STICK, USB_KBD] {
        assert!(hard_block(&cfg, dev).is_ok(), "{dev}");
    }
    assert!(hard_block(&cfg, "/devices/virtual/block/dm-0").is_err());
}

#[test]
fn encrypted_system_drive_is_followed_to_the_hardware() {
    let r = fake_pc("luks");
    r.use_mapper_root();
    let cfg = r.config();
    let e = hard_block(&cfg, DISK_PCI).unwrap_err();
    assert!(e.message.contains("it holds /"), "{e}");
    assert!(hard_block(&cfg, USB_STICK).is_ok());
}

#[test]
fn autofs_efi_and_by_uuid_mounts_are_protected_and_fail_closed() {
    let r = fake_pc("autofs-efi");
    let stick = format!("{USB_STICK}/block/sdb");
    r.write(&format!("/sys{stick}/sdb1/uevent"), "");
    r.link("/sys/class/block/sdb1", r.path(&format!("/sys{stick}/sdb1")).to_str().unwrap());
    r.link("/dev/disk/by-uuid/EFI-AUTO", "../../sdb1");
    // /efi mounted via autofs (x-systemd.automount) backed by UUID=EFI-AUTO in /etc/fstab.
    let mi = r.read("/proc/1/mountinfo");
    r.write(
        "/proc/1/mountinfo",
        &format!("{mi}99 1 0:55 / /efi rw - autofs systemd-1 rw\n"),
    );
    r.write("/etc/fstab", "UUID=\"EFI-AUTO\" /efi vfat defaults,x-systemd.automount 0 0\n");
    let e = hard_block(&r.config(), USB_STICK).unwrap_err();
    assert!(e.message.contains("/efi"), "{e}");

    // If autofs backing device cannot be resolved, fail closed (block disabling even NIC).
    r.write("/etc/fstab", "UUID=MISSING-EFI /efi vfat defaults,x-systemd.automount 0 0\n");
    assert_eq!(hard_block(&r.config(), NIC).unwrap_err().kind, Kind::Blocked);

    // /dev/disk/by-uuid/... directly in mountinfo canonicalizes to hardware.
    r.write("/etc/fstab", "");
    r.write(
        "/proc/1/mountinfo",
        &format!("{mi}99 1 0:99 / /opt rw - ext4 /dev/disk/by-uuid/EFI-AUTO rw\n"),
    );
    let e2 = hard_block(&r.config(), USB_STICK).unwrap_err();
    assert!(e2.message.contains("/opt"), "{e2}");
}

#[test]
fn unknown_system_drive_blocks_everything() {
    let r = fake_pc("unknown");
    r.write("/proc/1/mountinfo", "1 0 0:30 / / rw - overlay overlay rw\n");
    assert_eq!(hard_block(&r.config(), NIC).unwrap_err().kind, Kind::Blocked);
    r.write("/proc/1/mountinfo", "");
    assert!(hard_block(&r.config(), NIC).is_err());
    let empty = temp_root("nomounts");
    assert!(critical_devices(&empty.config()).is_err());
}

#[test]
fn mount_points_are_unescaped() {
    assert_eq!(unescape("/media/My\\040Disk"), "/media/My Disk");
    assert_eq!(unescape("/a\\b"), "/a\\b");
}

/// Hostile text of every kind: each check answers (mostly "no"), none panics.
#[test]
fn hostile_inputs_never_panic() {
    let r = crate::testing::temp_root("safety-hostile");
    let cfg = r.config();
    let long = "a".repeat(70_000);
    let samples = [
        "", " ", "-", ":", "/", "..", "../../etc/shadow", "\0", "\u{0}", "a\nb", "é", "\u{202e}x",
        "\u{feff}", "💥", "-rf", "$(id)", "`id`", "a;b", "a|b", "--", "::", "/::/", "0", "65536", "1-",
        "-1", "99999999999999999999", "1:0", "a/b/../c", "/sys/devices/../../etc", long.as_str(),
    ];
    for s in samples {
        let _ = check_package(s);
        let _ = check_sysctl_key(s);
        let _ = check_grub("GRUB_TIMEOUT", s);
        let _ = check_hostname(s);
        let _ = check_env_name(s);
        let _ = check_env_value("X", s);
        let _ = env_risk(s, Some(s));
        let _ = check_protocol(s);
        let _ = check_ports(s, "tcp");
        let _ = check_address(s);
        let _ = check_iface(s);
        let _ = check_rule_name(s);
        let _ = check_note(s, "note", 10);
        let _ = check_backup_name(s);
        let _ = device_path(&cfg, s);
    }
    // Shell and path syntax is refused where a value reaches a sourced file or a path.
    for s in ["$(id)", "`id`", "a\nb"] {
        assert!(check_grub("GRUB_TIMEOUT", s).is_err() && check_env_value("X", s).is_err());
    }
    for s in ["/devices/../../etc", "/sys/devices/a/../../x", "/devices/a\nb"] {
        assert!(device_path(&cfg, s).is_err());
    }
    assert!(check_package(&long).is_err() && check_hostname(&long).is_err());
}
