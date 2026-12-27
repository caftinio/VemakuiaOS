// Tests moved from src/packages.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use crate::error::Kind;

    const T: &str = "0123456789abcdef";

    fn check(v: Value) -> Result<Request> {
        let mut v = v;
        v["token"] = json!(T);
        check_request(&v.to_string())
    }

    #[test]
    fn requests_are_checked_completely() {
        for v in [
            json!({"op": "install", "packages": ["hello", "libc6:i386", "g++"], "debconf": true, "note": "why"}),
            json!({"op": "refresh"}),
            json!({"op": "deb", "deb": "/home/u/a b.deb", "sha256": "a".repeat(64)}),
            json!({"op": "change", "packages": ["a1"], "remove": ["b1"], "accept": {"remove": ["b1"]}}),
            json!({"op": "install", "packages": ["f1"], "expect": {"folder": "/usr/share/fonts", "min": 3}}),
            json!({"op": "install", "packages": ["f1"], "components": ["universe"], "restore": {"type": "Driver", "skip": true}}),
        ] {
            assert!(check(v.clone()).is_ok(), "{v}");
        }
        for v in [
            json!({"op": "dist-upgrade"}), json!({"op": "install"}), json!({"op": "refresh", "packages": ["a1"]}),
            json!({"op": "install", "packages": ["--purge"]}), json!({"op": "install", "packages": ["bash-"]}),
            json!({"op": "install", "packages": ["a1", "a1"]}), json!({"op": "install", "packages": "a1"}),
            json!({"op": "install", "packages": ["/tmp/x.deb"]}), json!({"op": "install", "packages": ["a1=1.0"]}),
            json!({"op": "install", "packages": ["a1"], "surprise": 1}),
            json!({"op": "remove", "packages": ["sudo"]}), json!({"op": "purge", "packages": ["apt:amd64"]}),
            json!({"op": "install", "packages": ["a1"], "accept": {"remove": ["systemd"]}}),
            json!({"op": "install", "packages": ["a1"], "accept": {"other": []}}),
            json!({"op": "change", "packages": ["a1"], "remove": ["a1:i386"]}),
            json!({"op": "install", "packages": ["a1"], "remove": ["b1"]}),
            json!({"op": "deb", "deb": "/home/u/a.deb"}), json!({"op": "deb", "deb": "a.deb", "sha256": "a".repeat(64)}),
            json!({"op": "deb", "deb": "/home/../a.deb", "sha256": "a".repeat(64)}),
            json!({"op": "deb", "deb": "/home//a.deb", "sha256": "a".repeat(64)}),
            json!({"op": "deb", "deb": "/a\n.deb", "sha256": "a".repeat(64)}),
            json!({"op": "deb", "deb": "/a.deb", "sha256": "A".repeat(64)}),
            json!({"op": "install", "packages": ["a1"], "deb": "/a.deb"}),
            json!({"op": "install", "packages": ["a1"], "expect": {"folder": "/usr/share/../x"}}),
            json!({"op": "install", "packages": ["a1"], "expect": {"folder": "/etc"}}),
            json!({"op": "install", "packages": ["a1"], "components": ["main"]}),
            json!({"op": "install", "packages": ["a1"], "restore": {"type": "Other"}}),
            json!({"op": "install", "packages": ["a1"], "note": "a\nb"}),
        ] {
            assert_eq!(check(v.clone()).unwrap_err().kind, Kind::Invalid, "{v}");
        }
        for no in ["", "[]", "{", r#"{"op":"refresh"}"#, r#"{"op":"refresh","token":"../../x/y/z/a/b/c"}"#] {
            assert!(check_request(no).is_err(), "{no}");
        }
        assert!(check_clean(&json!({"token": T, "cache": ["a1_1%3a2_all.deb"]}).to_string()).is_ok());
        for v in [json!({"cache": ["../a_1_all.deb"]}), json!({"kernels": ["bash"]}), json!({"sets": [".."]}), json!({})] {
            let mut v = v;
            v["token"] = json!(T);
            assert!(check_clean(&v.to_string()).is_err(), "{v}");
        }
    }

    #[test]
    fn simulation_and_real_run_differ_only_in_the_switches() {
        let c = Change::new("install", vec!["a1".into()], Accept::default());
        assert_eq!(command(&c, true, None).unwrap(), ["-s", "install", "a1"]);
        let real = command(&c, false, Some(7)).unwrap();
        assert!(real.contains(&"--no-remove".to_string()) && real.contains(&"APT::Status-Fd=7".to_string()));
        assert!(real.ends_with(&["install".into(), "a1".into()]));
        for op in OPS {
            let mut c = Change::new(op, vec![], Accept { remove: vec!["x1".into()], downgrade: vec!["y1".into()] });
            if *op == "deb" {
                assert!(command(&c, false, None).is_err());
                c.files = vec!["/s/a.deb".into()];
            }
            let a = command(&c, false, None).unwrap().join(" ");
            for never in ["dist-upgrade", "held", "essential", "unauthenticated", "force-yes", "insecure"] {
                assert!(!a.contains(never), "{a}");
            }
        }
        assert!(command(&Change { files: vec!["a.deb".into()], ..c }, false, None).is_err());
    }

    const SIM: &str = "\
The following packages will be REMOVED:
  old1
The following packages will be DOWNGRADED:
  down1
The following packages have been kept back:
  kept1 kept2
Inst new1 (1.0 Main:1/x [amd64])
Inst up1 [1.0] (2.0 Main:1/x-security, Main:1/x-updates [amd64]) []
Inst down1 [3.0] (2.0 Main:1/x [all])
Inst same1 [1.0] (1.0 Main:1/x [amd64])
Remv old1 [0.9]
Conf new1 (1.0 Main:1/x [amd64])
W: careful
";

    #[test]
    fn plans_are_read_and_compared_with_what_was_accepted() {
        let p = Plan::parse(SIM, Some(0));
        assert!(p.ok);
        assert_eq!((p.install.len(), p.upgrade.len(), p.downgrade.len(), p.reinstall.len(), p.remove.len()), (1, 1, 1, 1, 1));
        assert_eq!((p.upgrade[0].from.as_deref(), p.list("kept_back").len()), (Some("1.0"), 2));
        let mut c = Change::new("install", vec!["new1".into()], Accept::default());
        let e = p.check(&c).unwrap_err();
        assert_eq!(e.kind, Kind::PlanChanged);
        let v: Value = serde_json::from_str(&e.message).unwrap();
        assert_eq!(v["unaccepted"], json!({"remove": ["old1"], "downgrade": ["down1"]}));
        assert_eq!((&v["plan"]["upgrade"][0]["security"], &v["plan"]["remove"][0]["version"]), (&json!(true), &json!("0.9")));
        c.accept = Accept { remove: vec!["old1".into()], downgrade: vec!["down1".into()] };
        assert!(p.check(&c).is_ok());
        c.op = "autoremove".into();
        c.accept.remove.push("more1".into());
        assert_eq!(p.check(&c).unwrap_err().kind, Kind::PlanChanged);
        // A line about a change that is not understood is never skipped.
        for l in ["Inst new1 what", "Inst -x (1 a [all])", "Remv ;x", "E: broken"] {
            assert!(!Plan::parse(l, Some(0)).ok, "{l}");
        }
        assert!(!Plan::parse("", None).ok && !Plan::parse("x", Some(100)).ok);
        let held = Plan::parse("The following held packages will be changed:\n  h1\n", Some(0));
        assert_eq!(held.check(&c).unwrap_err().kind, Kind::Invalid);
        let crit = Plan::parse("Remv sudo [1]\n", Some(0));
        assert_eq!(crit.check(&c).unwrap_err().kind, Kind::Invalid);
        assert!(Plan::parse("E: Unable to locate package x1", Some(100)).missing_candidate());
    }

    #[test]
    fn only_harmless_refresh_failures_are_tolerated() {
        let t = |l: &[&str]| partial_refresh_ok(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let host = facts("archive").next().unwrap();
        assert!(t(&["Err:1 https://example.org/x stable", "E: Failed to fetch https://example.org/x  Connection failed", "E: Some index files failed to download."]));
        assert!(!t(&[]) && !t(&["E: other"]));
        assert!(!t(&[&format!("Err:1 http://de.{host}/x stable")]) && !t(&[&format!("Err:1 http://{host}/x stable")]));
        for bad in ["Hash Sum mismatch", "NO_PUBKEY 1", "The certificate is NOT trusted", "The repository is not signed.", "W: GPG error: x"] {
            assert!(!t(&["Err:1 https://example.org/x stable", bad]), "{bad}");
        }
    }

    #[test]
    fn components_are_added_only_to_the_own_archive() {
        let host = facts("archive").next().unwrap();
        let text = format!("Types: deb\nURIs: http://{host}/d/\nSuites: x\nComponents: main\n\nTypes: deb\nURIs: https://example.org/\nComponents: main\n");
        let new = add_component(&text, "universe", true);
        assert_eq!(new, text.replacen("Components: main\n", "Components: main universe\n", 1));
        assert_eq!(add_component(&new, "universe", true), new);
        let l = format!("deb [arch=amd64] http://{host}/d x main # a\ndeb https://example.org/ x main\n# deb http://{host}/d x main\n");
        assert_eq!(add_component(&l, "universe", false), l.replacen("x main # a", "x main universe # a", 1));
        assert!(!own_host(&format!("http://{host}.example.org/")) && !own_host(&format!("http://x{host}/")));
    }

    #[test]
    fn patterns_are_simple() {
        assert!(glob_match(b"*.ttf", b"a.ttf") && glob_match(b"a?c", b"abc") && !glob_match(b"*.ttf", b"a.txt"));
        assert!(cache_name("a1_1%3a2-3_amd64.deb").is_some_and(|x| x.1 == "1:2-3"));
        for no in ["a1.deb", "../a_1_all.deb", "a1_1_all.deb/x", "a1_1_all_x.deb", "A1_1_all.deb"] {
            assert!(cache_name(no).is_none(), "{no}");
        }
    }

    #[test]
    fn critical_and_structured_versions_are_enforced() {
        for pkg in [
            "thanksos-shell-rs", "thanksos-shell", "thanksos-shell-bin", "thanksos-dm", "thanksos-wm", "thanksos-sessiond",
            "thanksos-helperd", "thanksos-greeter", "thanksos-sched", "thanksos-lockscreen", "thanksos-desktop",
            "thanksos-release", "btrfs-progs", "cryptsetup",
            "cryptsetup-initramfs", "initramfs-tools", "shim-signed", "grub-efi-amd64-signed",
            "grub-efi-amd64-bin", "grub-pc", "grub-pc-bin", "grub2-common",
        ] {
            assert_eq!(check(json!({"op": "remove", "packages": [pkg]})).unwrap_err().kind, Kind::Invalid, "{pkg}");
            assert_eq!(
                check(json!({"op": "install", "packages": ["curl"], "accept": {"remove": [pkg]}})).unwrap_err().kind,
                Kind::Invalid,
                "{pkg}"
            );
        }
        let ok_req = check(json!({
            "op": "install",
            "packages": ["curl:amd64", "old-helper:amd64"],
            "versions": {"curl:amd64": "8.10.0-1", "old-helper:amd64": "1.2-1"},
            "accept": {"downgrade": ["curl"]}
        }))
        .unwrap();
        let argv = command(&ok_req.change, true, None).unwrap();
        assert!(argv.contains(&"curl:amd64=8.10.0-1".to_string()), "{argv:?}");
        assert!(argv.contains(&"old-helper:amd64=1.2-1".to_string()), "{argv:?}");
        for bad in [
            json!({"op": "install", "packages": ["curl"], "versions": {"other": "1.0"}}),
            json!({"op": "install", "packages": ["curl"], "versions": {"curl": "-bad"}}),
            json!({"op": "install", "packages": ["curl"], "versions": {"curl": "1.0;id"}}),
            json!({"op": "remove", "packages": ["curl"], "versions": {"curl": "1.0"}}),
        ] {
            assert_eq!(check(bad.clone()).unwrap_err().kind, Kind::Invalid, "{bad}");
        }
    }

    #[test]
    fn plan_check_preserves_package_architecture() {
        let p = Plan::parse("Remv libfoo [1.0]\n", Some(0));
        let c_i386 = Change::new(
            "install",
            vec!["bar".into()],
            Accept { remove: vec!["libfoo:i386".into()], downgrade: vec![] },
        );
        assert_eq!(p.check(&c_i386).unwrap_err().kind, Kind::PlanChanged);
        let p_i386 = Plan::parse("Remv libfoo:i386 [1.0]\n", Some(0));
        let c_native = Change::new(
            "install",
            vec!["bar".into()],
            Accept { remove: vec!["libfoo".into()], downgrade: vec![] },
        );
        assert_eq!(p_i386.check(&c_native).unwrap_err().kind, Kind::PlanChanged);
        assert!(p_i386.check(&c_i386).is_ok());
    }
