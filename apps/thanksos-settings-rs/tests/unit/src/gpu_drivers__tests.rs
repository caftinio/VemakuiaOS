// Tests moved from src/gpu_drivers.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use std::cell::RefCell;

    struct FakeBackend {
        adapters: Vec<PciAdapter>,
        kernel: String,
        cmdline: String,
        modules: Vec<(String, Option<String>)>,
        secure_boot: Option<bool>,
        installed: Vec<InstalledPkg>,
        available: Vec<AvailableBranch>,
        boot_tracks: BootTracksState,
        history: RefCell<Option<DriverSwitchHistory>>,
        boot_calls: RefCell<Vec<String>>,
    }

    impl GpuDriverBackend for FakeBackend {
        fn read_pci_adapters(&self) -> Vec<PciAdapter> {
            self.adapters.clone()
        }
        fn active_kernel_release(&self) -> String {
            self.kernel.clone()
        }
        fn cmdline(&self) -> String {
            self.cmdline.clone()
        }
        fn module_loaded(&self, name: &str) -> bool {
            self.modules.iter().any(|(m, _)| m == name)
        }
        fn module_version(&self, name: &str) -> Option<String> {
            self.modules.iter().find(|(m, _)| m == name).and_then(|(_, v)| v.clone())
        }
        fn secure_boot_enabled(&self) -> Option<bool> {
            self.secure_boot
        }
        fn installed_nvidia_packages(&self) -> Vec<InstalledPkg> {
            self.installed.clone()
        }
        fn available_nvidia_branches(&self) -> Vec<AvailableBranch> {
            self.available.clone()
        }
        fn query_boot_tracks(&self) -> BootTracksState {
            self.boot_tracks.clone()
        }
        fn set_boot_track(&self, track: &str) -> Result<String, String> {
            self.boot_calls.borrow_mut().push(track.to_string());
            Ok(format!("Armed {track}"))
        }
        fn load_history(&self) -> Option<DriverSwitchHistory> {
            self.history.borrow().clone()
        }
        fn save_history(&self, h: &DriverSwitchHistory) -> Result<(), String> {
            *self.history.borrow_mut() = Some(h.clone());
            Ok(())
        }
    }

    struct FakePkg {
        next_set: String,
        calls: RefCell<Vec<String>>,
    }
    impl PkgOps for FakePkg {
        fn install(&self, _: &[&str], _: &str, _: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
            Ok(())
        }
        fn refresh(&self, _: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
            Ok(())
        }
        fn change(
            &self,
            install: &[&str],
            remove: &[&str],
            _accept_remove: &[&str],
            _note: &str,
            p: &mut dyn FnMut(&str, f64),
        ) -> Result<JobResult, PkgError> {
            p("download", 50.0);
            p("install", 95.0);
            self.calls.borrow_mut().push(format!("change +{install:?} -{remove:?}"));
            Ok(JobResult { set_id: Some(self.next_set.clone()) })
        }
        fn undo(
            &self,
            set_id: &str,
            _accept_remove: &[&str],
            _accept_downgrade: &[&str],
            p: &mut dyn FnMut(&str, f64),
        ) -> Result<JobResult, PkgError> {
            p("install", 100.0);
            self.calls.borrow_mut().push(format!("undo {set_id}"));
            Ok(JobResult { set_id: Some(set_id.to_string()) })
        }
    }

    #[test]
    fn pci_id_classifier_covers_legacy_turing_ada_blackwell_amd_intel() {
        // Legacy Pre-1600 (Maxwell / Pascal / Volta): incompatible with -open and nvidia_rs.
        for (id, want, name) in [
            (0x13c2, NvidiaArch::Maxwell, "GTX 970"),
            (0x1c03, NvidiaArch::Pascal, "GTX 1060 6GB"),
            (0x1b06, NvidiaArch::Pascal, "GTX 1080 Ti"),
            (0x1d81, NvidiaArch::Volta, "TITAN V"),
        ] {
            let arch = classify_nvidia_pci(id);
            assert_eq!(arch, want, "{name}");
            assert!(arch.is_pre1600_legacy(), "{name} must be legacy");
            assert!(!arch.supports_open_kernel(), "{name} cannot use open kernel");
        }
        // Turing+ (GTX 16xx / RTX 20 / 30 / 40 / 50): supports Open-Kernel & nvidia_rs.
        for (id, want, name) in [
            (0x1f82, NvidiaArch::Turing, "GTX 1650"),
            (0x2184, NvidiaArch::Turing, "GTX 1660"),
            (0x1f08, NvidiaArch::Turing, "RTX 2060"),
            (0x2206, NvidiaArch::Ampere, "RTX 3080"),
            (0x2782, NvidiaArch::Ada, "RTX 4070 Ti"),
            (0x2b85, NvidiaArch::Blackwell, "RTX 5090"),
        ] {
            let arch = classify_nvidia_pci(id);
            assert_eq!(arch, want, "{name}");
            assert!(arch.supports_open_kernel(), "{name} must support open kernel");
            assert!(!arch.is_pre1600_legacy(), "{name} is not legacy");
        }
        // AMD RX 7900 XTX & Intel Iris Xe / Arc via vendor IDs.
        assert_eq!(GpuVendor::from_id(0x1002), GpuVendor::Amd);
        assert_eq!(GpuVendor::from_id(0x8086), GpuVendor::Intel);
    }

    #[test]
    fn sysfs_discovery_and_dpkg_apt_parsers() {
        let root = std::env::temp_dir().join(format!("thanksos-gpudrv-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let nv = root.join("sys/bus/pci/devices/0000:2b:00.0");
        let audio = root.join("sys/bus/pci/devices/0000:2b:00.1");
        let igpu = root.join("sys/bus/pci/devices/0000:00:02.0");
        fs::create_dir_all(&nv).unwrap();
        fs::create_dir_all(&audio).unwrap();
        fs::create_dir_all(&igpu).unwrap();
        fs::write(nv.join("vendor"), "0x10de\n").unwrap();
        fs::write(nv.join("device"), "0x2782\n").unwrap();
        fs::write(nv.join("class"), "0x030000\n").unwrap();
        fs::write(nv.join("boot_vga"), "1\n").unwrap();
        fs::write(audio.join("vendor"), "0x10de\n").unwrap();
        fs::write(audio.join("device"), "0x22bc\n").unwrap();
        fs::write(audio.join("class"), "0x040300\n").unwrap();
        fs::write(igpu.join("vendor"), "0x8086\n").unwrap();
        fs::write(igpu.join("device"), "0x46a6\n").unwrap();
        fs::write(igpu.join("class"), "0x030000\n").unwrap();
        fs::create_dir_all(root.join("usr/share/misc")).unwrap();
        fs::write(
            root.join("usr/share/misc/pci.ids"),
            "10de  NVIDIA Corporation\n\t2782  AD104 [GeForce RTX 4070 Ti]\n8086  Intel Corporation\n\t46a6  Alder Lake-P GT2 [Iris Xe Graphics]\n",
        )
        .unwrap();

        let adapters = discover_pci_adapters(&root);
        assert_eq!(adapters.len(), 2, "audio function excluded");
        assert_eq!(adapters[0].model, "Iris Xe Graphics");
        assert_eq!(adapters[0].vendor, GpuVendor::Intel);
        assert_eq!(adapters[1].model, "GeForce RTX 4070 Ti");
        assert_eq!(adapters[1].nvidia_arch, Some(NvidiaArch::Ada));
        assert!(adapters[1].boot_vga);
        let _ = fs::remove_dir_all(&root);

        let dpkg = "\
nvidia-driver-620-open\thold ok installed\t620.73.04-0ubuntu0.26.04.1
nvidia-dkms-595-open\tdeinstall ok config-files\t595.112.07
nvidia-prime\tinstall ok installed\t0.8.17
";
        let inst = parse_dpkg_query_lines(dpkg);
        assert_eq!(inst.len(), 2);
        assert_eq!(detect_installed_branch(&inst).as_deref(), Some("620-open"));

        let apt = "\
nvidia-driver-620-open - NVIDIA driver (open kernel) metapackage
nvidia-driver-595-open - NVIDIA driver (open kernel) metapackage
nvidia-driver-580 - NVIDIA driver metapackage
nvidia-driver-550-server - server metapackage
";
        let branches = parse_apt_search_branches(apt);
        assert_eq!(branches.len(), 3, "server excluded");
        assert_eq!(branches[0].package, "nvidia-driver-620-open");
        assert!(!branches[2].open_kernel);
    }

    #[test]
    fn legacy_gtx_1080_ti_switch_and_rollback_flow() {
        let backend = FakeBackend {
            adapters: vec![PciAdapter {
                pci_slot: "0000:01:00.0".into(),
                vendor_id: VENDOR_NVIDIA,
                device_id: 0x1b06,
                vendor: GpuVendor::Nvidia,
                model: "GeForce GTX 1080 Ti".into(),
                driver: "nouveau".into(),
                nvidia_arch: Some(NvidiaArch::Pascal),
                boot_vga: true,
            }],
            kernel: "7.3.8-thanksos3".into(),
            cmdline: String::new(),
            modules: vec![("nouveau".into(), None)],
            secure_boot: Some(false),
            installed: vec![
                InstalledPkg { name: "nvidia-driver-595-open".into(), version: "595.1".into(), held: false },
                InstalledPkg { name: "nvidia-prime".into(), version: "0.8".into(), held: false },
            ],
            available: parse_apt_search_branches(
                "nvidia-driver-595-open - open\nnvidia-driver-580 - proprietary\n",
            ),
            boot_tracks: BootTracksState::default(),
            history: RefCell::new(None),
            boot_calls: RefCell::new(Vec::new()),
        };

        let st = load_state_with(&backend);
        assert!(st.legacy_nvidia_only());
        assert!(!st.has_turing_plus_nvidia);
        assert_eq!(st.removable_nvidia_packages(), vec!["nvidia-driver-595-open"]);

        let pkg = FakePkg { next_set: "set-nv-580".into(), calls: RefCell::new(Vec::new()) };
        let mut pcts = Vec::new();
        let out = switch_apt_branch_with(&backend, &pkg, &st, "nvidia-driver-580", &mut |s| {
            pcts.push(stage_percent(s));
        })
        .unwrap();
        assert!(out.needs_reboot);
        assert_eq!(backend.history.borrow().as_ref().unwrap().last_set_id.as_deref(), Some("set-nv-580"));
        assert!(pcts.len() >= 2);

        // Reload state with new history and undo.
        let st2 = load_state_with(&backend);
        let undo_out = undo_last_apt_switch_with(&backend, &pkg, &st2, &mut |_| {}).unwrap();
        assert!(undo_out.needs_reboot);
        assert_eq!(backend.history.borrow().as_ref().unwrap().last_set_id, None);
        assert!(pkg.calls.borrow().iter().any(|c| c == "undo set-nv-580"));

        // Mesa switch cleans NVIDIA packages only (never nvidia-prime or mesa).
        let mesa_out = switch_to_mesa_with(&backend, &pkg, &st, &mut |_| {}).unwrap();
        assert!(mesa_out.needs_reboot);
        assert!(pkg.calls.borrow().iter().any(|c| c.contains("change +[] -[\"nvidia-driver-595-open\"]")));
    }

    #[test]
    fn boot_track_switch_rejects_bad_and_delegates_valid() {
        let backend = FakeBackend {
            adapters: Vec::new(),
            kernel: "7.3.8-thanksos3".into(),
            cmdline: String::new(),
            modules: Vec::new(),
            secure_boot: Some(false),
            installed: Vec::new(),
            available: Vec::new(),
            boot_tracks: BootTracksState { available: true, ..BootTracksState::default() },
            history: RefCell::new(None),
            boot_calls: RefCell::new(Vec::new()),
        };
        assert!(set_boot_track_with(&backend, "bad").is_err());
        assert!(backend.boot_calls.borrow().is_empty());
        assert!(set_boot_track_with(&backend, "rust").is_ok());
        assert!(set_boot_track_with(&backend, "stock").is_ok());
        assert_eq!(*backend.boot_calls.borrow(), vec!["rust", "stock"]);
    }

    #[test]
    fn resolve_selected_branch_prioritizes_selection_installed_cache_and_fallback() {
        let mut st = sample_state_rtx_with_tracks();
        // Default on Track B selects installed branch (620-open).
        let b_def = resolve_selected_branch(&st.open_branches, None, st.installed_branch.as_deref()).unwrap();
        assert_eq!(b_def.package, "nvidia-driver-620-open");
        // Explicit selection overrides installed branch.
        let b_sel = resolve_selected_branch(&st.open_branches, Some("nvidia-driver-595-open"), st.installed_branch.as_deref()).unwrap();
        assert_eq!(b_sel.package, "nvidia-driver-595-open");

        // Track C: neither 580 nor 550 is installed, both in cache -> newest in cache (580).
        let c_def = resolve_selected_branch(&st.proprietary_branches, None, st.installed_branch.as_deref()).unwrap();
        assert_eq!(c_def.package, "nvidia-driver-580");

        // If 580 is not in cache and 550 is in cache -> defaults to newest available in cache (550).
        st.proprietary_branches[0].in_apt_cache = false;
        let c_cache = resolve_selected_branch(&st.proprietary_branches, None, st.installed_branch.as_deref()).unwrap();
        assert_eq!(c_cache.package, "nvidia-driver-550");

        // If none are in cache -> falls back to newest known (580).
        st.proprietary_branches[1].in_apt_cache = false;
        let c_none = resolve_selected_branch(&st.proprietary_branches, None, st.installed_branch.as_deref()).unwrap();
        assert_eq!(c_none.package, "nvidia-driver-580");
        assert_eq!(branch_combo_label(c_none), "580 (nvidia-driver-580)");
        assert_eq!(branch_status_key(c_none, st.installed_branch.as_deref(), false, false), "Not in APT Cache");
    }
