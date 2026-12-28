// Tests moved from src/runner.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use crate::plan::tests::{live_probe, plan};
    use std::sync::mpsc::channel;

    fn dry(plan: &InstallPlan, probe: &SystemProbe) -> (Result<RunReport, String>, Vec<ProgressEvent>) {
        dry_with(plan, probe, None)
    }

    pub(crate) const TEST_TARGET: &str = "/tmp/thanksos-setup-root-test/target";

    fn dry_with(plan: &InstallPlan, probe: &SystemProbe, steps: Option<&str>) -> (Result<RunReport, String>, Vec<ProgressEvent>) {
        let (tx, rx) = channel();
        let opts = RunOptions {
            dry_run: true,
            dry_step_delay: Duration::ZERO,
            target_dir: PathBuf::from(TEST_TARGET),
            step_command: steps.map(PathBuf::from),
            steps_in_dry_run: steps.is_some(),
            step_timeouts: step_timeouts(None),
            quiet_stdout: false,
            cancel: None,
            mountinfo: None,
        };
        let r = run_install_with(plan, probe, &opts, tx);
        (r, rx.into_iter().collect())
    }

    #[test]
    fn stale_mounts_of_a_killed_run_are_removed_before_the_in_use_check() {
        let mut pr = live_probe();
        let sda = pr.disks.iter_mut().find(|d| d.path == "/dev/sda").expect("fixture has /dev/sda");
        sda.mountpoint = Some("/tmp/thanksos-setup-root-dead01/target".into());
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        // Without the mount table, the stale mount refuses the run (as before).
        let (r, _) = dry_with(&p, &pr, None);
        assert!(r.unwrap_err().contains("in use (mounted at /tmp/thanksos-setup-root-dead01/target)"));
        let mi = "\
22 1 8:2 / / rw - ext4 /dev/sdb2 rw
101 22 8:2 / /tmp/thanksos-setup-root-dead01/target rw - btrfs /dev/sda rw
102 101 0:5 / /tmp/thanksos-setup-root-dead01/target/dev rw - devtmpfs udev rw
103 22 8:2 / /tmp/thanksos-setup-root-test/target rw - btrfs /dev/sda rw
104 22 8:9 / /mnt/thanksos-setup-root-x/target rw - ext4 /dev/sdc1 rw
";
        let (tx, _rx) = channel();
        let opts = RunOptions {
            dry_run: true,
            dry_step_delay: Duration::ZERO,
            target_dir: PathBuf::from(TEST_TARGET),
            step_command: None,
            steps_in_dry_run: false,
            step_timeouts: step_timeouts(None),
            quiet_stdout: false,
            cancel: None,
            mountinfo: Some(mi.into()),
        };
        let r = run_install_with(&p, &pr, &opts, tx).unwrap();
        assert_eq!(r.commands[0], "umount /tmp/thanksos-setup-root-dead01/target/dev");
        assert_eq!(r.commands[1], "umount /tmp/thanksos-setup-root-dead01/target");
        let wipe = r.commands.iter().position(|c| c.starts_with("wipefs")).unwrap();
        assert!(wipe > 1, "cleanup runs before the first destructive command");
        assert!(!r.commands[..wipe].iter().any(|c| c.contains("thanksos-setup-root-test")), "the own session is never cleared up front");
        assert!(!r.commands.iter().any(|c| c.contains("/mnt/thanksos-setup-root-x")), "other paths are never touched");
    }

    fn has_cmd(r: &RunReport, needle: &str) -> bool {
        r.commands.iter().any(|c| c.contains(needle))
    }

    #[test]
    fn install_step_contract_uefi() {
        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p.oobe.scale = Some(1.5);
        p.oobe.theme = "dark".into();
        let (r, ev) = dry_with(&p, &live_probe(), Some(STEP_COMMAND));
        let r = r.unwrap();
        let steps: Vec<&str> = r
            .commands
            .iter()
            .filter_map(|c| c.strip_prefix("/usr/libexec/thanksos-live/install-step "))
            .map(|c| c.split(' ').next().unwrap())
            .collect();
        assert_eq!(steps, ["espcheck", "clock", "removelive", "gpudriver", "defaults", "finish"], "UEFI: no bootpkg");
        assert!(r.commands.iter().all(|c| !c.contains("install-step") || c.ends_with(" /tmp/thanksos-setup-root-test/target")));
        let idx = |n: &str| r.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}"));
        // the profile's sequence
        assert!(idx("mount -t vfat") < idx("install-step espcheck"));
        assert!(idx("install-step espcheck") < idx("unsquashfs"));
        assert!(!has_cmd(&r, "hwclock --systohc --utc"), "install-step clock owns RTC writing so offline dual-boot never shifts");
        assert!(idx("locale-gen") < idx("install-step clock"));
        assert!(idx("useradd") < idx("install-step removelive"));
        assert!(idx("install-step defaults") < idx("update-initramfs"));
        assert!(idx("update-grub") < idx("install-step finish"));
        // the built-in steps are not run as well
        assert!(!r.commands.iter().any(|c| c.contains("efibootmgr") || c.contains("thanksos-hwsetup") || c.contains("apt-get purge") || c.contains("os-prober")));
        // the contract lines are logged in order
        let lines: Vec<&String> = r.log.iter().filter(|l| l.starts_with("thanksos-setup: run ")).collect();
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0], "thanksos-setup: run /usr/libexec/thanksos-live/install-step espcheck /tmp/thanksos-setup-root-test/target");
        assert_eq!(lines[5], "thanksos-setup: run /usr/libexec/thanksos-live/install-step finish /tmp/thanksos-setup-root-test/target");
        assert!(ev.last().unwrap().done && ev.last().unwrap().error.is_none());
        // the new user's files
        for f in ["/home/anna/.config/thanksos/session/keyboard.json", "/home/anna/.config/thanksos/shell/scale.json", "/home/anna/.config/thanksos/shell/theme.json"] {
            assert!(r.files.iter().any(|x| x == f), "{f} not written: {:?}", r.files);
        }
    }

    #[test]
    fn install_step_contract_bios_has_bootpkg_first() {
        let mut pr = live_probe();
        pr.uefi = false;
        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p.uefi = false;
        let (r, _) = dry_with(&p, &pr, Some(STEP_COMMAND));
        let r = r.unwrap();
        let steps: Vec<&str> = r.commands.iter().filter_map(|c| c.strip_prefix("/usr/libexec/thanksos-live/install-step ")).map(|c| c.split(' ').next().unwrap()).collect();
        assert_eq!(steps, ["espcheck", "clock", "bootpkg", "removelive", "gpudriver", "defaults", "finish"]);
        assert!(!r.commands.iter().any(|c| c.contains("thanksos-pool")), "the BIOS packages come from bootpkg");
    }

    #[test]
    fn target_prefix_and_timeouts() {
        let d1 = default_target_dir();
        let d2 = default_target_dir();
        assert!(d1.to_string_lossy().starts_with("/tmp/thanksos-setup-root-"));
        assert!(d1.to_string_lossy().ends_with("/target"), "must mount inside 0700 parent dir: {}", d1.display());
        assert!(is_valid_target_dir(&d1));
        assert!(is_valid_target_dir(Path::new("/run/thanksos-setup/root-abc123")));
        // Direct child of /tmp (no 0700 parent dir) MUST be rejected!
        assert!(!is_valid_target_dir(Path::new("/tmp/thanksos-setup-root-flat")));
        assert!(!is_valid_target_dir(Path::new("/tmp/thanksos-setup-root-abc/../etc")));
        assert_ne!(d1, d2, "target mount path must be unpredictable, not fixed PID");
        assert!(!d1.to_string_lossy().ends_with(&format!("-{}", std::process::id())));
        let priv_dir = create_private_temp_dir("/tmp/thanksos-setup-test-priv-").unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&priv_dir).unwrap().permissions().mode() & 0o777, 0o700);
        // Verify private child creation inside 0700 parent
        let child = create_private_mount_child_in(&priv_dir, "mnt-").unwrap();
        assert_eq!(std::fs::metadata(&child).unwrap().permissions().mode() & 0o777, 0o700);
        let _ = std::fs::remove_dir(&child);
        let _ = std::fs::remove_dir(&priv_dir);
        let (tx, _rx) = channel();
        let opts = RunOptions { dry_run: true, target_dir: PathBuf::from("/mnt/x"), ..RunOptions::default() };
        let e = run_install_with(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }), &live_probe(), &opts, tx).unwrap_err();
        assert!(e.contains("/tmp/thanksos-setup-root-"), "{e}");
        let (tx2, _rx2) = channel();
        let opts_flat = RunOptions { dry_run: true, target_dir: PathBuf::from("/tmp/thanksos-setup-root-flat"), ..RunOptions::default() };
        assert!(run_install_with(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }), &live_probe(), &opts_flat, tx2).is_err());
        let t = step_timeouts(Some(r#"{"step_timeouts": {"espcheck": 5, "finish": 0}}"#));
        assert_eq!(t[0], ("espcheck".to_string(), 5));
        assert_eq!(t.iter().find(|x| x.0 == "finish").unwrap().1, 1800, "0 is no limit: default");
        assert_eq!(step_timeouts(None).len(), 7);
        assert_eq!(step_line(Path::new(STEP_COMMAND), "finish", Path::new("/tmp/thanksos-setup-root-42/target")), "thanksos-setup: run /usr/libexec/thanksos-live/install-step finish /tmp/thanksos-setup-root-42/target");
        assert!(profile_allows_btrfs_from(None));
        assert!(!profile_allows_btrfs_from(Some(r#"{"filesystem": {"default": "ext4", "choices": ["ext4"]}}"#)));
        assert!(profile_allows_btrfs_from(Some(r#"{"filesystem": {"default": "ext4", "choices": ["ext4", "btrfs"]}}"#)));
    }

    #[test]
    fn real_exec_step_timeout_stops_the_process() {
        let mut ex = RealExec::default();
        let start = Instant::now();
        let mut lines = Vec::new();
        let r = ex.run_lines_timeout("sh", &["-c", "echo started; sleep 30"], Duration::from_millis(300), &mut |l: &str| lines.push(l.to_string()));
        assert!(r.unwrap_err().contains("did not finish within"));
        assert!(start.elapsed() < Duration::from_secs(10));
        assert_eq!(lines, ["started"]);
        let r = ex.run_lines_timeout("sh", &["-c", "echo ok"], Duration::from_secs(20), &mut |_: &str| {});
        assert!(r.is_ok());
        let r = ex.run_lines_timeout("sh", &["-c", "echo bad >&2; exit 3"], Duration::from_secs(20), &mut |_: &str| {});
        assert!(r.unwrap_err().contains("bad"));
    }

    #[test]
    fn stages_sum_to_100() {
        let s: f32 = STAGES.iter().map(|s| s.1).sum();
        assert!((s - 100.0).abs() < 0.001);
    }

    #[test]
    fn unsquashfs_progress_parse() {
        assert_eq!(parse_unsquashfs_progress("42"), Some(42.0));
        assert_eq!(parse_unsquashfs_progress(" 100 "), Some(100.0));
        assert_eq!(parse_unsquashfs_progress("[=======|      ] 1234/5678  21%"), Some(21.0));
        assert_eq!(parse_unsquashfs_progress("Parallel unsquashfs: Using 8 processors"), None);
        assert_eq!(parse_unsquashfs_progress("130"), None);
        assert_eq!(parse_unsquashfs_progress("created 1234 files"), None);
        let (sp, eta) = copy_rate(10_000_000_000, 50.0, Duration::from_secs(20));
        assert_eq!(sp, Some(250.0));
        assert_eq!(eta, Some(20));
        assert_eq!(copy_rate(0, 50.0, Duration::from_secs(20)), (None, None));
        assert_eq!(copy_rate(1, 0.0, Duration::from_secs(20)), (None, None));
    }

    #[test]
    fn dry_run_erase_disk_uefi_stream() {
        let (r, ev) = dry(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }), &live_probe());
        let r = r.unwrap();
        // events: monotonic percent, every stage seen, ends done at 100
        let mut last = -1.0;
        for e in &ev {
            assert!(e.percent + 0.001 >= last, "percent went back: {} -> {} ({})", last, e.percent, e.detail);
            last = e.percent;
            assert_eq!(e.step_count, STAGES.len());
            assert!(e.error.is_none());
        }
        let stages: std::collections::BTreeSet<usize> = ev.iter().map(|e| e.step_idx).collect();
        assert_eq!(stages.len(), STAGES.len(), "every stage reported");
        let end = ev.last().unwrap();
        assert!(end.done && end.percent == 100.0 && end.detail.contains("nothing was written"));
        assert_eq!(ev.iter().filter(|e| e.done).count(), 1);
        let copy: Vec<&ProgressEvent> = ev.iter().filter(|e| e.step_idx == 5 && e.detail.contains('%')).collect();
        assert!(copy.len() >= 20, "smooth copy progress");
        assert!(copy.last().unwrap().percent > 60.0);
        // commands, in order
        let idx = |n: &str| r.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", r.commands));
        assert!(idx("wipefs --all --force /dev/sda") < idx("sfdisk"));
        assert!(idx("sfdisk") < idx("mkfs.vfat -F 32 -n EFI /dev/sda1"));
        assert!(has_cmd(&r, "mkfs.btrfs -f -L ThanksOS /dev/sda2"));
        for sv in ["@", "@home", "@var_log", "@var_cache", "@snapshots"] {
            assert!(has_cmd(&r, &format!("btrfs subvolume create /tmp/thanksos-setup-root-test/top/{sv}")), "{sv}");
        }
        assert!(!has_cmd(&r, "top/@restore") && !has_cmd(&r, "top/@log"));
        assert!(has_cmd(&r, "chmod 0700 /tmp/thanksos-setup-root-test/top/@snapshots"));
        assert!(has_cmd(&r, "mkdir -m 0700 /tmp/thanksos-setup-root-test/top/@snapshots/.thanksos"));
        assert!(has_cmd(&r, "subvol=@var_log /dev/sda2 /tmp/thanksos-setup-root-test/target/var/log"));
        assert!(has_cmd(&r, "subvol=@var_cache /dev/sda2 /tmp/thanksos-setup-root-test/target/var/cache"));
        assert!(has_cmd(&r, "subvol=@snapshots /dev/sda2 /tmp/thanksos-setup-root-test/target/.snapshots"));
        // Parents first: / before /var/log and /var/cache.
        assert!(idx("subvol=@ /dev/sda2") < idx("subvol=@var_log") && idx("subvol=@var_log") < idx("subvol=@var_cache"));
        // The boot guard is set up after the boot menu was written.
        assert!(idx("update-grub") < idx("thanksos-snapshot boot-entries --init"));
        assert!(has_cmd(&r, "systemctl enable thanksos-restore-boot.service"));
        assert!(has_cmd(&r, "mount -t vfat -o umask=0077 /dev/sda1 /tmp/thanksos-setup-root-test/target/boot/efi"));
        assert!(idx("unsquashfs -f -percentage -d /tmp/thanksos-setup-root-test/target /cdrom/casper/filesystem.squashfs") < idx("locale-gen"));
        assert!(has_cmd(&r, "mount -t efivarfs efivarfs /tmp/thanksos-setup-root-test/target/sys/firmware/efi/efivars"));
        assert!(has_cmd(&r, "systemd-machine-id-setup --root=/tmp/thanksos-setup-root-test/target"));
        assert!(has_cmd(&r, "useradd --create-home --user-group --shell /bin/bash --comment 'Anna Smith' --groups adm,cdrom,dip,lpadmin,plugdev,sudo,sambashare,systemd-journal anna"));
        assert!(has_cmd(&r, "chpasswd"));
        assert!(!r.commands.iter().any(|c| c.contains("secret pass")), "password never logged");
        assert!(has_cmd(&r, "apt-get purge -y --no-download"));
        assert!(has_cmd(&r, "thanksos-hwsetup --distro --target /tmp/thanksos-setup-root-test/target --ram-bytes 17179869184 --locale uk_UA.UTF-8 --timezone Europe/Kyiv"));
        assert!(idx("update-initramfs -u -k all") < idx("grub-install"));
        assert!(has_cmd(&r, "grub-install --target=x86_64-efi --efi-directory=/boot/efi --bootloader-id=debian --force --uefi-secure-boot --no-nvram"));
        assert!(!r.commands.iter().any(|c| c.contains("grub-install --target=x86_64-efi") && c.contains("--recheck")), "UEFI grub-install must omit BIOS-only --recheck");
        assert!(idx("grub-install") < idx("update-grub"));
        assert!(has_cmd(&r, "efibootmgr -q -c -d /dev/sda -p 1 -L ThanksOS -l '\\EFI\\debian\\shimx64.efi'"));
        assert!(!r.commands.iter().any(|c| c == "sync"), "O5: duplicate top-level sync removed (MountGuard::release flushes target)");
        let final_umount = r
            .commands
            .iter()
            .rposition(|c| c.starts_with("umount "))
            .unwrap();
        assert!(idx("update-grub") < final_umount);
        // another system on the second disk: GRUB-lean with its menu, lean start-up image
        let bc = idx("/usr/libexec/thanksos/thanksos-bootctl --root /tmp/thanksos-setup-root-test/target install --mode grub-lean --esp /boot/efi --firmware uefi --root-uuid 00000000-0000-4000-8000-00000000d7e5 --root-fs btrfs --esp-uuid D7E5-0001 --dual-boot");
        assert!(bc < idx("update-initramfs -u -k all"), "the lean config must exist before the start-up images are built");
        // the all-drivers image for the GRUB menu, before update-grub adds its entry
        let full = idx("thanksos-bootctl kernel-added --all");
        assert!(idx("update-initramfs -u -k all") < full && full < idx("update-grub"));
        // every mount is unmounted, in reverse order (ignoring mount --make-rslave propagation flags)
        let mounts: Vec<String> = r
            .commands
            .iter()
            .filter(|c| c.starts_with("mount ") && !c.starts_with("mount --make-"))
            .map(|c| c.rsplit(' ').next().unwrap().to_string())
            .collect();
        let umounts: Vec<String> = r.commands.iter().filter(|c| c.starts_with("umount ")).map(|c| c[7..].to_string()).collect();
        assert_eq!(mounts.len(), umounts.len());
        let top = "/tmp/thanksos-setup-root-test/top".to_string();
        let mut rest: Vec<String> = mounts.into_iter().filter(|m| *m != top).collect();
        rest.reverse();
        let after_top: Vec<String> = umounts.into_iter().filter(|m| *m != top).collect();
        assert_eq!(after_top, rest, "reverse order");
        for f in ["/etc/fstab", "/etc/hostname", "/etc/locale.conf", "/etc/lightdm/lightdm.conf", "/etc/default/grub", "/var/lib/thanksos-install/clock.record"] {
            assert!(r.files.iter().any(|x| x == f), "{f} not written");
        }
        assert!(r.log.iter().any(|l| l.contains("subvol=@snapshots,nosuid,nodev,noexec")));
        assert!(r.files.iter().any(|x| x == "/etc/thanksos-restore/restore.json"), "btrfs installs are protected (F8)");
    }

    #[test]
    fn dry_run_erase_disk_alone_uses_systemd_boot() {
        let mut pr = live_probe();
        for d in pr.disks.iter_mut() {
            for part in d.partitions.iter_mut() {
                part.os_hint = None;
            }
        }
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        assert_eq!(crate::plan::boot_mode(&p, &pr), BootMode::SdBoot);
        let (r, _) = dry(&p, &pr);
        let r = r.unwrap();
        let idx = |n: &str| r.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", r.commands));
        let install = idx("/usr/libexec/thanksos/thanksos-bootctl --root /tmp/thanksos-setup-root-test/target install --mode sdboot --esp /boot/efi --firmware uefi --root-uuid 00000000-0000-4000-8000-00000000d7e5 --root-fs btrfs --esp-uuid D7E5-0001");
        assert!(!r.commands[install].contains("--dual-boot"));
        let added = idx("/usr/libexec/thanksos/thanksos-bootctl kernel-added --all");
        assert!(r.commands[added].starts_with("chroot /tmp/thanksos-setup-root-test/target "), "UKIs are built inside the new system");
        assert!(install < idx("update-initramfs -u -k all"));
        assert!(idx("update-initramfs -u -k all") < idx("grub-install"));
        assert!(idx("grub-install") < idx("update-grub"));
        assert!(idx("update-grub") < added, "the router replaces grub-install's EFI config last");
        assert!(r.log.iter().any(|l| l.starts_with("boot: sdboot")));
        let units = idx("systemctl enable thanksos-boot-bless.service thanksos-boot-heal.service");
        assert!(r.commands[units].starts_with("chroot /tmp/thanksos-setup-root-test/target "), "enabled inside the new system");
        assert!(install < units && units < added, "boot counting is never left without its blesser");
        assert!(r.log.iter().any(|l| l.contains("lean start-up image")));
    }

    #[test]
    fn systemd_boot_failure_falls_back_to_grub_lean() {
        struct FailBootctl {
            commands: Vec<String>,
        }
        impl Exec for FailBootctl {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                let line = cmdline(prog, args);
                self.commands.push(line.clone());
                if line.contains("kernel-added --all") {
                    return Err("linuxx64.efi.stub: No such file or directory".into());
                }
                Ok(match prog {
                    "blkid" => "0f0e\n".into(),
                    _ => String::new(),
                })
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn is_dry(&self) -> bool {
                true
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }
        let mut pr = live_probe();
        for d in pr.disks.iter_mut() {
            for part in d.partitions.iter_mut() {
                part.os_hint = None;
            }
        }
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let (tx, _rx) = channel();
        let mut ex = FailBootctl { commands: Vec::new() };
        let mut ctx = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex,
            tx,
            target: PathBuf::from(TEST_TARGET),
            step: 0,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        let dev = Devices { root: "/dev/sda2".into(), efi: Some("/dev/sda1".into()), disk: "/dev/sda".into(), format_root: true, format_efi: true, ..Default::default() };
        boot_loader(&mut ctx, &dev).expect("a failed systemd-boot setup never fails the install");
        assert!(ctx.report.log.iter().any(|l| l.contains("switching to the GRUB menu")));
        drop(ctx);
        let pos = |n: &str| ex.commands.iter().rposition(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", ex.commands));
        let first = |n: &str| ex.commands.iter().position(|c| c.contains(n)).unwrap();
        assert!(first("kernel-added --all") < pos("install --mode grub-lean"));
        assert!(pos("install --mode grub-lean") < pos("update-initramfs -u -k all"), "start-up images rebuilt for GRUB-lean");
        assert!(pos("update-initramfs -u -k all") < pos("update-grub"));
        assert!(pos("kernel-added --all") < pos("update-grub"), "all-drivers image for the GRUB menu");
    }

    /// The lean start-up image cannot be built: the install rolls back to the broad image with
    /// the GRUB menu instead of aborting.
    #[test]
    fn lean_initramfs_failure_rolls_back_to_the_broad_image() {
        struct FailLean {
            commands: Vec<String>,
            failed: bool,
        }
        impl Exec for FailLean {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                let line = cmdline(prog, args);
                self.commands.push(line.clone());
                if line.contains("update-initramfs -u -k all") && !self.failed {
                    self.failed = true;
                    return Err("mkinitramfs: failed to determine device for /".into());
                }
                Ok(match prog {
                    "blkid" => "0f0e\n".into(),
                    _ => String::new(),
                })
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn is_dry(&self) -> bool {
                true
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }
        let mut pr = live_probe();
        for d in pr.disks.iter_mut() {
            for part in d.partitions.iter_mut() {
                part.os_hint = None;
            }
        }
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let (tx, _rx) = channel();
        let mut ex = FailLean { commands: Vec::new(), failed: false };
        let mut ctx = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex,
            tx,
            target: PathBuf::from(TEST_TARGET),
            step: 0,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        let dev = Devices { root: "/dev/sda2".into(), efi: Some("/dev/sda1".into()), disk: "/dev/sda".into(), format_root: true, format_efi: true, ..Default::default() };
        boot_loader(&mut ctx, &dev).expect("a failed lean image rolls back instead of failing the install");
        assert!(ctx.report.log.iter().any(|l| l.contains("lean start-up image could not be built")));
        assert!(ctx.report.log.iter().any(|l| l == "boot: grub-lean with the broad start-up image"));
        drop(ctx);
        let first = |n: &str| ex.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", ex.commands));
        let last = |n: &str| ex.commands.iter().rposition(|c| c.contains(n)).unwrap();
        let broad = first("install --mode grub-lean");
        assert!(ex.commands[broad].ends_with(" --initrd full"), "{}", ex.commands[broad]);
        assert!(first("update-initramfs -u -k all") < broad && broad < last("update-initramfs -u -k all"), "rebuilt after the rollback");
        assert!(!ex.commands.iter().any(|c| c.contains("kernel-added --all") && c.contains("sdboot")));
        assert!(last("update-initramfs -u -k all") < first("grub-install") && first("grub-install") < first("update-grub"));
        assert!(first("kernel-added --all") < first("update-grub"), "all-drivers entry for the GRUB menu");
    }

    #[test]
    fn dry_run_replace_partition_keeps_esp() {
        let (r, _) = dry(
            &plan(TargetMode::ReplacePartition { root_part: "/dev/nvme0n1p4".into(), efi_part: Some("/dev/nvme0n1p1".into()) }),
            &live_probe(),
        );
        let r = r.unwrap();
        assert!(!has_cmd(&r, "sfdisk") && !r.commands.iter().any(|c| c == "wipefs --all --force /dev/nvme0n1"), "partition table untouched");
        assert!(has_cmd(&r, "wipefs --all --force /dev/nvme0n1p4"), "root partition signatures wiped before mkfs");
        assert!(!has_cmd(&r, "wipefs --all --force /dev/nvme0n1p1"), "kept ESP is never wiped");
        assert!(!has_cmd(&r, "mkfs.vfat"), "the shared ESP is never formatted");
        assert!(has_cmd(&r, "mkfs.btrfs -f -L ThanksOS /dev/nvme0n1p4"));
        assert!(!r.commands.iter().any(|c| c.contains("mkfs") && c.contains("nvme0n1p3")));
        assert!(has_cmd(&r, "efibootmgr -q -c -d /dev/nvme0n1 -p 1"));
    }

    #[test]
    fn dry_run_bios_ext4() {
        let mut pr = live_probe();
        pr.uefi = false;
        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p.uefi = false;
        p.root_fs = RootFs::Ext4;
        p.account.autologin = true;
        let (r, ev) = dry(&p, &pr);
        let r = r.unwrap();
        assert!(ev.last().unwrap().done);
        assert!(has_cmd(&r, "sfdisk --wipe always --wipe-partitions always /dev/sda"));
        assert!(has_cmd(&r, "mkfs.ext4 -F -q -L ThanksOS /dev/sda1"));
        assert!(!has_cmd(&r, "btrfs subvolume") && !has_cmd(&r, "mkfs.vfat") && !has_cmd(&r, "efivarfs"));
        assert!(
            r.commands.iter().any(|c| c.contains("apt-get install -y") && c.contains("--force-unsafe-io") && c.contains("/var/cache/thanksos-pool/")),
            "BIOS GRUB from the ISO pool with fast dpkg options: {:?}",
            r.commands
        );
        assert!(has_cmd(&r, "grub-install --target=i386-pc --recheck --force /dev/sda"));
        assert!(!has_cmd(&r, "efibootmgr"));
        assert!(has_cmd(&r, "thanksos-bootctl --root /tmp/thanksos-setup-root-test/target install --mode bios --esp /boot/efi --firmware bios"));
        assert!(has_cmd(&r, "--root-fs ext4"));
        assert!(!has_cmd(&r, "--esp-uuid"));
        assert!(has_cmd(&r, "thanksos-bootctl kernel-added --all"), "BIOS keeps an all-drivers entry too");
        assert!(has_cmd(&r, "groupadd --force --system autologin"));
        assert!(has_cmd(&r, ",autologin anna"));
        assert!(r.log.iter().any(|l| l.contains("/\text4\tdefaults,noatime,errors=remount-ro")));
        assert!(!r.files.iter().any(|x| x.contains("thanksos-restore")), "ext4: no restore.json (unchanged behaviour)");
        assert!(!has_cmd(&r, "thanksos-snapshot"));
    }

    #[test]
    fn refused_plan_sends_error_event() {
        let (r, ev) = dry(&plan(TargetMode::EraseDisk { disk: "/dev/sdb".into() }), &live_probe());
        let e = r.unwrap_err();
        assert!(e.contains("live medium"));
        assert_eq!(ev.len(), 1);
        assert!(ev[0].done && ev[0].error.as_deref() == Some(e.as_str()));
    }

    #[test]
    fn real_run_refused_under_automation_or_without_root() {
        // the test runner never has root here, and may run under automation: either refusal is fine,
        // and neither touches anything
        let (tx, rx) = channel();
        // a path that never exists: even as root outside automation the run stops before any write
        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p.squashfs_path = "/nonexistent/thanksos-setup-test.squashfs".into();
        let r = run_install(&p, &live_probe(), false, tx);
        let e = r.unwrap_err();
        assert!(e.contains("automation") || e.contains("root") || e.contains("not found"), "{e}");
        assert!(rx.into_iter().last().unwrap().done);
    }

    #[test]
    fn mount_guard_dry_reverse_and_partial() {
        let mut ex = DryExec::default();
        let mut g = MountGuard::new(true);
        for d in ["/t", "/t/home", "/t/boot/efi", "/t/proc"] {
            g.mount(&mut ex, &["--bind"], "x", Path::new(d)).unwrap();
        }
        g.unmount_from(Path::new("/t/boot/efi"), &mut ex).unwrap();
        assert_eq!(g.mounted(), [PathBuf::from("/t"), PathBuf::from("/t/home")]);
        assert!(g.release(Some(&mut ex)).is_empty());
        let um: Vec<&String> = ex.commands.iter().filter(|c| c.starts_with("umount")).collect();
        assert_eq!(um, ["umount /t/proc", "umount /t/boot/efi", "umount /t/home", "umount /t"]);
        assert!(g.mounted().is_empty());
    }

    #[test]
    fn cmdline_quoting() {
        assert_eq!(cmdline("a", &["b c", "d", "it's", ""]), "a 'b c' d 'it'\\''s' ''");
    }

    #[test]
    fn leftovers_skip_owned_files() {
        let t = crate::testutil::TempDir::new("leftovers");
        let r = t.path();
        for f in ["etc/modprobe.d/nvidia-graphics.conf", "etc/modprobe.d/other.conf", "usr/lib/systemd/system/nvidia-persistenced.service", "usr/bin/prime-select", "etc/prime-discrete"] {
            std::fs::create_dir_all(r.join(f).parent().unwrap()).unwrap();
            std::fs::write(r.join(f), "").unwrap();
        }
        std::fs::create_dir_all(r.join("var/lib/dpkg/info")).unwrap();
        std::fs::write(r.join("var/lib/dpkg/info/nvidia-compute-utils.list"), "/lib/systemd/system/nvidia-persistenced.service\n").unwrap();
        assert_eq!(nvidia_leftovers(r), ["/etc/modprobe.d/nvidia-graphics.conf", "/etc/prime-discrete", "/usr/bin/prime-select"]);
    }

    #[test]
    fn dry_run_shrink_ntfs_and_ext4() {
        use crate::plan::GIB;
        let mut pr = live_probe();
        pr.disks[2].partitions[2].used_bytes = Some(150 * GIB);
        let p = plan(TargetMode::ShrinkAndInstallAlong {
            source_part: "/dev/nvme0n1p3".into(),
            efi_part: Some("/dev/nvme0n1p1".into()),
            new_existing_bytes: 300 * GIB,
            thanksos_alloc_bytes: 200 * GIB,
        });
        let (r, ev) = dry(&p, &pr);
        let r = r.unwrap();
        assert!(ev.last().unwrap().done && ev.last().unwrap().error.is_none());
        let idx = |n: &str| r.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", r.commands));
        assert!(idx("sfdisk --no-act --no-reread /dev/nvme0n1") < idx("ntfsinfo -m /dev/nvme0n1p3"));
        assert!(idx("ntfsinfo -m /dev/nvme0n1p3") < idx("ntfsresize --no-action --no-progress-bar --size 307200Mi /dev/nvme0n1p3"));
        assert!(!r.commands.iter().any(|c| c.contains("ntfsresize") && c.contains("--no-action") && c.contains("--force")), "ntfsresize pre-check must NOT pass --force");
        assert!(idx("ntfsresize --no-action --no-progress-bar --size 307200Mi /dev/nvme0n1p3") < idx("ntfsresize --force --size 307200Mi /dev/nvme0n1p3"));
        assert!(idx("ntfsresize --force --size 307200Mi /dev/nvme0n1p3") < idx("sfdisk --no-reread /dev/nvme0n1"));
        assert!(r.log.iter().any(|l| l.contains("start=") && l.contains("size=")));
        assert!(r.log.iter().any(|l| l.contains("GRUB_TIMEOUT_STYLE=menu, GRUB_TIMEOUT=5")));
        // nvme0n1 in live_probe() has p1..=p5, so the new partition is p6
        assert!(has_cmd(&r, "mkfs.btrfs -f -L ThanksOS /dev/nvme0n1p6"));
        assert!(!has_cmd(&r, "mkfs.vfat"), "existing ESP is never formatted");
        assert!(has_cmd(&r, "mount -t vfat -o umask=0077 /dev/nvme0n1p1"));

        // ext4 shrink + gap filling (when p2 is absent, p2 is reused cleanly)
        let mut pr_gap = pr.clone();
        pr_gap.disks[2].partitions.remove(1);
        pr_gap.disks[2].partitions[2].used_bytes = Some(30 * GIB);
        let p_ext = plan(TargetMode::ShrinkAndInstallAlong {
            source_part: "/dev/nvme0n1p4".into(),
            efi_part: Some("/dev/nvme0n1p1".into()),
            new_existing_bytes: 60 * GIB,
            thanksos_alloc_bytes: 40 * GIB,
        });
        let (r_ext, _) = dry(&p_ext, &pr_gap);
        let r_ext = r_ext.unwrap();
        let idx_e = |n: &str| r_ext.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", r_ext.commands));
        assert!(idx_e("sfdisk --no-act --no-reread /dev/nvme0n1") < idx_e("e2fsck -f -p /dev/nvme0n1p4"));
        assert!(idx_e("e2fsck -f -p /dev/nvme0n1p4") < idx_e("resize2fs /dev/nvme0n1p4 61440M"));
        assert!(idx_e("resize2fs /dev/nvme0n1p4 61440M") < idx_e("sfdisk --no-reread /dev/nvme0n1"));
        assert!(has_cmd(&r_ext, "mkfs.btrfs -f -L ThanksOS /dev/nvme0n1p2"));

        // BIOS shrink (no ESP; GPT disk with BIOS boot partition)
        let mut pr_bios = live_probe();
        pr_bios.uefi = false;
        pr_bios.disks[2].partitions[1].parttype = crate::probe::BIOS_GRUB_PARTTYPE.into();
        pr_bios.disks[2].partitions[2].used_bytes = Some(150 * GIB);
        let mut p_bios = plan(TargetMode::ShrinkAndInstallAlong {
            source_part: "/dev/nvme0n1p3".into(),
            efi_part: None,
            new_existing_bytes: 300 * GIB,
            thanksos_alloc_bytes: 200 * GIB,
        });
        p_bios.uefi = false;
        let (r_bios, _) = dry(&p_bios, &pr_bios);
        let r_bios = r_bios.unwrap();
        assert!(!has_cmd(&r_bios, "mount -t vfat"));
        assert!(has_cmd(&r_bios, "grub-install --target=i386-pc --recheck --force /dev/nvme0n1"));
    }

    #[test]
    fn dry_run_luks2_encryption_commands_and_crypttab() {
        // P0-1: UEFI + LUKS2 uses EraseDisk with p1=512M ESP, p2=1024M ext4 /boot, p3=LUKS2 root,
        // mounts /boot before /boot/efi, writes KEYMAP=y, and NEVER writes 60-thanksos-luks.cfg.
        let pr = live_probe();
        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p.encrypt_luks2 = true;
        p.luks_passphrase = "TopSecret#Luks2Pass".into();
        let (r, ev) = dry(&p, &pr);
        let r = r.unwrap();
        assert!(ev.last().unwrap().done && ev.last().unwrap().error.is_none());
        let idx = |n: &str| r.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", r.commands));
        let boot_mkfs = idx("mkfs.ext4 -F -q -L 'THANKSOS BOOT' /dev/sda2");
        let wipe_luks = idx("wipefs --all --force /dev/sda3");
        let fmt_pos = idx("cryptsetup luksFormat --type luks2 --cipher aes-xts-plain64 --key-size 512 --hash sha512 --pbkdf argon2id --batch-mode --key-file - /dev/sda3");
        let open_pos = idx("cryptsetup open --key-file - /dev/sda3 cryptroot");
        let mkfs_pos = idx("mkfs.btrfs -f -L ThanksOS /dev/mapper/cryptroot");
        let mount_boot = idx("mount -t ext4 -o defaults /dev/sda2 /tmp/thanksos-setup-root-test/target/boot");
        let mount_efi = idx("mount -t vfat -o umask=0077 /dev/sda1 /tmp/thanksos-setup-root-test/target/boot/efi");
        let setupcon_pos = idx("setupcon --save-only");
        let initrd_pos = idx("update-initramfs -u -k all");
        let close_pos = idx("cryptsetup close cryptroot");
        assert!(boot_mkfs < wipe_luks && wipe_luks < fmt_pos && fmt_pos < open_pos && open_pos < mkfs_pos);
        assert!(mount_boot < mount_efi, "/boot MUST mount before /boot/efi");
        assert!(mkfs_pos < setupcon_pos && setupcon_pos < initrd_pos && initrd_pos < close_pos);
        let bc = r.commands.iter().position(|c| c.contains("thanksos-bootctl") && c.contains(" install ")).expect("boot setup");
        assert!(r.commands[bc].contains(" --luks"), "{}", r.commands[bc]);
        assert!(bc < initrd_pos);
        let last_umount = r.commands.iter().rposition(|c| c.starts_with("umount ")).unwrap();
        assert!(last_umount < close_pos, "cryptsetup close must happen after all unmounts");
        assert!(r.files.iter().any(|f| f == "/etc/crypttab"));
        assert!(r.files.iter().any(|f| f == "/etc/initramfs-tools/initramfs.conf"));
        assert!(!r.files.iter().any(|f| f.contains("60-thanksos-luks.cfg")), "separate /boot must NOT emit GRUB_ENABLE_CRYPTODISK");
        assert!(r.log.iter().any(|l| l.contains("KEYMAP=y")));
        assert!(r.log.iter().any(|l| l.contains("\t/boot\text4\tdefaults\t0\t2")));
        assert!(r.log.iter().any(|l| l.contains("cryptroot\tUUID=00000000-0000-4000-8000-00000000d7e5\tnone\tluks,discard,initramfs")));
        assert!(r.log.iter().any(|l| l.contains("UUID=11111111-2222-4000-8000-00000000c207\t/\tbtrfs")));
        assert!(!r.commands.iter().any(|c| c.contains("TopSecret#Luks2Pass")));
        assert!(!r.log.iter().any(|l| l.contains("TopSecret#Luks2Pass")));

        // BIOS + EraseDisk + LUKS2: p1=1024M bootable ext4 /boot, p2=LUKS2 root, zero cryptodisk drop-in
        let mut pr_bios = live_probe();
        pr_bios.uefi = false;
        let mut p_bios = p.clone();
        p_bios.uefi = false;
        let (r_b, _) = dry(&p_bios, &pr_bios);
        let r_b = r_b.unwrap();
        assert!(has_cmd(&r_b, "mkfs.ext4 -F -q -L 'THANKSOS BOOT' /dev/sda1"));
        assert!(has_cmd(&r_b, "cryptsetup luksFormat --type luks2 --cipher aes-xts-plain64 --key-size 512 --hash sha512 --pbkdf argon2id --batch-mode --key-file - /dev/sda2"));
        assert!(!r_b.files.iter().any(|f| f.contains("60-thanksos-luks.cfg")));
        assert!(r_b.log.iter().any(|l| l.contains("\t/boot\text4\tdefaults\t0\t2")));
    }

    #[test]
    fn real_exec_allow_codes_and_sparse_sfdisk_validation() {
        let mut ex = RealExec::default();
        // Accepts code 0 and 1, rejects code 2, and uses stdout fallback when stderr is empty
        assert_eq!(ex.run_allow_codes("sh", &["-c", "echo ok; exit 1"], None, &[0, 1]).unwrap(), (1, "ok\n".into()));
        let err = ex.run_allow_codes("sh", &["-c", "echo fatal-stdout-reason; exit 4"], None, &[0, 1]).unwrap_err();
        assert!(err.contains("fatal-stdout-reason"), "{err}");

        // Verify sparse-image GPT sfdisk -J / --no-act / --append / readback AND 4-primary MBR refusal
        let td = crate::testutil::TempDir::new("sfdisk-real");
        let gpt_img = td.path().join("gpt.img");
        std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&gpt_img).unwrap().set_len(26 * 1024 * 1024 * 1024).unwrap();
        let gpt_s = format!(
            "label: gpt\nstart=2048, size={}, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7\n",
            25 * 1024 * 1024 * 1024u64 / 512
        );
        ex.run("sfdisk", &[gpt_img.to_str().unwrap()], Some(&gpt_s)).unwrap();
        let before_j = ex.run("sfdisk", &["-J", gpt_img.to_str().unwrap()], None).unwrap();
        let before_tbl = crate::shrink::parse_sfdisk_json(&before_j).unwrap();
        let p1 = before_tbl.partitions[0].node.clone();
        let dump = ex.run("sfdisk", &["-d", gpt_img.to_str().unwrap()], None).unwrap();
        let geom = crate::shrink::compute_shrink_sfdisk_geom(&before_tbl, &p1, 4 * crate::plan::GIB, 20 * crate::plan::GIB).unwrap();
        let noact_s = crate::shrink::build_sfdisk_noact_script(&dump, &p1, &geom).unwrap();
        let noact_out = ex.run("sfdisk", &["--no-act", "--no-reread", gpt_img.to_str().unwrap()], Some(&noact_s)).unwrap();
        crate::shrink::verify_sfdisk_noact_output(&noact_out, before_tbl.partitions.len()).unwrap();

        // Execute atomic table write (shrunk p1 + appended p2 in ONE sfdisk call) on the temp image
        ex.run("sfdisk", &["--no-reread", gpt_img.to_str().unwrap()], Some(&noact_s)).unwrap();
        let after_j = ex.run("sfdisk", &["-J", gpt_img.to_str().unwrap()], None).unwrap();
        let after_tbl = crate::shrink::parse_sfdisk_json(&after_j).unwrap();
        let new_node = crate::shrink::find_new_sfdisk_partition(
            &before_tbl,
            &after_tbl,
            geom.new_start_sector,
            geom.create_sectors,
            Some(2),
        )
        .unwrap();
        assert_eq!(after_tbl.partitions.len(), 2);
        assert!(new_node.ends_with('2'), "{new_node}");

        // 4-primary MBR image: sfdisk --no-act catches silent "All partitions used."
        let mbr_img = td.path().join("mbr4.img");
        std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&mbr_img).unwrap().set_len(128 * 1024 * 1024).unwrap();
        let mbr_s = "label: dos\nstart=2048, size=40960, type=7\nstart=43008, size=20480, type=83\nstart=63488, size=20480, type=83\nstart=83968, size=20480, type=83\n";
        ex.run("sfdisk", &[mbr_img.to_str().unwrap()], Some(mbr_s)).unwrap();
        let out = ex.run("sfdisk", &["--no-act", "--no-reread", "--append", mbr_img.to_str().unwrap()], Some("size=20480, type=83\n")).unwrap();
        assert!(crate::shrink::verify_sfdisk_noact_output(&out, 4).is_err());
    }

    #[test]
    fn dry_run_language_extras_online_cjk_complex_and_offline() {
        // 1. Japanese online -> apt-get install -y exact packages + /etc/environment.d/65-thanksos-ime.conf
        let mut pr_on = live_probe();
        pr_on.online = true;
        let mut p_ja = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p_ja.locale_code = "ja".into();
        p_ja.region = crate::system::region_for_locale("ja").unwrap();
        p_ja.install_lang_extras = true;
        let (r_ja, ev_ja) = dry(&p_ja, &pr_on);
        let r_ja = r_ja.unwrap();
        assert!(ev_ja.last().unwrap().done && ev_ja.last().unwrap().error.is_none());
        assert!(has_cmd(&r_ja, "apt-get update"));
        assert!(has_cmd(
            &r_ja,
            "apt-get install -y fcitx5 fcitx5-mozc fcitx5-frontend-gtk3 fcitx5-frontend-gtk4 fcitx5-frontend-qt6 fonts-noto-cjk"
        ));
        assert!(has_cmd(&r_ja, "apt-get clean"), "apt cache must be cleaned after language extras install");
        assert!(r_ja.files.iter().any(|f| f == "/etc/environment.d/65-thanksos-ime.conf"));
        assert!(r_ja.files.iter().any(|f| f == "/etc/skel/.config/environment.d/65-thanksos-ime.conf"));
        assert!(r_ja.files.iter().any(|f| f == "/home/anna/.config/environment.d/65-thanksos-ime.conf"));
        assert!(r_ja.log.iter().any(|l| l.contains("GTK_IM_MODULE=fcitx") && l.contains("QT_IM_MODULE=fcitx") && l.contains("XMODIFIERS=@im=fcitx")));

        // 2. Complex script (Thai) online -> apt-get install fonts-noto-core fonts-noto-extra, NO 65-thanksos-ime.conf
        let mut p_th = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p_th.locale_code = "th".into();
        p_th.region = crate::system::region_for_locale("th").unwrap();
        p_th.install_lang_extras = true;
        let (r_th, _) = dry(&p_th, &pr_on);
        let r_th = r_th.unwrap();
        assert!(has_cmd(&r_th, "apt-get install -y fonts-noto-core fonts-noto-extra"));
        assert!(!r_th.files.iter().any(|f| f.contains("65-thanksos-ime.conf")));

        // 3. Japanese offline -> skips apt-get install & does not write 65-thanksos-ime.conf
        let mut pr_off = live_probe();
        pr_off.online = false;
        let (r_off, _) = dry(&p_ja, &pr_off);
        let r_off = r_off.unwrap();
        assert!(!has_cmd(&r_off, "fcitx5-mozc"));
        assert!(!r_off.files.iter().any(|f| f.contains("65-thanksos-ime.conf")));
        assert!(r_off.log.iter().any(|l| l.contains("offline")));

        // 4. Standard Latin/Cyrillic (uk) -> never queues extras even if online
        let mut p_uk = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p_uk.install_lang_extras = true;
        let (r_uk, _) = dry(&p_uk, &pr_on);
        let r_uk = r_uk.unwrap();
        assert!(!has_cmd(&r_uk, "apt-get install -y fonts-noto"));
        assert!(!r_uk.files.iter().any(|f| f.contains("65-thanksos-ime.conf")));
    }

    #[test]
    fn root_mount_check_and_kept_home_symlink_refusal() {
        let td = crate::testutil::TempDir::new("laser3-runner");
        let root = td.path();
        assert!(check_root_mount_empty(root).is_ok());
        std::fs::create_dir(root.join("lost+found")).unwrap();
        assert!(check_root_mount_empty(root).is_ok(), "lost+found is permitted on fresh ext4");
        std::fs::create_dir(root.join("etc")).unwrap();
        assert!(check_root_mount_empty(root).unwrap_err().contains("non-empty root filesystem"));

        let uid = unsafe { libc::geteuid() };
        let gid = unsafe { libc::getegid() };
        let home = root.join("home-alice");
        let elsewhere = root.join("elsewhere");
        std::fs::create_dir(&home).unwrap();
        std::fs::create_dir(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join(".config")).unwrap();
        assert!(
            write_user_home_file_safe(&home, ".config/thanksos/locale.json", b"{\"locale\":\"en\"}", uid, gid, false).is_err(),
            "symlink directory in kept /home must be refused"
        );
        std::fs::remove_file(home.join(".config")).unwrap();
        write_user_home_file_safe(&home, ".config/thanksos/locale.json", b"{\"locale\":\"uk\"}", uid, gid, false).unwrap();
        assert_eq!(std::fs::read_to_string(home.join(".config/thanksos/locale.json")).unwrap(), "{\"locale\":\"uk\"}");
        write_user_home_file_safe(&home, ".config/thanksos/locale.json", b"{\"locale\":\"en\"}", uid, gid, true).unwrap();
        assert_eq!(std::fs::read_to_string(home.join(".config/thanksos/locale.json")).unwrap(), "{\"locale\":\"en\"}");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    #[test]
    fn fallback_hardware_defaults_purges_vm_guest_agents_on_bare_metal() {
        let pr = live_probe();
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let (rep, _) = dry(&p, &pr);
        let rep = rep.unwrap();
        assert!(
            rep.commands.iter().any(|c| {
                c.contains("apt-get purge -y --no-download")
                    && c.contains("Dpkg::Options::=--force-unsafe-io")
                    && c.contains("DPkg::Pre-Invoke::=")
                    && c.contains("DPkg::Pre-Install-Pkgs::=")
                    && c.contains("DPkg::Post-Invoke::=")
                    && c.contains("open-vm-tools-desktop open-vm-tools spice-vdagent qemu-guest-agent")
            }),
            "fallback !uses_steps() must purge VM guest agents with fast dpkg opts & suppressed snapshot hooks: {:?}",
            rep.commands
        );
    }

    #[test]
    fn dry_run_rslave_devpts_lc_all_and_real_exec_env() {
        let (r, _) = dry(&plan(TargetMode::EraseDisk { disk: "/dev/sda".into() }), &live_probe());
        let r = r.unwrap();
        let idx = |n: &str| r.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", r.commands));
        let target_rslave = idx("mount --make-rslave /tmp/thanksos-setup-root-test/target");
        let dev_bind = idx("mount --bind /dev /tmp/thanksos-setup-root-test/target/dev");
        let dev_rslave = idx("mount --make-rslave /tmp/thanksos-setup-root-test/target/dev");
        let devpts = idx("mount -t devpts -o gid=5,mode=620,ptmxmode=0666 devpts /tmp/thanksos-setup-root-test/target/dev/pts");
        let udev_bind = idx("mount --bind /run/udev /tmp/thanksos-setup-root-test/target/run/udev");
        let udev_rslave = idx("mount --make-rslave /tmp/thanksos-setup-root-test/target/run/udev");
        assert!(target_rslave < dev_bind);
        assert!(dev_bind < dev_rslave && dev_rslave < devpts, "devpts must mount AFTER --make-rslave on /dev");
        assert!(udev_bind < udev_rslave, "run/udev must get --make-rslave");
        assert!(!has_cmd(&r, "mount --bind /dev/pts"), "/dev/pts must NOT be bind-mounted from host");
        assert!(
            has_cmd(&r, "env -u LANGUAGE DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8 LANG=C.UTF-8 locale-gen"),
            "chroot must force LC_ALL=C.UTF-8 and unset LANGUAGE"
        );

        let mut ex = RealExec::default();
        let out = ex.run("sh", &["-c", "printf '%s|%s' \"$LC_ALL\" \"${LANGUAGE:-UNSET}\""], None).unwrap();
        assert_eq!(out, "C.UTF-8|UNSET");
    }

    #[test]
    fn dry_run_wipefs_and_home_label_in_manual_mode() {
        let p = plan(TargetMode::Manual {
            root_part: "/dev/nvme0n1p4".into(),
            format_root: true,
            efi_part: Some("/dev/nvme0n1p1".into()),
            format_efi: true,
            home_part: Some("/dev/sda1".into()),
            format_home: true,
        });
        let (r, _) = dry(&p, &live_probe());
        let r = r.unwrap();
        let idx = |n: &str| r.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", r.commands));
        assert!(idx("wipefs --all --force /dev/nvme0n1p1") < idx("mkfs.vfat -F 32 -n EFI /dev/nvme0n1p1"));
        assert!(idx("wipefs --all --force /dev/nvme0n1p4") < idx("mkfs.btrfs -f -L ThanksOS /dev/nvme0n1p4"));
        assert!(idx("wipefs --all --force /dev/sda1") < idx("mkfs.btrfs -f -L 'THANKSOS HOME' /dev/sda1"));
    }

    #[test]
    fn grub_install_retries_with_no_nvram_on_failure() {
        struct FailFirstGrubExec {
            commands: Vec<String>,
            failed_once: bool,
        }
        impl Exec for FailFirstGrubExec {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                let line = cmdline(prog, args);
                self.commands.push(line.clone());
                if line.contains("grub-install") && !line.contains("--no-nvram") && !self.failed_once {
                    self.failed_once = true;
                    return Err("efibootmgr failed: No space left on device".into());
                }
                Ok(String::new())
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn is_dry(&self) -> bool {
                true
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }
        let pr = live_probe();
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let (tx, _rx) = channel();
        let mut ex = FailFirstGrubExec { commands: Vec::new(), failed_once: false };
        let mut ctx = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex,
            tx,
            target: PathBuf::from(TEST_TARGET),
            step: 0,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        // Standard UEFI install with ESP passes --no-nvram directly (no throwaway "ubuntu" NVRAM write) and omits --recheck.
        let dev_efi = Devices {
            root: "/dev/sda2".into(),
            efi: Some("/dev/sda1".into()),
            disk: "/dev/sda".into(),
            format_root: true,
            format_efi: true,
            ..Default::default()
        };
        boot_loader(&mut ctx, &dev_efi).expect("UEFI grub-install with ESP should pass --no-nvram directly");
        drop(ctx);
        assert!(!ex.failed_once);
        let grub_calls: Vec<&String> = ex.commands.iter().filter(|c| c.contains("grub-install")).collect();
        assert_eq!(grub_calls.len(), 1, "{grub_calls:?}");
        assert!(grub_calls[0].contains("--no-nvram"));
        assert!(!grub_calls[0].contains("--recheck"));

        // Edge case without efi_finish (efi: None): still tries without --no-nvram first and retries with --no-nvram on failure.
        let (tx2, _rx2) = channel();
        let mut ex2 = FailFirstGrubExec { commands: Vec::new(), failed_once: false };
        let mut ctx2 = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex2,
            tx: tx2,
            target: PathBuf::from(TEST_TARGET),
            step: 0,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        let dev_no_efi = Devices {
            root: "/dev/sda2".into(),
            efi: None,
            disk: "/dev/sda".into(),
            format_root: true,
            format_efi: false,
            ..Default::default()
        };
        boot_loader(&mut ctx2, &dev_no_efi).expect("grub-install should succeed via --no-nvram fallback");
        assert!(ctx2.report.log.iter().any(|l| l.contains("--no-nvram")));
        drop(ctx2);
        assert!(ex2.failed_once);
        let grub_calls2: Vec<&String> = ex2.commands.iter().filter(|c| c.contains("grub-install")).collect();
        assert_eq!(grub_calls2.len(), 2, "{grub_calls2:?}");
        assert!(!grub_calls2[0].contains("--no-nvram"));
        assert!(grub_calls2[1].contains("--no-nvram"));
    }

    #[test]
    fn offline_dual_boot_rtc_leaves_hwclock_untouched_and_utc_when_alone() {
        let pr = live_probe();
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });

        // 1. Offline + local-RTC OS present: hwclock MUST NOT be invoked at all
        let (tx, _rx) = channel();
        let mut ex = DryExec::default();
        let mut ctx = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex,
            tx,
            target: PathBuf::from(TEST_TARGET),
            step: 6,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        let win = crate::probe::parse_os_prober("/dev/nvme0n1p1@/efi/Microsoft/Boot/bootmgfw.efi:Windows Boot Manager:Windows:efi\n");
        clock(&mut ctx, &win).unwrap();
        assert!(ctx.report.files.iter().any(|f| f == "/etc/adjtime"));
        drop(ctx);
        assert!(!ex.commands.iter().any(|c| c.starts_with("hwclock ")), "offline dual-boot must never touch RTC: {:?}", ex.commands);

        // 2. No local-RTC OS present: hwclock --systohc --utc IS invoked
        let (tx2, _rx2) = channel();
        let mut ex2 = DryExec::default();
        let mut ctx2 = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex2,
            tx: tx2,
            target: PathBuf::from(TEST_TARGET),
            step: 6,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        clock(&mut ctx2, &[]).unwrap();
        assert!(ex2.commands.iter().any(|c| c == "hwclock --systohc --utc"), "{:?}", ex2.commands);
    }

    #[test]
    fn dry_run_bios_over_2tib_uses_gpt_and_bios_boot() {
        use crate::plan::GIB;
        let mut pr = live_probe();
        pr.uefi = false;
        pr.disks[0].size_bytes = 4 * 1024 * GIB;
        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        p.uefi = false;
        let (r, ev) = dry(&p, &pr);
        let r = r.unwrap();
        assert!(ev.last().unwrap().done && ev.last().unwrap().error.is_none());
        let tbl = r.log.iter().find(|l| l.starts_with("partition table of /dev/sda:")).unwrap();
        assert!(tbl.contains("label: gpt"), "{tbl}");
        assert!(tbl.contains("size=1MiB"), "{tbl}");
        assert!(tbl.contains(&crate::probe::BIOS_GRUB_PARTTYPE.to_ascii_uppercase()), "{tbl}");
        assert!(has_cmd(&r, "mkfs.btrfs -f -L ThanksOS /dev/sda2"), "p1 is BIOS boot, p2 is root: {:?}", r.commands);
        assert!(!has_cmd(&r, "mkfs.vfat"));
        assert!(has_cmd(&r, "grub-install --target=i386-pc --recheck --force /dev/sda"));

        // Also with LUKS2 on 4 TiB BIOS disk: p1=BIOS boot, p2=/boot, p3=LUKS2 root
        p.encrypt_luks2 = true;
        p.luks_passphrase = "ThanksOSBios4TiB!".into();
        let (r_luks, _) = dry(&p, &pr);
        let r_luks = r_luks.unwrap();
        assert!(has_cmd(&r_luks, "mkfs.ext4 -F -q -L 'THANKSOS BOOT' /dev/sda2"));
        assert!(has_cmd(&r_luks, "cryptsetup luksFormat") && has_cmd(&r_luks, "/dev/sda3"));
    }

    #[test]
    fn kept_home_symlink_warns_and_skips_instead_of_aborting() {
        let td = crate::testutil::TempDir::new("kept-home-skip");
        let root = td.path();
        let uid = unsafe { libc::geteuid() };
        let gid = unsafe { libc::getegid() };
        std::fs::create_dir_all(root.join("etc")).unwrap();
        std::fs::write(root.join("etc/passwd"), format!("anna:x:{uid}:{gid}:Anna:/home/anna:/bin/bash\n")).unwrap();
        let home = root.join("home/anna");
        let elsewhere = td.path().join("elsewhere");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join(".config")).unwrap();

        let pr = live_probe();
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let (tx, _rx) = channel();
        let mut ex = RealExec::default();
        let mut ctx = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex,
            tx,
            target: root.to_path_buf(),
            step: 7,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        // Kept /home (home_exists == true): warns & skips symlinked .config without aborting
        write_user_home_files(&mut ctx, "/home/anna", true, false).expect("kept /home symlink must warn & skip");
        assert!(ctx.report.log.iter().any(|l| l.contains("skipping optional config")));
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
        // Fresh /home (home_exists == false): still refuses symlinked .config
        assert!(write_user_home_files(&mut ctx, "/home/anna", false, false).is_err());
    }

    #[test]
    fn leftovers_scans_systemd_subdirectories_recursively() {
        let t = crate::testutil::TempDir::new("leftovers-systemd-rec");
        let r = t.path();
        let wants = r.join("etc/systemd/system/multi-user.target.wants");
        std::fs::create_dir_all(&wants).unwrap();
        std::os::unix::fs::symlink("/usr/lib/systemd/system/nvidia-persistenced.service", wants.join("nvidia-persistenced.service")).unwrap();
        let found = nvidia_leftovers(r);
        assert!(
            found.contains(&"/etc/systemd/system/multi-user.target.wants/nvidia-persistenced.service".to_string()),
            "{found:?}"
        );
    }

    #[test]
    fn early_refused_plan_never_emits_negative_zero_percent() {
        let pr = live_probe();
        let mut p = plan(TargetMode::EraseDisk { disk: "/dev/nonexistent".into() });
        p.account.username = "root".into();
        let (tx, rx) = channel();
        let opts = RunOptions { dry_run: true, target_dir: PathBuf::from("/tmp/thanksos-setup-root-neg0/target"), ..Default::default() };
        assert!(run_install_with(&p, &pr, &opts, tx).is_err());
        let evs: Vec<ProgressEvent> = rx.iter().collect();
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].percent, 0.0);
        assert!(!evs[0].percent.is_sign_negative(), "percent must never be -0.0");
        assert_eq!(format!("{:5.1}%", evs[0].percent), "  0.0%");
    }

    #[test]
    fn dry_run_chmods_new_user_home_to_0700() {
        let pr = live_probe();
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let (tx, _rx) = channel();
        let opts = RunOptions { dry_run: true, target_dir: PathBuf::from("/tmp/thanksos-setup-root-chmod/target"), ..Default::default() };
        let r = run_install_with(&p, &pr, &opts, tx).unwrap();
        assert!(
            r.commands.iter().any(|c| c.contains("chmod 0700 /home/anna")),
            "expected chmod 0700 /home/anna in commands: {:?}",
            r.commands
        );
    }

    #[test]
    fn close_luks_retries_and_falls_back_to_deferred_when_mounts_clean() {
        // 1. Succeeds on 3rd attempt -> 2 settles, no --deferred.
        let mut calls = Vec::new();
        let mut settles = 0usize;
        let used_deferred = close_luks_with_retries(
            "cryptroot",
            true,
            8,
            |args| {
                calls.push(args.join(" "));
                if calls.len() < 3 { Err("busy".into()) } else { Ok(()) }
            },
            || settles += 1,
        )
        .unwrap();
        assert!(!used_deferred);
        assert_eq!(calls.len(), 3);
        assert_eq!(settles, 2);

        // 2. Busy across all 8 attempts, mounts_clean=true -> falls back to --deferred and succeeds.
        let mut calls = Vec::new();
        let mut settles = 0usize;
        let used_deferred = close_luks_with_retries(
            "cryptroot",
            true,
            8,
            |args| {
                calls.push(args.join(" "));
                if args.contains(&"--deferred") { Ok(()) } else { Err("Device cryptroot is still in use.".into()) }
            },
            || settles += 1,
        )
        .unwrap();
        assert!(used_deferred);
        assert_eq!(calls.len(), 9);
        assert_eq!(settles, 7);
        assert_eq!(calls.last().unwrap(), "close --deferred cryptroot");

        // 3. Both retries and --deferred fail -> returns error.
        let err = close_luks_with_retries(
            "cryptroot",
            true,
            3,
            |_| Err("still busy".into()),
            || {},
        )
        .unwrap_err();
        assert!(err.contains("deferred close also failed"), "{err}");

        // 4. mounts_clean=false -> must NOT fall back to --deferred.
        let mut saw_deferred = false;
        let err = close_luks_with_retries(
            "cryptroot",
            false,
            2,
            |args| {
                if args.contains(&"--deferred") {
                    saw_deferred = true;
                }
                Err("busy".into())
            },
            || {},
        )
        .unwrap_err();
        assert!(!saw_deferred);
        assert_eq!(err, "busy");
    }

    #[test]
    fn keep_home_defers_mount_until_after_unsquashfs_and_userdel_and_preserves_files() {
        // 1. Dry-run ordering: unsquashfs runs BEFORE preserved /home is mounted, and preserved /home
        //    is mounted right before useradd.
        let p = plan(TargetMode::Manual {
            root_part: "/dev/nvme0n1p4".into(),
            format_root: true,
            efi_part: Some("/dev/nvme0n1p1".into()),
            format_efi: false,
            home_part: Some("/dev/sda1".into()),
            format_home: false,
        });
        let (r, _) = dry(&p, &live_probe());
        let r = r.unwrap();
        let idx = |n: &str| r.commands.iter().position(|c| c.contains(n)).unwrap_or_else(|| panic!("no {n}: {:#?}", r.commands));
        let unsq = idx("unsquashfs ");
        let mnt_home = idx("mount -o noatime /dev/sda1 /tmp/thanksos-setup-root-test/target/home");
        let useradd = idx("useradd ");
        assert!(unsq < mnt_home, "preserved /home must NOT be mounted during unsquashfs: {unsq} vs {mnt_home}");
        assert!(mnt_home < useradd, "preserved /home must mount before useradd: {mnt_home} vs {useradd}");

        // 2. Non-dry fake exec: live user `thanksos` is removed BEFORE mounting preserved /home,
        //    existing files in kept /home/anna are NOT overwritten, and missing skel files ARE copied.
        struct FakeHomeExec {
            commands: Vec<String>,
        }
        impl Exec for FakeHomeExec {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                self.commands.push(cmdline(prog, args));
                Ok(String::new())
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn is_dry(&self) -> bool {
                false
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }
        let td = crate::testutil::TempDir::new("keep-home-order");
        let root = td.path();
        let uid = unsafe { libc::geteuid() };
        let gid = unsafe { libc::getegid() };
        std::fs::create_dir_all(root.join("etc/skel/.config/thanksos")).unwrap();
        std::fs::write(root.join("etc/skel/.bashrc"), "# skel bashrc\n").unwrap();
        std::fs::write(root.join("etc/skel/.profile"), "# skel profile\n").unwrap();
        std::fs::write(
            root.join("etc/passwd"),
            format!("thanksos:x:999:999:Live:/home/thanksos:/bin/bash\nanna:x:{uid}:{gid}:Anna:/home/anna:/bin/bash\n"),
        )
        .unwrap();
        std::fs::write(root.join("etc/group"), "sudo:x:27:\nsambashare:x:100:\nsystemd-journal:x:101:\n").unwrap();
        // Existing user home with custom .bashrc and custom keyboard.json
        std::fs::create_dir_all(root.join("home/anna/.config/thanksos/session")).unwrap();
        std::fs::write(root.join("home/anna/.bashrc"), "# my precious user bashrc\n").unwrap();
        std::fs::write(root.join("home/anna/.config/thanksos/session/keyboard.json"), "{\"custom\":true}\n").unwrap();

        let pr = live_probe();
        let (tx, _rx) = channel();
        let mut ex = FakeHomeExec { commands: Vec::new() };
        let mut g = MountGuard::new(true);
        let mut ctx = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex,
            tx,
            target: root.to_path_buf(),
            step: 7,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        let dev = Devices {
            root: "/dev/nvme0n1p4".into(),
            home: Some("/dev/sda1".into()),
            format_home: false,
            ..Default::default()
        };
        create_user(&mut ctx, &mut g, &dev).unwrap();
        let cmds = ex.commands.clone();
        let userdel_idx = cmds.iter().position(|c| c.contains("userdel --remove thanksos")).unwrap();
        let mount_idx = cmds.iter().position(|c| c.contains("mount -o noatime /dev/sda1")).unwrap();
        let useradd_idx = cmds.iter().position(|c| c.contains("useradd --no-create-home")).unwrap();
        assert!(userdel_idx < mount_idx, "userdel --remove MUST run before mounting kept /home: {cmds:?}");
        assert!(mount_idx < useradd_idx, "kept /home MUST mount before useradd: {cmds:?}");
        // Existing user files preserved untouched; missing skeleton file (.profile) copied!
        assert_eq!(std::fs::read_to_string(root.join("home/anna/.bashrc")).unwrap(), "# my precious user bashrc\n");
        assert_eq!(
            std::fs::read_to_string(root.join("home/anna/.config/thanksos/session/keyboard.json")).unwrap(),
            "{\"custom\":true}\n"
        );
        assert_eq!(std::fs::read_to_string(root.join("home/anna/.profile")).unwrap(), "# skel profile\n");
    }

    #[test]
    fn uefi_no_nvram_requires_verified_nvram_or_ours_fallback_and_existing_loader() {
        struct FakeUefiExec {
            commands: Vec<String>,
            nvram_write_fails: bool,
            nvram_listing: String,
        }
        impl Exec for FakeUefiExec {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                let line = cmdline(prog, args);
                self.commands.push(line.clone());
                if prog == "chroot" && line.contains("grub-install") && !line.contains("--no-nvram") {
                    return Err("efibootmgr: NVRAM locked".into());
                }
                if prog == "blkid" && args.contains(&"PARTUUID") {
                    return Ok("2222bbbb-0000-0000-0000-000000000000\n".into());
                }
                if prog == "sha256sum" {
                    return Ok("deadbeef  BOOTX64.EFI\n".into());
                }
                if prog == "efibootmgr" && args.contains(&"-c") {
                    if self.nvram_write_fails {
                        return Err("Could not prepare Boot variable: Read-only file system".into());
                    }
                    return Ok(String::new());
                }
                if prog == "efibootmgr" && args.contains(&"-v") {
                    return Ok(self.nvram_listing.clone());
                }
                Ok(String::new())
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn is_dry(&self) -> bool {
                false
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }

        let pr = live_probe();
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let dev = Devices {
            root: "/dev/sda2".into(),
            efi: Some("/dev/sda1".into()),
            disk: "/dev/sda".into(),
            format_root: true,
            format_efi: false,
            ..Default::default()
        };

        // Case 1: --no-nvram + efibootmgr fails + foreign EFI/BOOT/BOOTX64.EFI -> MUST FAIL with boot-setup error
        let td1 = crate::testutil::TempDir::new("uefi-fail-foreign");
        std::fs::create_dir_all(td1.path().join("boot/efi/EFI/debian")).unwrap();
        std::fs::write(td1.path().join("boot/efi/EFI/debian/shimx64.efi"), b"SHIM").unwrap();
        std::fs::write(td1.path().join("boot/efi/EFI/debian/grubx64.efi"), b"GRUB").unwrap();
        std::fs::create_dir_all(td1.path().join("boot/efi/EFI/BOOT")).unwrap();
        std::fs::write(td1.path().join("boot/efi/EFI/BOOT/BOOTX64.EFI"), b"FOREIGN").unwrap();
        let (tx, _rx) = channel();
        let mut ex1 = FakeUefiExec { commands: Vec::new(), nvram_write_fails: true, nvram_listing: String::new() };
        let mut ctx1 = Ctx {
            plan: &p, probe: &pr, ex: &mut ex1, tx, target: td1.path().to_path_buf(),
            step: 10, report: RunReport::default(), delay: Duration::ZERO, steps: None,
            esp_preflight: PreflightEspState::NotChecked, quiet_stdout: false, cancel: None, os_prober_confirmed_empty: false,
        };
        let err = boot_loader(&mut ctx1, &dev).unwrap_err();
        assert!(err.contains("UEFI boot setup failed"), "{err}");

        // Case 2: --no-nvram + efibootmgr fails + FREE EFI/BOOT/BOOTX64.EFI -> installs fallback & succeeds
        let td2 = crate::testutil::TempDir::new("uefi-ok-fallback");
        std::fs::create_dir_all(td2.path().join("boot/efi/EFI/debian")).unwrap();
        std::fs::write(td2.path().join("boot/efi/EFI/debian/shimx64.efi"), b"SHIM").unwrap();
        std::fs::write(td2.path().join("boot/efi/EFI/debian/grubx64.efi"), b"GRUB").unwrap();
        let (tx, _rx) = channel();
        let mut ex2 = FakeUefiExec { commands: Vec::new(), nvram_write_fails: true, nvram_listing: String::new() };
        let mut ctx2 = Ctx {
            plan: &p, probe: &pr, ex: &mut ex2, tx, target: td2.path().to_path_buf(),
            step: 10, report: RunReport::default(), delay: Duration::ZERO, steps: None,
            esp_preflight: PreflightEspState::NotChecked, quiet_stdout: false, cancel: None, os_prober_confirmed_empty: false,
        };
        boot_loader(&mut ctx2, &dev).expect("free fallback should allow --no-nvram install to succeed");
        assert!(td2.path().join("boot/efi/EFI/BOOT/BOOTX64.EFI").is_file());
        assert!(td2.path().join("boot/efi/EFI/BOOT/thanksos-os-fallback.sha256").is_file());

        // Case 3: Missing shimx64.efi & grubx64.efi -> MUST FAIL
        let td3 = crate::testutil::TempDir::new("uefi-fail-noloader");
        std::fs::create_dir_all(td3.path().join("boot/efi/EFI/debian")).unwrap();
        let (tx, _rx) = channel();
        let mut ex3 = FakeUefiExec { commands: Vec::new(), nvram_write_fails: false, nvram_listing: String::new() };
        let mut ctx3 = Ctx {
            plan: &p, probe: &pr, ex: &mut ex3, tx, target: td3.path().to_path_buf(),
            step: 10, report: RunReport::default(), delay: Duration::ZERO, steps: None,
            esp_preflight: PreflightEspState::NotChecked, quiet_stdout: false, cancel: None, os_prober_confirmed_empty: false,
        };
        let err3 = boot_loader(&mut ctx3, &dev).unwrap_err();
        assert!(err3.contains("neither shimx64.efi nor grubx64.efi"), "{err3}");

        // Case 4: --no-nvram + foreign fallback + efibootmgr -c succeeds and verified in efibootmgr -v -> succeeds
        let (tx, _rx) = channel();
        let mut ex4 = FakeUefiExec {
            commands: Vec::new(),
            nvram_write_fails: false,
            nvram_listing: "Boot0001* ThanksOS\tHD(1,GPT,2222bbbb-0000-0000-0000-000000000000,0x800,0x100000)/File(\\EFI\\debian\\shimx64.efi)\n".into(),
        };
        let mut ctx4 = Ctx {
            plan: &p, probe: &pr, ex: &mut ex4, tx, target: td1.path().to_path_buf(),
            step: 10, report: RunReport::default(), delay: Duration::ZERO, steps: None,
            esp_preflight: PreflightEspState::NotChecked, quiet_stdout: false, cancel: None, os_prober_confirmed_empty: false,
        };
        boot_loader(&mut ctx4, &dev).expect("verified NVRAM entry should succeed even with foreign fallback");
    }

    #[test]
    fn real_exec_broken_pipe_reaps_and_surfaces_stderr_and_watchdog_kills_stderr_grandchild() {
        // 1. Child exits immediately with stderr while fed 1 MiB on stdin -> BrokenPipe ignored,
        //    child reaped (no zombie), and real stderr is surfaced.
        let mut ex = RealExec::default();
        let big_stdin = "x".repeat(1024 * 1024);
        let err = ex
            .run_allow_codes("sh", &["-c", "echo actual-child-error >&2; exit 7"], Some(&big_stdin), &[0])
            .unwrap_err();
        assert!(err.contains("actual-child-error"), "must surface child stderr, not BrokenPipe: {err}");
        assert!(!err.contains("Broken pipe"), "{err}");

        // 2. Grandchild keeps stderr open after direct child exits -> watchdog stays active and kills PGID!
        let start = Instant::now();
        let r = ex.run_lines_timeout(
            "sh",
            &["-c", "(sleep 30) & echo parent-done"],
            Duration::from_millis(350),
            &mut |_| {},
        );
        assert!(r.unwrap_err().contains("did not finish within"));
        assert!(start.elapsed() < Duration::from_secs(5), "watchdog must kill grandchild holding pipes");
    }

    #[test]
    fn verify_kernel_partition_matches_catches_stale_geometry_and_parent() {
        let td = crate::testutil::TempDir::new("kern-part-verify");
        let sys = td.path().join("sys");
        let dev = td.path().join("dev");
        let part_dir = sys.join("devices/pci0/block/sda/sda2");
        std::fs::create_dir_all(&part_dir).unwrap();
        std::fs::create_dir_all(sys.join("class/block")).unwrap();
        std::fs::create_dir_all(&dev).unwrap();
        std::os::unix::fs::symlink(&part_dir, sys.join("class/block/sda2")).unwrap();
        std::fs::write(dev.join("sda2"), "").unwrap();
        std::fs::write(part_dir.join("partition"), "2\n").unwrap();
        std::fs::write(part_dir.join("start"), "1050624\n").unwrap();
        std::fs::write(part_dir.join("size"), "41943040\n").unwrap();

        let ok_part = crate::shrink::SfdiskPart {
            node: "/dev/sda2".into(),
            start: 1_050_624,
            size: 41_943_040,
            parttype: LINUX_PARTTYPE.into(),
        };
        assert!(verify_kernel_partition_matches(&sys, &dev, "/dev/sda", &ok_part, 512).is_ok());

        // Stale kernel start sector -> rejected
        let mut stale_start = ok_part.clone();
        stale_start.start = 2_000_000;
        assert!(verify_kernel_partition_matches(&sys, &dev, "/dev/sda", &stale_start, 512).unwrap_err().contains("Stale kernel partition geometry"));

        // Wrong parent disk -> rejected
        assert!(verify_kernel_partition_matches(&sys, &dev, "/dev/sdb", &ok_part, 512).unwrap_err().contains("parent disk"));

        // 4096-byte logical sector scaling (sfdisk sectors * 8 == kernel 512-byte sectors)
        let part_4k = crate::shrink::SfdiskPart {
            node: "/dev/sda2".into(),
            start: 1_050_624 / 8,
            size: 41_943_040 / 8,
            parttype: LINUX_PARTTYPE.into(),
        };
        assert!(verify_kernel_partition_matches(&sys, &dev, "/dev/sda", &part_4k, 4096).is_ok());
    }

    #[test]
    fn shared_esp_preflight_ownership_carried_across_root_uuid_change() {
        struct FakeBlkidExec {
            commands: Vec<String>,
            root_uuid: String,
        }
        impl Exec for FakeBlkidExec {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                self.commands.push(cmdline(prog, args));
                if prog == "blkid" && args.contains(&"UUID") {
                    return Ok(format!("{}\n", self.root_uuid));
                }
                Ok(String::new())
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn is_dry(&self) -> bool {
                false
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }
        let td = crate::testutil::TempDir::new("esp-preflight-carry");
        let esp = td.path().join("boot/efi");
        std::fs::create_dir_all(esp.join("EFI/debian")).unwrap();
        let old_uuid = "11111111-2222-3333-4444-555555555555";
        std::fs::write(
            esp.join("EFI/debian/grub.cfg"),
            format!("search.fs_uuid {old_uuid} root hd0,gpt4\n"),
        )
        .unwrap();

        let pr = live_probe();
        let mut p = plan(TargetMode::ReplacePartition {
            root_part: "/dev/nvme0n1p4".into(),
            efi_part: Some("/dev/nvme0n1p1".into()),
        });
        p.continue_on_shared_esp = false;

        let (tx, _rx) = channel();
        let mut ex = FakeBlkidExec { commands: Vec::new(), root_uuid: old_uuid.into() };
        let mut ctx = Ctx {
            plan: &p, probe: &pr, ex: &mut ex, tx, target: td.path().to_path_buf(),
            step: 0, report: RunReport::default(), delay: Duration::ZERO, steps: None,
            esp_preflight: PreflightEspState::NotChecked, quiet_stdout: false, cancel: None, os_prober_confirmed_empty: false,
        };
        // Pre-format inspection sees our own root UUID -> OwnedOrEmpty
        let (owner, stub_ids) = inspect_shared_esp(&mut ctx, &esp, Some("/dev/nvme0n1p4"));
        assert!(owner.is_none());
        assert_eq!(stub_ids, vec![old_uuid.to_string()]);
        ctx.esp_preflight = PreflightEspState::OwnedOrEmpty { stub_ids };
        drop(ctx);

        // Simulate mkfs changing root partition's UUID to a brand new UUID
        ex.root_uuid = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into();
        let (tx2, _rx2) = channel();
        let mut ctx2 = Ctx {
            plan: &p, probe: &pr, ex: &mut ex, tx: tx2, target: td.path().to_path_buf(),
            step: 4, report: RunReport::default(), delay: Duration::ZERO, steps: None,
            esp_preflight: PreflightEspState::OwnedOrEmpty { stub_ids: vec![old_uuid.into()] },
            quiet_stdout: false, cancel: None, os_prober_confirmed_empty: false,
        };
        let dev = Devices { root: "/dev/nvme0n1p4".into(), efi: Some("/dev/nvme0n1p1".into()), format_efi: false, ..Default::default() };
        // Post-format esp_check MUST NOT falsely abort even though root's UUID changed!
        esp_check(&mut ctx2, &dev).expect("preflight ownership must prevent post-format false foreign abort");
    }

    #[test]
    fn mount_guard_retains_failed_unmounts_until_retry_succeeds() {
        struct FlakyUmountExec {
            commands: Vec<String>,
            fail_target: Option<String>,
        }
        impl Exec for FlakyUmountExec {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                self.commands.push(cmdline(prog, args));
                if prog == "umount" && self.fail_target.as_deref() == args.first().copied() {
                    return Err("target is busy".into());
                }
                Ok(String::new())
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn is_dry(&self) -> bool {
                true
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }
        let mut ex = FlakyUmountExec { commands: Vec::new(), fail_target: Some("/t/home".into()) };
        let mut g = MountGuard::new(true);
        for d in ["/t", "/t/home", "/t/proc"] {
            g.mount(&mut ex, &["--bind"], "x", Path::new(d)).unwrap();
        }
        // unmount_from(/t/home) unmounts /t/proc cleanly, fails on /t/home -> retains /t/home!
        assert!(g.unmount_from(Path::new("/t/home"), &mut ex).is_err());
        assert_eq!(g.mounted(), [PathBuf::from("/t"), PathBuf::from("/t/home")]);

        // release() fails on /t/home, unmounts /t, retains /t/home for retry!
        let errs = g.release(Some(&mut ex));
        assert_eq!(errs.len(), 1);
        assert_eq!(g.mounted(), [PathBuf::from("/t/home")]);

        // Once no longer busy, retry succeeds and removes /t/home!
        ex.fail_target = None;
        assert!(g.release(Some(&mut ex)).is_empty());
        assert!(g.mounted().is_empty());
    }

    #[test]
    fn cooperative_cancel_aborts_install_cleanly() {
        let pr = live_probe();
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (tx, rx) = channel();
        let opts = RunOptions {
            dry_run: true,
            target_dir: PathBuf::from(TEST_TARGET),
            cancel: Some(cancel),
            ..Default::default()
        };
        let err = run_install_with(&p, &pr, &opts, tx).unwrap_err();
        assert!(err.contains("cancelled"), "{err}");
        let last = rx.into_iter().last().unwrap();
        assert!(last.done && last.error.is_some());
    }

    #[test]
    fn o1_o6_parallel_mkinitramfs_tmpfs_hooks_and_concurrent_grub_install() {
        use std::os::unix::fs::PermissionsExt as _;

        struct BatchInspectExec {
            commands: Vec<String>,
            root: PathBuf,
            saw_parallel: Vec<bool>,
            batch_sizes: Vec<usize>,
            tmpdir_existed_during_batch: bool,
        }
        impl Exec for BatchInspectExec {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                self.commands.push(cmdline(prog, args));
                if prog == "blkid" && args.contains(&"PARTUUID") {
                    return Ok("2222bbbb-0000-0000-0000-000000000000\n".into());
                }
                if prog == "sha256sum" {
                    return Ok("deadbeef  BOOTX64.EFI\n".into());
                }
                if prog == "efibootmgr" && args.contains(&"-v") {
                    return Ok("Boot0001* ThanksOS\tHD(1,GPT,2222bbbb-0000-0000-0000-000000000000,0x800,0x100000)/File(\\EFI\\debian\\shimx64.efi)\n".into());
                }
                Ok(String::new())
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn run_batch(&mut self, cmds: &[(String, Vec<String>)], parallel: bool) -> Vec<Result<String, String>> {
                self.saw_parallel.push(parallel);
                self.batch_sizes.push(cmds.len());
                self.tmpdir_existed_during_batch = self.root.join("run/thanksos-mkinitramfs").is_dir();
                cmds.iter()
                    .map(|(prog, args)| {
                        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                        let line = cmdline(prog, &refs);
                        self.commands.push(line.clone());
                        if let Some(pos) = args.iter().position(|a| a == "-o") {
                            if let Some(out_rel) = args.get(pos + 1) {
                                let p = self.root.join(out_rel.trim_start_matches('/'));
                                std::fs::write(&p, b"INITRD-DATA").unwrap();
                            }
                        }
                        Ok(String::new())
                    })
                    .collect()
            }
            fn is_dry(&self) -> bool {
                false
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }

        let td = crate::testutil::TempDir::new("o1-o6-parallel");
        let root = td.path();
        std::fs::create_dir_all(root.join("boot/efi/EFI/debian")).unwrap();
        std::fs::write(root.join("boot/vmlinuz-7.3.8-thanksos4"), b"kern1").unwrap();
        std::fs::write(root.join("boot/vmlinuz-7.0.0-48-generic"), b"kern2").unwrap();
        std::fs::write(root.join("boot/vmlinuz-7.0.0-48-generic.old"), b"ignored").unwrap();
        std::fs::write(root.join("boot/efi/EFI/debian/shimx64.efi"), b"SHIM").unwrap();
        std::fs::write(root.join("boot/efi/EFI/debian/grubx64.efi"), b"GRUB").unwrap();
        std::fs::create_dir_all(root.join("etc/thanksos")).unwrap();
        std::fs::write(root.join("etc/thanksos/boot.toml"), "mode = \"grub-lean\"\n").unwrap();
        std::fs::create_dir_all(root.join("etc/initramfs/post-update.d")).unwrap();
        assert_eq!(enumerate_boot_kernels(root), ["7.0.0-48-generic", "7.3.8-thanksos4"]);
        assert!(should_parallelize_mkinitramfs(2, 16.0));
        assert!(!should_parallelize_mkinitramfs(2, 2.0));
        assert!(!should_parallelize_mkinitramfs(1, 16.0));

        // 16 GiB host: parallel=true, batch has 2 mkinitramfs + 1 grub-install concurrently!
        let pr = live_probe();
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let dev = Devices {
            root: "/dev/sda2".into(),
            efi: Some("/dev/sda1".into()),
            disk: "/dev/sda".into(),
            format_root: true,
            format_efi: true,
            ..Default::default()
        };
        let (tx, _rx) = channel();
        let mut ex = BatchInspectExec {
            commands: Vec::new(),
            root: root.to_path_buf(),
            saw_parallel: Vec::new(),
            batch_sizes: Vec::new(),
            tmpdir_existed_during_batch: false,
        };
        let mut ctx = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex,
            tx,
            target: root.to_path_buf(),
            step: 10,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        boot_loader(&mut ctx, &dev).unwrap();
        drop(ctx);
        assert_eq!(ex.saw_parallel, vec![true]);
        assert_eq!(ex.batch_sizes, vec![3], "2 mkinitramfs + 1 grub-install in one concurrent batch");
        assert!(ex.tmpdir_existed_during_batch, "/run/thanksos-mkinitramfs must exist during mkinitramfs");
        assert!(!root.join("run/thanksos-mkinitramfs").exists(), "/run/thanksos-mkinitramfs must be cleaned up after");
        for ver in ["7.0.0-48-generic", "7.3.8-thanksos4"] {
            let final_p = root.join(format!("boot/initrd.img-{ver}"));
            assert!(final_p.is_file(), "atomic rename must produce {}", final_p.display());
            assert!(!root.join(format!("boot/initrd.img-{ver}.new")).exists(), ".new must be renamed away");
            assert_eq!(std::fs::metadata(&final_p).unwrap().permissions().mode() & 0o777, 0o600);
            assert!(
                ex.commands.iter().any(|c| c.contains("TMPDIR=/run/thanksos-mkinitramfs mkinitramfs -o") && c.contains(ver)),
                "missing tmpfs mkinitramfs for {ver}: {:?}",
                ex.commands
            );
            assert!(
                ex.commands.iter().any(|c| c.contains("run-parts --arg") && c.contains(&format!("/boot/initrd.img-{ver}")) && c.contains("/etc/initramfs/post-update.d")),
                "missing post-update.d hook for {ver}: {:?}",
                ex.commands
            );
        }
        assert!(
            ex.commands.iter().any(|c| c.contains("grub-install --target=x86_64-efi") && c.contains("--no-nvram") && !c.contains("--recheck")),
            "UEFI grub-install must omit --recheck and pass --no-nvram: {:?}",
            ex.commands
        );

        // Low-RAM (< 2.5 GiB) host: falls back to sequential (parallel=false)
        let mut pr_low = live_probe();
        pr_low.ram_gb = 2.0;
        let (tx2, _rx2) = channel();
        let mut ex2 = BatchInspectExec {
            commands: Vec::new(),
            root: root.to_path_buf(),
            saw_parallel: Vec::new(),
            batch_sizes: Vec::new(),
            tmpdir_existed_during_batch: false,
        };
        let mut ctx2 = Ctx {
            plan: &p,
            probe: &pr_low,
            ex: &mut ex2,
            tx: tx2,
            target: root.to_path_buf(),
            step: 10,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        boot_loader(&mut ctx2, &dev).unwrap();
        drop(ctx2);
        assert_eq!(ex2.saw_parallel, vec![false], "< 2.5 GiB RAM must fall back to sequential");

        // RealExec::run_batch genuinely executes commands in parallel and preserves result ordering.
        let mut real = RealExec::default();
        let cmds = vec![
            ("sh".into(), vec!["-c".into(), "sleep 0.15; echo first".into()]),
            ("sh".into(), vec!["-c".into(), "sleep 0.15; echo second".into()]),
        ];
        let t0 = Instant::now();
        let res = real.run_batch(&cmds, true);
        let elapsed = t0.elapsed();
        assert_eq!(res.len(), 2);
        assert_eq!(res[0].as_deref(), Ok("first\n"));
        assert_eq!(res[1].as_deref(), Ok("second\n"));
        assert!(elapsed < Duration::from_millis(280), "expected parallel overlap (<280ms), took {elapsed:?}");
    }

    #[test]
    fn o1_purge_bind_masks_update_initramfs_and_unmounts_on_error() {
        struct FailPurgeExec {
            commands: Vec<String>,
        }
        impl Exec for FailPurgeExec {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                let line = cmdline(prog, args);
                self.commands.push(line.clone());
                if prog == "chroot" && line.contains("apt-get purge") {
                    return Err("simulated dpkg failure".into());
                }
                Ok(String::new())
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn is_dry(&self) -> bool {
                false
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }
        let td = crate::testutil::TempDir::new("o1-mask-guard");
        let root = td.path();
        std::fs::create_dir_all(root.join("usr/sbin")).unwrap();
        std::fs::write(root.join("usr/sbin/update-initramfs"), "#!/bin/sh\n").unwrap();
        let pr = live_probe();
        let p = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        let (tx, _rx) = channel();
        let mut ex = FailPurgeExec { commands: Vec::new() };
        let mut ctx = Ctx {
            plan: &p,
            probe: &pr,
            ex: &mut ex,
            tx,
            target: root.to_path_buf(),
            step: 8,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: None,
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: false,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        let err = chroot_apt_purge_fast(&mut ctx, &["casper"]).unwrap_err();
        assert!(err.contains("simulated dpkg failure"));
        drop(ctx);
        let ui = root.join("usr/sbin/update-initramfs").display().to_string();
        let m_idx = ex.commands.iter().position(|c| c == &format!("mount --bind /bin/true {ui}")).expect("bind mount");
        let p_idx = ex.commands.iter().position(|c| {
            c.contains("apt-get purge -y --no-download")
                && c.contains("--force-unsafe-io")
                && c.contains("DPkg::Pre-Invoke::=")
                && c.contains("DPkg::Pre-Install-Pkgs::=")
                && c.contains("DPkg::Post-Invoke::=")
        }).expect("fast purge");
        let u_idx = ex.commands.iter().position(|c| c == &format!("umount {ui}")).expect("guaranteed unmount");
        assert!(m_idx < p_idx && p_idx < u_idx, "{:?}", ex.commands);
    }

    #[test]
    fn o2_o3_o4_deferred_restore_json_prebuilt_locale_skip_and_single_disk_os_prober_skip() {
        struct RecordingExec {
            commands: Vec<String>,
            step_envs: Vec<(String, Vec<(String, String)>)>,
            dropin_seen_during_update_grub: bool,
            root: PathBuf,
        }
        impl Exec for RecordingExec {
            fn run(&mut self, prog: &str, args: &[&str], _stdin: Option<&str>) -> Result<String, String> {
                let line = cmdline(prog, args);
                self.commands.push(line.clone());
                if prog == "blkid" && args.contains(&"UUID") {
                    return Ok("11111111-2222-4000-8000-00000000aaaa\n".into());
                }
                if prog == "blkid" && args.contains(&"PARTUUID") {
                    return Ok("2222bbbb-0000-0000-0000-000000000000\n".into());
                }
                if prog == "sha256sum" {
                    return Ok("deadbeef  BOOTX64.EFI\n".into());
                }
                if prog == "efibootmgr" && args.contains(&"-v") {
                    return Ok("Boot0001* ThanksOS\tHD(1,GPT,2222bbbb-0000-0000-0000-000000000000,0x800,0x100000)/File(\\EFI\\debian\\shimx64.efi)\n".into());
                }
                if prog == "chroot" && line.contains("update-grub") {
                    self.dropin_seen_during_update_grub =
                        self.root.join("etc/default/grub.d/zz-thanksos-install-skip-os-prober.cfg").is_file();
                }
                Ok(String::new())
            }
            fn run_lines(&mut self, prog: &str, args: &[&str], _line: &mut dyn FnMut(&str)) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                Ok(())
            }
            fn run_lines_timeout_env(
                &mut self,
                prog: &str,
                args: &[&str],
                env: &[(&str, &str)],
                _limit: Duration,
                _line: &mut dyn FnMut(&str),
            ) -> Result<(), String> {
                self.commands.push(cmdline(prog, args));
                self.step_envs.push((
                    args.first().copied().unwrap_or("").to_string(),
                    env.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect(),
                ));
                Ok(())
            }
            fn is_dry(&self) -> bool {
                false
            }
            fn record(&self) -> &[String] {
                &self.commands
            }
        }

        // O3 unit decision matrix
        assert_eq!(decide_locale_gen("en_US.UTF-8", true), LocaleGenAction::SkipPrebuilt);
        assert_eq!(decide_locale_gen("uk_UA.UTF-8", true), LocaleGenAction::SkipPrebuilt);
        assert_eq!(decide_locale_gen("ja_JP.UTF-8", true), LocaleGenAction::KeepExisting("ja_JP.UTF-8".into()));
        assert_eq!(decide_locale_gen("uk_UA.UTF-8", false), LocaleGenAction::FullRegen);

        // Single-disk probe: EraseDisk wipes the only target disk -> no_other_os_possible == true
        let mut pr_single = live_probe();
        pr_single.disks.retain(|d| d.path != "/dev/nvme0n1");
        let p_uk = plan(TargetMode::EraseDisk { disk: "/dev/sda".into() });
        assert!(no_other_os_possible(&p_uk, &pr_single));
        // Multi-disk probe with Windows on nvme0n1 -> no_other_os_possible == false
        assert!(!no_other_os_possible(&p_uk, &live_probe()));

        // Fake root with pre-built locale-archive & UEFI loader
        let td = crate::testutil::TempDir::new("o2-o3-o4-fake");
        let root = td.path();
        std::fs::create_dir_all(root.join("usr/lib/locale")).unwrap();
        std::fs::write(root.join("usr/lib/locale/locale-archive"), b"PREBUILT-ARCHIVE").unwrap();
        std::fs::create_dir_all(root.join("etc/default/grub.d")).unwrap();
        std::fs::write(root.join("etc/default/grub"), "GRUB_DEFAULT=0\n").unwrap();
        std::fs::create_dir_all(root.join("boot/efi/EFI/debian")).unwrap();
        std::fs::write(root.join("boot/efi/EFI/debian/shimx64.efi"), b"SHIM").unwrap();
        std::fs::write(root.join("boot/efi/EFI/debian/grubx64.efi"), b"GRUB").unwrap();

        let dev = Devices {
            root: "/dev/sda2".into(),
            efi: Some("/dev/sda1".into()),
            disk: "/dev/sda".into(),
            format_root: true,
            format_efi: true,
            ..Default::default()
        };

        // 1. configure() with uk_UA.UTF-8 + steps mode on single disk:
        //    - O2: does NOT write restore.json yet
        //    - O3: skips locale-gen completely (0 ms)
        //    - O4: passes THANKSOS_OTHER_OS_POSSIBLE=0 to install-step clock
        let (tx, _rx) = channel();
        let mut ex = RecordingExec {
            commands: Vec::new(),
            step_envs: Vec::new(),
            dropin_seen_during_update_grub: false,
            root: root.to_path_buf(),
        };
        let mut ctx = Ctx {
            plan: &p_uk,
            probe: &pr_single,
            ex: &mut ex,
            tx,
            target: root.to_path_buf(),
            step: 6,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: Some((PathBuf::from(STEP_COMMAND), step_timeouts(None))),
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: true,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        configure(&mut ctx, &dev).unwrap();
        assert!(!root.join("etc/thanksos-restore/restore.json").exists(), "O2: restore.json must NOT exist before purges");
        assert!(ctx.report.log.iter().any(|l| l.contains("locale-gen: skipped")), "O3: expected skip log");
        // Now run boot_loader(): writes restore.json AND skips os-prober during update-grub while keeping /etc/default/grub=false!
        boot_loader(&mut ctx, &dev).unwrap();
        assert!(root.join("etc/thanksos-restore/restore.json").is_file(), "O2: restore.json must be written in Stage 11");
        assert!(!root.join("etc/default/grub.d/zz-thanksos-install-skip-os-prober.cfg").exists(), "O4: transient drop-in must be removed");
        let grub_def = std::fs::read_to_string(root.join("etc/default/grub")).unwrap();
        assert!(grub_def.contains("GRUB_DISABLE_OS_PROBER=false"), "O4: /etc/default/grub must keep os-prober enabled for installed system");
        drop(ctx);
        assert!(!ex.commands.iter().any(|c| c.contains("locale-gen")), "O3: pre-built uk_UA.UTF-8 must skip locale-gen");
        assert!(
            ex.step_envs.iter().any(|(s, env)| s == "clock" && env.iter().any(|(k, v)| k == "THANKSOS_OTHER_OS_POSSIBLE" && v == "0")),
            "O4: single-disk EraseDisk must pass THANKSOS_OTHER_OS_POSSIBLE=0 to install-step clock: {:?}",
            ex.step_envs
        );
        assert!(ex.dropin_seen_during_update_grub, "O4: transient drop-in must be active during Stage 11 update-grub");
        assert!(
            ex.commands.iter().any(|c| c.contains("GRUB_DISABLE_OS_PROBER=true update-grub")),
            "O4: Stage 11 update-grub must pass GRUB_DISABLE_OS_PROBER=true when alone: {:?}",
            ex.commands
        );

        // 2. Non-prebuilt locale (ja_JP.UTF-8) with locale-archive present -> uses --keep-existing ja_JP.UTF-8
        let mut p_ja = p_uk.clone();
        p_ja.locale_code = "ja".into();
        p_ja.region = crate::system::region_for_locale("ja").unwrap();
        let (tx2, _rx2) = channel();
        let mut ex2 = RecordingExec {
            commands: Vec::new(),
            step_envs: Vec::new(),
            dropin_seen_during_update_grub: false,
            root: root.to_path_buf(),
        };
        let mut ctx2 = Ctx {
            plan: &p_ja,
            probe: &live_probe(),
            ex: &mut ex2,
            tx: tx2,
            target: root.to_path_buf(),
            step: 6,
            report: RunReport::default(),
            delay: Duration::ZERO,
            steps: Some((PathBuf::from(STEP_COMMAND), step_timeouts(None))),
            esp_preflight: PreflightEspState::NotChecked,
            quiet_stdout: true,
            cancel: None,
            os_prober_confirmed_empty: false,
        };
        configure(&mut ctx2, &dev).unwrap();
        drop(ctx2);
        assert!(
            ex2.commands.iter().any(|c| c.contains("locale-gen --keep-existing ja_JP.UTF-8")),
            "O3: extra locale must use --keep-existing: {:?}",
            ex2.commands
        );
        assert!(
            ex2.step_envs.iter().any(|(s, env)| s == "clock" && env.is_empty()),
            "O4: dual-boot probe must NOT pass THANKSOS_OTHER_OS_POSSIBLE=0: {:?}",
            ex2.step_envs
        );
    }

#[test]
fn network_install_apt_sources_use_official_debian_mirrors() {
    let text = crate::runner::debian_apt_sources(
        crate::runner::DEBIAN_NET_MIRROR,
        crate::runner::DEBIAN_NET_SECURITY_MIRROR,
        crate::runner::DEBIAN_NET_SUITE,
    );
    assert!(text.contains("deb http://deb.debian.org/debian trixie main contrib non-free non-free-firmware"));
    assert!(text.contains("trixie-updates"));
    assert!(text.contains("deb http://security.debian.org/debian-security trixie-security"));
    assert_eq!(text.lines().count(), 3);
}
