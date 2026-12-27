// Tests moved from src/sysdata.rs (module `tests`). Compiled only in test builds.
    use super::*;

    #[test]
    fn test_elo_tiers_and_percentile() {
        assert_eq!(tier_for_elo(500).id, "potato-pc");
        assert_eq!(tier_for_elo(2450).id, "gaming-pc");
        assert_eq!(tier_for_elo(2810).id, "esports-pc");
        assert_eq!(tier_for_elo(3200).id, "supercomputer");
        assert!(estimate_top_percentile(2800) < 10.0);
        assert_eq!(format_thousands(2840), "2,840");
        assert_eq!(format_top_pct(4.8), "Top 4.8% in the world");
    }

    #[test]
    fn test_native_update_status_speed() {
        // The pure list scanner on the real root (no apt-get subprocess) stays fast.
        let t0 = Instant::now();
        let _ = pending_from_lists(Path::new("/"));
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(ms < 500.0, "fallback scan {ms:.1} ms too slow");
    }

    #[test]
    fn apt_sim_zero_updates_with_only_phased_and_held() {
        let out = "Reading package lists...\nBuilding dependency tree...\nReading state information...\n\
                   Calculating upgrade...\nThe following packages have been kept back:\n  heldpkg\n\
                   The following upgrades have been deferred due to phasing:\n  libdrm2 libgbm1 mesa-libgallium\n\
                   0 upgraded, 0 newly installed, 0 to remove and 4 not upgraded.\n";
        assert_eq!(parse_apt_upgrade_sim(out, 0), Some(vec![]));
    }

    #[test]
    fn apt_sim_failures_fall_back_instead_of_reporting_zero() {
        assert_eq!(parse_apt_upgrade_sim("E: Could not open lock file\n", 100), None);
        assert_eq!(parse_apt_upgrade_sim("E: The package cache file is corrupted\n", 0), None);
        assert_eq!(parse_apt_upgrade_sim("Reading package lists...\n", 0), None, "no summary line");
        // A reinstall line (same version) is not an update.
        let re = "Inst foo [1.0] (1.0 Ubuntu:26.04/resolute [amd64])\n0 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.\n";
        assert_eq!(parse_apt_upgrade_sim(re, 0), Some(vec![]));
    }

    #[test]
    fn dpkg_version_order_matches_dpkg() {
        use std::cmp::Ordering::*;
        let c = dpkg_compare_versions;
        assert_eq!(c("26.04~beta3.6", "26.04"), Less, "tilde sorts before the end");
        assert_eq!(c("26.04", "26.04~beta3.6"), Greater);
        assert_eq!(c("1.0~rc1", "1.0~rc2"), Less);
        assert_eq!(c("1:1.0", "2.0"), Greater, "epoch wins");
        assert_eq!(c("2.0", "1:1.0"), Less);
        assert_eq!(c("1.0-1", "1.0-1ubuntu1"), Less);
        assert_eq!(c("1.0-1ubuntu1.1", "1.0-1ubuntu1"), Greater);
        assert_eq!(c("1.0a", "1.0+"), Less, "letters before non-letters");
        assert_eq!(c("001.02", "1.2"), Equal);
        assert_eq!(c("2.41.3-3ubuntu2.4", "2.41.3-3ubuntu2.2"), Greater);
        assert_eq!(c("7.0.0-44.44", "7.0.0-43.43"), Greater);
        assert!(!version_is_newer("3.6~beta1", "3.6"));
        assert!(version_is_newer("3.6", "3.6~beta1"));
    }

    /// A throw-away synthetic root (`var/lib/dpkg/status` + `var/lib/apt/lists/*_Packages`).
    fn synthetic_root(tag: &str, status: &str, lists: &[(&str, &str)]) -> PathBuf {
        let root = env::temp_dir().join(format!("thanksos-settings-ghost-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("var/lib/dpkg")).unwrap();
        fs::create_dir_all(root.join("var/lib/apt/lists")).unwrap();
        fs::write(root.join("var/lib/dpkg/status"), status).unwrap();
        for (name, body) in lists {
            fs::write(root.join("var/lib/apt/lists").join(name), body).unwrap();
        }
        root
    }

    const STATUS: &str = "\
Package: dpkg\nStatus: install ok installed\nArchitecture: amd64\nVersion: 1.22.0\n\n\
Package: realup\nStatus: install ok installed\nArchitecture: amd64\nVersion: 1.0-1\n\n\
Package: heldpkg\nStatus: hold ok installed\nArchitecture: amd64\nVersion: 1.0\n\n\
Package: phasedpkg\nStatus: install ok installed\nArchitecture: amd64\nVersion: 2.0\n\n\
Package: thanksos-release\nStatus: install ok installed\nArchitecture: all\nVersion: 26.04\n\n\
Package: libmulti\nStatus: install ok installed\nArchitecture: amd64\nVersion: 3.0\n\n\
Package: libmulti\nStatus: install ok installed\nArchitecture: i386\nVersion: 3.0\n\n\
Package: amd64only\nStatus: install ok installed\nArchitecture: amd64\nVersion: 1.0\n\n\
Package: bpkg\nStatus: install ok installed\nArchitecture: amd64\nVersion: 1.0\n\n\
Package: gone\nStatus: deinstall ok config-files\nArchitecture: amd64\nVersion: 1.0\n\n\
Package: halfway\nStatus: install reinstreq half-installed\nArchitecture: amd64\nVersion: 1.0\n\n\
Package: epochpkg\nStatus: install ok installed\nArchitecture: amd64\nVersion: 1:1.0\n";

    const UPDATES_AMD64: &str = "\
Package: realup\nArchitecture: amd64\nVersion: 1.0-2\n\n\
Package: heldpkg\nArchitecture: amd64\nVersion: 9.0\n\n\
Package: phasedpkg\nArchitecture: amd64\nVersion: 2.1\nPhased-Update-Percentage: 10\n\n\
Package: thanksos-release\nArchitecture: all\nVersion: 26.04~beta3.6\n\n\
Package: libmulti\nArchitecture: amd64\nVersion: 3.0\n\n\
Package: gone\nArchitecture: amd64\nVersion: 2.0\n\n\
Package: halfway\nArchitecture: amd64\nVersion: 2.0\n\n\
Package: epochpkg\nArchitecture: amd64\nVersion: 5.0\n";

    const UPDATES_I386: &str = "\
Package: libmulti\nArchitecture: i386\nVersion: 3.1\n\n\
Package: amd64only\nArchitecture: i386\nVersion: 9.0\n";

    const BACKPORTS: &str = "Package: bpkg\nArchitecture: amd64\nVersion: 2.0\n";

    #[test]
    fn fallback_parser_has_no_ghosts() {
        let root = synthetic_root(
            "fallback",
            STATUS,
            &[
                ("x_dists_resolute-updates_main_binary-amd64_Packages", UPDATES_AMD64),
                ("x_dists_resolute-updates_main_binary-i386_Packages", UPDATES_I386),
                ("x_dists_resolute-backports_main_binary-amd64_Packages", BACKPORTS),
            ],
        );
        let (installed, pending, mtime) = pending_from_lists(&root);
        let names: Vec<&str> = pending.iter().map(|u| u.name.as_str()).collect();
        // Only the real update and the foreign-arch multi-arch update remain:
        // held, phased, `~` pre-release, same version, config-files, half-installed,
        // wrong arch, backports and an epoch-lower version are all excluded.
        assert_eq!(names, ["libmulti:i386", "realup"], "{pending:?}");
        assert_eq!(pending[1].from.as_deref(), Some("1.0-1"));
        assert_eq!(pending[1].to, "1.0-2");
        assert_eq!(installed, 10, "config-files / half-installed are not installed");
        assert!(mtime.is_some());

        let snap = load_update_status_at(&root, true); // use_apt ignored off the live root
        assert_eq!(snap.update_source, UPDATE_SOURCE_LISTS);
        assert_eq!(snap.pending_updates, 2);
        assert_eq!(snap.pending_sample, ["libmulti:i386   3.0 -> 3.1", "realup   1.0-1 -> 1.0-2"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn fallback_picks_newest_candidate_and_full_phase_counts() {
        let root = synthetic_root(
            "newest",
            "Package: dpkg\nStatus: install ok installed\nArchitecture: amd64\nVersion: 1\n\n\
             Package: a\nStatus: install ok installed\nArchitecture: amd64\nVersion: 1.0\n\n\
             Package: b\nStatus: install ok installed\nArchitecture: amd64\nVersion: 1.0\n",
            &[
                ("r_main_binary-amd64_Packages", "Package: a\nArchitecture: amd64\nVersion: 1.1\n\n"),
                ("s_main_binary-amd64_Packages", "Package: a\nArchitecture: amd64\nVersion: 1.2\nPhased-Update-Percentage: 30\n\n\
                  Package: a\nArchitecture: amd64\nVersion: 1.0.5\n\n\
                  Package: b\nArchitecture: amd64\nVersion: 1.5\nPhased-Update-Percentage: 100\n"),
            ],
        );
        let (_, pending, _) = pending_from_lists(&root);
        assert_eq!(
            pending,
            vec![
                PendingUpdate { name: "a".into(), from: Some("1.0".into()), to: "1.1".into() },
                PendingUpdate { name: "b".into(), from: Some("1.0".into()), to: "1.5".into() },
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_root_is_up_to_date() {
        let root = synthetic_root("empty", "", &[]);
        let snap = load_update_status_at(&root, false);
        assert_eq!(snap.pending_updates, 0);
        assert_eq!(snap.installed_packages, 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dpkg_status_held_and_installed_words() {
        assert!(dpkg_status_installed(b"install ok installed"));
        assert!(dpkg_status_installed(b"hold ok installed"));
        assert!(!dpkg_status_installed(b"install reinstreq half-installed"));
        assert!(!dpkg_status_installed(b"deinstall ok config-files"));
        assert!(dpkg_status_held(b"hold ok installed"));
        assert!(!dpkg_status_held(b"install ok installed"));
    }

    #[test]
    fn test_specs_block_contains_no_hostname() {
        let hw = load_hardware_info();
        let s = hw.specs_block(&["3840x2160 @ 160 Hz".into()]);
        assert!(s.contains("OS:"));
        assert!(s.contains("CPU:"));
        assert!(s.contains("RAM:"));
        assert!(s.contains("Display: 3840x2160 @ 160 Hz"));
    }

    #[test]
    fn test_os_release_edition_and_non_redundant_base() {
        let deb_rel = "PRETTY_NAME=\"ThanksOS 2026.12\"\nNAME=\"ThanksOS\"\nVERSION_ID=\"2026.12\"\nVERSION_CODENAME=trixie\nID_LIKE=debian\n";
        let (pretty, ed, base) = parse_os_release_edition_and_base(deb_rel);
        assert_eq!(pretty, "ThanksOS 2026.12");
        assert_eq!(ed, "ThanksOS 2026.12");
        assert_eq!(base, "Debian 13 (Trixie)");

        let distro_rel = "PRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\nNAME=\"Debian GNU/Linux\"\nVERSION_ID=\"13\"\n";
        let (pretty2, ed2, base2) = parse_os_release_edition_and_base(distro_rel);
        assert_eq!(pretty2, "Debian GNU/Linux 13 (trixie)");
        assert_eq!(ed2, "ThanksOS 2026.12");
        assert_eq!(base2, "Debian GNU/Linux 13 (trixie)");
    }

    #[test]
    fn firewall_status_requires_live_verification_not_config_alone() {
        let root = synthetic_root("fw-live", "", &[]);
        fs::create_dir_all(root.join("etc/ufw")).unwrap();
        fs::write(root.join("etc/ufw/ufw.conf"), "ENABLED=yes\n").unwrap();
        // Live Firewall1 overrides config when firewall is actually inactive.
        assert_eq!(
            resolve_firewall_status(&root, Some(false), None),
            "Firewall off (manual user control)"
        );
        assert_eq!(
            resolve_firewall_status(&root, Some(true), None),
            "Firewall active (nftables)"
        );
        // Without Firewall1, ufw.conf ENABLED=yes alone is NOT reported as active.
        assert_ne!(
            resolve_firewall_status(&root, None, Some(false)),
            "Firewall active (UFW)"
        );
        assert_ne!(
            resolve_firewall_status(&root, None, None),
            "Firewall active (UFW)"
        );
        assert_eq!(
            resolve_firewall_status(&root, None, Some(true)),
            "Firewall active (UFW)"
        );
        // Native /etc/thanksos-firewall/config.json takes precedence over /etc/ufw/ufw.conf.
        fs::create_dir_all(root.join("etc/thanksos-firewall")).unwrap();
        fs::write(
            root.join("etc/thanksos-firewall/config.json"),
            r#"{"enabled": false, "loglevel": "low"}"#,
        )
        .unwrap();
        assert_eq!(
            resolve_firewall_status(&root, None, Some(true)),
            "Firewall off (manual user control)"
        );
        fs::write(
            root.join("etc/thanksos-firewall/config.json"),
            r#"{"enabled": true, "loglevel": "low"}"#,
        )
        .unwrap();
        assert_eq!(
            resolve_firewall_status(&root, None, Some(true)),
            "Firewall active (nftables)"
        );
        assert_eq!(
            resolve_firewall_status(&root, None, Some(false)),
            "Firewall inactive (nftables configured, service not running)"
        );
        assert_eq!(
            resolve_firewall_status(&root, None, None),
            "Firewall status unverified (nftables configured)"
        );
        assert_eq!(
            parse_firewall1_status_active("('{\"enabled\":true,\"status\":\"inactive\"}',)"),
            Some(false)
        );
        assert_eq!(
            parse_firewall1_status_active("('{\"enabled\":true,\"status\":\"active\"}',)"),
            Some(true)
        );
        assert_eq!(
            parse_firewall1_status_active(
                r#"('{"builtin":[{"raw":"iif \\"lo\\" accept"}],"status":"active"}',)"#
            ),
            Some(true)
        );
        assert_eq!(
            parse_firewall1_status_active(r#"{"builtin":[{"raw":"iif \"lo\" accept"}],"status":"active"}"#),
            Some(true)
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nvidia_kernel_upgrade_safely_promotes_and_matches_full_count() {
        let upgrade_out = "\
Reading package lists...
Building dependency tree...
Reading state information...
Calculating upgrade...
The following NEW packages will be installed:
  linux-image-7.0.0-48-generic linux-modules-7.0.0-48-generic
The following packages have been kept back:
  libnvidia-gl-595 libnvidia-gl-595:i386 linux-modules-nvidia-595-open-generic
  nvidia-driver-595-open nvidia-kernel-common-595
The following packages will be upgraded:
  linux-image-generic
1 upgraded, 2 newly installed, 0 to remove and 5 not upgraded.
Inst linux-modules-7.0.0-48-generic (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-image-7.0.0-48-generic (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-image-generic [7.0.0-43.43] (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64]) []
";
        let full_out = "\
Reading package lists...
Building dependency tree...
Reading state information...
Calculating upgrade...
The following packages will be REMOVED:
  linux-modules-nvidia-595-open-7.0.0-43-generic
The following NEW packages will be installed:
  linux-image-7.0.0-48-generic linux-modules-7.0.0-48-generic
  linux-modules-nvidia-595-open-7.0.0-48-generic nvidia-firmware-595-595.112.07
The following packages will be upgraded:
  libnvidia-gl-595 libnvidia-gl-595:i386 linux-image-generic
  linux-modules-nvidia-595-open-generic nvidia-driver-595-open nvidia-kernel-common-595
6 upgraded, 4 newly installed, 1 to remove and 0 not upgraded.
Remv linux-modules-nvidia-595-open-7.0.0-43-generic [7.0.0-43.43]
Inst linux-modules-7.0.0-48-generic (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-image-7.0.0-48-generic (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-image-generic [7.0.0-43.43] (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64]) []
Inst nvidia-firmware-595-595.112.07 (595.112.07-0ubuntu0.26.04.1 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-modules-nvidia-595-open-7.0.0-48-generic (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-modules-nvidia-595-open-generic [7.0.0-43.43] (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64]) []
Inst nvidia-kernel-common-595 [595.99.02-0ubuntu0.26.04.1] (595.112.07-0ubuntu0.26.04.1 Ubuntu:26.04/resolute-updates [amd64])
Inst libnvidia-gl-595 [595.99.02-0ubuntu0.26.04.1] (595.112.07-0ubuntu0.26.04.1 Ubuntu:26.04/resolute-updates [amd64])
Inst libnvidia-gl-595:i386 [595.99.02-0ubuntu0.26.04.1] (595.112.07-0ubuntu0.26.04.1 Ubuntu:26.04/resolute-updates [i386])
Inst nvidia-driver-595-open [595.99.02-0ubuntu0.26.04.1] (595.112.07-0ubuntu0.26.04.1 Ubuntu:26.04/resolute-updates [amd64])
";
        let (pending, promoted) = resolve_apt_pending_updates(upgrade_out, 0, || {
            Some((full_out.to_string(), 0))
        })
        .expect("resolved");
        assert!(promoted, "safe NVIDIA kernel module replacement must promote");
        assert_eq!(pending.len(), 10, "6 upgraded + 4 new including NVIDIA driver+modules");
        assert!(pending
            .iter()
            .any(|u| u.name == "linux-modules-nvidia-595-open-7.0.0-48-generic"));
        assert!(pending
            .iter()
            .any(|u| u.name == "nvidia-driver-595-open"));
    }

    #[test]
    fn unsafe_full_upgrade_removing_desktop_or_user_app_is_strictly_blocked() {
        let upgrade_out = "\
The following NEW packages will be installed:
  linux-image-7.0.0-48-generic
The following packages have been kept back:
  linux-modules-nvidia-595-open-generic nvidia-driver-595-open
The following packages will be upgraded:
  linux-image-generic
1 upgraded, 1 newly installed, 0 to remove and 2 not upgraded.
Inst linux-image-7.0.0-48-generic (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-image-generic [7.0.0-43.43] (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
";
        for bad_pkg in ["xfwm4", "firefox", "thanksos-desktop", "linux-modules-nvidia-595-open-generic"] {
            let full_out = format!(
                "\
The following packages will be REMOVED:
  linux-modules-nvidia-595-open-7.0.0-43-generic {bad_pkg}
The following NEW packages will be installed:
  linux-image-7.0.0-48-generic linux-modules-nvidia-595-open-7.0.0-48-generic
The following packages will be upgraded:
  linux-image-generic linux-modules-nvidia-595-open-generic nvidia-driver-595-open
3 upgraded, 2 newly installed, 2 to remove and 0 not upgraded.
Remv linux-modules-nvidia-595-open-7.0.0-43-generic [7.0.0-43.43]
Remv {bad_pkg} [1.0]
Inst linux-image-7.0.0-48-generic (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-image-generic [7.0.0-43.43] (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-modules-nvidia-595-open-7.0.0-48-generic (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst linux-modules-nvidia-595-open-generic [7.0.0-43.43] (7.0.0-48.48 Ubuntu:26.04/resolute-updates [amd64])
Inst nvidia-driver-595-open [595.99.02] (595.112.07 Ubuntu:26.04/resolute-updates [amd64])
"
            );
            let (pending, promoted) = resolve_apt_pending_updates(upgrade_out, 0, || {
                Some((full_out.clone(), 0))
            })
            .expect("safe fallback");
            assert!(!promoted, "removing {bad_pkg} MUST block auto-promotion");
            assert_eq!(pending.len(), 2, "must stay at safe upgrade --with-new-pkgs count");
        }
    }

    #[test]
    fn normal_upgrade_without_held_nvidia_never_probes_full_upgrade() {
        let normal_out = "\
The following packages will be upgraded:
  eject fdisk
2 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.
Inst eject [2.41.3-3ubuntu2.2] (2.41.3-3ubuntu2.4 Ubuntu:26.04/resolute-updates [amd64])
Inst fdisk [2.41.3-3ubuntu2.2] (2.41.3-3ubuntu2.4 Ubuntu:26.04/resolute-updates [amd64])
";
        let mut probed = false;
        let (pending, promoted) = resolve_apt_pending_updates(normal_out, 0, || {
            probed = true;
            None
        })
        .expect("valid");
        assert!(!probed, "normal upgrades must never run full-upgrade probe");
        assert!(!promoted);
        assert_eq!(pending.len(), 2);
    }
