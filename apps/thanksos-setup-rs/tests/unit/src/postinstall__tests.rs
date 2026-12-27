// Tests moved from src/postinstall.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::plan::tests::plan;
use crate::plan::TargetMode;
use crate::testutil::TempDir;

fn region(l: &str, x: Option<&str>) -> RegionConfig {
    RegionConfig {
        locale: "uk_UA.UTF-8".into(),
        timezone: "Europe/Kyiv".into(),
        kb_layout: l.into(),
        kb_extra: x.map(Into::into),
        kb_switch: crate::plan::default_kb_switch(),
    }
}

#[test]
fn btrfs_subvols_follow_the_shared_layout() {
    assert_eq!(BTRFS_SUBVOLS.len(), BTRFS_LAYOUT.len());
    for (a, b) in BTRFS_SUBVOLS.iter().zip(BTRFS_LAYOUT) {
        assert_eq!((a.0, a.1), (b.name, b.mount));
    }
    let v: serde_json::Value = serde_json::from_str(&restore_settings()).unwrap();
    assert_eq!((&v["enabled"], &v["keep_identity"], &v["rate_minutes"]), (&serde_json::json!(true), &serde_json::json!(true), &serde_json::json!(0)));
}

#[test]
fn fstab_btrfs_subvolumes() {
    let s = fstab(&FstabSpec {
        root_uuid: "R".into(),
        root_fstype: "btrfs".into(),
        btrfs_subvols: true,
        boot_uuid: Some("BOOT-EXT4".into()),
        efi_uuid: Some("ABCD-1234".into()),
        home: None,
    });
    assert!(s.contains("UUID=R\t/\tbtrfs\tdefaults,noatime,compress=zstd:1,subvol=@\t0\t0\n"));
    assert!(s.contains("UUID=R\t/home\tbtrfs\tdefaults,noatime,compress=zstd:1,subvol=@home\t0\t0\n"));
    assert!(s.contains("UUID=R\t/var/log\tbtrfs\tdefaults,noatime,compress=zstd:1,subvol=@var_log\t0\t0\n"));
    assert!(s.contains("UUID=R\t/var/cache\tbtrfs\tdefaults,noatime,compress=zstd:1,subvol=@var_cache\t0\t0\n"));
    assert!(s.contains("UUID=R\t/.snapshots\tbtrfs\tdefaults,noatime,compress=zstd:1,subvol=@snapshots,nosuid,nodev,noexec\t0\t0\n"));
    assert!(!s.contains("subvolid"));
    assert_eq!(s.lines().filter(|l| l.contains("\tbtrfs\t")).count(), 5);
    assert!(s.contains("UUID=BOOT-EXT4\t/boot\text4\tdefaults\t0\t2\n"));
    assert!(s.contains("UUID=ABCD-1234\t/boot/efi\tvfat\tumask=0077,nofail\t0\t2\n"));
    assert!(!s.contains("automount"), "grub-install needs a real mount of /boot/efi");
    assert!(!s.contains("subvolid"), "subvolumes by name only");
    assert!(!s.contains("swap\t"), "no swap line (zram)");
}

#[test]
fn fstab_ext4_bios_and_home() {
    let s = fstab(&FstabSpec {
        root_uuid: "R4".into(),
        root_fstype: "ext4".into(),
        btrfs_subvols: false,
        boot_uuid: None,
        efi_uuid: None,
        home: Some(("H".into(), "ext4".into())),
    });
    assert!(s.contains("UUID=R4\t/\text4\tdefaults,noatime,errors=remount-ro\t0\t1\n"));
    assert!(s.contains("UUID=H\t/home\text4\tdefaults,noatime\t0\t2\n"));
    assert!(!s.contains("/boot/efi"));
    // btrfs root + separate home: no @home line
    let s = fstab(&FstabSpec {
        root_uuid: "R".into(),
        root_fstype: "btrfs".into(),
        btrfs_subvols: true,
        boot_uuid: None,
        efi_uuid: None,
        home: Some(("H".into(), "btrfs".into())),
    });
    assert!(!s.contains("subvol=@home"));
    assert!(s.contains("UUID=H\t/home\tbtrfs\tdefaults,noatime,compress=zstd:1\t0\t0"));
    // kept btrfs without our layout
    let s = fstab(&FstabSpec { root_uuid: "K".into(), root_fstype: "btrfs".into(), btrfs_subvols: false, boot_uuid: None, efi_uuid: None, home: None });
    assert!(s.contains("UUID=K\t/\tbtrfs\tdefaults,noatime,compress=zstd:1\t0\t0") && !s.contains("subvol="));
}

#[test]
fn identity_files() {
    assert_eq!(hostname_file("anna-pc"), "anna-pc\n");
    let h = hosts_file("anna-pc");
    assert!(h.starts_with("127.0.0.1\tlocalhost\n127.0.1.1\tanna-pc\n"));
    assert!(h.contains("::1\tlocalhost ip6-localhost ip6-loopback"));
    assert_eq!(default_locale("uk_UA.UTF-8"), "LANG=uk_UA.UTF-8\n");
    assert_eq!(timezone_file("Europe/Kyiv"), "Europe/Kyiv\n");
    assert_eq!(localtime_target("Europe/Kyiv"), "/usr/share/zoneinfo/Europe/Kyiv");
}

#[test]
fn locale_gen() {
    let src = "# header\n# de_DE.UTF-8 UTF-8\n# en_US.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\n# en_US ISO-8859-1\n";
    let out = update_locale_gen(src, &["de_DE.UTF-8"]);
    assert!(out.starts_with("# header\nde_DE.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\n# en_US ISO-8859-1\n"), "{out}");
    assert_eq!(out.matches("en_US.UTF-8 UTF-8").count(), 1, "no duplicate");
    assert!(out.ends_with("uk_UA.UTF-8 UTF-8\n"), "missing ones appended");
    let out = update_locale_gen("", &["fr_FR.UTF-8"]);
    assert_eq!(out, "en_US.UTF-8 UTF-8\nuk_UA.UTF-8 UTF-8\nfr_FR.UTF-8 UTF-8\n");
}

#[test]
fn keyboard_files() {
    let k = default_keyboard(&region("us", Some("ua")));
    // default switch: Ctrl+Shift on release, done by the session: never a grp: option
    assert!(k.contains("XKBMODEL=\"pc105\"\nXKBLAYOUT=\"us,ua\"\nXKBVARIANT=\"\"\nXKBOPTIONS=\"\"\n"), "{k}");
    assert!(!k.contains("grp:"), "{k}");
    assert!(k.contains("BACKSPACE=\"guess\""));
    let k = default_keyboard(&region("us", None));
    assert!(k.contains("XKBLAYOUT=\"us\"\nXKBVARIANT=\"\"\nXKBOPTIONS=\"\"\n"));
    let k = default_keyboard(&region("us", Some("ua(winkeys)")));
    assert!(k.contains("XKBLAYOUT=\"us,ua\"\nXKBVARIANT=\",winkeys\""));
    let x = xorg_keyboard_conf(&region("us", Some("ua")));
    assert!(x.contains("Option \"XkbLayout\" \"us,ua\""));
    assert!(!x.contains("XkbOptions") && !x.contains("grp:"), "release switch: no XKB group option: {x}");
    let mut alt = region("us", Some("ua"));
    alt.kb_switch = "alt_shift_release".into();
    assert!(!default_keyboard(&alt).contains("grp:"));
    let mut win = region("us", Some("ua"));
    win.kb_switch = "grp:win_space_toggle".into();
    assert!(default_keyboard(&win).contains("XKBOPTIONS=\"grp:win_space_toggle\""));
    assert!(xorg_keyboard_conf(&win).contains("Option \"XkbOptions\" \"grp:win_space_toggle\""));
    let mut none = region("us", Some("ua"));
    none.kb_switch = String::new();
    assert!(!default_keyboard(&none).contains("grp:"));
    assert!(!x.contains("XkbVariant"), "no empty XkbVariant line");
    let x = xorg_keyboard_conf(&region("de", Some("de")));
    assert!(x.contains("\"de\"") && !x.contains("grp:"), "same layout twice is one layout");
    assert_eq!(split_layout("ua(phonetic)"), ("ua", "phonetic"));
}

#[ignore = "locale pack cut"]
#[test]
fn user_home_files_session_keyboard_and_look() {
    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.region.kb_extra = Some("ua(winkeys)".into());
    let files = user_home_files(&p);
    // Live TextEngine and new accounts inherit the same AA default. Leave
    // both preference files alone so a kept home retains its own choice.
    assert!(thanksos_common_rs::theme::DEFAULT_FONT_SMOOTHING.is_smooth());
    assert!(!files.iter().any(|(path, _)| path.ends_with("fonts.json") || path.ends_with("fonts.conf")));
    assert_eq!(files.len(), 2, "keyboard + locale.json");
    let (rel, kb) = &files[0];
    assert_eq!(rel, ".config/thanksos/session/keyboard.json");
    let (loc_rel, loc_json) = &files[1];
    assert_eq!(loc_rel, ".config/thanksos/locale.json");
    let loc_v: serde_json::Value = serde_json::from_str(loc_json).unwrap();
    assert_eq!(loc_v["locale"], "uk");
    let v: serde_json::Value = serde_json::from_str(kb).unwrap();
    assert_eq!(v["layouts"], serde_json::json!(["us", "ua"]));
    assert_eq!(v["variants"], serde_json::json!(["", "winkeys"]));
    assert_eq!(v["switch"], "ctrl_shift_release");
    p.oobe = crate::plan::OobeConfig {
        scale: Some(2.0),
        theme: "light".into(),
        ui_style: "modern".into(),
        apply_live_display: true,
        monitors: vec![
            crate::plan::MonitorMode { output: "eDP-1".into(), w: 3840, h: 2160, rate: 59.997, x: 0, y: 0, primary: false, mm_w: 344, mm_h: 194 },
            crate::plan::MonitorMode { output: "HDMI-A-0".into(), w: 1920, h: 1080, rate: 144.0, x: 3840, y: 0, primary: true, mm_w: 0, mm_h: 0 },
        ],
    };
    let files = user_home_files(&p);
    let get = |n: &str| -> serde_json::Value {
        serde_json::from_str(&files.iter().find(|f| f.0.ends_with(n)).unwrap_or_else(|| panic!("no {n}")).1).unwrap()
    };
    assert_eq!(get("shell/scale.json")["scale"], 2.0);
    let t = get("shell/theme.json");
    assert_eq!((t["apps"].as_str(), t["shell"].as_str(), t["ui_style"].as_str(), t["accent"].as_str()), (Some("light"), Some("light"), Some("modern"), Some(thanksos_common_rs::theme::DEFAULT_ACCENT)));
    let d = get("settings/display-mode.json");
    assert_eq!(d["backend"], "xrandr");
    assert_eq!(d["output"], "HDMI-A-0", "the primary monitor at the top level");
    assert_eq!(d["rate"], 144.0);
    assert_eq!(d["global_scale"], 2.0);
    assert_eq!(d["monitors"][0]["rate"], 60.0, "rounded to 2 decimals");
    assert_eq!(d["monitors"][0]["primary"], false);
    assert_eq!(d["monitors"][1]["primary"], true);
    assert_eq!(d["monitors"][1]["x"], 3840);
    p.oobe.apply_live_display = false;
    p.oobe.theme.clear();
    let files = user_home_files(&p);
    assert!(!files.iter().any(|f| f.0.contains("display-mode")));
    let t: serde_json::Value = serde_json::from_str(&files.iter().find(|f| f.0.ends_with("theme.json")).unwrap().1).unwrap();
    assert!(t.get("apps").is_none() && t["ui_style"] == "modern");

    p.oobe.theme = "dark".into();
    p.oobe.ui_style = "modern".into();
    let files = user_home_files(&p);
    let get_obs = |n: &str| -> serde_json::Value {
        serde_json::from_str(&files.iter().find(|f| f.0.ends_with(n)).unwrap_or_else(|| panic!("no {n}")).1).unwrap()
    };
    let th = get_obs("shell/theme.json");
    assert_eq!(th["active_preset"], "thanksos-obsidian");
    assert_eq!(th["apps"], "dark");
    assert_eq!(th["shell"], "dark");
    assert_eq!(th["ui_style"], "modern");
    assert_eq!(th["modern_palette"], "oled_obsidian");
    assert_eq!(th["accent"], "#0063b1");
    assert_eq!(th["glass_enabled"], true);
    assert_eq!(th["glass_strength"], "balanced");
    assert_eq!(th["glass_live_wallpaper"], "live_144hz");
    assert_eq!(th["window_shadows"], false);
    let dk = get_obs("desktop/config.json");
    assert_eq!(dk["wallpaper"]["mode"], "color");
    assert_eq!(dk["wallpaper"]["color"], "#0063b1");
    assert_eq!(dk["wallpaper"]["live"], "off");
    assert_eq!(dk["wallpaper_hue_shift"], "off");
    let tb = get_obs("taskbar/config.json");
    assert_eq!(tb["style"], "classic");
    assert_eq!(tb["alignment"], "center");
    assert_eq!(tb["size"], "normal");
    assert_eq!(tb["tasks"]["indicator"], "classic");
    assert_eq!(tb["colors"]["background"], "#000000");
    assert_eq!(tb["colors"]["text"], "#f0f4fa");

    assert_eq!(passwd_ids("root:x:0:0::/root:/bin/bash\nanna:x:1000:1001:Anna:/home/anna:/bin/bash\n", "anna"), Some((1000, 1001)));
    assert_eq!(passwd_ids("annab:x:1:1::/:/bin/sh\n", "anna"), None);
}

#[test]
fn lightdm() {
    let fresh = lightdm_conf(None, GREETER, Some("anna"));
    assert!(fresh.contains("[SeatDefaults]\ngreeter-session=thanksos-greeter\nuser-session=thanksos\nautologin-user=anna\nautologin-user-timeout=0\nautologin-session=thanksos\n"), "{fresh}");
    let no = lightdm_conf(None, GREETER, None);
    assert!(no.contains("autologin-user=\n"), "disabled autologin must write explicit empty override: {no}");
    assert!(!no.contains("autologin-session"), "{no}");
    let existing = "[LightDM]\nx=1\n\n[Seat:*]\n#autologin-user=\ngreeter-session=old\nautologin-user=live\nother=keep\n\n[XDMCPServer]\nenabled=false\n";
    let out = lightdm_conf(Some(existing), "lightdm-gtk-greeter", Some("anna"));
    assert!(out.contains("[LightDM]\nx=1\n"));
    assert!(out.contains("greeter-session=lightdm-gtk-greeter"));
    assert!(!out.contains("autologin-user=live"));
    assert_eq!(out.matches("autologin-user=anna").count(), 1);
    assert!(out.contains("[SeatDefaults]\nautologin-user=anna\nautologin-user-timeout=0\nautologin-session=thanksos\n"), "{out}");
    assert!(out.contains("other=keep"));
    assert!(out.contains("[XDMCPServer]\nenabled=false"));
    let sec = out.split("[XDMCPServer]").next().unwrap();
    assert!(sec.contains("user-session=thanksos"), "missing keys land in [Seat:*]");
    assert!(!sec.contains("autologin-user=anna"), "autologin must live under [SeatDefaults], not [Seat:*]");
    let off = lightdm_conf(Some(&out), GREETER, None);
    assert!(off.contains("\nautologin-user=\n"), "disabled autologin writes explicit empty autologin-user=: {off}");
    assert!(!off.contains("autologin-user=anna") && !off.contains("autologin-session"), "{off}");
    assert!(off.contains("#autologin-user="), "comments are kept");
}

#[test]
fn grub_default() {
    let stock = "# If you change this file...\nGRUB_DEFAULT=0\nGRUB_TIMEOUT_STYLE=hidden\nGRUB_TIMEOUT=0\n\
                  GRUB_DISTRIBUTOR=`( . /etc/os-release; echo ${NAME:-Base} ) 2>/dev/null || echo Base`\n\
                  GRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash mitigations=off\"\nGRUB_CMDLINE_LINUX=\"\"\n#GRUB_DISABLE_OS_PROBER=false\n";
    let out = update_grub_default(stock);
    assert!(out.contains("GRUB_DISTRIBUTOR=\"ThanksOS\"\n"));
    assert!(!out.contains("os-release"));
    assert!(out.contains("GRUB_DISABLE_OS_PROBER=false\n") && !out.contains("#GRUB_DISABLE_OS_PROBER"));
    assert!(out.contains("GRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"\n"), "{out}");
    assert!(out.contains("GRUB_TIMEOUT=0\n"), "existing values are kept");
    assert!(out.contains("GRUB_DISABLE_RECOVERY=false") && out.contains("GRUB_TERMINAL_OUTPUT=\"console\""));
    assert_eq!(out.matches("GRUB_DEFAULT=").count(), 1);
    assert_eq!(update_grub_default(&out), out, "idempotent");
    let empty = update_grub_default("");
    assert!(empty.contains("GRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"") && empty.contains("GRUB_TIMEOUT=5"));
    assert_eq!(strip_mitigations_off("export GRUB_CMDLINE_LINUX='mitigations=off a'"), "export GRUB_CMDLINE_LINUX='a'");
    assert_eq!(strip_mitigations_off("X=\"mitigations=off\""), "X=\"mitigations=off\"");
    let dual = update_grub_default_with(stock, true);
    assert!(dual.contains("GRUB_TIMEOUT_STYLE=menu\n"), "{dual}");
    assert!(dual.contains("GRUB_TIMEOUT=5\n"), "{dual}");
    assert!(!dual.contains("GRUB_TIMEOUT_STYLE=hidden"));
    let dual_empty = update_grub_default_with("", true);
    assert!(dual_empty.contains("GRUB_TIMEOUT_STYLE=menu\n"));
    assert_eq!(dual_empty.matches("GRUB_TIMEOUT=").count(), 1);
}

#[test]
fn efi_helpers() {
    let csv = bootx64_csv();
    assert_eq!(&csv[..4], &[0xFF, 0xFE, b's', 0]);
    let back: Vec<u16> = csv[2..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(String::from_utf16(&back).unwrap(), "shimx64.efi,ThanksOS,,This is the boot entry for ThanksOS\n");
    let ebm = "BootCurrent: 0001\nBootOrder: 0003,0001,0000\n\
        Boot0000* Other Boot Manager\tHD(1,GPT,1111aaaa-0000-0000-0000-000000000000,0x800,0x82000)/File(\\EFI\\Other\\boot.efi)\n\
        Boot0001* debian\tHD(1,GPT,2222BBBB-0000-0000-0000-000000000000,0x800,0x100000)/File(\\EFI\\debian\\shimx64.efi)\n\
        Boot0003* ThanksOS\tHD(1,GPT,2222bbbb-0000-0000-0000-000000000000,0x800,0x100000)/File(\\EFI\\debian\\grubx64.efi)\n\
        Boot0004* debian\tHD(2,GPT,3333cccc-0000-0000-0000-000000000000,0x800,0x100000)/File(\\EFI\\debian\\shimx64.efi)\n\
        Boot0005* USB\tPciRoot(0x0)\n";
    assert_eq!(efibootmgr_our_entries(ebm, "2222bbbb-0000-0000-0000-000000000000", 1), ["0001", "0003"]);
    let mbr = "Boot0007* debian\tHD(1,MBR,0x00abcdef,0x800,0x100000)/File(\\EFI\\debian\\shimx64.efi)\n\
               Boot0008* debian\tHD(2,MBR,0xabcdef,0x800,0x100000)/File(\\EFI\\debian\\shimx64.efi)\n";
    assert_eq!(efibootmgr_our_entries(mbr, "00abcdef-01", 1), ["0007"]);
    let stub = "search.fs_uuid 0f3a1e2b-1111-2222-3333-444455556666 root hd0,gpt2\nset prefix=($root)'/@/boot/grub'\nconfigfile $prefix/grub.cfg\n";
    assert_eq!(grub_stub_fs_ids(stub), ["0f3a1e2b-1111-2222-3333-444455556666"]);
    assert_eq!(grub_stub_fs_ids("search --fs-uuid --set=root ABCD-1234\n"), ["abcd-1234"]);
    assert!(grub_stub_fs_ids("configfile /x\n").is_empty());
}

#[test]
fn packages_and_live_cleanup() {
    let status = "Package: live-boot\nStatus: install ok installed\n\nPackage: live-config\nStatus: install ok installed\n\nPackage: live-config-systemd\nStatus: install ok installed\n\nPackage: thanksos-live\nStatus: install ok installed\n\n\
                  Package: gone\nStatus: deinstall ok config-files\n\nPackage: thanksos-setup\nStatus: install ok installed\n";
    let inst = parse_dpkg_installed(status);
    assert!(inst.contains("live-boot") && inst.contains("thanksos-live") && !inst.contains("gone"));
    let list = "live-boot\nthanksos-live\n# comment\nlib-only-live:amd64\ngone\n";
    assert_eq!(live_removal_packages(Some(list), &inst), ["live-boot", "thanksos-live", "thanksos-setup"]);
    assert_eq!(live_removal_packages(None, &inst), ["live-boot", "live-config", "live-config-systemd", "thanksos-live", "thanksos-setup"]);
    assert!(live_removal_packages(Some("x; rm -rf /\n"), &inst).iter().all(|p| inst.contains(p)));
    let files = live_removal_files(Some("/usr/share/thanksos-live\nrelative\n/\n/a/../etc\n/etc/xdg/autostart/x.desktop\n"));
    assert_eq!(files, ["/usr/share/thanksos-live", "/etc/xdg/autostart/x.desktop"]);
    assert_eq!(live_removal_files(None).len(), FALLBACK_LIVE_FILES.len());
}

#[test]
fn clock_helpers() {
    assert_eq!(adjtime_local(None), "0.0 0 0.0\n0\nLOCAL\n");
    assert_eq!(adjtime_local(Some("1.5 1700000000 0.0\n1700000000\nUTC\n")), "1.5 1700000000 0.0\n1700000000\nLOCAL\n");
    assert_eq!(adjtime_local(Some("junk!\nx\n")), "0.0 0 0.0\n0\nLOCAL\n");
    let e = crate::probe::parse_os_prober("/dev/sda1@/efi/x.efi:Other System:Other:efi\n/dev/sdb2:Linux X:LX:linux\n");
    assert_eq!(local_rtc_systems(&e), ["/dev/sda1 (Other System)"]);
}

#[test]
fn gpu_decision() {
    let pats = nvidia_modaliases(
        "Package: nvidia-driver-580\nStatus: install ok installed\nModaliases: nvidia(pci:v000010DEd00002684sv*sd*bc03sc*i*, pci:v000010DEd00002204sv*sd*bc03sc*i*)\n\n\
         Package: other\nStatus: install ok installed\nModaliases: x(pci:v00008086d*sv*sd*bc03sc*i*)\n",
    );
    assert_eq!(pats.len(), 2);
    assert!(glob_match(&pats[0], "pci:v000010DEd00002684sv00001043sd00008933bc03sc00i00"));
    assert!(!glob_match(&pats[0], "pci:v000010DEd00001C82sv00001043sd00008933bc03sc00i00"));
    let dev = |drv: Option<&str>, ma: &str| PciDisplay {
        slot: "0000:01:00.0".into(),
        vendor: "0x10de".into(),
        class: "0x030000".into(),
        driver: drv.map(Into::into),
        modalias: ma.into(),
    };
    let supported = "pci:v000010DEd00002684sv00001043sd00008933bc03sc00i00";
    assert_eq!(gpu_driver_decision(false, &[], false, "", &pats), GpuDriverDecision::NoDriverImage);
    assert!(matches!(gpu_driver_decision(true, &[dev(Some("nvidia"), "")], false, "", &pats), GpuDriverDecision::Keep { .. }));
    assert!(matches!(gpu_driver_decision(true, &[dev(None, supported)], false, "nomodeset", &pats), GpuDriverDecision::Keep { reason } if reason.contains("Safe Graphics")));
    assert!(matches!(gpu_driver_decision(true, &[dev(Some("nouveau"), supported)], false, "thanksos.freegpu", &pats), GpuDriverDecision::Remove { reason } if reason.contains("freegpu")));
    // Explicit thanksos.freegpu ALWAYS wins even if nvidia kernel module bound or /proc/driver/nvidia/gpus exists
    assert!(matches!(gpu_driver_decision(true, &[dev(Some("nvidia"), supported)], true, "boot=casper thanksos.freegpu quiet", &pats), GpuDriverDecision::Remove { reason } if reason.contains("freegpu")));
    assert!(matches!(gpu_driver_decision(true, &[dev(Some("nouveau"), "pci:v000010DEd00001C82")], false, "", &pats), GpuDriverDecision::Remove { .. }));
    assert!(matches!(gpu_driver_decision(true, &[], false, "", &pats), GpuDriverDecision::Remove { reason } if reason.contains("no NVIDIA")));
    assert!(matches!(gpu_driver_decision(true, &[], true, "", &pats), GpuDriverDecision::Keep { .. }));
    assert!(is_nvidia_package("libnvidia-gl-580") && !is_nvidia_package("mesa"));
}

#[test]
fn config_tree_in_fake_root() {
    let t = TempDir::new("tree");
    let root = t.path();
    std::fs::create_dir_all(root.join("etc/default/grub.d")).unwrap();
    std::fs::create_dir_all(root.join("etc/skel/.config/thanksos/welcome")).unwrap();
    std::fs::create_dir_all(root.join("usr/share/xgreeters")).unwrap();
    std::fs::write(root.join("usr/share/xgreeters/thanksos-greeter.desktop"), "").unwrap();
    std::fs::write(root.join("etc/skel/.config/thanksos/welcome/done"), "{}").unwrap();
    std::fs::write(root.join("etc/locale.gen"), "# en_US.UTF-8 UTF-8\n# uk_UA.UTF-8 UTF-8\n").unwrap();
    std::fs::write(root.join("etc/default/grub"), "GRUB_DEFAULT=0\nGRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"\n").unwrap();
    std::fs::write(root.join("etc/default/grub.d/40-x.cfg"), "GRUB_CMDLINE_LINUX=\"$GRUB_CMDLINE_LINUX mitigations=off\"\n").unwrap();
    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.account.autologin = true;
    let inp = ConfigInputs {
        plan: &p,
        fstab: FstabSpec { root_uuid: "RU".into(), root_fstype: "btrfs".into(), btrfs_subvols: true, boot_uuid: None, efi_uuid: Some("EF-01".into()), home: None },
        greeter: pick_greeter(root),
        luks_uuid: None,
        dual_boot: false,
    };
    let written = write_config_tree(root, &inp).unwrap();
    let rd = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap();
    assert!(rd("etc/fstab").contains("UUID=RU\t/\tbtrfs\t"));
    assert!(rd("etc/fstab").contains("UUID=EF-01\t/boot/efi\tvfat\tumask=0077,nofail\t"));
    assert_eq!(rd("etc/hostname"), "anna-pc\n");
    assert!(rd("etc/hosts").contains("127.0.1.1\tanna-pc"));
    assert_eq!(rd("etc/default/locale"), "LANG=uk_UA.UTF-8\n");
    assert_eq!(rd("etc/locale.gen"), "en_US.UTF-8 UTF-8\nuk_UA.UTF-8 UTF-8\n");
    assert_eq!(rd("etc/timezone"), "Europe/Kyiv\n");
    assert_eq!(std::fs::read_link(root.join("etc/localtime")).unwrap(), PathBuf::from("/usr/share/zoneinfo/Europe/Kyiv"));
    assert!(rd("etc/default/keyboard").contains("XKBLAYOUT=\"us,ua\""));
    assert!(rd("etc/X11/xorg.conf.d/00-keyboard.conf").contains("\"us,ua\""));
    let ld = rd("etc/lightdm/lightdm.conf");
    assert!(ld.contains("greeter-session=thanksos-greeter") && ld.contains("autologin-user=anna"));
    assert!(rd("etc/sudoers.d/10-installer").contains("%sudo ALL=(ALL:ALL) ALL"));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(root.join("etc/sudoers.d/10-installer")).unwrap().permissions().mode() & 0o777, 0o440);
    let g = rd("etc/default/grub");
    assert!(g.contains("GRUB_DISTRIBUTOR=\"ThanksOS\"") && g.contains("GRUB_DISABLE_OS_PROBER=false"));
    assert!(!root.join("etc/default/grub.d/50-thanksos.cfg").exists(), "os-prober lives only in /etc/default/grub");
    assert_eq!(rd("etc/default/grub.d/40-x.cfg"), "GRUB_CMDLINE_LINUX=\"$GRUB_CMDLINE_LINUX\"\n");
    assert!(!root.join("etc/skel/.config/thanksos/welcome/done").exists());
    assert!(written.contains(&"/etc/fstab".to_string()) && written.contains(&"/etc/localtime".to_string()));
    assert!(!std::fs::read_dir(root.join("etc")).unwrap().flatten().any(|e| e.path().extension().is_some_and(|x| x == "thanksos-new")));
    // run twice: same result (re-run after a failed install)
    write_config_tree(root, &inp).unwrap();
    assert_eq!(rd("etc/default/grub"), g);
    assert!(!root.join("etc/crypttab").exists());
    // restore.json is intentionally deferred until after Stage 9-10 package purges (O2)
    // so 80-thanksos-btrfs-snapshot never snapshots the half-installed live tree during install.
    assert!(!root.join("etc/thanksos-restore/restore.json").exists());
    assert!(!written.contains(&"/etc/thanksos-restore/restore.json".to_string()));
    let restore_path = write_restore_config(root).unwrap();
    assert_eq!(restore_path, "/etc/thanksos-restore/restore.json");
    let rj: serde_json::Value = serde_json::from_str(&rd("etc/thanksos-restore/restore.json")).unwrap();
    assert_eq!((&rj["enabled"], &rj["keep_identity"]), (&serde_json::json!(true), &serde_json::json!(true)));
    assert_eq!(std::fs::metadata(root.join("etc/thanksos-restore/restore.json")).unwrap().permissions().mode() & 0o777, 0o644);
}

#[test]
fn config_tree_ext4_writes_no_restore_json() {
    let t = TempDir::new("tree-ext4");
    let root = t.path();
    std::fs::create_dir_all(root.join("etc/default")).unwrap();
    std::fs::write(root.join("etc/default/grub"), "GRUB_DEFAULT=0\n").unwrap();
    let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    let inp = ConfigInputs {
        plan: &p,
        fstab: FstabSpec { root_uuid: "RU".into(), root_fstype: "ext4".into(), btrfs_subvols: false, boot_uuid: None, efi_uuid: None, home: None },
        greeter: pick_greeter(root),
        luks_uuid: None,
        dual_boot: false,
    };
    let written = write_config_tree(root, &inp).unwrap();
    assert!(!root.join("etc/thanksos-restore").exists());
    assert!(!written.iter().any(|w| w.contains("thanksos-restore")));
}

#[test]
fn crypttab_and_luks_config_tree() {
    let ct = crypttab(CRYPT_MAPPER_NAME, "abcd-1234");
    assert!(ct.contains("cryptroot\tUUID=abcd-1234\tnone\tluks,discard,initramfs\n"), "{ct}");
    assert!(grub_cryptodisk_dropin().contains("GRUB_ENABLE_CRYPTODISK=y"));
    assert_eq!(update_initramfs_keymap("# KEYMAP=n\nMODULES=most\n"), "KEYMAP=y\nMODULES=most\n");
    assert_eq!(update_initramfs_keymap("MODULES=most\n"), "MODULES=most\nKEYMAP=y\n");

    // Standard layout: separate unencrypted /boot -> writes crypttab + KEYMAP=y + /boot fstab, NEVER writes 60-thanksos-luks.cfg
    let t = TempDir::new("tree-luks-boot");
    let root = t.path();
    std::fs::create_dir_all(root.join("etc/default/grub.d")).unwrap();
    std::fs::create_dir_all(root.join("etc/initramfs-tools")).unwrap();
    std::fs::write(root.join("etc/locale.gen"), "en_US.UTF-8 UTF-8\n").unwrap();
    std::fs::write(root.join("etc/default/grub"), "GRUB_DEFAULT=0\nGRUB_TIMEOUT_STYLE=hidden\nGRUB_TIMEOUT=0\n").unwrap();
    std::fs::write(root.join("etc/initramfs-tools/initramfs.conf"), "#KEYMAP=n\nMODULES=most\n").unwrap();
    std::fs::write(root.join("etc/default/grub.d/60-thanksos-luks.cfg"), "GRUB_ENABLE_CRYPTODISK=y\n").unwrap();
    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.encrypt_luks2 = true;
    p.luks_passphrase = "ThanksOSPass2026!".into();
    let inp = ConfigInputs {
        plan: &p,
        fstab: FstabSpec {
            root_uuid: "INNER-FS-UUID".into(),
            root_fstype: "btrfs".into(),
            btrfs_subvols: true,
            boot_uuid: Some("BOOT-UUID-4444".into()),
            efi_uuid: Some("EF-01".into()),
            home: None,
        },
        greeter: GREETER.into(),
        luks_uuid: Some("OUTER-LUKS-UUID".into()),
        dual_boot: true,
    };
    let written = write_config_tree(root, &inp).unwrap();
    assert!(written.contains(&"/etc/crypttab".to_string()));
    assert!(written.contains(&"/etc/initramfs-tools/initramfs.conf".to_string()));
    assert!(!written.contains(&"/etc/default/grub.d/60-thanksos-luks.cfg".to_string()));
    assert!(!root.join("etc/default/grub.d/60-thanksos-luks.cfg").exists(), "separate /boot must not keep GRUB_ENABLE_CRYPTODISK");
    let rd = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap();
    assert!(rd("etc/crypttab").contains("cryptroot\tUUID=OUTER-LUKS-UUID\tnone\tluks,discard,initramfs"));
    assert!(rd("etc/fstab").contains("UUID=INNER-FS-UUID"));
    assert!(rd("etc/fstab").contains("UUID=BOOT-UUID-4444\t/boot\text4\tdefaults\t0\t2\n"));
    assert!(rd("etc/initramfs-tools/initramfs.conf").contains("KEYMAP=y\n"));
    assert!(rd("etc/default/grub").contains("GRUB_TIMEOUT_STYLE=menu\n"));
    assert!(rd("etc/default/grub").contains("GRUB_TIMEOUT=5\n"));

    // Edge case: unsplit LUKS (boot_uuid: None) still writes 60-thanksos-luks.cfg
    let inp_unsplit = ConfigInputs {
        plan: &p,
        fstab: FstabSpec { root_uuid: "INNER-FS-UUID".into(), root_fstype: "btrfs".into(), btrfs_subvols: true, boot_uuid: None, efi_uuid: Some("EF-01".into()), home: None },
        greeter: GREETER.into(),
        luks_uuid: Some("OUTER-LUKS-UUID".into()),
        dual_boot: false,
    };
    let written2 = write_config_tree(root, &inp_unsplit).unwrap();
    assert!(written2.contains(&"/etc/default/grub.d/60-thanksos-luks.cfg".to_string()));
    assert!(rd("etc/default/grub.d/60-thanksos-luks.cfg").contains("GRUB_ENABLE_CRYPTODISK=y"));
}

#[ignore = "locale pack cut"]
#[test]
fn target_locale_json_and_default_locale_in_temp_dir() {
    use thanksos_common_rs::i18n;

    for (code, want_code, want_posix) in [
        ("en", "en", "en_US.UTF-8"),
        ("uk", "uk", "uk_UA.UTF-8"),
        ("de", "de", "de_DE.UTF-8"),
        ("ja", "ja", "ja_JP.UTF-8"),
        ("ar", "ar", "ar_SA.UTF-8"),
        ("sr-Latn", "sr-Latn", "sr_RS@latin"),
        ("zh-Hant", "zh-Hant", "zh_TW.UTF-8"),
        ("qu", "qu", "quz_PE.UTF-8"),
        ("haw", "haw", "en_US.UTF-8"),
    ] {
        let t = TempDir::new(&format!("locale-{want_code}"));
        let root = t.path();
        std::fs::create_dir_all(root.join("etc/default/grub.d")).unwrap();
        std::fs::write(root.join("etc/locale.gen"), format!("# {want_posix} UTF-8\n")).unwrap();
        std::fs::write(root.join("etc/default/grub"), "GRUB_DEFAULT=0\n").unwrap();

        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p.locale_code = code.into();
        p.region = crate::system::region_for_locale(code).unwrap();

        let inp = ConfigInputs {
            plan: &p,
            fstab: FstabSpec {
                root_uuid: "RU".into(),
                root_fstype: "btrfs".into(),
                btrfs_subvols: true,
                boot_uuid: None,
                efi_uuid: Some("EF-01".into()),
                home: None,
            },
            greeter: GREETER.into(),
            luks_uuid: None,
            dual_boot: false,
        };
        let written = write_config_tree(root, &inp).unwrap();
        assert!(written.contains(&"/etc/default/locale".to_string()));
        assert!(written.contains(&"/etc/skel/.config/thanksos/locale.json".to_string()));

        let def_loc = std::fs::read_to_string(root.join("etc/default/locale")).unwrap();
        assert_eq!(def_loc, format!("LANG={want_posix}\n"));

        let lg = std::fs::read_to_string(root.join("etc/locale.gen")).unwrap();
        assert!(lg.contains(&format!("{want_posix} UTF-8\n")), "{lg}");

        let skel_loc = root.join("etc/skel/.config/thanksos/locale.json");
        assert_eq!(i18n::load_locale_from(&skel_loc), Some(want_code.to_string()));

        let user_rel = write_target_user_locale(root, &p).unwrap();
        assert_eq!(user_rel, "/home/anna/.config/thanksos/locale.json");
        let user_loc = root.join("home/anna/.config/thanksos/locale.json");
        assert_eq!(i18n::load_locale_from(&user_loc), Some(want_code.to_string()));

        let home_files = user_home_files(&p);
        let (_, lj) = home_files.iter().find(|(rel, _)| rel == ".config/thanksos/locale.json").unwrap();
        assert_eq!(lj, &std::fs::read_to_string(&user_loc).unwrap());
    }

    // Russian / unknown locale codes are strictly rejected without writing files
    let bad_dir = TempDir::new("locale-bad");
    let mut p_bad = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    for bad in ["ru", "ru_RU.UTF-8", "xx-NONE"] {
        p_bad.locale_code = bad.into();
        assert!(locale_json(bad).is_err());
        assert!(write_target_user_locale(bad_dir.path(), &p_bad).is_err());
    }
    assert!(!bad_dir.path().join("home/anna/.config/thanksos/locale.json").exists());
}

#[test]
fn target_ime_env_dropin_written_only_for_fcitx5_extras() {
    let t = TempDir::new("ime-dropin");
    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.locale_code = "ja".into();
    p.install_lang_extras = false;
    assert!(write_target_ime_env(t.path(), &p).unwrap().is_empty());

    p.install_lang_extras = true;
    let written = write_target_ime_env(t.path(), &p).unwrap();
    let expected_body = "GTK_IM_MODULE=fcitx\nQT_IM_MODULE=fcitx\nXMODIFIERS=@im=fcitx\n";
    for path in [
        "/etc/environment.d/65-thanksos-ime.conf",
        "/etc/skel/.config/environment.d/65-thanksos-ime.conf",
        "/home/anna/.config/environment.d/65-thanksos-ime.conf",
    ] {
        assert!(written.contains(&path.to_string()), "missing {path}: {written:?}");
        assert_eq!(std::fs::read_to_string(t.path().join(path.trim_start_matches('/'))).unwrap(), expected_body);
    }

    // Complex script without Fcitx5 does not write 65-thanksos-ime.conf
    let t2 = TempDir::new("ime-dropin-th");
    p.locale_code = "th".into();
    assert!(write_target_ime_env(t2.path(), &p).unwrap().is_empty());
    assert!(!t2.path().join("etc/environment.d/65-thanksos-ime.conf").exists());
    assert!(!t2.path().join("etc/skel/.config/environment.d/65-thanksos-ime.conf").exists());
    assert!(!t2.path().join("home/anna/.config/environment.d/65-thanksos-ime.conf").exists());
}

#[test]
fn write_atomic_secure_refuses_symlinks_and_preserves_0600() {
    use std::os::unix::fs::PermissionsExt;
    let t = TempDir::new("atomic-sec");
    let root = t.path();
    let target = root.join("secret");
    let link = root.join("link");
    std::fs::write(&target, "keep").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(write_atomic_secure(&link, b"pwn", 0o600).unwrap_err().contains("symlink"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep");

    let real = root.join("wifi.nmconnection");
    write_atomic_secure(&real, b"psk=1234", 0o600).unwrap();
    assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::read(&real).unwrap(), b"psk=1234");
}

#[test]
fn write_config_tree_handles_ubuntu2604_locale_symlink() {
    let t = TempDir::new("ubuntu2604-locale");
    let root = t.path();
    std::fs::create_dir_all(root.join("etc/default")).unwrap();
    std::fs::write(root.join("etc/locale.conf"), "LANG=C.UTF-8\n").unwrap();
    std::os::unix::fs::symlink("../locale.conf", root.join("etc/default/locale")).unwrap();

    let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    let inp = ConfigInputs {
        plan: &p,
        fstab: FstabSpec {
            root_uuid: "R".into(),
            root_fstype: "ext4".into(),
            btrfs_subvols: false,
            boot_uuid: None,
            efi_uuid: Some("E".into()),
            home: None,
        },
        greeter: GREETER.into(),
        luks_uuid: None,
        dual_boot: false,
    };
    let written = write_config_tree(root, &inp).expect("canonical ../locale.conf symlink must succeed");
    assert!(written.contains(&"/etc/locale.conf".to_string()));
    assert!(written.contains(&"/etc/default/locale".to_string()));
    assert_eq!(std::fs::read_to_string(root.join("etc/locale.conf")).unwrap(), "LANG=uk_UA.UTF-8\n");
    assert_eq!(std::fs::read_to_string(root.join("etc/default/locale")).unwrap(), "LANG=uk_UA.UTF-8\n");
    assert_eq!(std::fs::read_link(root.join("etc/default/locale")).unwrap(), PathBuf::from("../locale.conf"));

    // An unexpected symlink target must still be refused.
    let t2 = TempDir::new("bad-locale-symlink");
    let root2 = t2.path();
    std::fs::create_dir_all(root2.join("etc/default")).unwrap();
    std::fs::write(root2.join("etc/shadow"), "keep").unwrap();
    std::os::unix::fs::symlink("../shadow", root2.join("etc/default/locale")).unwrap();
    let err = write_config_tree(root2, &inp).unwrap_err();
    assert!(err.contains("symlink"), "unexpected symlink must be refused: {err}");
    assert_eq!(std::fs::read_to_string(root2.join("etc/shadow")).unwrap(), "keep");

    // An absolute /etc/locale.conf symlink must be normalized to relative ../locale.conf.
    let t3 = TempDir::new("abs-locale-symlink");
    let root3 = t3.path();
    std::fs::create_dir_all(root3.join("etc/default")).unwrap();
    std::os::unix::fs::symlink("/etc/locale.conf", root3.join("etc/default/locale")).unwrap();
    let written3 = write_config_tree(root3, &inp).unwrap();
    assert!(written3.contains(&"/etc/default/locale".to_string()));
    assert_eq!(std::fs::read_link(root3.join("etc/default/locale")).unwrap(), PathBuf::from("../locale.conf"));
    assert_eq!(std::fs::read_to_string(root3.join("etc/default/locale")).unwrap(), "LANG=uk_UA.UTF-8\n");
}

#[test]
fn skel_locale_zero_lock_0755_dirs_and_parent_symlink_refusal() {
    use std::os::unix::fs::PermissionsExt;
    let t = TempDir::new("skel-locale-secure");
    let root = t.path();
    let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    let inp = ConfigInputs {
        plan: &p,
        fstab: FstabSpec {
            root_uuid: "R".into(),
            root_fstype: "ext4".into(),
            btrfs_subvols: false,
            boot_uuid: None,
            efi_uuid: Some("E".into()),
            home: None,
        },
        greeter: GREETER.into(),
        luks_uuid: None,
        dual_boot: false,
    };
    write_config_tree(root, &inp).unwrap();
    let skel_file = root.join("etc/skel/.config/thanksos/locale.json");
    assert_eq!(std::fs::metadata(&skel_file).unwrap().permissions().mode() & 0o777, 0o644);
    assert_eq!(std::fs::metadata(root.join("etc/skel/.config")).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(std::fs::metadata(root.join("etc/skel/.config/thanksos")).unwrap().permissions().mode() & 0o777, 0o755);
    // Zero .lock files left behind in /etc/skel
    let thanksos_entries: Vec<String> = std::fs::read_dir(root.join("etc/skel/.config/thanksos"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(thanksos_entries, vec!["locale.json"]);

    // Symlinked parent directory under /etc/skel must be refused by O_NOFOLLOW (no chroot escape)
    let t2 = TempDir::new("skel-escape");
    let root2 = t2.path();
    let outside = TempDir::new("skel-outside");
    std::fs::create_dir_all(root2.join("etc/skel")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root2.join("etc/skel/.config")).unwrap();
    let err = write_config_tree(root2, &inp).unwrap_err();
    assert!(err.contains("symlink") || err.contains("parent"), "{err}");
    assert!(!outside.path().join("thanksos/locale.json").exists());
}

#[test]
fn grub_d_skips_symlinks_and_untouched_no_trailing_newline() {
    let t = TempDir::new("grub-d-safety");
    let root = t.path();
    let outside = TempDir::new("grub-d-outside");
    let outside_cfg = outside.path().join("host.cfg");
    std::fs::write(&outside_cfg, "GRUB_CMDLINE_LINUX=\"mitigations=off\"\n").unwrap();
    std::fs::create_dir_all(root.join("etc/default/grub.d")).unwrap();
    std::os::unix::fs::symlink(&outside_cfg, root.join("etc/default/grub.d/99-link.cfg")).unwrap();
    std::fs::write(root.join("etc/default/grub.d/10-untouched.cfg"), "GRUB_RECORDFAIL_TIMEOUT=5").unwrap();
    std::fs::write(root.join("etc/default/grub.d/20-mit.cfg"), "GRUB_CMDLINE_LINUX=\"mitigations=off\"").unwrap();

    let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    let inp = ConfigInputs {
        plan: &p,
        fstab: FstabSpec {
            root_uuid: "R".into(),
            root_fstype: "ext4".into(),
            btrfs_subvols: false,
            boot_uuid: None,
            efi_uuid: Some("E".into()),
            home: None,
        },
        greeter: GREETER.into(),
        luks_uuid: None,
        dual_boot: false,
    };
    let written = write_config_tree(root, &inp).unwrap();
    // Symlink was skipped and outside target untouched
    assert_eq!(std::fs::read_to_string(&outside_cfg).unwrap(), "GRUB_CMDLINE_LINUX=\"mitigations=off\"\n");
    assert!(!written.iter().any(|w| w.ends_with("99-link.cfg")));
    // Untouched file without trailing newline was NOT rewritten
    assert_eq!(std::fs::read_to_string(root.join("etc/default/grub.d/10-untouched.cfg")).unwrap(), "GRUB_RECORDFAIL_TIMEOUT=5");
    assert!(!written.iter().any(|w| w.ends_with("10-untouched.cfg")));
    // File with mitigations=off WAS rewritten cleanly
    assert_eq!(std::fs::read_to_string(root.join("etc/default/grub.d/20-mit.cfg")).unwrap(), "GRUB_CMDLINE_LINUX=\"\"\n");
    assert!(written.iter().any(|w| w.ends_with("20-mit.cfg")));
}

#[test]
fn update_locale_gen_matches_bare_utf8_locales_like_vi_vn() {
    let src = "# en_US.UTF-8 UTF-8\n# uk_UA.UTF-8 UTF-8\n# vi_VN UTF-8\n# hi_IN UTF-8\n# sr_RS@latin UTF-8\n";
    let out = update_locale_gen(src, &["vi_VN.UTF-8", "hi_IN.UTF-8", "sr_RS@latin"]);
    assert!(out.contains("\nvi_VN UTF-8\n"), "{out}");
    assert!(out.contains("\nhi_IN UTF-8\n"), "{out}");
    assert!(out.contains("\nsr_RS@latin UTF-8\n"), "{out}");
    assert!(!out.contains("vi_VN.UTF-8 UTF-8"), "must not append invalid .UTF-8 duplicate: {out}");
    assert!(!out.contains("hi_IN.UTF-8 UTF-8"), "must not append invalid .UTF-8 duplicate: {out}");
}

#[test]
fn disabled_autologin_clears_inherited_thanksos_dm_and_sets_accounts_service_false() {
    let t = TempDir::new("autologin-disable");
    let root = t.path();
    std::fs::create_dir_all(root.join("etc/lightdm/lightdm.conf.d")).unwrap();
    std::fs::create_dir_all(root.join("etc/thanksos-dm/thanksos-dm.conf.d")).unwrap();
    std::fs::create_dir_all(root.join("var/lib/AccountsService/users")).unwrap();
    std::fs::write(
        root.join("etc/lightdm/lightdm.conf.d/50-live.conf"),
        "[Seat:*]\nautologin-user=thanksos\nautologin-user-timeout=0\n",
    )
    .unwrap();
    std::fs::write(
        root.join("etc/thanksos-dm/thanksos-dm.conf"),
        "[Seat:*]\nautologin-user=thanksos\nautologin-session=thanksos\n",
    )
    .unwrap();
    std::fs::write(
        root.join("var/lib/AccountsService/users/thanksos"),
        "[User]\nAutomaticLogin=true\n",
    )
    .unwrap();

    let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
    p.account.autologin = false;
    let inp = ConfigInputs {
        plan: &p,
        fstab: FstabSpec {
            root_uuid: "R".into(),
            root_fstype: "ext4".into(),
            btrfs_subvols: false,
            boot_uuid: None,
            efi_uuid: Some("E".into()),
            home: None,
        },
        greeter: GREETER.into(),
        luks_uuid: None,
        dual_boot: false,
    };
    write_config_tree(root, &inp).unwrap();

    let ld = std::fs::read_to_string(root.join("etc/lightdm/lightdm.conf")).unwrap();
    assert!(ld.contains("autologin-user=\n"), "{ld}");
    let dropin = std::fs::read_to_string(root.join("etc/lightdm/lightdm.conf.d/50-live.conf")).unwrap();
    assert!(dropin.contains("autologin-user=\n") && !dropin.contains("autologin-user=thanksos"), "{dropin}");
    let ndm = std::fs::read_to_string(root.join("etc/thanksos-dm/thanksos-dm.conf")).unwrap();
    assert!(ndm.contains("autologin-user=\n") && !ndm.contains("autologin-user=thanksos"), "{ndm}");
    let acct = std::fs::read_to_string(root.join("var/lib/AccountsService/users/anna")).unwrap();
    assert!(acct.contains("AutomaticLogin=false\n"), "{acct}");
    assert!(!root.join("var/lib/AccountsService/users/thanksos").exists());
}
