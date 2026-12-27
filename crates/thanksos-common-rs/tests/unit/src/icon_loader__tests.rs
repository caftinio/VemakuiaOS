// Tests moved from src/icon_loader.rs (module `tests`). Compiled only in test builds.
    use super::*;

    #[test]
    fn test_svg_rasterization_and_bgra_blit() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32">
            <rect x="0" y="0" width="32" height="32" fill="#000000"/>
        </svg>"##;
        let icon = decode_svg_bytes(svg, 48).expect("svg decode");
        assert_eq!(icon.w, 48);
        assert_eq!(icon.h, 48);
        // Center pixel keeps the SVG fill #000000 (R=0, G=0, B=0, A=255)
        let ci = (24 * 48 + 24) * 4;
        assert_eq!(icon.rgba[ci], 0);
        assert_eq!(icon.rgba[ci + 1], 0);
        assert_eq!(icon.rgba[ci + 2], 0);
        assert_eq!(icon.rgba[ci + 3], 255);

        let mut bgra = vec![0u8; 64 * 64 * 4];
        blit_rgba_to_bgra(&mut bgra, 64, 64, 8, 8, &icon);
        let di = (32 * 64 + 32) * 4;
        assert_eq!(bgra[di], 0x00); // B
        assert_eq!(bgra[di + 1], 0x00); // G
        assert_eq!(bgra[di + 2], 0x00); // R
        assert_eq!(bgra[di + 3], 255);
    }

    #[test]
    fn test_png_decode_and_scale() {
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, 16, 16);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            let mut pixels = vec![0u8; 16 * 16 * 4];
            for ch in pixels.as_chunks_mut::<4>().0 {
                ch.copy_from_slice(&[240, 180, 40, 255]);
            }
            w.write_image_data(&pixels).unwrap();
        }
        let icon = decode_png_bytes(&png_bytes, 32).expect("png decode");
        assert_eq!(icon.w, 32);
        assert_eq!(icon.h, 32);
        let ci = (16 * 32 + 16) * 4;
        assert_eq!(icon.rgba[ci], 240);
        assert_eq!(icon.rgba[ci + 1], 180);
        assert_eq!(icon.rgba[ci + 2], 40);
        assert_eq!(icon.rgba[ci + 3], 255);
    }

    #[test]
    fn test_all_transparent_icons_are_treated_as_missing() {
        let blank = IconPixmap { w: 4, h: 4, rgba: vec![0u8; 4 * 4 * 4] };
        assert!(blank.is_blank());
        assert!(reject_blank(Some(blank)).is_none());
        let mut one = vec![0u8; 4 * 4 * 4];
        one[7] = 1;
        let visible = IconPixmap { w: 4, h: 4, rgba: one };
        assert!(!visible.is_blank());
        assert!(reject_blank(Some(visible)).is_some());
        assert!(IconPixmap { w: 0, h: 0, rgba: vec![] }.is_blank());

        // Fully transparent RGBA PNG decodes to None
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, 8, 8);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[0u8; 8 * 8 * 4]).unwrap();
        }
        assert!(decode_png_bytes(&png_bytes, 16).is_none());

        // Empty / invisible SVG decodes to None; corrupt bytes too
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="none"/></svg>"#;
        assert!(decode_svg_bytes(svg, 16).is_none());
        assert!(decode_png_bytes(b"not a png", 16).is_none());

        // Loader falls back to the next candidate when the first file is blank
        let dir = std::env::temp_dir().join(format!("thanksos-blank-icon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let blank_path = dir.join("blank.png");
        std::fs::write(&blank_path, &png_bytes).unwrap();
        let good_path = dir.join("good.svg");
        std::fs::write(
            &good_path,
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="red"/></svg>"#,
        )
        .unwrap();
        let mut loader = IconLoader::new();
        let got = loader
            .load_any(&[blank_path.to_str().unwrap(), good_path.to_str().unwrap()], 16)
            .expect("falls back to the visible icon");
        assert!(!got.is_blank());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_desktop_icon_entry() {
        let desktop = "[Desktop Entry]\nName=Demo\nIcon=thanksos-explorer\n[Desktop Action New]\nIcon=other\n";
        assert_eq!(
            parse_desktop_icon(desktop).as_deref(),
            Some("thanksos-explorer")
        );
    }

    #[test]
    fn test_tinted_svg_replaces_current_color() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" width="32" height="32"><rect x="4" y="4" width="24" height="24" fill="currentColor"/></svg>"##;
        let mut loader = IconLoader::new();
        let key = format!("tinted:{}:{svg}", crate::theme::DEFAULT_ACCENT);
        let pix = loader.load(&key, 32).expect("tinted inline svg");
        let ci = (16 * 32 + 16) * 4;
        let (r, g, b) = crate::theme::DEFAULT_ACCENT_RGB;
        assert_eq!(pix.rgba[ci], r);
        assert_eq!(pix.rgba[ci + 1], g);
        assert_eq!(pix.rgba[ci + 2], b);
        assert_eq!(pix.rgba[ci + 3], 255);
    }

    #[test]
    fn test_parse_xsettings_icon_theme_and_thanksos_dir_lookup() {
        let xml = r#"<?xml version="1.1" encoding="UTF-8"?>
<channel name="xsettings" version="1.0">
  <property name="Net" type="empty">
    <property name="ThemeName" type="string" value="Arc-Dark"/>
    <property name="IconThemeName" type="string" value="breeze-dark-xfce"/>
  </property>
</channel>"#;
        assert_eq!(
            parse_xsettings_icon_theme(xml).as_deref(),
            Some("breeze-dark-xfce")
        );

        // Verify temporary THANKSOS app icon directory lookup via THANKSOS_APPS_DIR
        let tmp = std::env::temp_dir().join(format!(
            "thanksos-rust-lab-icon-test-{}",
            std::process::id()
        ));
        let app_dir = tmp.join("thanksos-demoapp").join("icons").join("app");
        let _ = fs::create_dir_all(&app_dir);
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="#22aa44"/></svg>"##;
        let svg_path = app_dir.join("app-demoapp.svg");
        fs::write(&svg_path, svg).unwrap();
        let prev = env::var("THANKSOS_APPS_DIR").ok();
        env::set_var("THANKSOS_APPS_DIR", &tmp);
        let resolved = resolve_thanksos_app_icon("thanksos-demoapp", 32);
        if let Some(p) = prev {
            env::set_var("THANKSOS_APPS_DIR", p);
        } else {
            env::remove_var("THANKSOS_APPS_DIR");
        }
        let _ = fs::remove_dir_all(&tmp);
        assert_eq!(resolved, Some(svg_path));
    }

    #[test]
    fn test_window_class_resolves_reverse_dns_desktop_via_startup_wm_class() {
        let tmp = std::env::temp_dir().join(format!("thanksos-icon-desktop-index-{}", std::process::id()));
        let apps = tmp.join("applications");
        let _ = fs::create_dir_all(&apps);
        // A reverse-DNS entry whose windows carry a short WM_CLASS unrelated to the file name.
        fs::write(
            apps.join("org.example.Recorder.desktop"),
            "[Desktop Entry]\nName=Recorder\nExec=recorder %U\nIcon=org.example.Recorder\nStartupWMClass=rec\n",
        )
        .unwrap();
        // A sandboxed entry: Exec runs a wrapper, only the reverse-DNS id names the app.
        fs::write(
            apps.join("io.example.Painter.desktop"),
            "[Desktop Entry]\nName=Painter\nExec=/usr/bin/flatpak run --branch=stable io.example.Painter\nIcon=io.example.Painter\n",
        )
        .unwrap();
        // A wrapper-launched entry found by its real program.
        fs::write(
            apps.join("tool.desktop"),
            "[Desktop Entry]\nName=Tool\nExec=env GDK_BACKEND=x11 /opt/tool/bin/toolbin\nIcon=tool-icon\n[Desktop Action x]\nIcon=wrong\n",
        )
        .unwrap();
        fs::write(apps.join("noicon.desktop"), "[Desktop Entry]\nName=None\nExec=none\n").unwrap();

        let index = build_desktop_index(std::slice::from_ref(&apps));
        let _ = fs::remove_dir_all(&tmp);
        assert_eq!(index.len(), 3, "entries without Icon= are skipped: {index:?}");

        // WM_CLASS matches StartupWMClass case-insensitively.
        assert_eq!(match_desktop_index("rec", &index).as_deref(), Some("org.example.Recorder"));
        assert_eq!(match_desktop_index("REC", &index).as_deref(), Some("org.example.Recorder"));
        // The desktop id itself, any case, with or without `.desktop`.
        assert_eq!(
            match_desktop_index("ORG.EXAMPLE.RECORDER.desktop", &index).as_deref(),
            Some("org.example.Recorder")
        );
        // Exec program (the binary name many X11 apps use as WM_CLASS).
        assert_eq!(match_desktop_index("recorder", &index).as_deref(), Some("org.example.Recorder"));
        assert_eq!(match_desktop_index("toolbin", &index).as_deref(), Some("tool-icon"));
        // Sandboxed: never indexed as the wrapper, found by the reverse-DNS tail.
        assert_eq!(match_desktop_index("flatpak", &index), None);
        assert_eq!(match_desktop_index("env", &index), None);
        assert_eq!(match_desktop_index("painter", &index).as_deref(), Some("io.example.Painter"));
        assert_eq!(match_desktop_index("unknown", &index), None);
        assert_eq!(match_desktop_index("", &index), None);
    }

    #[test]
    fn test_startup_wm_class_beats_reverse_dns_tail() {
        let entries = vec![
            desktop_icon_entry("com.example.Studio", "[Desktop Entry]\nIcon=a\n").unwrap(),
            desktop_icon_entry("other", "[Desktop Entry]\nIcon=b\nStartupWMClass=Studio\n").unwrap(),
        ];
        assert_eq!(match_desktop_index("studio", &entries).as_deref(), Some("b"));
    }

    #[test]
    fn test_native_personalize_icon_never_comes_from_icon_theme() {
        let mut loader = IconLoader::new();
        for key in ["thanksos-personalize", "thanksos-settings-cp-personalization"] {
            for sz in [16u32, 32, 64, 128] {
                let pix = loader.load(key, sz).unwrap_or_else(|| panic!("{key}@{sz}"));
                assert_eq!((pix.w, pix.h), (sz, sz));
                assert!(!pix.is_blank());
            }
        }
        // The built-in SVG renders the THANKSOS accent blue in the middle of the screen area.
        let direct = decode_svg_bytes(crate::native_icons::PERSONALIZE_SVG.as_bytes(), 64).unwrap();
        let via_loader = loader.load("thanksos-personalize", 64).unwrap().clone();
        let at = |p: &IconPixmap, x: usize, y: usize| {
            let i = (y * 64 + x) * 4;
            [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2], p.rgba[i + 3]]
        };
        assert_eq!(at(&direct, 12, 14), [0x00, 0x78, 0xd7, 0xff]);
        // Sharp 90-degree outer corner: the frame's corner pixel is fully opaque.
        assert_eq!(at(&direct, 4, 8)[3], 0xff);
        assert_eq!(at(&direct, 3, 7)[3], 0x00);
        if resolve_thanksos_app_icon("thanksos-personalize", 64).is_none() {
            assert_eq!(via_loader.rgba, direct.rgba, "no installed override: the built-in icon");
        }
    }

    #[test]
    fn test_firefox_never_aliases_to_chrome() {
        let ff = icon_aliases("firefox");
        assert!(ff.contains(&"firefox"));
        assert!(ff.contains(&"firefox-esr"));
        assert!(ff.contains(&"org.mozilla.firefox"));
        assert!(ff.contains(&"web-browser"));
        assert!(
            !ff.contains(&"google-chrome") && !ff.contains(&"chromium"),
            "firefox must never alias to chrome/chromium: {ff:?}"
        );

        let chrome = icon_aliases("google-chrome");
        assert!(!chrome.contains(&"firefox") && !chrome.contains(&"chromium"));
        assert!(chrome.contains(&"web-browser"));

        let chromium = icon_aliases("chromium");
        assert!(!chromium.contains(&"firefox") && !chromium.contains(&"google-chrome"));
        assert!(chromium.contains(&"web-browser"));
    }

    fn crc32_test(bytes: &[u8]) -> u32 {
        crc32_update(0, bytes)
    }

    fn make_stored_gzip(payload: &[u8]) -> Vec<u8> {
        let mut gz = Vec::new();
        gz.extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3]);
        let mut rem = payload;
        while !rem.is_empty() || payload.is_empty() {
            let chunk_len = rem.len().min(65535);
            let is_last = chunk_len == rem.len();
            gz.push(if is_last { 1 } else { 0 });
            let l = chunk_len as u16;
            gz.extend_from_slice(&l.to_le_bytes());
            gz.extend_from_slice(&(!l).to_le_bytes());
            gz.extend_from_slice(&rem[..chunk_len]);
            rem = &rem[chunk_len..];
            if is_last {
                break;
            }
        }
        gz.extend_from_slice(&crc32_test(payload).to_le_bytes());
        gz.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        gz
    }

    #[test]
    fn test_svg_ignores_external_image_href() {
        let dir = std::env::temp_dir().join(format!("thanksos-svg-href-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // Create a visible PNG that must NOT be resolved via <image href>.
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, 8, 8);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&vec![255u8; 8 * 8 * 4]).unwrap();
        }
        let img_path = dir.join("secret.png");
        fs::write(&img_path, &png_bytes).unwrap();

        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\"><image href=\"{}\" width=\"16\" height=\"16\"/></svg>",
            img_path.display()
        );
        // External file must not be loaded, leaving canvas blank -> None.
        assert!(decode_svg_bytes(svg.as_bytes(), 16).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_svgz_decompression_is_bounded_at_8_mib() {
        let small = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#11aa22"/></svg>"##;
        let small_gz = make_stored_gzip(small);
        assert!(decode_svg_bytes(&small_gz, 16).is_some());

        // Compressed SVG larger than 8 MiB uncompressed must be rejected cleanly.
        let mut huge = Vec::from(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><!--"##.as_slice(),
        );
        huge.resize(MAX_SVGZ_DECOMPRESSED_BYTES + 128, b'a');
        huge.extend_from_slice(br##"--><rect width="16" height="16" fill="#11aa22"/></svg>"##);
        let huge_gz = make_stored_gzip(&huge);
        assert!(decompress_gzip_bounded(&huge_gz, MAX_SVGZ_DECOMPRESSED_BYTES).is_none());
        assert!(decode_svg_bytes(&huge_gz, 16).is_none());
    }

    #[test]
    fn test_png_rejects_oversized_dimensions_before_alloc() {
        let mut huge_hdr = Vec::new();
        let mut enc = png::Encoder::new(&mut huge_hdr, 4097, 4097);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let _ = enc.write_header().unwrap();
        // Even with truncated pixel body, dimension guard must reject before allocation.
        assert!(!png_dimensions_valid(&huge_hdr));
        assert!(decode_png_bytes(&huge_hdr, 32).is_none());
    }

    #[test]
    fn test_read_icon_file_bounded_rejects_fifo_and_oversized() {
        let dir = std::env::temp_dir().join(format!("thanksos-icon-fifo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("pipe.png");
        let c_fifo = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);
        // Must not block on FIFO and must return None.
        assert!(read_icon_file_bounded(&fifo).is_none());
        // Must reject /proc, /sys, /dev and symlinks pointing into them.
        assert!(read_icon_file_bounded(Path::new("/proc/self/stat")).is_none());
        assert!(read_icon_file_bounded(Path::new("/sys/kernel/hostname")).is_none());
        assert!(read_icon_file_bounded(Path::new("/dev/null")).is_none());
        let sym = dir.join("proc_sym.png");
        let _ = std::os::unix::fs::symlink("/proc/self/stat", &sym);
        assert!(read_icon_file_bounded(&sym).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
