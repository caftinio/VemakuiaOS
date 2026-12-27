// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::cups::{PrintJob, PrinterQueue, PrintingState};
use crate::dbus_ops::{AvahiState, BtAdapter, BtDevice, BtState, DisksState, DriveInfo, FoundPrinter, FsEntry};
use crate::phones::{MediaDevice, MediaState};
use std::collections::HashMap;

fn mock_page() -> Page {
    let bt = BtState {
        state: "on".into(),
        text: "Bluetooth is on".into(),
        why: String::new(),
        adapters: vec![BtAdapter {
            path: "/org/bluez/hci0".into(),
            address: "11:22:33:44:55:66".into(),
            name: "hci0".into(),
            powered: true,
            discovering: false,
            pairable: true,
        }],
        devices: vec![
            BtDevice {
                path: "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01".into(),
                address: "AA:BB:CC:DD:EE:01".into(),
                name: "BT Keyboard".into(),
                icon: "input-keyboard".into(),
                kind: "keyboard".into(),
                paired: true,
                bonded: true,
                trusted: true,
                connected: true,
                blocked: false,
                adapter: "/org/bluez/hci0".into(),
                rssi: Some(-42),
                battery: Some(85),
            },
            BtDevice {
                path: "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_02".into(),
                address: "AA:BB:CC:DD:EE:02".into(),
                name: "BT Headphones".into(),
                icon: "audio-headphones".into(),
                kind: "headset".into(),
                paired: true,
                bonded: true,
                trusted: true,
                connected: false,
                blocked: false,
                adapter: "/org/bluez/hci0".into(),
                rssi: None,
                battery: Some(12),
            },
        ],
        fake: true,
    };

    let mut by_node = HashMap::new();
    let drv = DriveInfo {
        path: "/org/freedesktop/UDisks2/drives/usb_flash".into(),
        vendor: "Stick Co".into(),
        model: "USB Flash".into(),
        bus: "usb".into(),
        removable: true,
        ejectable: true,
        can_power_off: true,
        size: 8_000_000_000,
        nodes: vec!["/dev/sdb".into()],
        mounts: vec!["/media/test/USB".into()],
        filesystems: vec![FsEntry {
            block: "/org/freedesktop/UDisks2/block_devices/sdb1".into(),
            node: "/dev/sdb1".into(),
            label: "USB".into(),
            fstype: "vfat".into(),
            mounts: vec!["/media/test/USB".into()],
        }],
    };
    by_node.insert("/dev/sdb".into(), drv);

    let disks = DisksState {
        ok: true,
        why: String::new(),
        drives: HashMap::new(),
        by_node,
        fake: true,
    };

    let printing = PrintingState {
        service: "on".into(),
        text: "Printing is on".into(),
        why: String::new(),
        default: Some("Office_Laser".into()),
        printers: vec![
            PrinterQueue {
                name: "Office_Laser".into(),
                info: "Office Laser".into(),
                location: "Room 2".into(),
                model: "Generic IPP Everywhere".into(),
                uri: "ipp://192.0.2.5/ipp/print".into(),
                state: 4,
                status: "Printing".into(),
                reasons: vec![],
                accepting: true,
                shared: false,
                default: true,
                jobs: vec![
                    PrintJob {
                        id: "Office_Laser-12".into(),
                        queue: "Office_Laser".into(),
                        number: 12,
                        user: "tester".into(),
                        size: 1024,
                        date: "Tue Nov 19 10:00:00 2026".into(),
                        held: false,
                        alerts: String::new(),
                        title: "letter.txt".into(),
                        printing: true,
                    },
                    PrintJob {
                        id: "Office_Laser-13".into(),
                        queue: "Office_Laser".into(),
                        number: 13,
                        user: "tester".into(),
                        size: 2048,
                        date: "Tue Nov 19 10:01:00 2026".into(),
                        held: true,
                        alerts: "job-hold-until-specified".into(),
                        title: "report.pdf".into(),
                        printing: false,
                    },
                ],
                pdf: false,
            },
            PrinterQueue {
                name: "PDF".into(),
                info: "PDF".into(),
                location: String::new(),
                model: "Generic CUPS-PDF Printer".into(),
                uri: "cups-pdf:/".into(),
                state: 3,
                status: "Ready".into(),
                reasons: vec![],
                accepting: true,
                shared: false,
                default: false,
                jobs: vec![],
                pdf: true,
            },
        ],
        units: HashMap::new(),
        enabled: Some(true),
        fake: true,
    };

    let found = AvahiState {
        ok: true,
        why: String::new(),
        printers: vec![FoundPrinter {
            id: "0000-hall".into(),
            name: "Hall Printer".into(),
            model: "Hall Co Printer 5".into(),
            location: "Hallway".into(),
            host: "hall.local".into(),
            address: "192.0.2.20".into(),
            port: 631,
            rp: "ipp/print".into(),
            uuid: "0000-hall".into(),
            secure: true,
            usb: false,
            uri: "dnssd://Hall%20Printer._ipps._tcp.local/?uuid=0000-hall".into(),
            stype: "_ipps._tcp".into(),
            adminurl: String::new(),
            color: true,
        }],
    };

    let media = MediaState {
        ok: true,
        why: String::new(),
        devices: vec![MediaDevice {
            name: "Phone Co Phone".into(),
            kind: "mtp".into(),
            uri: "mtp://Phone_Co_Phone_PC0001/".into(),
            unix_device: "/dev/bus/usb/001/009".into(),
            serial: "PC0001".into(),
            mounted: true,
            mount_uri: "mtp://Phone_Co_Phone_PC0001/".into(),
        }],
    };

    Page::build(PathBuf::from("/nonexistent-fixture"), bt, disks, printing, found, media)
}

#[test]
fn test_page_sections_and_json_contract() {
    let p = mock_page();
    assert_eq!(p.section("printers").len(), 2);
    assert_eq!(p.section("found").len(), 1);
    assert!(p.section("devices").len() >= 4); // computer + 2 BT + 1 media
    assert!(p.by_id("printer:Office_Laser").unwrap().default);
    let j = p.as_json();
    assert_eq!(j["print_service"]["state"], "on");
    assert_eq!(j["bluetooth"]["state"], "on");
    assert_eq!(j["zeroconf"]["printers"], 1);
}

#[test]
fn test_troubleshoot_checks_printer_and_bt() {
    let p = mock_page();
    let pr = p.by_id("printer:Office_Laser").unwrap();
    let rows = troubleshoot::checks(pr, Some(&p));
    assert!(rows.iter().any(|r| r.check == "Paused documents" && !r.ok));
    assert!(rows.iter().any(|r| r.check == "Print service" && r.ok));

    let bt = p.by_id("bt:AA:BB:CC:DD:EE:02").unwrap();
    let brows = troubleshoot::checks(bt, Some(&p));
    assert!(brows.iter().any(|r| r.check == "Connected" && !r.ok));
    assert!(brows.iter().any(|r| r.check == "Battery" && !r.ok));
}

#[test]
fn test_plan_dry_run_steps_and_confirm() {
    let p = mock_page();
    let pr = p.by_id("printer:Office_Laser").unwrap();
    let rm = actions::plan("remove", Some(pr), "", Some(&p));
    assert!(rm.steps.iter().any(|s| s.contains("lpadmin -x Office_Laser")));
    assert!(rm.confirm.as_deref().unwrap_or("").contains("2 waiting documents"));

    let sd = actions::plan("set-default", Some(pr), "", Some(&p));
    assert!(!sd.possible);

    let pdf = p.by_id("printer:PDF").unwrap();
    let sd_pdf = actions::plan("set-default", Some(pdf), "", Some(&p));
    assert!(sd_pdf.steps.iter().any(|s| s.contains("lpoptions -d PDF")));
}

#[test]
fn test_stopped_state_fields() {
    let st = stopped_state();
    assert_eq!(st.get("visible"), Some(&Value::Bool(false)));
    assert!(st.contains_key("theme"));
}

#[test]
fn test_app_state_filtering_selection_icons_and_palettes() {
    let p = mock_page();
    let mut pics = icons::Pictures::new();
    for light in [false, true] {
        let mut st = ui::AppState::new(2.0, light, (0x00, 0x78, 0xd7), String::new());
        st.page = Some(p.clone());
        st.selected_id = Some("printer:Office_Laser".into());
        let pal = st.palette();
        assert_eq!(st.current_tile().unwrap().name, "Office Laser");
        let pm = pics.get("devices.printer", 128, true, false, pal.text);
        assert_eq!(pm.w, 128);
        assert!(pm.rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 200));

        st.filter = "laser".into();
        let vis = st.visible_tiles();
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].id, "printer:Office_Laser");

        let sj = st.status_json();
        assert_eq!(sj.get("selected"), Some(&Value::String("printer:Office_Laser".into())));
        assert_eq!(sj.get("print_service"), Some(&Value::String("on".into())));
    }
}

#[test]
fn test_search_matches_ukrainian_names_case_insensitively() {
    let mut p = mock_page();
    let t = p.tiles.iter_mut().find(|t| t.id == "bt:AA:BB:CC:DD:EE:02").unwrap();
    t.name = "Навушники Ґрати".into();
    let mut st = ui::AppState::new(2.0, false, (0x00, 0x78, 0xd7), String::new());
    st.page = Some(p);
    st.filter = "НАВУШ".into();
    let vis = st.visible_tiles();
    assert_eq!(vis.len(), 1);
    assert_eq!(vis[0].id, "bt:AA:BB:CC:DD:EE:02");
    st.filter = "ґрати".into();
    assert_eq!(st.visible_tiles().len(), 1);
}

#[test]
fn test_arrow_keys_walk_drawn_order_and_skip_folded_groups() {
    let p = mock_page();
    let mut st = ui::AppState::new(2.0, false, (0x00, 0x78, 0xd7), String::new());
    st.folded.clear();
    st.page = Some(p.clone());
    let all = st.nav_ids();
    // Drawn order: every Devices tile before every Printers tile, and so on.
    let rank = |id: &String| {
        let sec = &p.by_id(id).unwrap().section;
        hw::SECTIONS.iter().position(|(k, _)| k == sec).unwrap()
    };
    assert!(all.windows(2).all(|w| rank(&w[0]) <= rank(&w[1])));
    assert_eq!(all.len(), st.visible_tiles().len());

    st.folded.insert("devices".into());
    let nav = st.nav_ids();
    assert!(!nav.is_empty());
    assert!(nav.iter().all(|id| p.by_id(id).unwrap().section != "devices"));
    assert!(nav.contains(&"printer:Office_Laser".to_string()));
}

#[test]
fn test_modern_c6_titanium_neon_palette_tokens() {
    use thanksos_common_rs::modern_ui::{ModernPaletteId, ModernTokens};

    let dark_tok = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#3898ff");
    let dark_pal = dialogs_ui::Palette::from_tokens(dark_tok);
    assert!(!dark_pal.light);
    assert_eq!(dark_pal.window, (0x06, 0x07, 0x09));
    assert_eq!(dark_pal.bar_bg, (0x0c, 0x0e, 0x13));
    assert_eq!(dark_pal.tok.card, (0x12, 0x15, 0x1c));
    assert_eq!(dark_pal.tok.r_card, 12);
    assert_eq!(dark_pal.tok.r_input, 10);
    assert_eq!(dark_pal.tok.r_pill, 999);

    let light_tok = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#000000");
    let light_pal = dialogs_ui::Palette::from_tokens(light_tok);
    assert!(light_pal.light);
    assert_eq!(light_pal.window, (0xf5, 0xf6, 0xf9));
    assert_eq!(light_pal.tok.card, (0xff, 0xff, 0xff));
}
