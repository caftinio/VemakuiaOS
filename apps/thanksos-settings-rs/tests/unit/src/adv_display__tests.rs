// Tests moved from src/adv_display.rs (module `tests`). Compiled only in test builds.
    use super::*;

    const SAMPLE_EDID_HEX: &str = "\
        00ffffffffffff0005e383b4b5690f00\
        04230103804627782ec9f5ad5146a124\
        0c5054bfef00d1c081803168317c4568\
        457c0101010150d000a0f0703e803058\
        8a00ba892100001a000000ff00313332\
        32313331323331323333000000fc0055\
        33324734550a202020202020000000fd\
        0830a01e6996000a2020202020200188\
        02034af1e278024f9004031f1301125d\
        5e5f60613f757623090707830100006d\
        030c00200038442000600102036dd85d\
        c401788063020000c3641de305e301e3\
        0f006ce606070163631f70c200a0a0a0\
        555030203500ba892100001e4d6c80a0\
        70703e8030203a00ba892100001a0000\
        00000000000000000000000000000090";

    const SAMPLE_XRANDR: &str = "\
Screen 0: minimum 8 x 8, current 3840 x 2160, maximum 32767 x 32767
DP-0 disconnected (normal left inverted right x axis y axis)
HDMI-0 connected primary 3840x2160+0+0 (0x1bf) normal (normal left inverted right x axis y axis) 700mm x 390mm
\tEDID: 
\t\t00ffffffffffff0005e383b4b5690f00
\t\t04230103804627782ec9f5ad5146a124
\t\t0c5054bfef00d1c081803168317c4568
\t\t457c0101010150d000a0f0703e803058
\t\t8a00ba892100001a000000ff00313332
\t\t32313331323331323333000000fc0055
\t\t33324734550a202020202020000000fd
\t\t0830a01e6996000a2020202020200188
\t\t02034af1e278024f9004031f1301125d
\t\t5e5f60613f757623090707830100006d
\t\t030c00200038442000600102036dd85d
\t\tc401788063020000c3641de305e301e3
\t\t0f006ce606070163631f70c200a0a0a0
\t\t555030203500ba892100001e4d6c80a0
\t\t70703e8030203a00ba892100001a0000
\t\t00000000000000000000000000000090
  3840x2160 (0x1be) 1445.000MHz +HSync -VSync +preferred
        h: width  3840 start 3888 end 3920 total 4000 skew 0 clock 361.25KHz
        v: height 2160 start 2163 end 2168 total 2258           clock 160.00Hz
  3840x2160 (0x1bf) 1280.000MHz +HSync -VSync *current
        h: width  3840 start 3888 end 3920 total 4000 skew 0 clock 320.00KHz
        v: height 2160 start 2163 end 2168 total 2222           clock 144.00Hz
  2560x1440 (0x1c0) 500.000MHz +HSync -VSync
        h: width  2560 start 2608 end 2640 total 2720 skew 0 clock 183.82KHz
        v: height 1440 start 1443 end 1448 total 1532           clock 120.00Hz
  1920x1080i (0x1c1) 74.250MHz +HSync +VSync Interlace
        h: width  1920 start 2008 end 2052 total 2200 skew 0 clock 33.75KHz
        v: height 1080 start 1084 end 1094 total 1125           clock 60.00Hz
";

    #[test]
    fn test_edid_parsing_name_vrr_and_hdmi21_caps() {
        let bytes = decode_hex(SAMPLE_EDID_HEX);
        assert_eq!(bytes.len(), 256);
        let f = parse_edid(&bytes);
        assert_eq!(f.name, "U32G4U");
        assert_eq!(f.vrr_range, Some((48, 160)));
        assert_eq!(f.width_mm, 700);
        assert_eq!(f.height_mm, 390);
        assert_eq!(f.max_frl_code, Some(6)); // FRL 48 Gbps
        assert!(f.dsc_supported);
    }

    #[test]
    fn test_xrandr_parsing_modes_and_rates() {
        let outs = parse_xrandr(SAMPLE_XRANDR);
        assert_eq!(outs.len(), 1);
        let o = &outs[0];
        assert_eq!(o.output, "HDMI-0");
        assert_eq!(o.connection, "HDMI");
        assert_eq!(o.name, "U32G4U");
        assert_eq!(o.vrr_range, Some((48, 160)));
        assert_eq!(o.width_mm, 700);
        assert_eq!(o.height_mm, 390);
        // Interlaced 1920x1080i must be filtered out
        assert_eq!(o.modes.len(), 3);
        assert_eq!(o.current.as_ref().unwrap().rate, 144.0);
        assert_eq!(o.top_rate_at_current(), Some(160.0));
        assert_eq!(o.offered_resolutions(false), vec![(3840, 2160), (2560, 1440)]);
        assert_eq!(o.offered_rates(3840, 2160, false), vec![160.0, 144.0]);
    }

    #[test]
    fn clean_rate_scales_its_tolerance_and_rejects_corrupt_rates() {
        assert_eq!(clean_rate(59.94), None);
        assert_eq!(clean_rate(143.99), Some(144));
        assert_eq!(clean_rate(1000.08), Some(1000));
        assert_eq!(clean_rate(1023.98), Some(1024));
        assert_eq!(clean_rate(4000.3), Some(4000));
        assert_eq!(clean_rate(1e6), None);
        assert_eq!(clean_rate(0.0), None);
        assert_eq!(clean_rate(f64::INFINITY), None);
        assert_eq!(clean_rate(f64::NAN), None);
    }

    #[test]
    fn offered_rates_hide_zero_hz_and_keep_fast_modes() {
        let mut o = parse_xrandr(SAMPLE_XRANDR).remove(0);
        let mode = |w: u32, h: u32, rate: f64| DisplayModeEntry { w, h, rate, pixel_clock_mhz: 0.0, current: false, preferred: false };
        o.modes.push(mode(3840, 2160, 0.0));
        o.modes.push(mode(3840, 2160, f64::NAN));
        o.modes.push(mode(3840, 2160, 1000.08));
        o.modes.push(mode(7680, 4320, 0.0));
        assert_eq!(o.offered_rates(3840, 2160, false), vec![1000.0, 160.0, 144.0]);
        assert_eq!(o.offered_rates(3840, 2160, true), vec![1000.08, 160.0, 144.0]);
        assert_eq!(o.top_rate_at_current(), Some(1000.08));
        assert!(o.offered_resolutions(true).iter().all(|r| *r != (7680, 4320)), "a 0 Hz mode offers no resolution");
    }

    #[test]
    fn edid_range_offsets_reach_510_hz() {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(b"\x00\xff\xff\xff\xff\xff\xff\x00");
        e[57] = 0xFD;
        e[58] = 0x02;
        e[59] = 48;
        e[60] = 255;
        assert_eq!(parse_edid(&e).vrr_range, Some((48, 510)));
        e[58] = 0x03;
        e[59] = 1;
        assert_eq!(parse_edid(&e).vrr_range, Some((256, 510)));
        e[58] = 0x01;
        e[59] = 48;
        e[60] = 144;
        assert_eq!(parse_edid(&e).vrr_range, None);
    }

    #[test]
    fn test_nv_batch_parser_handles_wrapped_metamode() {
        let raw = "\n  Attribute 'CurrentMetaMode' (host:0.0): id=50, switchable=yes,\n  source=RandR :: DPY-0: 3840x2160_144 @3840x2160 +0+0\n  {AllowGSYNCCompatible=Off, ViewPortIn=3840x2160, ViewPortOut=3840x2160+0+0}\n\n  Attribute 'SyncToVBlank' (host:0.0): 0.\n    'SyncToVBlank' is a boolean attribute.\n\n  Attribute 'AllowFlipping' (host:0.0): 1.\n  Attribute 'CurrentColorSpace' (host:0[dpy:0]): 0.\n  Attribute 'Dithering' (host:0[dpy:0]): 2.\n";
        let m = parse_nv_settings_batch(raw);
        assert!(m.get("CurrentMetaMode").unwrap().contains("AllowGSYNCCompatible=Off"));
        assert_eq!(m.get("SyncToVBlank").map(String::as_str), Some("0"));
        assert_eq!(m.get("AllowFlipping").map(String::as_str), Some("1"));
        assert_eq!(m.get("Dithering").map(String::as_str), Some("2"));
    }

    #[test]
    fn test_input_lag_analysis_green_vs_amber() {
        let mut outs = parse_xrandr(SAMPLE_XRANDR);
        // Currently at 144 Hz while 160 Hz is available + SyncToVBlank on
        let (w1, t1, s1) = analyze_input_lag(&outs, Some(false), true, false, Some(true), Some(true));
        assert_eq!(t1, Tone::Warn);
        assert_eq!(w1.len(), 2);
        assert!(s1.contains("144 Hz") && s1.contains("160 Hz"));
        assert!(s1.contains("Sync to VBlank"));

        // Switch active mode to 160 Hz, compositor off, VRR off, SyncToVBlank off, AllowFlipping on
        outs[0].current = Some(outs[0].modes[0].clone());
        let (w2, t2, s2) = analyze_input_lag(&outs, Some(false), true, false, Some(false), Some(true));
        assert!(w2.is_empty());
        assert_eq!(t2, Tone::Ok);
        assert_eq!(s2, NO_LAG_TEXT);

        // Compositor on + VRR on + AllowFlipping off
        let (w3, t3, _) = analyze_input_lag(&outs, Some(true), true, true, Some(false), Some(false));
        assert_eq!(t3, Tone::Warn);
        assert_eq!(w3.len(), 3);
    }

    #[test]
    fn test_metamode_builder_preserves_vrr_off_and_rotation() {
        let live = "DPY-0: 3840x2160_144 @3840x2160 +0+0 {AllowGSYNCCompatible=Off, Rotation=left, ViewPortIn=2160x3840, ViewPortOut=3840x2160+0+0}";
        let built = build_nvidia_metamode(live, "DPY-0", 3840, 2160, 160, true);
        assert!(built.contains("DPY-0: 3840x2160_160 @2160x3840 +0+0"));
        assert!(built.contains("Rotation=left"));
        assert!(built.contains("AllowGSYNCCompatible=Off"));
        assert!(built.contains("ViewPortIn=2160x3840"));
        assert!(built.contains("ViewPortOut=3840x2160+0+0"));
    }

    #[test]
    fn test_all_18_rows_built_and_headless_safe() {
        let outs = parse_xrandr(SAMPLE_XRANDR);
        let mut nv = HashMap::new();
        nv.insert(
            "CurrentMetaMode".into(),
            "id=50 :: DPY-0: 3840x2160_144 @3840x2160 +0+0 {AllowGSYNCCompatible=Off}".into(),
        );
        nv.insert("SyncToVBlank".into(), "0".into());
        nv.insert("AllowFlipping".into(), "1".into());
        nv.insert("CurrentColorSpace".into(), "0".into());
        nv.insert("ColorRange".into(), "0".into());
        nv.insert("Dithering".into(), "2".into());
        nv.insert("CurrentDitheringDepth".into(), "0".into());
        let info = build_info(
            outs,
            nv,
            vec![NvSmiGpu {
                name: "Test GPU 4070".into(),
                driver_version: "595.99.02".into(),
                power_limit: "240 W".into(),
                power_max: "285 W".into(),
            }],
            parse_gsync_status_text("G-SYNC: off   indicator: off   permission: no"),
            Some(false),
            Some("2".into()),
            true,
            Vec::new(),
            true,
            true,
            "nvidia".into(),
            String::new(),
            String::new(),
            (Some(157), Some(157), true),
            42.5,
        );
        assert_eq!(info.rows.len(), 18);
        assert_eq!(info.row_value("monitor"), "U32G4U (700 × 390 mm)");
        assert_eq!(info.row_value("connection"), "HDMI (HDMI-0)");
        assert!(info.row_value("rate").contains("144.00 Hz"));
        assert!(info.row_value("rate").contains("160.00 Hz"));
        assert!(info.row_value("colour").contains("RGB"));
        assert!(info.row_value("colour").contains("dithering off"));
        assert!(info.row_value("colour_depth").contains("Dithering: Off"));
        assert!(info.row_value("vrr").contains("48 to 160 Hz"));
        assert!(info.row_value("vrr").contains("xorg.conf.d"));
        assert_eq!(info.row_value("compositor"), "Off");
        assert_eq!(info.row_value("vsync"), "Off");
        assert_eq!(info.row_value("flipping"), "On");
        assert_eq!(info.row_value("gpu"), "Test GPU 4070");
        assert_eq!(info.row_value("driver"), "nvidia 595.99.02");
        assert_eq!(info.row_value("power"), "240 W · card max 285 W");
        assert!(info.row_value("cap").starts_with("157 fps"));

        // Headless / non-NVIDIA must also produce 18 rows without panicking
        let headless = build_info(
            Vec::new(),
            HashMap::new(),
            Vec::new(),
            None,
            None,
            None,
            false,
            Vec::new(),
            false,
            false,
            "i915".into(),
            String::new(),
            "Integrated Graphics".into(),
            (None, None, false),
            5.0,
        );
        assert_eq!(headless.rows.len(), 18);
        assert_eq!(headless.backend, "xrandr");
        assert_eq!(headless.row_value("driver"), "i915");
    }

    #[test]
    fn test_proton_cap_file_roundtrip_and_validation() {
        let tmp = env::temp_dir().join(format!("thanksos-advdisp-cap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("proton-fps-limit.conf");
        fs::write(&f, "# keep comment\nFOO=bar\nDXVK_FRAME_RATE=141\n").unwrap();

        assert_eq!(read_proton_cap_at(&f), (Some(141), None, true));
        assert!(write_proton_cap_at(&f, 15).is_err());
        write_proton_cap_at(&f, 4097).unwrap();
        assert_eq!(read_proton_cap_at(&f), (Some(4097), Some(4097), true));
        write_proton_cap_at(&f, MAX_FPS_CAP).unwrap();
        assert!(write_proton_cap_at(&f, 100_001).is_err());
        write_proton_cap_at(&f, 157).unwrap();
        let content = fs::read_to_string(&f).unwrap();
        assert!(content.contains("# keep comment"));
        assert!(content.contains("FOO=bar"));
        assert!(content.contains("DXVK_FRAME_RATE=157"));
        assert!(content.contains("VKD3D_FRAME_RATE=157"));
        assert_eq!(read_proton_cap_at(&f), (Some(157), Some(157), true));

        write_proton_cap_at(&f, 0).unwrap();
        assert_eq!(read_proton_cap_at(&f), (Some(0), Some(0), true));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_automation_gate_blocks_mutations() {
        // Under THANKSOS_SETTINGS_DRY_RUN=1, apply_display_mode / set_vrr / set_nv_switch refuse!
        let prev = env::var("THANKSOS_SETTINGS_DRY_RUN").ok();
        env::set_var("THANKSOS_SETTINGS_DRY_RUN", "1");
        let info = build_info(
            parse_xrandr(SAMPLE_XRANDR),
            HashMap::new(),
            Vec::new(),
            parse_gsync_status_text("G-SYNC: off indicator: off permission: no"),
            Some(false),
            None,
            false,
            Vec::new(),
            true,
            true,
            "nvidia".into(),
            String::new(),
            String::new(),
            (None, None, false),
            1.0,
        );
        assert!(apply_display_mode(&info, "HDMI-0", 3840, 2160, 160.0).is_err());
        assert!(set_vrr(&info, true).is_err());
        assert!(set_nv_switch("SyncToVBlank", false).is_err());
        assert!(set_color_space(&info, "0").is_err());
        assert!(set_color_range(&info, "0").is_err());
        assert!(set_bit_depth(&info, "2").is_err());
        match prev {
            Some(v) => env::set_var("THANKSOS_SETTINGS_DRY_RUN", v),
            None => env::remove_var("THANKSOS_SETTINGS_DRY_RUN"),
        }
    }

    fn blocked_bridge_link(nv: &[(&str, &str)], edid_bus: Option<&str>, deep_color_off: bool) -> LinkHealth {
        let outs = parse_xrandr(SAMPLE_XRANDR);
        let nv = nv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let edid_bytes = decode_hex(SAMPLE_EDID_HEX);
        let dc = DrmConnector {
            connector: "HDMI-A-1".into(),
            kind: "hdmi".into(),
            path: PathBuf::from("/nonexistent"),
            caps: parse_edid(&edid_bytes),
            edid_bytes,
        };
        inspect_link(&outs, &nv, &[dc], deep_color_off, |_| ScdcProbe {
            detail: "SCDC blocked".into(),
            edid_bus: edid_bus.map(str::to_string),
            ..Default::default()
        })
    }

    const NV_LINK: [(&str, &str); 4] = [
        ("CurrentMetaMode", "id=50 :: DPY-0: 3840x2160_144 @3840x2160 +0+0 {ViewPortIn=3840x2160}"),
        ("CurrentColorSpace", "0"),
        ("CurrentColorRange", "0"),
        ("CurrentDitheringDepth", "0"),
    ];

    #[test]
    fn test_blocked_i2c_bridge_is_verified_through_the_driver() {
        let l = blocked_bridge_link(&NV_LINK, Some("/dev/i2c-5"), true);
        assert!(l.verified);
        assert_eq!((l.badge.as_str(), l.tone), ("Verified", Tone::Ok));
        assert!(
            l.summary.contains(
                "Verified via EDID (/dev/i2c-5) + NVIDIA active link (4K 144 Hz, 8-bit RGB, FRL/uncompressed)"
            ),
            "{}",
            l.summary
        );
        // A driver that reports the depth itself is believed.
        let mut nv = NV_LINK.to_vec();
        nv.push(("CurrentBitDepth", "10"));
        assert!(blocked_bridge_link(&nv, Some("/dev/i2c-5"), false).summary.contains("10-bit RGB"));
    }

    #[test]
    fn test_driver_verification_needs_every_source() {
        assert!(!blocked_bridge_link(&NV_LINK, None, true).verified, "no EDID answer");
        for skip in ["CurrentMetaMode", "CurrentColorSpace", "CurrentColorRange"] {
            let nv: Vec<_> = NV_LINK.into_iter().filter(|(k, _)| *k != skip).collect();
            assert!(!blocked_bridge_link(&nv, Some("/dev/i2c-5"), true).verified, "{skip}");
        }
        let mut nv = NV_LINK;
        nv[0].1 = "id=51 :: DPY-0: 1920x1080_60 @1920x1080 +0+0 {}";
        assert!(!blocked_bridge_link(&nv, Some("/dev/i2c-5"), true).verified, "driver shows another mode");
        // 16-bit colour does not fit uncompressed: never called verified.
        let mut nv = NV_LINK.to_vec();
        nv.push(("CurrentBitDepth", "16"));
        let l = blocked_bridge_link(&nv, Some("/dev/i2c-5"), false);
        assert!(!l.verified && l.dsc_active);
    }

    #[test]
    fn test_small_signal_is_tmds() {
        let mode = DisplayModeEntry {
            w: 2560, h: 1440, rate: 59.95, pixel_clock_mhz: 241.5, current: true, preferred: false,
        };
        let nv: HashMap<String, String> = [
            ("CurrentMetaMode", "DPY-1: 2560x1440 @2560x1440 +0+0 {}"),
            ("CurrentColorSpace", "0"),
            ("ColorRange", "1"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let caps = EdidFacts { max_tmds_mhz: Some(600), ..Default::default() };
        let link = DriverLink { mode: &mode, stream_gbps: 5.8, format: "8-bit RGB".into() };
        let text = verify_by_driver("/dev/i2c-2", &nv, &caps, &link).unwrap();
        assert!(text.ends_with("(1440p 59.95 Hz, 8-bit RGB, TMDS/uncompressed)"), "{text}");
    }

    #[test]
    fn test_own_window_manager_never_queries_its_channel() {
        use std::cell::RefCell;
        let asked = RefCell::new(Vec::new());
        let query = |c: &str, _: &str| {
            asked.borrow_mut().push(c.to_string());
            Some("true".to_string())
        };
        let own = sys_backends::WmInfo { name: "thanksos-wm".into(), composited: false };
        assert_eq!(query_desktop_settings(&own, false, query), (Some(false), None));
        assert!(asked.borrow().is_empty(), "nothing may start the settings daemon");
        assert_eq!(query_desktop_settings(&own, true, query).1.as_deref(), Some("true"));
        assert_eq!(asked.take(), ["xsettings"]);
        let other = sys_backends::WmInfo { name: "Xfwm4".into(), composited: false };
        assert_eq!(query_desktop_settings(&other, false, query), (Some(false), None));
        assert!(asked.borrow().is_empty(), "nor under another window manager");
        assert_eq!(query_desktop_settings(&other, true, query).0, Some(true));
        assert_eq!(asked.take(), ["xfwm4", "xsettings"]);
    }

    #[test]
    fn test_primary_refresh_rate() {
        assert_eq!(refresh_hz_of(&parse_xrandr(SAMPLE_XRANDR)), Some(144));
        assert_eq!(refresh_hz_of(&[]), None);
    }

    #[test]
    fn test_scdc_and_dpcd_register_decoders() {
        let mut regs = HashMap::new();
        regs.insert(0x31, 0x06); // FRL 48 Gbps (4x12)
        regs.insert(0x40, 0x1e); // bits 1..4 all set -> 4 lanes locked
        regs.insert(0x50, 0x00);
        regs.insert(0x51, 0x80); // valid, 0 errors
        let scdc = parse_scdc_bytes(&regs).unwrap();
        assert_eq!(scdc.frl_code, Some(6));
        assert_eq!(scdc.frl_gbps, 48.0);
        assert_eq!(scdc.lane_locks, Some(true));
        assert_eq!(scdc.error_total, 0);

        let dpcd = parse_dpcd_bytes(&[0x1e, 0x04], &[0x00], &[0, 0x80, 0, 0x80, 0, 0x80, 0, 0x80]);
        assert!(dpcd.link_rate.contains("HBR3"));
        assert_eq!(dpcd.lanes, 4);
        assert_eq!(dpcd.dsc_enabled, Some(false));
        assert_eq!(dpcd.symbol_errors, 0);
    }
