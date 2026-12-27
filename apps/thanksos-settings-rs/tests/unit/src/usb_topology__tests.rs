// Tests moved from src/usb_topology.rs (module `tests`). Compiled only in test builds.
    use super::*;

    fn dev(name: &str, class: DevClass, speed: f64, pc: &str, b: Option<u8>) -> UsbDevice {
        let (bus, ports) = parse_port_path(name).unwrap();
        UsbDevice {
            sysname: name.into(),
            bus,
            depth: ports.len() - 1,
            manufacturer: String::new(),
            product: format!("Test {}", class.label()),
            vid: "1234".into(),
            pid: "5678".into(),
            speed_mbps: speed,
            class,
            power_control: pc.into(),
            b_interval: b,
            hidraw: Vec::new(),
            hid_access: None,
        }
    }

    fn bus(n: u32, bdf: &str, class: ControllerClass, speed: f64, devices: Vec<UsbDevice>) -> UsbBus {
        UsbBus {
            bus: n,
            speed_mbps: speed,
            driver: "xhci_hcd".into(),
            pci: Some(PciInfo { bdf: bdf.into(), vendor: 0x1022, device: 1, class: 0x0c0330 }),
            class,
            irq: None,
            devices,
            grade: Grade { score: 0, verdict: Verdict::Empty, reasons: vec![], advice: String::new() },
            sibling_buses: vec![],
        }
    }

    #[test]
    fn speed_labels() {
        assert_eq!(speed_label(1.5), "1.5 Mbps");
        assert_eq!(speed_label(12.0), "12 Mbps");
        assert_eq!(speed_label(480.0), "480 Mbps");
        assert_eq!(speed_label(5000.0), "5 Gbps");
        assert_eq!(speed_label(10000.0), "10 Gbps");
        assert_eq!(speed_label(20000.0), "20 Gbps");
        assert_eq!(speed_label(0.0), "Unknown speed");
    }

    #[test]
    fn polling_math_matches_the_usb_spec() {
        // High-Speed: 125 µs micro-frames, 2^(b-1).
        assert_eq!(poll_hz(480.0, 1), 8000);
        assert_eq!(poll_hz(480.0, 2), 4000);
        assert_eq!(poll_hz(480.0, 3), 2000);
        assert_eq!(poll_hz(480.0, 4), 1000);
        assert_eq!(poll_hz(480.0, 7), 125);
        assert_eq!(poll_hz(5000.0, 1), 8000, "SuperSpeed uses the same micro-frame formula");
        assert_eq!(poll_hz(480.0, 16), 1, "huge intervals never divide by zero");
        assert_eq!(poll_hz(480.0, 0), 8000, "bInterval 0 is clamped to 1");
        // Full / Low-Speed: 1 ms frames.
        assert_eq!(poll_hz(12.0, 1), 1000);
        assert_eq!(poll_hz(12.0, 2), 500);
        assert_eq!(poll_hz(12.0, 8), 125);
        assert_eq!(poll_hz(1.5, 10), 100);
        assert_eq!(poll_hz(12.0, 0), 1000);
        assert_eq!(parse_b_interval("0a"), Some(10));
        assert_eq!(parse_b_interval("01\n"), Some(1));
        assert_eq!(parse_b_interval(""), None);
        assert_eq!(hz_label(4000), "4000 Hz");
    }

    #[test]
    fn device_classes() {
        let i = |c: &str, p: &str| IfaceInfo { class: c.into(), subclass: "00".into(), protocol: p.into(), pointer: false };
        assert_eq!(classify_device("09", &[i("09", "00")]), DevClass::Hub);
        assert_eq!(classify_device("00", &[i("01", "00"), i("01", "00"), i("03", "00")]), DevClass::Audio, "headset with HID buttons");
        assert_eq!(classify_device("ef", &[i("0e", "00"), i("01", "00")]), DevClass::Audio);
        assert_eq!(classify_device("ef", &[i("0e", "00")]), DevClass::Video);
        assert_eq!(classify_device("00", &[i("08", "50")]), DevClass::Storage);
        let bt = IfaceInfo { class: "e0".into(), subclass: "01".into(), protocol: "01".into(), pointer: false };
        assert_eq!(classify_device("e0", &[bt]), DevClass::Bluetooth);
        assert_eq!(classify_device("00", &[i("03", "02"), i("03", "01")]), DevClass::HidMouse, "receiver = mouse + keyboard");
        let report_mouse = IfaceInfo { class: "03".into(), subclass: "00".into(), protocol: "00".into(), pointer: true };
        assert_eq!(classify_device("00", &[report_mouse]), DevClass::HidMouse);
        assert_eq!(classify_device("00", &[i("03", "01")]), DevClass::HidKeyboard);
        assert_eq!(classify_device("00", &[i("03", "00")]), DevClass::Hid);
        assert_eq!(classify_device("00", &[i("11", "00")]), DevClass::Billboard);
        assert_eq!(classify_device("ff", &[i("ff", "00")]), DevClass::Vendor);
        assert_eq!(classify_device("00", &[]), DevClass::Other);
        assert!(DevClass::Hub.contends() && DevClass::Storage.contends() && !DevClass::HidMouse.contends());
    }

    #[test]
    fn port_paths() {
        assert_eq!(parse_port_path("3-4"), Some((3, vec![4])));
        assert_eq!(parse_port_path("1-5.1"), Some((1, vec![5, 1])));
        assert_eq!(parse_port_path("2-1.4.3"), Some((2, vec![1, 4, 3])));
        assert_eq!(parse_port_path("1-5:1.0"), None);
        assert_eq!(parse_port_path("usb1"), None);
        assert_eq!(parse_port_path("1-0:1.0"), None);
        let d = dev("2-1.4.3", DevClass::HidMouse, 480.0, "on", Some(1));
        assert_eq!((d.depth, d.port_label().as_str()), (2, "Via Hub ×2"));
        assert_eq!(dev("3-4", DevClass::Hid, 12.0, "on", None).port_label(), "Direct");
        assert_eq!(dev("1-5.1", DevClass::Hid, 12.0, "on", None).port_label(), "Via Hub");
    }

    #[test]
    fn device_names_fall_back_to_ids() {
        let mut d = dev("1-1", DevClass::Hid, 12.0, "on", None);
        d.manufacturer = "Acme".into();
        d.product = "Pointer".into();
        assert_eq!(d.name(), "Acme Pointer");
        d.product = "Acme Pointer".into();
        assert_eq!(d.name(), "Acme Pointer", "no doubled maker name");
        d.product.clear();
        assert_eq!(d.name(), "Acme");
        d.manufacturer.clear();
        assert_eq!(d.name(), "1234:5678");
    }

    #[test]
    fn pci_placement_heuristic() {
        assert!(is_bdf("0000:2d:00.3") && !is_bdf("pci0000:00") && !is_bdf("usb3"));
        assert_eq!(
            pci_chain("/sys/devices/pci0000:00/0000:00:08.1/0000:2d:00.3/usb3"),
            vec!["0000:00:08.1".to_string(), "0000:2d:00.3".to_string()]
        );
        // CPU I/O die: root port → controller with instrumentation / crypto / audio siblings.
        let cpu = PciTopo { hops: 2, vendor: 0x1022, slot: 0, function: 3, sibling_classes: vec![0x130000, 0x108000, 0x040300] };
        assert_eq!(classify_controller(&cpu), ControllerClass::CpuDirect);
        // Chipset I/O hub: the controller sits next to SATA and the downstream bridge.
        let chip = PciTopo { hops: 2, vendor: 0x1022, slot: 0, function: 0, sibling_classes: vec![0x010601, 0x060400] };
        assert_eq!(classify_controller(&chip), ControllerClass::Chipset);
        // Behind a PCIe switch.
        let deep = PciTopo { hops: 4, vendor: 0x1022, ..Default::default() };
        assert_eq!(classify_controller(&deep), ControllerClass::Chipset);
        // Root-bus controller: chipset-integrated, except the CPU's USB4 / Type-C slot.
        let pch = PciTopo { hops: 1, vendor: 0x8086, slot: 0x14, ..Default::default() };
        assert_eq!(classify_controller(&pch), ControllerClass::Chipset);
        let tcss = PciTopo { hops: 1, vendor: 0x8086, slot: 0x0d, ..Default::default() };
        assert_eq!(classify_controller(&tcss), ControllerClass::CpuDirect);
        // Lone platform controller on a root port.
        let lone = PciTopo { hops: 2, vendor: 0x8086, ..Default::default() };
        assert_eq!(classify_controller(&lone), ControllerClass::CpuDirect);
        // Any other vendor = discrete PCIe controller, wherever it sits.
        let card = PciTopo { hops: 3, vendor: 0x1b21, ..Default::default() };
        assert_eq!(classify_controller(&card), ControllerClass::PcieXhci);
        assert_eq!(classify_controller(&PciTopo::default()), ControllerClass::Integrated);
        assert_eq!(hc_kind(0x0c0330), "xHCI");
        assert_eq!(hc_kind(0x0c0320), "EHCI");
    }

    const INTERRUPTS: &str = "            CPU0       CPU1       CPU2
   0:         41          0          0  IR-IO-APIC    2-edge      timer
  39:        100        200          0  IR-PCI-MSIX-0000:02:00.0    0-edge      xhci_hcd
  48:          5      70000         10  IR-PCI-MSIX-0000:2d:00.3    0-edge      xhci_hcd
  49:          0          0          0  IR-PCI-MSIX-0000:2d:00.3    1-edge      xhci_hcd
  60:        900          0          0  IR-PCI-MSI 1048576-edge      ehci_hcd:usb5
  70:        123          0          0  IR-PCI-MSIX-0000:2b:00.0    0-edge      gpu_drv
 NMI:          0          0          0   Non-maskable interrupts
";

    #[test]
    fn interrupts_parse_and_match_controllers() {
        let lines = parse_interrupts(INTERRUPTS);
        assert_eq!(lines.len(), 6, "named rows like NMI are skipped");
        assert_eq!(lines[1], IrqLine { irq: 39, total: 300, desc: "IR-PCI-MSIX-0000:02:00.0 0-edge xhci_hcd".into() });
        // By PCI address: the busiest vector wins.
        assert_eq!(pick_irq(&lines, &[], "0000:2d:00.3"), Some((48, 70015)));
        assert_eq!(pick_irq(&lines, &[], "0000:02:00.0"), Some((39, 300)));
        // By the device's own MSI vector list (older kernels do not print the address).
        assert_eq!(pick_irq(&lines, &[60], "0000:00:12.0"), Some((60, 900)));
        // A vector that is not a host controller is never picked.
        assert_eq!(pick_irq(&lines, &[70], "0000:2b:00.0"), None);
        assert_eq!(pick_irq(&lines, &[], "0000:09:00.0"), None);
        assert_eq!(cpu_label("11"), "CPU 11");
        assert_eq!(cpu_label("0-15"), "CPUs 0-15");
        assert_eq!(cpu_label(""), "CPU ?");
    }

    #[test]
    fn grading_clean_shared_bottleneck_empty() {
        let mouse = dev("3-4", DevClass::HidMouse, 480.0, "on", Some(1));
        let g = grade_bus(480.0, std::slice::from_ref(&mouse), &[]);
        assert_eq!((g.verdict, g.score), (Verdict::CleanDirect, 100));

        let audio = dev("1-3", DevClass::Audio, 12.0, "on", None);
        let g = grade_bus(480.0, &[mouse.clone(), audio.clone()], &[]);
        assert_eq!(g.verdict, Verdict::SharedBus);
        assert!(g.advice.starts_with("Shares controller with audio/hub/storage"));
        assert_eq!(g.score, 88);

        // Contention on the other bus of the same controller counts too.
        let disk = dev("2-1", DevClass::Storage, 5000.0, "on", None);
        let g = grade_bus(480.0, std::slice::from_ref(&mouse), &[&disk]);
        assert_eq!(g.verdict, Verdict::SharedBus);

        let hubbed = dev("1-5.2", DevClass::HidMouse, 480.0, "on", Some(1));
        assert_eq!(grade_bus(480.0, &[hubbed], &[]).verdict, Verdict::Bottleneck);
        let slow = dev("1-2", DevClass::HidMouse, 12.0, "on", Some(1));
        let g = grade_bus(480.0, &[slow], &[]);
        assert_eq!(g.verdict, Verdict::Bottleneck);
        assert!(g.reasons[0].contains("caps polling at 1000 Hz"));
        let sleepy = dev("1-2", DevClass::HidMouse, 480.0, "auto", Some(1));
        assert_eq!(grade_bus(480.0, &[sleepy], &[]).verdict, Verdict::Bottleneck);
        // A slow root bus (companion controller) is a bottleneck for anything on it.
        let kb = dev("5-1", DevClass::HidKeyboard, 12.0, "on", Some(8));
        assert_eq!(grade_bus(12.0, &[kb], &[]).verdict, Verdict::Bottleneck);
        // Autosuspend on a keyboard is not a gaming bottleneck.
        let kb_auto = dev("3-2", DevClass::HidKeyboard, 12.0, "auto", Some(8));
        assert_eq!(grade_bus(480.0, &[kb_auto], &[]).verdict, Verdict::CleanDirect);

        let g = grade_bus(10000.0, &[], &[]);
        assert_eq!((g.verdict, g.score), (Verdict::Empty, 100));
        let g = grade_bus(10000.0, &[], &[&audio]);
        assert_eq!((g.verdict, g.score), (Verdict::Empty, 80));
        assert!(g.advice.contains("busy devices"), "{}", g.advice);
        assert!(grade_bus(480.0, &[mouse, audio, disk.clone(), disk], &[]).score < 100);
    }

    #[test]
    fn tip_points_at_the_cleanest_other_controller() {
        let mouse = dev("1-4", DevClass::HidMouse, 480.0, "on", Some(1));
        let hub = dev("1-5", DevClass::Hub, 480.0, "auto", None);
        let buses = vec![
            bus(1, "0000:02:00.0", ControllerClass::Chipset, 480.0, vec![mouse, hub]),
            bus(2, "0000:02:00.0", ControllerClass::Chipset, 10000.0, vec![]),
            bus(4, "0000:2d:00.3", ControllerClass::CpuDirect, 10000.0, vec![]),
            bus(3, "0000:2d:00.3", ControllerClass::CpuDirect, 480.0, vec![]),
            bus(5, "0000:05:00.0", ControllerClass::PcieXhci, 480.0, vec![]),
        ];
        let t = finish(buses);
        assert_eq!(t.buses.iter().map(|b| b.bus).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5], "sorted by bus");
        assert_eq!(t.buses[0].grade.verdict, Verdict::SharedBus);
        assert_eq!(t.buses[0].sibling_buses, vec![2]);
        assert_eq!(t.buses[1].grade.verdict, Verdict::Empty);
        assert_eq!(t.buses[1].grade.score, 80, "the empty USB 3 bus shares a busy controller");
        let tip = t.tip.clone().expect("a tip");
        assert!(tip.contains("Bus 001") && tip.contains("Bus 003") && tip.contains("CPU-Direct") && tip.contains("8000 Hz"), "{tip}");
        assert_eq!(t.controller_count(), 3);
        assert_eq!(t.active_count(), 1);
        assert_eq!(t.count(Verdict::Empty), 4);

        // Already clean: no tip.
        let clean = finish(vec![
            bus(3, "0000:2d:00.3", ControllerClass::CpuDirect, 480.0, vec![dev("3-4", DevClass::HidMouse, 480.0, "on", Some(1))]),
            bus(1, "0000:02:00.0", ControllerClass::Chipset, 480.0, vec![]),
        ]);
        assert_eq!(clean.tip, None);
        // Nowhere better to go: no tip.
        let stuck = finish(vec![bus(1, "0000:02:00.0", ControllerClass::Chipset, 480.0, vec![
            dev("1-4", DevClass::HidMouse, 480.0, "on", Some(1)),
            dev("1-5", DevClass::Hub, 480.0, "auto", None),
        ])]);
        assert_eq!(stuck.tip, None);
    }

    #[test]
    fn chips_show_port_speed_polling_power_and_hid_access() {
        let mut m = dev("3-4", DevClass::HidMouse, 480.0, "on", Some(1));
        m.hid_access = Some(HidrawAccess::Ready);
        let labels: Vec<String> = device_chips(&m).into_iter().map(|c| c.0).collect();
        assert_eq!(labels, ["HID Mouse/Dongle", "Port 3-4 · Direct", "480 Mbps", "8000 Hz capable", "Always Awake", "WebHID Ready"]);
        let mut k = dev("1-5.1", DevClass::HidKeyboard, 12.0, "auto", Some(2));
        k.hid_access = Some(HidrawAccess::Denied);
        let labels: Vec<String> = device_chips(&k).into_iter().map(|c| c.0).collect();
        assert_eq!(labels, ["HID Keyboard", "Port 1-5.1 · Via Hub", "12 Mbps", "500 Hz", "Autosuspend", "No hidraw uaccess"]);
    }

    // ---- full sysfs scan on a fake tree --------------------------------------------------

    fn tmp(tag: &str) -> PathBuf {
        let p = env::temp_dir().join(format!("thanksos-usb-topo-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    fn ep(dir: &Path, name: &str, kind: &str, direction: &str, b: &str) {
        write(&dir.join(name).join("type"), &format!("{kind}\n"));
        write(&dir.join(name).join("direction"), &format!("{direction}\n"));
        write(&dir.join(name).join("bInterval"), &format!("{b}\n"));
    }

    #[test]
    fn scan_reads_a_fake_two_controller_tree() {
        let root = tmp("scan");
        let devs = root.join("sys/bus/usb/devices");
        fs::create_dir_all(&devs).unwrap();
        let pci = root.join("sys/devices/pci0000:00");
        // Chipset xHCI 02:00.0 next to SATA + a bridge; CPU xHCI 2d:00.3 next to SoC functions.
        let chip = pci.join("0000:00:01.2/0000:02:00.0");
        for (f, v) in [("vendor", "0x1022"), ("device", "0x43ee"), ("class", "0x0c0330")] {
            write(&chip.join(f), v);
        }
        write(&pci.join("0000:00:01.2/0000:02:00.1/class"), "0x010601");
        write(&pci.join("0000:00:01.2/0000:02:00.2/class"), "0x060400");
        fs::create_dir_all(chip.join("msi_irqs/39")).unwrap();
        let cpu = pci.join("0000:00:08.1/0000:2d:00.3");
        for (f, v) in [("vendor", "0x1022"), ("device", "0x149c"), ("class", "0x0c0330")] {
            write(&cpu.join(f), v);
        }
        write(&pci.join("0000:00:08.1/0000:2d:00.0/class"), "0x130000");
        write(&pci.join("0000:00:08.1/0000:2d:00.4/class"), "0x040300");
        for (n, parent, speed) in [(1, &chip, "480"), (2, &chip, "10000"), (3, &cpu, "480"), (4, &cpu, "10000")] {
            let hub = parent.join(format!("usb{n}"));
            write(&hub.join("busnum"), &format!("{n}\n"));
            write(&hub.join("speed"), &format!("{speed}\n"));
            write(&hub.join("idVendor"), "1d6b\n");
            std::os::unix::fs::symlink(&hub, devs.join(format!("usb{n}"))).unwrap();
        }
        write(&root.join("proc/interrupts"), INTERRUPTS);
        write(&root.join("proc/irq/39/smp_affinity_list"), "0-15\n");
        write(&root.join("proc/irq/48/effective_affinity_list"), "11\n");
        write(&root.join("proc/irq/48/smp_affinity_list"), "0-15\n");

        // Bus 1: a hub at 1-5 with an audio device + HID behind it.
        let d = devs.join("1-5");
        for (f, v) in [("idVendor", "aaaa"), ("idProduct", "0001"), ("speed", "480"), ("bDeviceClass", "09"), ("product", "Test Hub"), ("power/control", "auto")] {
            write(&d.join(f), v);
        }
        write(&d.join("1-5:1.0/bInterfaceClass"), "09");
        let a = devs.join("1-5.1");
        for (f, v) in [("idVendor", "bbbb"), ("idProduct", "0002"), ("speed", "12"), ("bDeviceClass", "00"), ("product", "Test Audio"), ("power/control", "on")] {
            write(&a.join(f), v);
        }
        write(&a.join("1-5.1:1.0/bInterfaceClass"), "01");
        write(&a.join("1-5.1:1.3/bInterfaceClass"), "03");
        write(&a.join("1-5.1:1.3/bInterfaceProtocol"), "00");
        ep(&a.join("1-5.1:1.3"), "ep_87", "Interrupt", "in", "02");
        // Bus 3: a lone high-rate receiver, mouse + keyboard interfaces, both 8 kHz.
        let r = devs.join("3-4");
        for (f, v) in [("idVendor", "cccc"), ("idProduct", "0003"), ("speed", "480"), ("bDeviceClass", "00"), ("manufacturer", "Test"), ("product", "Test Receiver"), ("power/control", "on")] {
            write(&r.join(f), v);
        }
        for (i, proto) in [("3-4:1.0", "02"), ("3-4:1.1", "01")] {
            write(&r.join(i).join("bInterfaceClass"), "03");
            write(&r.join(i).join("bInterfaceProtocol"), proto);
        }
        ep(&r.join("3-4:1.0"), "ep_81", "Interrupt", "in", "01");
        ep(&r.join("3-4:1.0"), "ep_02", "Interrupt", "out", "01");
        ep(&r.join("3-4:1.1"), "ep_82", "Interrupt", "in", "04");
        write(&r.join("3-4:1.0/0003:CCCC:0003.0001/hidraw/hidraw0/dev"), "240:0");
        write(&root.join("dev/hidraw0"), "");
        // Interfaces and root-hub interfaces are not devices.
        write(&devs.join("1-0:1.0/bInterfaceClass"), "09");

        let t = scan(&root);
        let _ = fs::remove_dir_all(&root);
        assert_eq!(t.buses.len(), 4);
        let b1 = &t.buses[0];
        assert_eq!((b1.bus, b1.class, b1.kind()), (1, ControllerClass::Chipset, "xHCI"));
        assert_eq!(b1.header(), "Bus 001 · Chipset xHCI · 480 Mbps");
        assert_eq!(b1.irq, Some(IrqInfo { irq: 39, total: 300, cpus: "0-15".into() }), "smp_affinity_list fallback");
        assert_eq!(b1.devices.iter().map(|d| d.sysname.as_str()).collect::<Vec<_>>(), ["1-5", "1-5.1"]);
        assert_eq!(b1.devices[0].class, DevClass::Hub);
        let audio = &b1.devices[1];
        assert_eq!((audio.class, audio.depth, audio.b_interval, audio.poll_hz()), (DevClass::Audio, 1, Some(2), Some(500)));
        assert_eq!(b1.grade.verdict, Verdict::SharedBus);

        let b3 = &t.buses[2];
        assert_eq!(b3.class, ControllerClass::CpuDirect);
        assert_eq!(b3.header(), "Bus 003 · CPU-Direct xHCI · 480 Mbps");
        assert_eq!(b3.irq_label(), "IRQ 48 (CPU 11)");
        assert_eq!(b3.sibling_buses, vec![4]);
        let rx = &b3.devices[0];
        assert_eq!(rx.name(), "Test Receiver");
        assert_eq!((rx.class, rx.depth, rx.b_interval, rx.poll_hz()), (DevClass::HidMouse, 0, Some(1), Some(8000)));
        assert_eq!(rx.hidraw, vec!["hidraw0".to_string()]);
        assert_eq!(rx.hid_access, Some(HidrawAccess::Ready));
        assert_eq!(b3.grade.verdict, Verdict::CleanDirect);
        assert_eq!(t.buses[3].header(), "Bus 004 · CPU-Direct xHCI · 10 Gbps");
        assert_eq!(t.controller_count(), 2);
        assert_eq!(t.tip, None, "the receiver is already on the clean CPU-Direct controller");
    }

    #[test]
    fn scan_of_an_empty_root_is_empty() {
        let root = tmp("empty");
        let t = scan(&root);
        let _ = fs::remove_dir_all(&root);
        assert!(t.buses.is_empty() && t.tip.is_none());
        assert_eq!(t.device_count(), 0);
    }
