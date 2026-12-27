// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::catalog::THANKSOS_OS_LINKS;
use crate::settings::PinnedFolder;
use thanksos_common_rs::xkb::keysym_to_char;

#[test]
fn test_file_type_icons_are_distinct() {
    use crate::catalog::{recent_file_icon, FileKind};
    use std::path::Path;

    let dir = std::env::temp_dir();
    let cases = [
        ("/nonexistent/Snip_20261205_230401_109.png", FileKind::Image, "image-x-generic"),
        ("/nonexistent/clip.MP4", FileKind::Video, "video-x-generic"),
        ("/nonexistent/track.mp3", FileKind::Audio, "audio-x-generic"),
        ("/nonexistent/bundle.zip", FileKind::Archive, "package-x-generic"),
        ("/nonexistent/manual.pdf", FileKind::Pdf, "application-pdf"),
        ("/nonexistent/main.rs", FileKind::Code, "text-x-script"),
        ("/nonexistent/notes.txt", FileKind::Document, "text-x-generic"),
        ("/nonexistent/blob.qqq", FileKind::Other, "application-octet-stream"),
    ];
    for (p, kind, icon) in cases {
        assert_eq!(FileKind::from_path(Path::new(p)), kind, "{p}");
        assert_eq!(recent_file_icon(Path::new(p)), icon, "{p}");
    }
    assert_eq!(FileKind::from_path(&dir), FileKind::Folder);
    assert_eq!(recent_file_icon(&dir), "folder");

    // Every category maps to its own icon name and round-trips through the painter lookup.
    let mut names = std::collections::HashSet::new();
    for k in FileKind::ALL {
        assert!(names.insert(k.icon_name()), "duplicate icon for {k:?}");
        assert_eq!(FileKind::from_icon_name(k.icon_name()), Some(k));
        assert!(
            thanksos_common_rs::icon_loader::decode_svg_bytes(k.fallback_svg().as_bytes(), 24)
                .is_some(),
            "vector fallback for {k:?} must decode"
        );
    }
    // Images must never fall back to the plain text sheet.
    for ext in ["png", "jpg", "jpeg", "webp", "bmp", "gif", "svg", "avif", "tiff", "ico"] {
        assert_eq!(FileKind::from_extension(ext), FileKind::Image, "{ext}");
    }
}

#[test]
fn test_startmenu_size_presets_and_r35_links() {
    let table = key_table();
    let mut raw = Map::new();
    raw.insert("size_preset".into(), json!("compact"));
    let compact = MenuSettings::from_raw(&raw, &table);
    assert_eq!(compact.right_width, 163);
    assert_eq!(compact.height, 443);
    assert_eq!(compact.row_height, 28);
    assert_eq!(compact.icon_size, 22);

    raw.insert("size_preset".into(), json!("normal"));
    let normal = MenuSettings::from_raw(&raw, &table);
    assert_eq!(normal.width, 407);
    assert_eq!(normal.right_width, 163);
    assert_eq!(normal.height, 490);
    assert_eq!(normal.row_height, 32);
    assert_eq!(normal.icon_size, 24);

    raw.insert("size_preset".into(), json!("large"));
    let large = MenuSettings::from_raw(&raw, &table);
    assert_eq!(large.width, 470);
    assert_eq!(large.right_width, 182);
    assert_eq!(large.height, 560);
    assert_eq!(large.icon_size, 30);

    raw.insert("layout".into(), json!("modern"));
    let modern = MenuSettings::from_raw(&raw, &table);
    assert_eq!(modern.layout, MenuLayout::Modern);
    assert_eq!(modern.window_logical_size(None, None), (700, 720));

    assert!(THANKSOS_OS_LINKS.is_empty());
    for link in THANKSOS_OS_LINKS {
        assert!(!link.icon.is_empty());
        assert!(link.url.starts_with("https://"));
    }
}

#[test]
fn test_pinned_folders_r36_operations() {
    let pinned = vec![
        "a.desktop".to_string(),
        "b.desktop".to_string(),
        "c.desktop".to_string(),
        "d.desktop".to_string(),
    ];
    let (p1, f1, fid) = group_into_folder(&pinned, &[], "c.desktop", Some("b.desktop"), "Tools");
    assert_eq!(f1.len(), 1);
    assert_eq!(f1[0].id, fid);
    assert_eq!(f1[0].name, "Tools");
    assert_eq!(f1[0].apps, vec!["b.desktop", "c.desktop"]);
    assert_eq!(p1, vec!["a.desktop", "b.desktop", "c.desktop", "d.desktop"]);

    let (p2, f2) = add_to_folder(&p1, &f1, "d.desktop", &fid);
    assert_eq!(f2[0].apps, vec!["b.desktop", "c.desktop", "d.desktop"]);

    let avail: HashSet<&str> = ["a.desktop", "b.desktop", "c.desktop", "d.desktop"]
        .into_iter()
        .collect();
    let tiles = resolve_modern_tiles(&p2, &f2, &avail);
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0], ModernTileEntry::App("a.desktop".into()));
    assert!(matches!(tiles[1], ModernTileEntry::Folder { ref name, .. } if name == "Tools"));

    let f3 = rename_folder(&f2, &fid, "Utilities");
    assert_eq!(f3[0].name, "Utilities");

    let p3 = move_tile_to_front(&p2, &f3, true, &fid);
    assert_eq!(p3[0], "b.desktop");

    let (p4, f4) = remove_from_folder(&p3, &f3, "d.desktop", &fid);
    assert_eq!(f4[0].apps, vec!["b.desktop", "c.desktop"]);
    assert!(p4.contains(&"d.desktop".to_string()));

    let (p5, f5) = ungroup_folder(&p4, &f4, &fid);
    assert!(f5.is_empty());
    assert_eq!(p5.len(), 4);

    let sanitized = sanitize_pinned_folders(Some(&json!([
        {"id": "f1", "name": "Games", "apps": ["g1.desktop", "g1.desktop", "bad/path.desktop"]},
        {"name": "   ", "apps": ["x.desktop"]},
        {"name": "Empty", "apps": []}
    ])));
    assert_eq!(
        sanitized,
        vec![PinnedFolder {
            id: "f1".into(),
            name: "Games".into(),
            apps: vec!["g1.desktop".into()],
        }]
    );
}

#[ignore = "locale pack cut"]
#[test]
fn test_local_search_ukrainian_and_latin() {
    let apps = vec![
        DesktopApp {
            id: "notes.desktop".into(),
            name: "Нотатки Київ".into(),
            generic: "Text Editor".into(),
            exec: "true".into(),
            icon: "".into(),
            category: "Utilities".into(),
            categories: vec!["Utility".into()],
            comment: "Українські нотатки є і ї ґ".into(),
            keywords: String::new(),
            name_en: String::new(),
            search_alt: String::new(),
            path: PathBuf::from("/tmp/notes.desktop"),
            workdir: String::new(),
            terminal: false,
            actions: Vec::new(),
        },
        DesktopApp {
            id: "calc.desktop".into(),
            name: "Calculator".into(),
            generic: "Calculator".into(),
            exec: "true".into(),
            icon: "".into(),
            category: "Utilities".into(),
            categories: vec!["Utility".into()],
            comment: "Math".into(),
            keywords: String::new(),
            name_en: String::new(),
            search_alt: String::new(),
            path: PathBuf::from("/tmp/calc.desktop"),
            workdir: String::new(),
            terminal: false,
            actions: Vec::new(),
        },
    ];
    let cp = load_control_panel();
    let ua = local_search(&apps, &cp, "київ", 5);
    assert_eq!(ua.len(), 1);
    assert_eq!(ua[0].title, "Нотатки Київ");
    let en = local_search(&apps, &cp, "calc", 5);
    assert_eq!(en.len(), 1);
    assert_eq!(en[0].title, "Calculator");
}

#[ignore = "locale pack cut"]
#[test]
fn test_ukrainian_cyrillic_keysyms() {
    assert_eq!(keysym_to_char(0x06a4), Some('є'));
    assert_eq!(keysym_to_char(0x06a6), Some('і'));
    assert_eq!(keysym_to_char(0x06a7), Some('ї'));
    assert_eq!(keysym_to_char(0x06ad), Some('ґ'));
    assert_eq!(keysym_to_char(0x06cb), Some('к'));
    assert_eq!(keysym_to_char(0x0100_0407), Some('Ї'));
    // Legacy keysyms outside the Ukrainian alphabet (io, yeru, e-rev, hardsign) decode to None.
    for ks in [0x06a3u32, 0x06d9, 0x06dc, 0x06df, 0x06b3, 0x06f9, 0x06fc, 0x06ff] {
        assert_eq!(keysym_to_char(ks), None, "keysym {ks:#x}");
    }
}

#[test]
fn wake_socket_drain_reports_a_closed_writer() {
    let (rx, mut tx) = UnixStream::pair().unwrap();
    rx.set_nonblocking(true).unwrap();
    assert!(drain_wake_socket(&rx), "idle wake socket is alive");
    tx.write_all(&[1, 1, 1]).unwrap();
    assert!(drain_wake_socket(&rx), "pending wake bytes are drained");
    drop(tx);
    // A closed writer leaves the fd readable forever; the caller must drop it.
    let mut fds = [libc::pollfd { fd: rx.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
    assert_eq!(poll_until_signal(&mut fds, 0), 1);
    assert!(!drain_wake_socket(&rx), "EOF means the worker is gone");
}

#[test]
fn test_diamond_idle_poll_timeouts_and_ppoll_wakeups() {
    assert_eq!(merge_poll_timeout(-1, 16), 16);
    assert_eq!(merge_poll_timeout(1000, -1), 1000);
    assert_eq!(merge_poll_timeout(-1, -1), -1);
    assert_eq!(merge_poll_timeout(30, 16), 16);
    // A readable fd wakes the (otherwise infinite) wait; an idle one times out cleanly.
    let mut pfd = [0 as libc::c_int; 2];
    assert_eq!(unsafe { libc::pipe(pfd.as_mut_ptr()) }, 0);
    let mut fds = [libc::pollfd { fd: pfd[0], events: libc::POLLIN, revents: 0 }];
    assert_eq!(poll_until_signal(&mut fds, 0), 0);
    assert_eq!(unsafe { libc::write(pfd[1], b"x".as_ptr().cast(), 1) }, 1);
    assert_eq!(poll_until_signal(&mut fds, -1), 1);
    assert_ne!(fds[0].revents & libc::POLLIN, 0);
    unsafe {
        libc::close(pfd[0]);
        libc::close(pfd[1]);
    }
}

#[test]
fn test_diamond_desktop_exec_quoting_keeps_argv_intact() {
    use crate::catalog::split_exec_tokens;
    assert_eq!(
        split_exec_tokens(r#""/opt/My App/run" --name "a b" %U"#),
        vec!["/opt/My App/run", "--name", "a b"]
    );
    // Single-quoted paths as written by make_pin().
    assert_eq!(
        split_exec_tokens(r"xdg-open '/home/user/My Docs/it'\''s.txt'"),
        vec!["xdg-open", "/home/user/My Docs/it's.txt"]
    );
    // Shell metacharacters are plain argv text (no shell is ever involved).
    assert_eq!(split_exec_tokens("echo ;rm -rf ~ $(x)"), vec!["echo", ";rm", "-rf", "~", "$(x)"]);
    // Garbage / empty / unterminated input never panics.
    assert!(split_exec_tokens("").is_empty());
    assert!(split_exec_tokens("   %f %U ").is_empty());
    assert_eq!(split_exec_tokens("\"unterminated arg"), vec!["unterminated arg"]);
    assert_eq!(split_exec_tokens("trailing\\"), vec!["trailing"]);
}

#[test]
fn test_diamond_search_typing_follows_layout_group_and_altgr() {
    use crate::x11_input::KeyboardLayoutMap;
    use thanksos_common_rs::xkb::CoreKeymap;
    // keycode 10: us g/G, ua г/Г, then G1 levels 3/4 empty, G2 levels 3/4 = ґ/Ґ.
    let map = CoreKeymap::from_parts(
        10,
        8,
        vec![0x67, 0x47, 0x06c7, 0x06e7, 0, 0, 0x06ad, 0x06bd],
    );
    let kb = KeyboardLayoutMap::from_parts(map, 0x80);
    let g1: u16 = 1 << 13;
    assert_eq!(kb.decode_char(10, 0), Some('g'));
    assert_eq!(kb.decode_char(10, 0x01), Some('G'));
    assert_eq!(kb.decode_char(10, g1), Some('г'));
    assert_eq!(kb.decode_char(10, g1 | 0x02), Some('Г'));
    assert_eq!(kb.decode_char(10, g1 | 0x80), Some('ґ'));
    assert_eq!(kb.decode_char(10, g1 | 0x80 | 0x01), Some('Ґ'));
    // Out-of-range keycodes and an empty map never panic.
    assert_eq!(kb.decode_char(255, 0), None);
    assert_eq!(kb.decode_char(0, 0), None);
    let empty = KeyboardLayoutMap::from_parts(CoreKeymap::default(), 0);
    assert_eq!(empty.decode_char(10, g1), None);
}

#[test]
fn test_classic_right_column_lists_videos_between_pictures_and_downloads() {
    use crate::render_classic::paint_classic;
    let scale = 1.0;
    let table = key_table();
    let mut raw = Map::new();
    raw.insert("layout".into(), json!("classic"));
    let cfg = MenuSettings::from_raw(&raw, &table);
    let w = (cfg.width as f32 * scale).round() as i32;
    let h = (cfg.height as f32 * scale).round() as i32;
    let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
    let mut icons = crate::catalog::IconCache::new();
    let mut eng: Option<TextEngine> = None;
    let mut hbs = Vec::new();
    let mut metrics = SearchTextMetrics::default();
    let mut sb = None;
    paint_classic(
        &mut surf, &mut eng, &mut icons, &cfg, ThemeMode::Light, (0x00, 0x78, 0xd7), scale,
        PageMode::Home, "", 0, None, &[], &[], &[], None, 0, None, None, None,
        &ClassicDragVisual::default(), None, false, &mut hbs, &mut metrics, &mut sb,
    );
    let places: Vec<(&str, i32, i32)> = hbs
        .iter()
        .filter_map(|b| match &b.action {
            HitAction::RightItem(l) => Some((l.as_str(), b.y, b.h)),
            _ => None,
        })
        .collect();
    let labels: Vec<&str> = places.iter().map(|p| p.0).take(5).collect();
    assert_eq!(labels, ["user", "Documents", "Pictures", "Videos", "Downloads"]);
    // Every right-column row still fits inside the window.
    let last = hbs
        .iter()
        .rfind(|b| matches!(&b.action, HitAction::RightItem(_)))
        .expect("right column rows present");
    assert!(last.y + last.h <= h, "right column overflows: {:?} vs h={h}", (last.y, last.h));
}

#[test]
fn test_parse_user_dir_resolves_videos_and_falls_back() {
    let home = Path::new("/home/u");
    let raw = "# comment\nXDG_VIDEOS_DIR=\"$HOME/Clips\"\nXDG_MUSIC_DIR=\"/mnt/music\"\nXDG_PUBLICSHARE_DIR=\"$HOME/\"\n";
    assert_eq!(
        crate::settings::parse_user_dir(raw, "VIDEOS", home),
        Some(PathBuf::from("/home/u/Clips"))
    );
    assert_eq!(
        crate::settings::parse_user_dir(raw, "MUSIC", home),
        Some(PathBuf::from("/mnt/music"))
    );
    // Pointing at $HOME means "disabled": caller uses the ~/<Name> fallback.
    assert_eq!(crate::settings::parse_user_dir(raw, "PUBLICSHARE", home), None);
    assert_eq!(crate::settings::parse_user_dir(raw, "PICTURES", home), None);
}

/// Paint a real Modern Start Menu offscreen and return its hit boxes + settings.
fn modern_menu_hitboxes(scale: f32) -> (MenuSettings, i32, i32, Vec<HitBox>) {
    let table = key_table();
    let mut raw = Map::new();
    raw.insert("layout".into(), json!("modern"));
    let cfg = MenuSettings::from_raw(&raw, &table);
    let w = (cfg.width as f32 * scale).round() as i32;
    let h = (cfg.height as f32 * scale).round() as i32;
    let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
    let mut icons = crate::catalog::IconCache::new();
    let mut eng: Option<TextEngine> = None;
    let mut hbs = Vec::new();
    let mut metrics = SearchTextMetrics::default();
    let mut sb = None;
    crate::render_modern::paint_modern(
        &mut surf, &mut eng, &mut icons, &cfg, ThemeMode::Dark, UiStyle::Modern,
        (0x00, 0x78, 0xd7), scale, PageMode::Home, "", 0, None, &[], &[], &[],
        None, None, false, "", 0, None, None, None, true, Some((0, "Power")),
        &crate::render_modern::ModernDragVisual::default(), false, &mut hbs, &mut metrics,
        &mut sb,
    );
    (cfg, w, h, hbs)
}

#[test]
fn test_modern_power_popup_sits_above_footer_with_zero_overlap() {
    let scale = 2.0;
    let (cfg, w, h, hbs) = modern_menu_hitboxes(scale);
    let win_rect = [1500, 2160 - 96 - h, w, h];
    let pwr = hbs
        .iter()
        .find(|b| matches!(b.action, HitAction::PowerMenu))
        .expect("modern footer has a Power button");
    let btn_root = [win_rect[0] + pwr.x, win_rect[1] + pwr.y, pwr.w, pwr.h];
    let anchor = modern_power_anchor(btn_root, win_rect, &cfg, scale);
    let footer_top = win_rect[1] + crate::render_modern::modern_footer_top(h, &cfg, scale);
    assert_eq!(anchor[1], footer_top);
    let mut no_eng = None;
    let fly = crate::flyout::layout_flyout_styled(
        FlyoutKind::Power { exclude_main: false },
        build_power_flyout(None),
        anchor,
        win_rect,
        3840,
        2160,
        scale,
        cfg.font_px,
        cfg.icon_size,
        &mut no_eng,
        true,
    );
    let [fx, fy, fw, fh] = fly.rect;
    let gap = (crate::flyout::MODERN_POWER_GAP_LPX as f32 * scale).round() as i32;
    // Clean gap above the footer bar, right-aligned with the Power button.
    assert_eq!(fy + fh + gap, footer_top);
    assert_eq!(fx + fw, btn_root[0] + btn_root[2]);
    // Zero overlap with ANY footer element (Power + 4 shortcut buttons + account pill).
    for b in hbs.iter().filter(|b| win_rect[1] + b.y >= footer_top) {
        let (bx, by) = (win_rect[0] + b.x, win_rect[1] + b.y);
        let overlap = fx < bx + b.w && bx < fx + fw && fy < by + b.h && by < fy + fh;
        assert!(!overlap, "popup {:?} overlaps footer box {:?}", fly.rect, (bx, by, b.w, b.h));
    }
    // Popup stays inside the Start Menu's work area.
    assert!(fy >= win_rect[1]);
}

#[test]
fn test_modern_tooltip_never_drawn_under_open_power_popup() {
    // With the Power popup open, a pending "Power" tooltip must not be painted: compare
    // against the same frame painted with no tooltip at all.
    let scale = 2.0;
    let table = key_table();
    let mut raw = Map::new();
    raw.insert("layout".into(), json!("modern"));
    let cfg = MenuSettings::from_raw(&raw, &table);
    let w = (cfg.width as f32 * scale).round() as i32;
    let h = (cfg.height as f32 * scale).round() as i32;
    let paint = |tip: Option<(usize, &str)>| {
        let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
        let mut icons = crate::catalog::IconCache::new();
        let mut eng: Option<TextEngine> = None;
        let mut hbs = Vec::new();
        let mut metrics = SearchTextMetrics::default();
        let mut sb = None;
        crate::render_modern::paint_modern(
            &mut surf, &mut eng, &mut icons, &cfg, ThemeMode::Dark, UiStyle::Modern,
            (0x00, 0x78, 0xd7), scale, PageMode::Home, "", 0, None, &[], &[], &[],
            None, None, false, "", 0, None, None, None, true, tip,
            &crate::render_modern::ModernDragVisual::default(), false, &mut hbs,
            &mut metrics, &mut sb,
        );
        let idx = hbs.iter().position(|b| matches!(b.action, HitAction::PowerMenu));
        (surf.pixels().to_vec(), idx)
    };
    let (_, pwr_idx) = paint(None);
    let pwr_idx = pwr_idx.expect("power button");
    let (with_tip, _) = paint(Some((pwr_idx, "Power")));
    let (no_tip, _) = paint(None);
    assert!(with_tip == no_tip, "tooltip pill leaked under the open Power popup");
}

#[test]
fn test_modern_flyout_style_gate_keeps_classic_untouched() {
    use crate::flyout::{flyout_shape_radius_px, flyout_uses_modern};
    assert!(flyout_uses_modern(MenuLayout::Modern, UiStyle::Modern));
    assert!(!flyout_uses_modern(MenuLayout::Modern, UiStyle::Classic));
    assert!(!flyout_uses_modern(MenuLayout::Classic, UiStyle::Modern));
    assert!(!flyout_uses_modern(MenuLayout::Classic, UiStyle::Classic));
    assert_eq!(flyout_shape_radius_px(false, 300, 200, 2.0), 0);
    assert_eq!(flyout_shape_radius_px(true, 300, 200, 2.0), 20);
    // Clamped to half the short side on tiny popups.
    assert_eq!(flyout_shape_radius_px(true, 300, 16, 2.0), 8);
    // Classic geometry is unchanged (4 px gap, 26 px rows).
    let mut no_eng = None;
    let classic = crate::flyout::layout_flyout(
        FlyoutKind::Power { exclude_main: false },
        build_power_flyout(None),
        [1000, 1800, 72, 72],
        [0, 1000, 1200, 976],
        3840,
        2160,
        2.0,
        12,
        24,
        &mut no_eng,
    );
    assert_eq!(classic.item_rects[0][3], 52);
    assert_eq!(classic.rect[1] + classic.rect[3] + 8, 1800);
}

#[test]
fn test_modern_flyout_palette_and_rounded_corners_vs_classic() {
    use crate::flyout::{modern_flyout_colors, paint_flyout, paint_flyout_modern};
    use thanksos_common_rs::modern_ui::{ModernPaletteId, ModernTokens};
    let scale = 2.0;
    let tok = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#000000");
    let c = modern_flyout_colors(&tok);
    // Titanium Neon: deep slate surface, cooler hairline, bright ink — never Classic #232323.
    assert_eq!(c.bg, tok.card);
    assert_ne!(c.bg, (0x23, 0x23, 0x23));
    assert!(c.bg.2 > c.bg.0, "surface is blue-tinted slate");
    assert!(c.border.2 > c.border.0, "hairline is blue-tinted");
    assert!(thanksos_common_rs::theme::contrast_ratio_rgb(c.fg, c.bg) >= 7.0);
    assert_ne!(c.sel_bg, c.bg);

    let mut no_eng = None;
    let fly = crate::flyout::layout_flyout_styled(
        FlyoutKind::Power { exclude_main: false },
        build_power_flyout(None),
        [3000, 1800, 72, 72],
        [2400, 1000, 900, 976],
        3840,
        2160,
        scale,
        12,
        24,
        &mut no_eng,
        true,
    );
    let (fw, fh) = (fly.rect[2], fly.rect[3]);
    let mut cfg = MenuSettings::from_raw(&Map::new(), &key_table());
    cfg.layout = MenuLayout::Modern;
    let mut icons = crate::catalog::IconCache::new();
    let mut eng: Option<TextEngine> = None;
    let mut surf = ShmSurface::new_offscreen(fw as u32, fh as u32);
    paint_flyout_modern(&mut surf, &fly, &mut eng, &mut icons, &cfg, &tok, scale);
    let px = |s: &ShmSurface, x: i32, y: i32| {
        let o = ((y * fw + x) * 4) as usize;
        let d = s.pixels();
        (d[o + 2], d[o + 1], d[o])
    };
    // Rounded: the very corner pixel is outside the card (masked away by X11 SHAPE too).
    assert_eq!(px(&surf, 0, 0), c.outside);
    assert_eq!(px(&surf, fw - 1, fh - 1), c.outside);
    // Inside the padding band: the slate card surface.
    assert_eq!(px(&surf, fw / 2, 6), c.bg);
    // Straight edge midpoint carries the hairline.
    assert_eq!(px(&surf, fw / 2, 0), c.border);

    // Classic style through the public entry point stays the sharp #232323 box.
    cfg.layout = MenuLayout::Classic;
    let mut classic = ShmSurface::new_offscreen(fw as u32, fh as u32);
    paint_flyout(
        &mut classic, &fly, &mut eng, &mut icons, &cfg, ThemeMode::Dark, UiStyle::Modern,
        (0, 0x78, 0xd7), scale,
    );
    let cpx = |x: i32, y: i32| {
        let o = ((y * fw + x) * 4) as usize;
        let d = classic.pixels();
        (d[o + 2], d[o + 1], d[o])
    };
    assert_eq!(cpx(0, 0), (0x5a, 0x5a, 0x5a));
    assert_eq!(cpx(fw / 2, fh - 3), (0x23, 0x23, 0x23));
}

#[test]
fn test_power_menu_items_exclude_main() {
    let items = build_power_menu_items(Some("shutdown"));
    assert!(!items.iter().any(|it| matches!(it, MenuItem::Action { id, .. } if id == "pwr:shutdown")));
    assert!(items.iter().any(|it| matches!(it, MenuItem::Action { id, .. } if id == "pwr:lock")));
    assert!(items.iter().any(|it| matches!(it, MenuItem::Action { id, .. } if id == "pwr:restart")));
    assert!(items.iter().any(|it| matches!(it, MenuItem::Action { id, .. } if id == "pwr:sleep")));
}

fn mk_app(id: &str, name: &str, cats: &[&str]) -> DesktopApp {
    let categories: Vec<String> = cats.iter().map(|s| (*s).to_string()).collect();
    let category = crate::catalog::classify_category_for_app(id, &categories);
    DesktopApp {
        id: id.into(),
        name: name.into(),
        generic: String::new(),
        exec: "/bin/true".into(),
        icon: id.trim_end_matches(".desktop").into(),
        category,
        categories,
        comment: String::new(),
        keywords: String::new(),
        name_en: String::new(),
        search_alt: String::new(),
        path: PathBuf::from(format!("/tmp/{id}")),
        workdir: String::new(),
        terminal: false,
        actions: Vec::new(),
    }
}

#[test]
fn test_home_population_usage_pinned_hidden_and_backfill() {
    let apps = vec![
        mk_app("a.desktop", "Alpha", &["Utility"]),
        mk_app("b.desktop", "Beta", &["Utility"]),
        mk_app("c.desktop", "Gamma", &["Utility"]),
        mk_app("d.desktop", "Delta", &["Utility"]),
        mk_app("e.desktop", "Epsilon", &["Utility"]),
        mk_app("f.desktop", "Zeta", &["Utility"]),
        mk_app("g.desktop", "Eta", &["Utility"]),
    ];
    let mut pins = HashMap::new();
    pins.insert(
        "pin-custom123456.desktop".to_string(),
        mk_app("pin-custom123456.desktop", "Custom Pin", &["Game"]),
    );
    let pinned_ids = vec![
        "a.desktop".to_string(),
        "pin-custom123456.desktop".to_string(),
    ];
    let hidden_ids: HashSet<String> = ["c.desktop".to_string()].into_iter().collect();
    let mut usage = HashMap::new();
    usage.insert("a.desktop".to_string(), 999); // already pinned -> skipped from recent
    usage.insert("c.desktop".to_string(), 500); // hidden -> skipped from recent
    usage.insert("d.desktop".to_string(), 42);
    usage.insert("e.desktop".to_string(), 80);
    usage.insert("b.desktop".to_string(), 15);
    usage.insert("f.desktop".to_string(), 5);

    let (pinned, recent) =
        ordered_home_apps_from(&apps, &pins, &pinned_ids, &hidden_ids, &usage, 6);
    assert_eq!(pinned.len(), 2);
    assert_eq!(pinned[0].id, "a.desktop");
    assert_eq!(pinned[1].id, "pin-custom123456.desktop");
    // All 4 remaining frequent slots filled in descending usage order (e=80, d=42, b=15, f=5), skipping pinned & hidden!
    let rec_ids: Vec<&str> = recent.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(rec_ids, vec!["e.desktop", "d.desktop", "b.desktop", "f.desktop"]);

    // Fresh install (empty usage.json) still backfills frequent slots so Home is NEVER empty!
    let empty_usage = HashMap::new();
    let (p2, r2) =
        ordered_home_apps_from(&apps, &pins, &pinned_ids, &hidden_ids, &empty_usage, 6);
    assert_eq!(p2.len(), 2);
    assert_eq!(r2.len(), 4);
    assert!(!r2.iter().any(|a| a.id == "a.desktop" || a.id == "c.desktop"));
}

#[test]
fn test_category_icons_and_thanksos_os_links_svg_resolution() {
    // Test category & link icon lookup using real checkout icons (or temp dir fallback)
    let mut icons = IconCache::new();
    if let Some(dev_path) = crate::catalog::resolve_category_icon_path("Development", "multi", 48)
    {
        let fname = dev_path.file_name().unwrap().to_string_lossy();
        assert_eq!(fname, "development-multi_48.png");
        let pix = icons.load_category("Development", "multi", 48).expect("dev icon");
        assert_eq!((pix.w, pix.h), (48, 48));
    }
    if let Some(adm_path) =
        crate::catalog::resolve_category_icon_path("THANKSOS Administrative Tools", "multi", 48)
    {
        let fname = adm_path.file_name().unwrap().to_string_lossy();
        assert_eq!(fname, "thanksos-administrative-tools-multi_48.png");
    }
    if let Some(sys_path) =
        crate::catalog::resolve_category_icon_path("THANKSOS System", "multi", 48)
    {
        let fname = sys_path.file_name().unwrap().to_string_lossy();
        assert_eq!(fname, "thanksos-system-multi_48.png");
    }
    // Bundled ThanksOS Links SVGs
    for svg_name in ["thanksos-link-bug", "thanksos-link-discord", "thanksos-link-patches"] {
        if let Some(lp) = crate::catalog::resolve_link_icon_path(svg_name) {
            assert!(lp.to_string_lossy().ends_with(".svg"));
            let pix = icons.load_link_icon(svg_name, 48).expect("link svg");
            assert_eq!((pix.w, pix.h), (48, 48));
        }
    }
    // All Programs category classification includes THANKSOS System, Settings & all_order
    let sample = vec![
        mk_app("thanksos-devmgr.desktop", "Device Manager", &["System", "Settings"]),
        mk_app("thanksos-taskmgr.desktop", "Task Manager", &["System"]),
        mk_app("mystery.desktop", "Mystery Tool", &[]),
    ];
    assert_eq!(sample[0].category, "Settings");
    assert_eq!(sample[1].category, "THANKSOS System");
    assert_eq!(sample[2].category, "Lost & Found");
    let custom_order = vec![
        "folder:/THANKSOS System".to_string(),
        "folder:/Settings".to_string(),
    ];
    let cats = crate::catalog::ordered_all_categories(&sample, &custom_order);
    assert_eq!(cats[0], "THANKSOS System");
    assert_eq!(cats[1], "Settings");
    assert_eq!(cats[2], "Lost & Found");
}

#[test]
fn test_bundled_thanksos5_category_icons_distinct_sharp_and_contact_sheet() {
    use crate::catalog::{category_icon_slug, IconCache};
    use crate::category_icons::{bundled_category_icon_svg, CANONICAL_CATEGORIES};
    use crate::gfx::{draw_category_icon, draw_text_centered_v};
    use thanksos_common_rs::text::FontRole;
    use std::collections::HashSet;

    // 1. Slug differentiation: Settings != System != THANKSOS Administrative Tools != THANKSOS System
    assert_eq!(category_icon_slug("Settings"), "settings");
    assert_eq!(category_icon_slug("System"), "system");
    assert_eq!(
        category_icon_slug("THANKSOS Administrative Tools"),
        "thanksos-administrative-tools"
    );
    assert_eq!(category_icon_slug("THANKSOS System"), "thanksos-system");

    // 2. Strict 90-degree sharp corners (no rx/ry) on THANKSOS System 3x3 grid squares
    for cw in ["multi", "thanksos"] {
        let sys_svg = bundled_category_icon_svg("thanksos-system", cw).expect("thanksos-system svg");
        let grid_part = sys_svg.split("STRICT 90-degree").nth(1).expect("grid comment");
        assert!(
            !grid_part.contains("rx=") && !grid_part.contains("ry="),
            "THANKSOS System 3x3 logo squares must have strict 90-degree sharp corners ({cw})"
        );
        assert!(sys_svg.contains("#38bdf8") && sys_svg.contains("#facc15"));
    }

    // 3. All 12 canonical category icons decode cleanly at 1x (20px) and 2x (40px) and are distinct
    let mut icons = IconCache::new();
    for cw in ["multi", "thanksos", "classic"] {
        for sz in [20u32, 40u32] {
            let mut seen_rgba: HashSet<Vec<u8>> = HashSet::new();
            for cat in CANONICAL_CATEGORIES {
                let pix = icons
                    .load_category(cat, cw, sz)
                    .unwrap_or_else(|| panic!("missing category icon for {cat} ({cw}, {sz})"))
                    .clone();
                assert_eq!((pix.w, pix.h), (sz, sz));
                assert!(!pix.is_blank(), "{cat} ({cw}, {sz}) must not be blank");
                assert!(
                    seen_rgba.insert(pix.rgba),
                    "duplicate rendered icon pixels for {cat} ({cw}, {sz})"
                );
            }
        }
    }

    // 4. Optional 200% HiDPI contact sheet PNG generator guarded by THANKSOS_STARTMENU_CAT_ICONS_PNG
    if let Ok(out_path) = env::var("THANKSOS_STARTMENU_CAT_ICONS_PNG") {
        let out_path = PathBuf::from(out_path);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        // Three full side-by-side panels: Obsidian Dark (#0b1018), Crisp Light (#ffffff), Warm Cream (#faf5eb)
        // Each row shows: [40px multi (2x)] [20px multi (1x)] [40px thanksos (2x)] [20px thanksos (1x)] + Category Label
        let panels: [(&str, Rgb, Rgb, Rgb); 3] = [
            ("DARK (#0b1018)", (0x0b, 0x10, 0x18), (0xee, 0xf4, 0xff), (0x1e, 0x29, 0x3b)),
            ("LIGHT (#ffffff)", (0xff, 0xff, 0xff), (0x14, 0x14, 0x14), (0xd1, 0xd5, 0xdb)),
            ("COZY WARM (#faf5eb)", (0xfa, 0xf5, 0xeb), (0x2c, 0x24, 0x1e), (0xdd, 0xd0, 0xbe)),
        ];
        let panel_w = 500i32;
        let header_h = 48i32;
        let row_h = 54i32;
        let pad_y = 16i32;
        let total_w = panel_w * 3;
        let total_h = header_h + (CANONICAL_CATEGORIES.len() as i32) * row_h + pad_y;
        let mut surf = ShmSurface::new_offscreen(total_w as u32, total_h as u32);
        let mut eng = TextEngine::new(None);

        for (p_idx, (title, bg, fg, sep)) in panels.iter().enumerate() {
            let px0 = p_idx as i32 * panel_w;
            surf.fill_rect(px0, 0, panel_w, total_h, *bg);
            if p_idx > 0 {
                surf.fill_rect(px0, 0, 2, total_h, *sep);
            }
            draw_text_centered_v(
                &mut surf,
                &mut eng,
                px0 + 20,
                8,
                32,
                px0 + panel_w - 16,
                title,
                12.0,
                2.0,
                FontRole::UiBold,
                *fg,
            );
            surf.fill_rect(px0 + 16, header_h - 4, panel_w - 32, 1, *sep);

            for (r_idx, cat) in CANONICAL_CATEGORIES.iter().enumerate() {
                let ry = header_h + (r_idx as i32) * row_h;
                let x40 = px0 + 20;
                let y40 = ry + (row_h - 40) / 2;
                draw_category_icon(&mut surf, &mut icons, cat, "multi", x40, y40, 40);

                let x20 = x40 + 52;
                let y20 = ry + (row_h - 20) / 2;
                draw_category_icon(&mut surf, &mut icons, cat, "multi", x20, y20, 20);

                let x_thanksos = x20 + 34;
                draw_category_icon(&mut surf, &mut icons, cat, "thanksos", x_thanksos, y40, 40);

                let x20_thanksos = x_thanksos + 50;
                draw_category_icon(&mut surf, &mut icons, cat, "thanksos", x20_thanksos, y20, 20);

                draw_text_centered_v(
                    &mut surf,
                    &mut eng,
                    x20_thanksos + 32,
                    ry,
                    row_h,
                    px0 + panel_w - 12,
                    cat,
                    12.0,
                    2.0,
                    FontRole::UiRegular,
                    *fg,
                );
            }
        }
        surf.save_png(&out_path).expect("save contact sheet png");
    }
}

#[test]
fn test_control_panel_complete_list_and_distinct_icons() {
    let items = load_control_panel();
    if items.len() < 10 {
        return;
    }
    let devmgr = items
        .iter()
        .find(|it| it.name.eq_ignore_ascii_case("Device Manager"))
        .expect("Device Manager present");
    let services = items
        .iter()
        .find(|it| it.name.eq_ignore_ascii_case("Services"))
        .expect("Services present");
    assert_ne!(devmgr.icon, "preferences-system");
    assert_ne!(services.icon, "preferences-system");
    assert_ne!(devmgr.icon, services.icon);

    let mut icons = IconCache::new();
    if let (Some(d_px), Some(s_px)) = (
        icons.load_scaled(&devmgr.icon, 32).cloned(),
        icons.load_scaled(&services.icon, 32).cloned(),
    ) {
        assert_ne!(
            d_px.rgba, s_px.rgba,
            "Device Manager and Services must render distinct THANKSOS icons"
        );
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_search_box_ctrl_a_backspace_delete_typing_us_and_ukrainian() {
    let mut sb = SearchBoxState::default();
    sb.set_text("hello world".into());
    assert_eq!(sb.cursor, 11);
    assert_eq!(sb.selection_range(), None);

    // 1. Ctrl+A (physical Group-0 'a' = 0x61 — identical on BOTH US and Ukrainian keyboard layouts!)
    // Even if decoded_char were Ukrainian 'ф' (0x06c6), physical g0 is still 0x61!
    assert_eq!(
        sb.apply_key(b'a' as u32, Some('ф'), true, false, false),
        SearchEditEffect::SelectionOrCursorChanged
    );
    assert_eq!(sb.selection_range(), Some((0, 11)));

    // Backspace immediately clears ALL selected text!
    assert_eq!(
        sb.apply_key(XK_BACKSPACE, None, false, false, false),
        SearchEditEffect::TextChanged
    );
    assert_eq!(sb.text, "");
    assert_eq!(sb.cursor, 0);
    assert_eq!(sb.selection_range(), None);

    // 2. Ukrainian text + Ctrl+A -> Delete immediately clears all!
    sb.set_text("привіт світ".into());
    assert_eq!(
        sb.apply_key(b'a' as u32, Some('ф'), true, false, false),
        SearchEditEffect::SelectionOrCursorChanged
    );
    assert_eq!(sb.selection_range(), Some((0, 11)));
    assert_eq!(
        sb.apply_key(XK_DELETE, None, false, false, false),
        SearchEditEffect::TextChanged
    );
    assert_eq!(sb.text, "");

    // 3. Ctrl+A -> typing a character replaces selected text!
    sb.set_text("firefox".into());
    sb.apply_key(b'a' as u32, Some('a'), true, false, false);
    assert_eq!(
        sb.apply_key(b'c' as u32, Some('c'), false, false, false),
        SearchEditEffect::TextChanged
    );
    assert_eq!(sb.text, "c");
    assert_eq!(sb.cursor, 1);
    assert_eq!(sb.selection_range(), None);

    // 4. Ctrl+A -> Left / Right / Home / End collapses selection cleanly!
    sb.set_text("calc".into());
    sb.apply_key(b'a' as u32, None, true, false, false);
    assert_eq!(
        sb.apply_key(XK_LEFT, None, false, false, false),
        SearchEditEffect::SelectionOrCursorChanged
    );
    assert_eq!(sb.selection_range(), None);
    assert_eq!(sb.cursor, 0);

    sb.apply_key(b'a' as u32, None, true, false, false);
    sb.apply_key(XK_RIGHT, None, false, false, false);
    assert_eq!(sb.selection_range(), None);
    assert_eq!(sb.cursor, 4);

    // 5. Ctrl+Backspace deletes previous word; Ctrl+U clears line; paste replaces selection!
    sb.set_text("thanksos start menu".into());
    assert_eq!(
        sb.apply_key(XK_BACKSPACE, None, true, false, false),
        SearchEditEffect::TextChanged
    );
    assert_eq!(sb.text, "thanksos start ");
    sb.select_all();
    sb.replace_selection_or_insert("pasted");
    assert_eq!(sb.text, "pasted");
    assert_eq!(
        sb.apply_key(b'u' as u32, Some('г'), true, false, false),
        SearchEditEffect::TextChanged
    );
    assert_eq!(sb.text, "");
}

#[ignore = "locale pack cut"]
#[test]
fn test_search_box_shift_selection_word_jump_copy_cut_and_double_click() {
    let mut sb = SearchBoxState::default();
    sb.set_text("thanksos greeter settings".into());
    assert_eq!(sb.cursor, 25);

    // Shift+Left extends selection left from end
    assert_eq!(
        sb.apply_key(XK_LEFT, None, false, true, false),
        SearchEditEffect::SelectionOrCursorChanged
    );
    assert_eq!(sb.selection_range(), Some((24, 25)));
    assert_eq!(sb.selected_text().as_deref(), Some("s"));

    // Ctrl+Shift+Left extends selection across word boundary
    sb.apply_key(XK_LEFT, None, true, true, false);
    assert_eq!(sb.selected_text().as_deref(), Some("settings"));
    assert_eq!(sb.copy_text().as_deref(), Some("settings"));

    // Cut removes selected text only
    assert_eq!(sb.cut_text().as_deref(), Some("settings"));
    assert_eq!(sb.text, "thanksos greeter ");
    assert_eq!(sb.selection_range(), None);
    // Copy / cut with no selection returns None
    assert_eq!(sb.copy_text(), None);
    assert_eq!(sb.cut_text(), None);

    // Ctrl+Left jumps to start of previous word, Shift+Home selects to start
    sb.apply_key(XK_LEFT, None, true, false, false);
    assert_eq!(sb.cursor, 9);
    sb.apply_key(XK_HOME, None, false, true, false);
    assert_eq!(sb.selected_text().as_deref(), Some("thanksos "));

    // Ctrl+Delete deletes next word cleanly
    sb.move_cursor(0, false);
    assert_eq!(
        sb.apply_key(XK_DELETE, None, true, false, false),
        SearchEditEffect::TextChanged
    );
    assert_eq!(sb.text, " greeter ");

    // Double-click word selection & word-drag selection (Latin + Ukrainian)
    sb.set_text("hello світ world".into());
    assert!(sb.select_word_at(8)); // inside "світ"
    assert_eq!(sb.selected_text().as_deref(), Some("світ"));
    let (ba, bb) = sb.word_bounds_at(8);
    assert!(sb.select_word_range(ba, bb, 13)); // drag right into "world"
    assert_eq!(sb.selected_text().as_deref(), Some("світ world"));
    assert!(sb.select_word_range(ba, bb, 2)); // drag left into "hello"
    assert_eq!(sb.selected_text().as_deref(), Some("hello світ"));

    // Single-line paste sanitizer strips newlines/tabs cleanly
    assert_eq!(sanitize_paste_text("line1\r\nline2\tline3\n"), "line1 line2 line3");

    // Replace selection with pasted text
    sb.replace_selection_or_insert(&sanitize_paste_text("task\nmanager"));
    assert_eq!(sb.text, "task manager world");
}

#[test]
fn test_searchd_wire_response_parsing() {
    // 1. Flat wire reply (exact schema returned by thanksos-searchd with `flat: true`)
    let flat_reply = json!({
        "ok": true,
        "q": "task",
        "items": [
            {
                "type": "calc",
                "cat": "answers",
                "name": "= 4",
                "sub": "2+2",
                "value": "4",
                "key": "calc:2+2"
            },
            {
                "type": "app",
                "cat": "apps",
                "name": "Task Manager",
                "sub": "System Monitor",
                "desktop": "/home/user/.local/share/applications/thanksos-taskmgr.desktop",
                "argv": ["/usr/bin/thanksos-taskmgr", "--show"],
                "icon": "thanksos-taskmgr",
                "key": "app:thanksos-taskmgr.desktop"
            },
            {
                "type": "file",
                "cat": "files",
                "name": "Task Manager.desktop",
                "path": "/home/user/Desktop/Task Manager.desktop",
                "dir": "/home/user/Desktop",
                "key": "file:/home/user/Desktop/Task Manager.desktop"
            },
            {
                "type": "setting",
                "cat": "settings",
                "name": "Notification Area Icons",
                "sub": "Taskbar tray",
                "argv": ["/usr/bin/thanksos-tray"],
                "icon": "thanksos-tray",
                "key": "set:thanksos-tray.desktop"
            },
            {
                "type": "folder",
                "cat": "folders",
                "name": "greeter",
                "path": "/home/user/Projects/thanksos-greeter/greeter",
                "dir": "/home/user/Projects/thanksos-greeter",
                "key": "file:/home/user/Projects/thanksos-greeter/greeter"
            },
            {
                "type": "file",
                "cat": "documents",
                "name": "notes.md",
                "path": "/home/user/Documents/notes.md",
                "dir": "/home/user/Documents",
                "key": "file:/home/user/Documents/notes.md"
            },
            {
                "type": "command",
                "cat": "commands",
                "name": "htop",
                "argv": ["htop"],
                "terminal": true,
                "key": "cmd:htop"
            },
            {
                "type": "web",
                "cat": "web",
                "name": "task",
                "sub": "See web results",
                "url": "https://example.org/?q=task",
                "key": "web:task"
            }
        ]
    });
    let hits = crate::catalog::parse_searchd_response(&flat_reply, 20);
    // Generic `web` fallback is filtered out; duplicate `Task Manager.desktop` file is suppressed!
    assert!(!hits.iter().any(|h| h.kind == "web"));
    assert!(!hits.iter().any(|h| h.title == "Task Manager.desktop"));
    assert_eq!(hits.len(), 6);
    // Ordered by group priority: Answers -> Programs -> Settings -> Commands -> Folders -> Files
    let groups: Vec<&str> = hits.iter().map(|h| h.group.as_str()).collect();
    assert_eq!(
        groups,
        vec!["Answers", "Programs", "Settings", "Commands", "Folders", "Files"]
    );
    assert_eq!(hits[1].path_or_id, "thanksos-taskmgr.desktop");
    assert_eq!(hits[1].argv, vec!["/usr/bin/thanksos-taskmgr", "--show"]);
    assert!(hits[1].from_searchd);
    assert!(hits[3].terminal);

    // 2. Grouped wire reply (`best` + `groups`, returned by thanksos-searchd without `flat: true`)
    let grouped_reply = json!({
        "ok": true,
        "q": "greet",
        "best": {
            "type": "file",
            "cat": "files",
            "name": "greeter.py",
            "path": "/tmp/greeter/greeter.py",
            "dir": "/tmp/greeter",
            "key": "file:/tmp/greeter/greeter.py"
        },
        "groups": [
            {
                "cat": "folders",
                "title": "Folders",
                "items": [
                    {
                        "type": "folder",
                        "cat": "folders",
                        "name": "greeter",
                        "path": "/tmp/greeter",
                        "dir": "/tmp",
                        "key": "file:/tmp/greeter"
                    }
                ]
            }
        ]
    });
    let ghits = crate::catalog::parse_searchd_response(&grouped_reply, 12);
    assert_eq!(ghits.len(), 2);
    assert_eq!(ghits[0].group, "Folders");
    assert_eq!(ghits[1].group, "Files");
    assert_eq!(ghits[1].title, "greeter.py");
}

#[test]
fn test_enriched_local_search_keywords_exec_settings_and_cpanel() {
    let _guard = StartMenuLocaleGuard::acquire("en");
    let mut app = mk_app("thanksos-greeter.desktop", "Login Screen", &["Settings"]);
    app.generic = "Display Manager Greeter".into();
    app.keywords = "signin;autologin;greeter;lock".into();
    app.exec = "/usr/bin/thanksos-greeter --preview".into();
    let apps = vec![app];
    let cp = load_control_panel();

    // Matches by keyword & exec basename + THANKSOS Settings page (`Sign-in options`)
    let hits = local_search(&apps, &cp, "greet", 12);
    assert!(hits.iter().any(|h| h.kind == "app" && h.title == "Login Screen"));
    assert!(hits.iter().any(|h| h.kind == "setting" && h.title == "Sign-in options"));

    // Matches by fuzzy 1-char typo ("greter" -> greeter)
    let fuzzy = local_search(&apps, &cp, "greter", 12);
    assert!(!fuzzy.is_empty(), "fuzzy local search should find greeter");
}

#[test]
fn test_query_searchd_live_wire_roundtrip_and_env_override() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    // Verify default socket path matches thanksos-searchd (`thanksos-search-<uid>.sock`), NOT `thanksos-searchd.sock`!
    let prev = env::var("THANKSOS_SEARCH_SOCK").ok();
    env::remove_var("THANKSOS_SEARCH_SOCK");
    let default_sock = crate::settings::searchd_socket_path();
    let fname = default_sock
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    assert!(
        fname.starts_with("thanksos-search-") && fname.ends_with(".sock"),
        "unexpected default searchd socket path: {}",
        default_sock.display()
    );

    let sock_path = std::env::temp_dir().join(format!(
        "thanksos-startmenu-test-searchd-{}.sock",
        std::process::id()
    ));
    let _ = fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path).expect("bind mock searchd");

    let srv = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut line = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let _ = reader.read_line(&mut line);
            let req: Value = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(req.get("op").and_then(Value::as_str), Some("search"));
            assert_eq!(req.get("q").and_then(Value::as_str), Some("greet"));
            assert_eq!(req.get("flat").and_then(Value::as_bool), Some(true));
            let reply = json!({
                "ok": true,
                "id": 1,
                "q": "greet",
                "items": [
                    {
                        "type": "app",
                        "cat": "apps",
                        "name": "THANKSOS Greeter",
                        "sub": "Login screen",
                        "desktop": "/usr/share/applications/thanksos-greeter.desktop",
                        "argv": ["/usr/bin/thanksos-greeter"],
                        "icon": "thanksos-greeter",
                        "key": "app:thanksos-greeter.desktop"
                    },
                    {
                        "type": "folder",
                        "cat": "folders",
                        "name": "greeter",
                        "path": "/tmp/thanksos-greeter/greeter",
                        "dir": "/tmp/thanksos-greeter",
                        "key": "file:/tmp/thanksos-greeter/greeter"
                    }
                ]
            });
            let mut wire = serde_json::to_string(&reply).unwrap();
            wire.push('\n');
            let _ = stream.write_all(wire.as_bytes());
        }
    });

    env::set_var("THANKSOS_SEARCH_SOCK", &sock_path);
    let hits = query_searchd("greet", 12).expect("query_searchd returned Some");
    match prev {
        Some(v) => env::set_var("THANKSOS_SEARCH_SOCK", v),
        None => env::remove_var("THANKSOS_SEARCH_SOCK"),
    }
    let _ = srv.join();
    let _ = fs::remove_file(&sock_path);

    assert_eq!(hits.len(), 2);
    assert!(hits.iter().all(|h| h.from_searchd));
    assert_eq!(hits[0].group, "Programs");
    assert_eq!(hits[0].title, "THANKSOS Greeter");
    assert_eq!(hits[1].group, "Folders");
    assert_eq!(hits[1].title, "greeter");
}

#[test]
fn test_modern_c6_palette_tokens_and_classic_preservation() {
    use crate::render_modern::{build_modern_palette, build_modern_palette_c6};
    use thanksos_common_rs::modern_ui::ModernPaletteId;

    // C6 — Titanium Neon dark tokens
    let tok_dark = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#000000");
    let pal_dark = build_modern_palette_c6(&tok_dark);
    assert!(pal_dark.dark);
    assert_eq!(pal_dark.bg, (0x06, 0x07, 0x09));
    assert_eq!(pal_dark.footer_bg, (0x0c, 0x0e, 0x13));
    assert_eq!(pal_dark.search_bg, tok_dark.card);
    assert_eq!(pal_dark.btn_bg, tok_dark.card2);
    assert_eq!(pal_dark.tile_hover, tok_dark.hover);
    assert_eq!(pal_dark.border, tok_dark.border);
    assert!(pal_dark.top_specular.is_some());
    assert_eq!(tok_dark.r_window, 14);
    assert_eq!(tok_dark.r_input, 10);
    assert_eq!(tok_dark.r_tile, 10);
    assert_eq!(tok_dark.r_pill, 999);

    // C6 Light mode tokens
    let tok_light = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#000000");
    let pal_light = build_modern_palette_c6(&tok_light);
    assert!(!pal_light.dark);
    assert_eq!(pal_light.bg, (0xf5, 0xf6, 0xf9));
    assert_eq!(pal_light.footer_bg, (0xef, 0xf1, 0xf6));
    assert!(pal_light.top_specular.is_some());

    // Classic UiStyle palette preserved untouched
    let classic = build_modern_palette(ThemeMode::Dark, (0x00, 0x78, 0xd7));
    assert_eq!(classic.bg, (0x20, 0x20, 0x20));
    assert_eq!(classic.footer_bg, (0x19, 0x19, 0x19));
    assert!(classic.top_specular.is_none());
}

#[test]
fn test_startmenu_restart_cli_run_as_admin_and_xdnd_drop_to_pin() {
    let _guard = StartMenuLocaleGuard::acquire("en");
    // 1. --restart & --version CLI parsing
    assert_eq!(
        detect_startmenu_cli_flag(&["--restart".into()]),
        StartMenuCliFlag::Restart
    );
    assert_eq!(
        detect_startmenu_cli_flag(&["--version".into()]),
        StartMenuCliFlag::Version
    );
    assert_eq!(
        detect_startmenu_cli_flag(&["--help".into()]),
        StartMenuCliFlag::Help
    );
    assert_eq!(
        detect_startmenu_cli_flag(&["--open-for-drag".into()]),
        StartMenuCliFlag::Other
    );

    // 2. App item right-click context menu includes "Run as administrator"
    let menu = build_app_context_menu_items(false, false, None, &[], &[]);
    assert!(menu.iter().any(|it| matches!(
        it,
        MenuItem::Action { id, label, .. }
        if id == "run_admin" && label == "Run as administrator"
    )));
    assert!(menu.iter().any(|it| matches!(
        it,
        MenuItem::Action { id, label, .. }
        if id == "open" && label == "Open"
    )));

    // 3. XDND drop-to-pin pins file, folder, and .desktop launcher cleanly without duplicates
    let base = env::temp_dir().join(format!(
        "thanksos-startmenu-xdnd-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    let cfg_home = base.join("config");
    let doc = base.join("notes.txt");
    let folder = base.join("Projects");
    let desk = base.join("sample.desktop");
    let data_home = base.join("data");
    fs::create_dir_all(&cfg_home).unwrap();
    fs::create_dir_all(&data_home).unwrap();
    fs::create_dir_all(&folder).unwrap();
    fs::write(&doc, "hello").unwrap();
    fs::write(
        &desk,
        "[Desktop Entry]\nType=Application\nName=Sample App\nExec=/usr/bin/true\nIcon=application-x-executable\n",
    )
    .unwrap();

    let prev_xdg = env::var("XDG_CONFIG_HOME").ok();
    let prev_data = env::var("XDG_DATA_HOME").ok();
    env::set_var("XDG_CONFIG_HOME", &cfg_home);
    env::set_var("XDG_DATA_HOME", &data_home);

    let mut pinned: Vec<String> = Vec::new();
    let added = pin_paths_into_list(&[doc.clone(), folder.clone(), desk.clone()], &mut pinned);
    assert_eq!(added.len(), 3);
    assert_eq!(pinned.len(), 3);
    for pid in &added {
        assert!(
            pins_dir().join(pid).is_file(),
            "expected generated pin desktop file for {pid}"
        );
    }

    // Dropping the same items again does not duplicate pins
    let added_again = pin_paths_into_list(&[doc, folder, desk], &mut pinned);
    assert!(added_again.is_empty());
    assert_eq!(pinned.len(), 3);

    match prev_xdg {
        Some(v) => env::set_var("XDG_CONFIG_HOME", v),
        None => env::remove_var("XDG_CONFIG_HOME"),
    }
    match prev_data {
        Some(v) => env::set_var("XDG_DATA_HOME", v),
        None => env::remove_var("XDG_DATA_HOME"),
    }
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_uniform_app_context_menu_and_desktop_shortcut_helper() {
    let _guard = StartMenuLocaleGuard::acquire("en");
    let menu = build_app_context_menu_items(false, false, None, &[], &[]);
    let has_item = |want_id: &str, want_label: &str| {
        menu.iter().any(|it| {
            matches!(
                it,
                MenuItem::Action { id, label, .. } if id == want_id && label == want_label
            )
        })
    };
    assert!(has_item("pin_taskbar", "Pin to taskbar"));
    assert!(has_item("desktop_shortcut", "Create Desktop Shortcut"));
    assert!(has_item("open_loc", "Open File Location"));
    assert!(has_item("uninstall", "Uninstall"));

    let base = env::temp_dir().join(format!(
        "thanksos-startmenu-shortcut-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    let desktop_dir = base.join("Desktop");
    let src_desktop = base.join("src.desktop");
    fs::create_dir_all(&base).unwrap();
    let src_content =
        "[Desktop Entry]\nType=Application\nName=Demo Editor\nExec=/usr/bin/demo-editor %F\nIcon=demo\n";
    fs::write(&src_desktop, src_content).unwrap();

    // 1. Copy existing .desktop file into Desktop/<AppName>.desktop with mode 0o755
    let app_copy = DesktopApp {
        id: "demo-editor.desktop".into(),
        name: "Demo Editor".into(),
        generic: String::new(),
        exec: "/usr/bin/demo-editor %F".into(),
        icon: "demo".into(),
        category: "Office".into(),
        categories: vec!["Office".into()],
        comment: "Edit text".into(),
        keywords: String::new(),
        name_en: String::new(),
        search_alt: String::new(),
        path: src_desktop.clone(),
        workdir: String::new(),
        terminal: false,
        actions: Vec::new(),
    };
    let created_copy = create_desktop_shortcut_in_dir(&desktop_dir, &app_copy).unwrap();
    assert_eq!(created_copy, desktop_dir.join("Demo Editor.desktop"));
    assert_eq!(fs::read_to_string(&created_copy).unwrap(), src_content);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&created_copy).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    // 2. Generate clean valid .desktop entry when source path does not exist
    let app_gen = DesktopApp {
        id: "cli-tool.desktop".into(),
        name: "CLI/Tool".into(),
        generic: String::new(),
        exec: "/usr/bin/cli-tool".into(),
        icon: "utilities-terminal".into(),
        category: "System".into(),
        categories: vec!["System".into()],
        comment: "Run CLI tool".into(),
        keywords: String::new(),
        name_en: String::new(),
        search_alt: String::new(),
        path: base.join("does-not-exist.desktop"),
        workdir: String::new(),
        terminal: true,
        actions: Vec::new(),
    };
    let created_gen = create_desktop_shortcut_in_dir(&desktop_dir, &app_gen).unwrap();
    assert_eq!(created_gen, desktop_dir.join("CLI-Tool.desktop"));
    let body = fs::read_to_string(&created_gen).unwrap();
    assert!(body.contains("[Desktop Entry]"));
    assert!(body.contains("Type=Application"));
    assert!(body.contains("Name=CLI/Tool"));
    assert!(body.contains("Exec=/usr/bin/cli-tool"));
    assert!(body.contains("Icon=utilities-terminal"));
    assert!(body.contains("Terminal=true"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&created_gen).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    let _ = fs::remove_dir_all(&base);
}

fn sample_classic_home_hit_boxes() -> Vec<HitBox> {
    // 200% scale Classic layout (814x980 window, 64px row height)
    let mut hbs = Vec::new();
    for (i, id) in ["alpha.desktop", "beta.desktop", "gamma.desktop"]
        .iter()
        .enumerate()
    {
        let mut hb = HitBox::new(
            10,
            10 + (i as i32) * 64,
            480,
            64,
            HitAction::LaunchApp((*id).into()),
            HitCursor::Arrow,
        );
        hb.list_row = Some(ListRowKind::PinnedApp(i));
        hbs.push(hb);
    }
    // All Programs toggle row
    hbs.push(HitBox::new(
        10,
        780,
        480,
        64,
        HitAction::ToggleAllPrograms,
        HitCursor::Arrow,
    ));

    // Right-pane Settings & Run... items
    hbs.push(HitBox::new(
        500,
        400,
        300,
        64,
        HitAction::RightItem("Settings".into()),
        HitCursor::Arrow,
    ));
    hbs.push(HitBox::new(
        500,
        464,
        300,
        64,
        HitAction::RightItem("Run...".into()),
        HitCursor::Arrow,
    ));
    hbs
}

#[test]
fn test_mouse_up_activation_and_move_away_cancel() {
    let hbs = sample_classic_home_hit_boxes();
    let win_rect = [0, 0, 814, 980];
    let scale = 2.0;

    // 1. Press + tiny jitter (< threshold) + release on same pinned item -> triggers launch!
    let mut ptr = PointerInteraction::default();
    ptr.press(MenuLayout::Classic, PageMode::Home, &hbs, 0, 120, 40);
    assert!(ptr.is_active());
    assert!(!ptr.is_dragging());
    assert_eq!(ptr.pressed_idx(), Some(0));
    let (_, entered, hov) = ptr.motion(&hbs, win_rect, scale, 122, 42);
    assert!(!entered);
    assert!(!ptr.is_dragging());
    assert_eq!(hov, Some(0));
    match ptr.release(&hbs, win_rect, scale, 122, 42) {
        PointerReleaseOutcome::Activate(HitAction::LaunchApp(id)) => {
            assert_eq!(id, "alpha.desktop");
        }
        other => panic!("expected LaunchApp(alpha.desktop), got {other:?}"),
    }
    assert!(!ptr.is_active());

    // 2. Press + release on same right-pane item -> activates Settings
    ptr.press(MenuLayout::Classic, PageMode::Home, &hbs, 4, 600, 430);
    assert_eq!(ptr.pressed_idx(), Some(4));
    match ptr.release(&hbs, win_rect, scale, 602, 431) {
        PointerReleaseOutcome::Activate(HitAction::RightItem(lbl)) => {
            assert_eq!(lbl, "Settings");
        }
        other => panic!("expected RightItem(Settings), got {other:?}"),
    }

    // 3. Press on Settings + move away to Run... + release -> cancels launch!
    ptr.press(MenuLayout::Classic, PageMode::Home, &hbs, 4, 600, 430);
    let (_, _, hov_away) = ptr.motion(&hbs, win_rect, scale, 600, 490);
    // While the button is held only the pressed row may light up (audit 2026-12-03).
    assert_eq!(hov_away, None);
    let (_, _, hov_back) = ptr.motion(&hbs, win_rect, scale, 600, 432);
    assert_eq!(hov_back, Some(4));
    let (_, _, hov_away) = ptr.motion(&hbs, win_rect, scale, 600, 490);
    assert_eq!(hov_away, None);
    match ptr.release(&hbs, win_rect, scale, 600, 490) {
        PointerReleaseOutcome::Cancelled => {}
        other => panic!("expected Cancelled on move-away release, got {other:?}"),
    }

    // 4. Press on Settings + move outside window + release -> cancels launch!
    ptr.press(MenuLayout::Classic, PageMode::Home, &hbs, 4, 600, 430);
    let (_, _, hov_out) = ptr.motion(&hbs, win_rect, scale, 900, 430);
    assert_eq!(hov_out, None);
    match ptr.release(&hbs, win_rect, scale, 900, 430) {
        PointerReleaseOutcome::Cancelled => {}
        other => panic!("expected Cancelled outside window, got {other:?}"),
    }
}

#[test]
fn test_classic_pinned_drag_reorder_and_persist() {
    let hbs = sample_classic_home_hit_boxes();
    let win_rect = [0, 0, 814, 980];
    let scale = 2.0;

    // 1. Drag alpha.desktop (index 0) past gamma.desktop (index 2) -> reorders, does NOT launch
    let mut ptr = PointerInteraction::default();
    ptr.press(MenuLayout::Classic, PageMode::Home, &hbs, 0, 120, 40);
    let (repaint, entered, _) = ptr.motion(&hbs, win_rect, scale, 120, 190);
    assert!(entered);
    assert!(repaint);
    assert!(ptr.is_dragging());
    let vis = ptr.classic_drag_visual();
    assert_eq!(vis.dragging_app_id.as_deref(), Some("alpha.desktop"));
    assert_eq!(vis.pin_insert_before, Some(3));

    let (app_id, slot) = match ptr.release(&hbs, win_rect, scale, 120, 190) {
        PointerReleaseOutcome::ReorderPinned {
            app_id,
            insert_before,
        } => (app_id, insert_before),
        other => panic!("expected ReorderPinned, got {other:?}"),
    };
    assert_eq!(app_id, "alpha.desktop");
    assert_eq!(slot, 3);

    // Apply reorder while preserving a non-visible pinned entry at the end
    let current = vec![
        "alpha.desktop".into(),
        "beta.desktop".into(),
        "gamma.desktop".into(),
        "uninstalled.desktop".into(),
    ];
    let visible = vec![
        "alpha.desktop".into(),
        "beta.desktop".into(),
        "gamma.desktop".into(),
    ];
    let reordered = reorder_pinned_list(&current, &visible, &app_id, slot);
    assert_eq!(
        reordered,
        vec![
            "beta.desktop",
            "gamma.desktop",
            "alpha.desktop",
            "uninstalled.desktop",
        ]
    );

    // Persist to disk and reload via MenuSettings::from_raw
    let tmp = env::temp_dir().join(format!(
        "thanksos-startmenu-pin-persist-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let cfg_file = tmp.join("config.json");
    let mut patch = Map::new();
    patch.insert("pinned".into(), json!(reordered));
    config::merge_write(&cfg_file, &patch, &[], false).unwrap();
    let raw = config::read(&cfg_file);
    let loaded = MenuSettings::from_raw(&raw, &key_table());
    assert_eq!(
        loaded.pinned,
        vec![
            "beta.desktop",
            "gamma.desktop",
            "alpha.desktop",
            "uninstalled.desktop",
        ]
    );
    let _ = fs::remove_dir_all(&tmp);

    // 2. Move Up / Move Down context menu helper stays exact and clamped
    assert_eq!(
        move_pinned_by_delta(&current, &visible, "beta.desktop", -1),
        vec![
            "beta.desktop",
            "alpha.desktop",
            "gamma.desktop",
            "uninstalled.desktop",
        ]
    );
    assert_eq!(
        move_pinned_by_delta(&current, &visible, "beta.desktop", 1),
        vec![
            "alpha.desktop",
            "gamma.desktop",
            "beta.desktop",
            "uninstalled.desktop",
        ]
    );
    assert_eq!(
        move_pinned_by_delta(&current, &visible, "alpha.desktop", -1),
        current
    );
}

#[test]
fn test_drag_cancel_via_escape_and_invalid_drop() {
    let hbs = sample_classic_home_hit_boxes();
    let win_rect = [0, 0, 814, 980];
    let scale = 2.0;

    // 1. Escape / right-click cancel mid-drag -> clears state, subsequent release does nothing
    let mut ptr = PointerInteraction::default();
    ptr.press(MenuLayout::Classic, PageMode::Home, &hbs, 0, 120, 40);
    ptr.motion(&hbs, win_rect, scale, 120, 150);
    assert!(ptr.is_dragging());
    assert!(ptr.cancel());
    assert!(!ptr.is_active());
    assert!(!ptr.classic_drag_visual().is_active());
    match ptr.release(&hbs, win_rect, scale, 120, 150) {
        PointerReleaseOutcome::None => {}
        other => panic!("expected None after cancel, got {other:?}"),
    }

    // 2. Drag sideways far outside left pane (> 30 lpx) -> invalid drop -> Cancelled, no launch
    ptr.press(MenuLayout::Classic, PageMode::Home, &hbs, 0, 120, 40);
    ptr.motion(&hbs, win_rect, scale, 650, 100);
    assert!(ptr.is_dragging());
    assert_eq!(ptr.classic_drag_visual().pin_insert_before, None);
    match ptr.release(&hbs, win_rect, scale, 650, 100) {
        PointerReleaseOutcome::Cancelled => {}
        other => panic!("expected Cancelled on sideways out-of-pane drop, got {other:?}"),
    }

}

#[test]
fn test_classic_all_programs_category_drag_reorder() {
    let win_rect = [0, 0, 814, 980];
    let scale = 2.0;
    let cats = ["Development", "Games", "Office"];
    let mut hbs = Vec::new();
    for (i, c) in cats.iter().enumerate() {
        let mut hb = HitBox::new(
            10,
            10 + (i as i32) * 52,
            480,
            52,
            HitAction::ToggleCategory((*c).into()),
            HitCursor::Arrow,
        );
        hb.list_row = Some(ListRowKind::AllCategory(i));
        hbs.push(hb);
    }
    hbs.push(HitBox::new(
        10,
        780,
        480,
        64,
        HitAction::ToggleAllPrograms,
        HitCursor::Arrow,
    ));

    // Plain click toggles category
    let mut ptr = PointerInteraction::default();
    ptr.press(MenuLayout::Classic, PageMode::AllPrograms, &hbs, 1, 100, 80);
    match ptr.release(&hbs, win_rect, scale, 100, 82) {
        PointerReleaseOutcome::Activate(HitAction::ToggleCategory(c)) => {
            assert_eq!(c, "Games");
        }
        other => panic!("expected ToggleCategory(Games), got {other:?}"),
    }

    // Drag "Office" (idx 2) above "Development" (idx 0) -> ReorderCategory, does NOT toggle
    ptr.press(MenuLayout::Classic, PageMode::AllPrograms, &hbs, 2, 100, 140);
    let (_, entered, _) = ptr.motion(&hbs, win_rect, scale, 100, 20);
    assert!(entered);
    assert_eq!(ptr.classic_drag_visual().cat_insert_before, Some(0));
    match ptr.release(&hbs, win_rect, scale, 100, 20) {
        PointerReleaseOutcome::ReorderCategory {
            category,
            insert_before,
        } => {
            assert_eq!(category, "Office");
            assert_eq!(insert_before, 0);
            let ordered: Vec<String> = cats.iter().map(|s| (*s).to_string()).collect();
            assert_eq!(
                reorder_all_categories(&ordered, &category, insert_before),
                vec!["folder:/Office", "folder:/Development", "folder:/Games"]
            );
        }
        other => panic!("expected ReorderCategory, got {other:?}"),
    }
}

// -----------------------------------------------------------------------
// Manual GUI audit 2026-12-03 regressions
// -----------------------------------------------------------------------

fn hb_at(y: i32, action: HitAction) -> HitBox {
    HitBox::new(10, y, 480, 56, action, HitCursor::Arrow)
}

fn search_hit(title: &str) -> SearchHit {
    SearchHit {
        group: "Programs".into(),
        kind: "app".into(),
        title: title.into(),
        subtitle: String::new(),
        icon: String::new(),
        path_or_id: format!("{title}.desktop"),
        argv: Vec::new(),
        terminal: false,
        searchd_key: String::new(),
        from_searchd: false,
    }
}

#[test]
fn test_audit_stale_hover_index_is_reconciled_after_relayout() {
    // Home layout: pointer on "All Programs" (index 3)
    let home = vec![
        hb_at(0, HitAction::LaunchApp("a".into())),
        hb_at(56, HitAction::LaunchApp("b".into())),
        hb_at(112, HitAction::LaunchApp("c".into())),
        hb_at(780, HitAction::ToggleAllPrograms),
    ];
    let ptr = Some((100, 800));
    assert_eq!(reconcile_hover_idx(&home, Some(3), ptr, (814, 980)), None);
    // All Programs layout: twelve category rows come first, Back is now index 12.
    let mut all: Vec<HitBox> = (0..12)
        .map(|i| hb_at(i * 56, HitAction::ToggleCategory(format!("cat{i}"))))
        .collect();
    all.push(hb_at(780, HitAction::ToggleAllPrograms));
    // Stale index 3 now points at "cat3" far above the pointer -> must move to Back.
    assert_eq!(reconcile_hover_idx(&all, Some(3), ptr, (814, 980)), Some(Some(12)));
    // Pointer over nothing -> hover cleared.
    assert_eq!(
        reconcile_hover_idx(&all, Some(3), Some((100, 900)), (814, 980)),
        Some(None)
    );
    // No hover, unknown pointer, or pointer outside the window -> untouched.
    assert_eq!(reconcile_hover_idx(&all, None, ptr, (814, 980)), None);
    assert_eq!(reconcile_hover_idx(&all, Some(3), None, (814, 980)), None);
    assert_eq!(reconcile_hover_idx(&all, Some(3), Some((900, 10)), (814, 980)), None);
}

#[test]
fn test_audit_classic_keyboard_skips_scrollbar_and_search_box() {
    let mut hbs: Vec<HitBox> = (0..3)
        .map(|i| hb_at(i * 56, HitAction::LaunchSearch(search_hit(&format!("r{i}")))))
        .collect();
    hbs.push(HitBox::new(490, 0, 10, 700, HitAction::Scrollbar, HitCursor::Arrow));
    hbs.push(hb_at(780, HitAction::ToggleAllPrograms));
    hbs.push(hb_at(900, HitAction::FocusSearch));
    hbs.push(HitBox::new(520, 40, 280, 56, HitAction::RightItem("Documents".into()), HitCursor::Arrow));
    assert_eq!(classic_list_row_count(&hbs), 3);
    let cands = classic_nav_candidates(&hbs);
    assert_eq!(cands, vec![0, 1, 2, 4, 6]);
    // Down from the last result skips the scrollbar (3) and lands on Back (4)
    assert_eq!(classic_nav_step(&cands, Some(2), true), Some(4));
    // Down from Back skips the search box (5)
    assert_eq!(classic_nav_step(&cands, Some(4), true), Some(6));
    // Clamped at both ends
    assert_eq!(classic_nav_step(&cands, Some(6), true), Some(6));
    assert_eq!(classic_nav_step(&cands, Some(0), false), Some(0));
    // Up from Back returns to the last result, never the scrollbar
    assert_eq!(classic_nav_step(&cands, Some(4), false), Some(2));
    // Fresh start
    assert_eq!(classic_nav_step(&cands, None, true), Some(0));
    assert_eq!(classic_nav_step(&cands, None, false), Some(6));
    assert_eq!(classic_nav_step(&[], None, true), None);
}

#[test]
fn test_audit_selection_found_by_action_after_scroll() {
    let before: Vec<HitBox> = ["echo", "epic", "alpha"]
        .iter()
        .enumerate()
        .map(|(i, t)| hb_at(i as i32 * 56, HitAction::LaunchSearch(search_hit(t))))
        .collect();
    let anchor = before[1].action.clone();
    // After scrolling by one row the same item sits at index 0
    let after: Vec<HitBox> = ["epic", "alpha", "blackmagic"]
        .iter()
        .enumerate()
        .map(|(i, t)| hb_at(i as i32 * 56, HitAction::LaunchSearch(search_hit(t))))
        .collect();
    assert_eq!(find_hit_by_action(&after, &anchor), Some(0));
    // Scrolled out of view entirely -> not found (kept off-screen by the daemon)
    let gone: Vec<HitBox> = ["alpha", "blackmagic"]
        .iter()
        .enumerate()
        .map(|(i, t)| hb_at(i as i32 * 56, HitAction::LaunchSearch(search_hit(t))))
        .collect();
    assert_eq!(find_hit_by_action(&gone, &anchor), None);
}

#[test]
fn test_audit_list_drag_press_hover_confined_to_pressed_row() {
    let hbs = sample_classic_home_hit_boxes();
    let win_rect = [0, 0, 814, 980];
    let mut ptr = PointerInteraction::default();
    // Pinned row press, jitter below the drag threshold onto the row edge
    ptr.press(MenuLayout::Classic, PageMode::Home, &hbs, 0, 120, 70);
    let (_, entered, hov) = ptr.motion(&hbs, win_rect, 2.0, 120, 74);
    assert!(!entered);
    // Pointer now over the neighbouring row (beta): no highlight anywhere
    assert_eq!(hov, None);
    assert!(matches!(ptr.release(&hbs, win_rect, 2.0, 120, 74), PointerReleaseOutcome::Cancelled));
    // Same press staying on the row keeps it lit
    ptr.press(MenuLayout::Classic, PageMode::Home, &hbs, 0, 120, 40);
    let (_, _, hov) = ptr.motion(&hbs, win_rect, 2.0, 121, 41);
    assert_eq!(hov, Some(0));
}

fn tile_row() -> Vec<HitBox> {
    // 200% Modern pinned grid: 176 px tiles on a 192 px pitch (16 px gutters)
    (0..6)
        .map(|i| {
            let mut hb = HitBox::new(
                42 + i * 192,
                200,
                176,
                176,
                HitAction::LaunchApp(format!("t{i}")),
                HitCursor::Pointer,
            );
            hb.tile_idx = Some(i as usize);
            hb
        })
        .collect()
}

#[test]
fn test_audit_modern_grid_gutter_is_not_a_dead_drop_zone() {
    let hbs = tile_row();
    // Gutter between tile 3 (ends at 794) and tile 4 (starts at 810)
    assert_eq!(grid_drop_target(&hbs, 0, true, 2.0, 800, 260), (None, Some(4)));
    assert_eq!(grid_drop_target(&hbs, 0, true, 2.0, 805, 260), (None, Some(4)));
    // Inside a tile edge still inserts, centre still groups
    assert_eq!(grid_drop_target(&hbs, 0, true, 2.0, 780, 260), (None, Some(4)));
    assert_eq!(grid_drop_target(&hbs, 0, true, 2.0, 706, 260), (Some(3), None));
    // Folder sources never group
    assert_eq!(grid_drop_target(&hbs, 0, false, 2.0, 650, 260), (None, Some(3)));
    // Gutter right beside the source tile is a no-op
    assert_eq!(grid_drop_target(&hbs, 2, true, 2.0, 418, 260), (None, None));
    assert_eq!(grid_drop_target(&hbs, 2, true, 2.0, 610, 260), (None, None));
    // Over the source itself or far below the row -> nothing
    assert_eq!(grid_drop_target(&hbs, 0, true, 2.0, 100, 260), (None, None));
    assert_eq!(grid_drop_target(&hbs, 0, true, 2.0, 800, 600), (None, None));
    // Far outside the row horizontally -> nothing
    assert_eq!(grid_drop_target(&hbs, 0, true, 2.0, 1240, 260), (None, None));
}

#[test]
fn test_audit_expanded_tree_chevron_points_down() {
    let pts = crate::gfx::triangle_down_points(100.0, 50.0, 7.0);
    // Flat base on top, apex below and centred on the collapsed arrow's centre
    assert_eq!(pts[0].1, pts[1].1);
    assert!(pts[2].1 > pts[0].1);
    assert!((pts[2].0 - 103.5).abs() < 0.01);
    assert!(((pts[0].0 + pts[1].0) / 2.0 - pts[2].0).abs() < 0.01);
}

struct StartMenuLocaleGuard {
    prev_locale: String,
    prev_env: Option<std::ffi::OsString>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl StartMenuLocaleGuard {
    fn acquire(locale: &str) -> Self {
        let lock = crate::settings::I18N_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_locale = i18n::active_locale();
        let prev_env = env::var_os("THANKSOS_LOCALE_FILE");
        i18n::set_active_locale(locale).expect("valid test locale");
        Self {
            prev_locale,
            prev_env,
            _lock: lock,
        }
    }
}

impl Drop for StartMenuLocaleGuard {
    fn drop(&mut self) {
        match self.prev_env.as_ref() {
            Some(v) => unsafe { env::set_var("THANKSOS_LOCALE_FILE", v) },
            None => unsafe { env::remove_var("THANKSOS_LOCALE_FILE") },
        }
        let _ = i18n::set_active_locale(&self.prev_locale);
    }
}

#[ignore = "locale pack cut"]
#[test]
fn app_names_follow_a_live_language_switch() {
    let file = "[Desktop Entry]\nType=Application\nName=File Explorer\nExec=thanksos-explorer\n";
    let parse = || {
        crate::catalog::parse_desktop_entry(
            file,
            Path::new("/nonexistent/thanksos-explorer.desktop"),
            "thanksos-explorer.desktop".into(),
            true,
        )
        .unwrap()
    };
    let _guard = StartMenuLocaleGuard::acquire("en");
    assert_eq!(parse().name, "File Explorer");
    // A switch reloads the locale and re-parses the catalog (`reload_all_live`).
    i18n::set_active_locale("uk").unwrap();
    assert_eq!(parse().name, "Провідник");
    i18n::set_active_locale("en").unwrap();
    assert_eq!(parse().name, "File Explorer");
}

#[ignore = "locale pack cut"]
#[test]
fn test_startmenu_i18n_headers_power_uk_de_and_live_reload() {
    let _guard = StartMenuLocaleGuard::acquire("en");

    // Verify English defaults stay exact
    let en_power: Vec<String> = build_power_flyout(None)
        .into_iter()
        .filter(|it| !it.is_separator)
        .map(|it| it.label)
        .collect();
    for want in ["Sleep", "Restart", "Shut down", "Sign out", "Lock"] {
        assert!(en_power.iter().any(|l| l == want), "missing EN power label: {want}");
    }
    assert_eq!(i18n::t(MsgKey::AllApps), "All apps");
    assert_eq!(i18n::t(MsgKey::Pinned), "Pinned");
    assert_eq!(i18n::t(MsgKey::Recent), "Recent");
    assert_eq!(i18n::t(MsgKey::Settings), "Settings");
    assert_eq!(i18n::t(MsgKey::Files), "Files");
    assert_eq!(i18n::t(MsgKey::Power), "Power");
    assert_eq!(i18n::t(MsgKey::Search), "Search");

    // Verify Ukrainian and German translations resolve cleanly across Start Menu power items & headers
    for lang in ["uk", "de"] {
        i18n::set_active_locale(lang).unwrap();
        let fly_labels: Vec<String> = build_power_flyout(None)
            .into_iter()
            .filter(|it| !it.is_separator)
            .map(|it| it.label)
            .collect();
        let menu_labels: Vec<String> = build_power_menu_items(None)
            .into_iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } => Some(label),
                _ => None,
            })
            .collect();
        for key in [
            MsgKey::Sleep,
            MsgKey::Restart,
            MsgKey::ShutDown,
            MsgKey::SignOut,
            MsgKey::Lock,
        ] {
            let want = i18n::t_for(lang, key);
            assert!(fly_labels.iter().any(|l| l == want), "{lang}: power flyout missing {key:?} = {want}");
            assert!(menu_labels.iter().any(|l| l == want), "{lang}: power menu missing {key:?} = {want}");
        }
        for hdr_key in [
            MsgKey::AllApps,
            MsgKey::Pinned,
            MsgKey::Recent,
            MsgKey::Settings,
            MsgKey::Files,
            MsgKey::Power,
            MsgKey::Search,
        ] {
            assert_eq!(i18n::t(hdr_key), i18n::t_for(lang, hdr_key));
            assert_ne!(i18n::t(hdr_key), i18n::t_for("en", hdr_key));
        }
    }

    // Verify reload_active_locale() updates live from persisted locale.json
    let tmp = env::temp_dir().join(format!("thanksos-sm-i18n-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let loc_file = tmp.join("locale.json");
    unsafe { env::set_var("THANKSOS_LOCALE_FILE", &loc_file) };
    i18n::save_locale_to(&loc_file, "uk").unwrap();
    assert_eq!(i18n::reload_active_locale(), "uk");
    assert_eq!(i18n::t(MsgKey::Pinned), "Закріплені");
    assert_eq!(i18n::t(MsgKey::ShutDown), "Вимкнути");

    i18n::save_locale_to(&loc_file, "de").unwrap();
    assert_eq!(i18n::reload_active_locale(), "de");
    assert_eq!(i18n::t(MsgKey::AllApps), "Alle Apps");
    assert_eq!(i18n::t(MsgKey::SignOut), "Abmelden");
    let _ = fs::remove_dir_all(&tmp);
}

#[ignore = "locale pack cut"]
#[test]
fn test_startmenu_ukrainian_full_coverage_right_col_cpanel_categories_and_restart_fit() {
    use crate::catalog::{category_icon_slug, ControlPanelEntry};
    use crate::category_icons::{bundled_category_icon_svg, CANONICAL_CATEGORIES};
    use crate::flyout::{build_control_panel_flyout, FlyoutAction};
    use crate::render_classic::{paint_classic, right_item_display_label};
    use thanksos_common_rs::text::FontRole;

    let _guard = StartMenuLocaleGuard::acquire("uk");

    // 1. Right-column items resolve to native Ukrainian
    let expected_right = [
        ("Documents", "Документи"),
        ("Pictures", "Зображення"),
        ("Videos", "Відео"),
        ("Downloads", "Завантаження"),
        ("Recent Items", "Нещодавні елементи"),
        ("My PC", "Мій ПК"),
        ("Control Panel", "Панель керування"),
        ("Settings", "Параметри"),
        ("Uninstall a program", "Видалити програму"),
        ("Run...", "Виконати..."),
    ];
    for (en, uk) in expected_right {
        assert_eq!(
            right_item_display_label(en),
            uk,
            "right-column item {en:?} must resolve to native Ukrainian"
        );
    }

    // 2. Control Panel items resolve via i18n::tr_dyn & build_control_panel_flyout while keeping IDs/icons/cmds
    let expected_cpanel = [
        ("Accessibility", "Спеціальні можливості"),
        ("Administrative Tools", "Адміністрування"),
        ("Advanced sharing settings", "Додаткові параметри спільного доступу"),
        ("Backup and Restore", "Резервне копіювання та відновлення"),
        ("Computer Management", "Керування комп'ютером"),
        ("Date and Time", "Дата й час"),
        ("Default Programs", "Програми за замовчуванням"),
        ("Device Manager", "Диспетчер пристроїв"),
        ("Devices and Printers", "Пристрої та принтери"),
        ("Disk Cleanup", "Очищення диска"),
        ("Disk Management", "Керування дисками"),
        ("Ease of Access Center", "Центр спеціальних можливостей"),
        ("Event Viewer", "Перегляд подій"),
        ("Explorer Options", "Параметри Провідника"),
        ("Fonts", "Шрифти"),
        ("Indexing Options", "Параметри індексування"),
        ("Key Binder", "Призначення клавіш"),
        ("Keyboard", "Клавіатура"),
        ("Mouse", "Миша"),
        ("Network and Sharing Center", "Центр мережевих підключень і спільного доступу"),
        ("THANKSOS Firewall", "Брандмауер THANKSOS"),
        ("THANKSOS Security", "Безпека THANKSOS"),
        ("THANKSOS Studio", "Студія THANKSOS"),
        ("Notification Area Icons", "Значки області сповіщень"),
        ("Power Options", "Електроживлення"),
        ("Region", "Регіон"),
        ("Registry Editor", "Редактор реєстру"),
        ("Resource Monitor", "Монітор ресурсів"),
        ("Services", "Служби"),
        ("Sound", "Звук"),
        ("System Information", "Відомості про систему"),
        ("System Properties", "Властивості системи"),
        ("System Restore", "Відновлення системи"),
        ("Task Manager", "Диспетчер завдань"),
        ("Taskbar and Navigation", "Панель завдань і навігація"),
        ("Uninstall a program", "Видалити програму"),
        ("User Accounts", "Облікові записи користувачів"),
    ];
    let cp_entries: Vec<ControlPanelEntry> = expected_cpanel
        .iter()
        .enumerate()
        .map(|(i, (en, _))| ControlPanelEntry {
            id: format!("cp-{i}.desktop"),
            name: (*en).into(),
            icon: format!("icon-{i}"),
            cmd: vec![format!("cmd-{i}")],
            keywords: String::new(),
        })
        .collect();
    let fly_items = build_control_panel_flyout(&cp_entries);
    assert_eq!(fly_items.len(), expected_cpanel.len());
    for (i, ((en, uk), fi)) in expected_cpanel.iter().zip(fly_items.iter()).enumerate() {
        assert_eq!(i18n::tr_dyn(en).as_ref(), *uk, "Control Panel {en:?}");
        assert_eq!(fi.label, *uk, "flyout Control Panel label for {en:?}");
        assert_eq!(
            fi.action,
            Some(FlyoutAction::RunControlPanel(format!("cp-{i}.desktop"))),
            "Control Panel id must stay canonical for {en:?}"
        );
        assert_eq!(fi.icon.as_deref(), Some(format!("icon-{i}").as_str()));
    }

    // 3. All 12 All-Programs categories resolve to Ukrainian AND category_icon_slug stays intact!
    let expected_cats = [
        ("Development", "Розробка", "development"),
        ("Games", "Ігри", "games"),
        ("Graphics", "Графіка", "graphics"),
        ("Internet", "Інтернет", "internet"),
        ("Multimedia", "Мультимедіа", "multimedia"),
        ("THANKSOS Administrative Tools", "Адміністрування THANKSOS", "thanksos-administrative-tools"),
        ("THANKSOS System", "Система THANKSOS", "thanksos-system"),
        ("Office", "Офіс", "office"),
        ("Settings", "Параметри", "settings"),
        ("System", "Система", "system"),
        ("Utilities", "Утиліти", "utilities"),
        ("Lost & Found", "Інше", "lost-and-found"),
    ];
    assert_eq!(CANONICAL_CATEGORIES.len(), expected_cats.len());
    for (en, uk, slug) in expected_cats {
        assert_eq!(
            i18n::tr_dyn(en).as_ref(),
            uk,
            "All-Programs category {en:?} must resolve to Ukrainian"
        );
        assert_eq!(category_icon_slug(en), slug);
        assert!(
            bundled_category_icon_svg(slug, "multi").is_some(),
            "bundled SVG missing for {en} ({slug})"
        );
    }

    // 4. Power split button "Restart" -> "Перезапуск" fits cleanly inside Classic Start Menu with zero "..." ellipsis!
    assert_eq!(i18n::t(MsgKey::Restart), "Перезапуск");
    let table = key_table();
    let mut raw = Map::new();
    raw.insert("layout".into(), json!("classic"));
    raw.insert("power_button".into(), json!("restart"));
    let cfg = MenuSettings::from_raw(&raw, &table);
    let scale = 2.0;
    let w = (cfg.width as f32 * scale).round() as i32;
    let h = (cfg.height as f32 * scale).round() as i32;
    let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
    let mut icons = IconCache::new();
    let mut eng = TextEngine::new(None);
    let mut hbs = Vec::new();
    let mut metrics = SearchTextMetrics::default();
    let mut sb = None;
    paint_classic(
        &mut surf,
        &mut eng,
        &mut icons,
        &cfg,
        ThemeMode::Dark,
        (0x00, 0x78, 0xd7),
        scale,
        PageMode::Home,
        "",
        0,
        None,
        &[],
        &[],
        &[],
        None,
        0,
        None,
        None,
        None,
        &ClassicDragVisual::default(),
        None,
        false,
        &mut hbs,
        &mut metrics,
        &mut sb,
    );
    let pwr_main = hbs
        .iter()
        .find(|b| matches!(b.action, HitAction::PowerMain))
        .expect("PowerMain hitbox present");
    if let Some(ref mut te) = eng {
        let text_avail = (pwr_main.w - (15.0 * scale).round() as i32).max(16);
        let elided = te.elide_right(
            "Перезапуск",
            text_avail,
            cfg.font_px as f32,
            scale,
            FontRole::UiRegular,
        );
        assert_eq!(
            elided, "Перезапуск",
            "PowerMain width {} must fit 'Перезапуск' without ellipsis (got {:?})",
            pwr_main.w, elided
        );
    }

    // 5. Context menus & Modern labels resolve to Ukrainian
    let ctx = build_app_context_menu_items(false, true, None, &[], &[]);
    assert!(ctx.iter().any(|it| matches!(
        it,
        MenuItem::Action { id, label, .. } if id == "run_admin" && label == "Запуск від імені адміністратора"
    )));
    assert!(ctx.iter().any(|it| matches!(
        it,
        MenuItem::Action { id, label, .. } if id == "pin_start" && label == "Закріпити в меню «Пуск»"
    )));
    assert_eq!(i18n::tr("Ungroup"), "Розгрупувати");
}

#[test]
fn test_warm_cream_and_pastel_modern_colors_propagate_to_startmenu() {
    use crate::flyout::modern_flyout_colors;
    use crate::render_modern::{
        build_modern_palette_c6, resolve_modern_tokens_with, resolve_shell_modern_tokens_from,
    };
    use thanksos_common_rs::modern_ui::ModernPaletteId;
    use thanksos_common_rs::themes_gallery::{apply_theme_to_config_dir, find_theme};

    let tmp = env::temp_dir().join(format!("thanksos-sm-warm-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    for id in ["warm-cream", "latte-linen", "sakura-pastel", "sky-pastel"] {
        let preset = find_theme(id).unwrap();
        let dir = tmp.join(id);
        apply_theme_to_config_dir(preset, &dir).unwrap();
        let tok = resolve_shell_modern_tokens_from(
            &dir.join("shell/theme.json"),
            true,
            preset.accent_hex,
        );
        assert!(tok.is_light, "{id} must stay light");
        assert_eq!(tok.canvas, preset.surface_bg, "{id} canvas");
        assert_eq!(tok.card, preset.card_bg, "{id} card");
        assert_eq!(tok.text, preset.text_fg, "{id} ink");
        assert_ne!(tok.canvas, (0xf5, 0xf6, 0xf9), "{id} must use warm/pastel canvas");

        let pal = build_modern_palette_c6(&tok);
        assert_eq!(pal.bg, preset.surface_bg);
        assert_eq!(pal.search_bg, preset.card_bg);
        assert_eq!(pal.text, preset.text_fg);

        let fcol = modern_flyout_colors(&tok);
        assert_eq!(fcol.outside, preset.surface_bg);
        assert_eq!(fcol.bg, preset.card_bg);
        assert_eq!(fcol.fg, preset.text_fg);
    }

    // Default Obsidian and default empty Dark/Light tokens stay pixel-faithful
    let obs = find_theme("thanksos-obsidian").unwrap();
    let obs_dir = tmp.join("obsidian");
    apply_theme_to_config_dir(obs, &obs_dir).unwrap();
    let obs_tok = resolve_shell_modern_tokens_from(
        &obs_dir.join("shell/theme.json"),
        false,
        obs.accent_hex,
    );
    assert!(!obs_tok.is_light);
    assert_eq!(obs_tok.canvas, (0x0b, 0x10, 0x18));
    assert_eq!(obs_tok.card, (0x10, 0x18, 0x26));

    let empty = Map::new();
    assert_eq!(
        resolve_modern_tokens_with(ModernPaletteId::TitaniumNeon, false, "#000000", &empty),
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#000000")
    );
    assert_eq!(
        resolve_modern_tokens_with(ModernPaletteId::TitaniumNeon, true, "#000000", &empty),
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#000000")
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_startmenu_double_buffer_ping_pong_invariants() {
    let mut s = ShmSurface::new_double_buffered_offscreen(16, 16);
    assert!(s.is_double_buffered());
    assert_eq!(s.active_buffer_index(), 0);
    s.clear((12, 34, 56));
    assert_eq!((s.pixels()[2], s.pixels()[1], s.pixels()[0]), (12, 34, 56));
    s.swap_buffers();
    assert_eq!(s.active_buffer_index(), 1);
    s.clear((78, 90, 12));
    assert_eq!((s.pixels()[2], s.pixels()[1], s.pixels()[0]), (78, 90, 12));
    s.swap_buffers();
    assert_eq!(s.active_buffer_index(), 0);
    assert_eq!((s.pixels()[2], s.pixels()[1], s.pixels()[0]), (12, 34, 56));
}

#[test]
fn test_all_1click_themes_transform_classic_and_modern_startmenu_with_wcag_contrast() {
    use crate::flyout::{layout_flyout_styled, paint_flyout_with_tokens};
    use crate::render_classic::{build_classic_palette_with_tokens, paint_classic_with_tokens};
    use crate::render_modern::{
        build_modern_palette_c6, paint_modern_with_tokens, resolve_shell_theme_tokens_from,
    };
    use thanksos_common_rs::themes_gallery::{apply_theme_to_config_dir, find_theme};

    let tmp = env::temp_dir().join(format!("thanksos-sm-all-themes-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let px = |s: &ShmSurface, x: i32, y: i32| -> Rgb {
        let o = ((y * s.width() as i32 + x) * 4) as usize;
        let d = s.pixels();
        (d[o + 2], d[o + 1], d[o])
    };

    let required = [
        "warm-cream",
        "sakura-pastel",
        "midnight-neon",
        "esports-stealth",
        "latte-linen",
        "sky-pastel",
        "nordic-slate",
        "amber-dusk",
        "thanksos-obsidian",
        "classic-sharp",
    ];

    for id in required {
        let preset = find_theme(id).expect("preset exists");
        let dir = tmp.join(id);
        apply_theme_to_config_dir(preset, &dir).unwrap();
        let theme_json = dir.join("shell/theme.json");
        let (_, shell_mode, accent_hex) = theme::read_theme_from(&theme_json);
        let ui_style = theme::read_ui_style_from(&theme_json);
        let accent = theme::hex_to_rgb(&accent_hex).unwrap();
        let is_light = shell_mode == ThemeMode::Light;

        let tok = resolve_shell_theme_tokens_from(&theme_json, is_light, &accent_hex)
            .unwrap_or_else(|| panic!("{id} must resolve active theme tokens"));

        // 1. Classic 2-pane palette adopts theme surfaces + >= 4.5:1 WCAG contrast everywhere
        let cpal = build_classic_palette_with_tokens(shell_mode, "follow", accent, Some(&tok));
        assert!(cpal.btn_rgb_stops.is_some(), "{id} classic power button must be themed");
        assert!(cpal.btn_hot_rgb_stops.is_some());
        if is_light {
            assert_eq!(cpal.left_bg, preset.surface_bg, "{id} classic light left_bg");
            assert_ne!(cpal.left_bg, (0xff, 0xff, 0xff), "{id} must not stay plain white");
            assert_eq!(cpal.field_bg, preset.card_bg, "{id} classic light search_bg");
            assert_ne!(cpal.right_bg, (0xe6, 0xe6, 0xe6), "{id} must not stay classic grey");
        } else {
            assert_eq!(cpal.left_bg, preset.card_bg, "{id} classic dark left_bg");
            assert_eq!(cpal.right_bg, preset.surface_bg, "{id} classic dark right_bg");
            assert_ne!(cpal.left_bg, (0x2b, 0x2b, 0x2b), "{id} must not stay classic #2b2b2b");
            assert_ne!(cpal.right_bg, (0x22, 0x22, 0x22), "{id} must not stay classic #222222");
            assert_ne!(cpal.field_bg, (0x1f, 0x1f, 0x1f), "{id} must not stay classic #1f1f1f");
        }

        for (label, fg, bg) in [
            ("classic left_text/left_bg", cpal.left_text, cpal.left_bg),
            ("classic left_text/left_sel", cpal.left_text, cpal.left_sel),
            ("classic left_text/hl_top", cpal.left_text, cpal.hl_top),
            ("classic left_text/hl_bottom", cpal.left_text, cpal.hl_bottom),
            ("classic left_dim/left_bg", cpal.left_dim, cpal.left_bg),
            ("classic field_text/field_bg", cpal.field_text, cpal.field_bg),
            ("classic field_ph/field_bg", cpal.field_placeholder, cpal.field_bg),
            ("classic right_text/right_bg", cpal.right_text, cpal.right_bg),
            ("classic right_text/right_hot", cpal.right_text, cpal.right_hot),
            ("classic flyout_fg/flyout_bg", cpal.flyout_right_fg, cpal.flyout_right_bg),
            ("classic flyout_dis/flyout_bg", cpal.flyout_right_dis, cpal.flyout_right_bg),
            ("classic flyout_fg/flyout_sel", cpal.flyout_right_fg, cpal.flyout_right_sel),
        ] {
            let ratio = theme::contrast_ratio_rgb(fg, bg);
            assert!(ratio >= 4.5, "{id} {label} WCAG contrast {ratio:.2} < 4.5");
        }
        for (_, bcol) in cpal.btn_rgb_stops.unwrap() {
            let ratio = theme::contrast_ratio_rgb(cpal.right_text, bcol);
            assert!(ratio >= 4.5, "{id} classic power button WCAG contrast {ratio:.2} < 4.5");
        }

        // 2. Modern palette adopts theme surfaces + >= 4.5:1 WCAG contrast everywhere
        let mpal = build_modern_palette_c6(&tok);
        assert_eq!(mpal.bg, preset.surface_bg, "{id} modern canvas");
        assert_eq!(mpal.search_bg, preset.card_bg, "{id} modern card");
        assert_eq!(mpal.text, preset.text_fg, "{id} modern text");
        for (label, fg, bg) in [
            ("modern text/bg", mpal.text, mpal.bg),
            ("modern text/footer_bg", mpal.text, mpal.footer_bg),
            ("modern text/search_bg", mpal.text, mpal.search_bg),
            ("modern text/tile_hover", mpal.text, mpal.tile_hover),
            ("modern text/tile_sel", mpal.text, mpal.tile_sel),
            ("modern text/btn_bg", mpal.text, mpal.btn_bg),
            ("modern text/overlay_bg", mpal.text, mpal.overlay_bg),
            ("modern dim/bg", mpal.dim, mpal.bg),
            ("modern dim/search_bg", mpal.dim, mpal.search_bg),
            ("modern dim/footer_bg", mpal.dim, mpal.footer_bg),
        ] {
            let ratio = theme::contrast_ratio_rgb(fg, bg);
            assert!(ratio >= 4.5, "{id} {label} WCAG contrast {ratio:.2} < 4.5");
        }

        // 3. Offscreen pixel render check: Classic 2-pane + Modern + Flyout
        let table = key_table();
        let mut raw_classic = Map::new();
        raw_classic.insert("layout".into(), json!("classic"));
        let cfg_classic = MenuSettings::from_raw(&raw_classic, &table);
        let cw = cfg_classic.width;
        let ch = cfg_classic.height;
        let mut csurf = ShmSurface::new_offscreen(cw as u32, ch as u32);
        let mut icons = crate::catalog::IconCache::new();
        let mut eng: Option<TextEngine> = None;
        let mut hbs = Vec::new();
        let mut metrics = SearchTextMetrics::default();
        let mut sb = None;
        paint_classic_with_tokens(
            &mut csurf, &mut eng, &mut icons, &cfg_classic, shell_mode, accent, Some(&tok),
            1.0, PageMode::Home, "", 0, None, &[], &[], &[], None, 0, None, None, None,
            &ClassicDragVisual::default(), None, false, false, &mut hbs, &mut metrics, &mut sb,
        );
        assert_eq!(px(&csurf, cw - 20, 20), cpal.right_bg, "{id} rendered classic right_bg");
        assert_eq!(px(&csurf, 20, 20), cpal.left_bg, "{id} rendered classic left_bg");
        assert_eq!(px(&csurf, 30, ch - 25), cpal.field_bg, "{id} rendered classic search_bg");

        let mut raw_modern = Map::new();
        raw_modern.insert("layout".into(), json!("modern"));
        let mut cfg_modern = MenuSettings::from_raw(&raw_modern, &table);
        cfg_modern.corner_radius = if preset.rounded_corners { 12 } else { 0 };
        let mspec = cfg_modern.modern_spec();
        let mut msurf = ShmSurface::new_offscreen(mspec.width as u32, mspec.height as u32);
        hbs.clear();
        paint_modern_with_tokens(
            &mut msurf, &mut eng, &mut icons, &cfg_modern, shell_mode, ui_style, accent,
            Some(&tok), 1.0, PageMode::Home, "", 0, None, &[], &[], &[], None, None,
            false, "", 0, None, None, None, false, None, &ModernDragVisual::default(), false,
            &mut hbs, &mut metrics, &mut sb,
        );
        assert_eq!(px(&msurf, 8, mspec.pad + 10), mpal.bg, "{id} rendered modern bg");
        assert_eq!(px(&msurf, mspec.pad + 30, mspec.pad + 4), mpal.search_bg, "{id} rendered modern search_bg");
        assert_eq!(px(&msurf, mspec.width / 2, mspec.height - 6), mpal.footer_bg, "{id} rendered modern footer_bg");
        if !preset.rounded_corners {
            // Sharp presets (e.g. esports-stealth) stay razor-sharp in Modern layout too
            assert_eq!(px(&msurf, 0, 0), mpal.border, "{id} sharp corner pixel");
        }

        let mut no_eng = None;
        let fly = layout_flyout_styled(
            FlyoutKind::Power { exclude_main: false },
            build_power_flyout(None),
            [1000, 1800, 72, 72],
            [0, 1000, 1200, 976],
            3840,
            2160,
            1.0,
            13,
            24,
            &mut no_eng,
            crate::flyout::flyout_uses_modern(MenuLayout::Classic, ui_style),
        );
        let mut fsurf = ShmSurface::new_offscreen(fly.rect[2] as u32, fly.rect[3] as u32);
        paint_flyout_with_tokens(
            &mut fsurf, &fly, &mut eng, &mut icons, &cfg_classic, shell_mode, ui_style, accent,
            Some(&tok), 1.0,
        );
        assert_eq!(px(&fsurf, fly.rect[2] / 2, 2), tok.card, "{id} classic flyout bg");
    }

    // Empty modern_colors + mismatched polarity return None, keeping Classic #ffffff/#1f1f1f untouched
    let empty_dir = tmp.join("empty");
    fs::create_dir_all(empty_dir.join("shell")).unwrap();
    let empty_theme = empty_dir.join("shell/theme.json");
    fs::write(&empty_theme, r##"{"shell":"dark","apps":"dark","accent":"#000000"}"##).unwrap();
    assert!(resolve_shell_theme_tokens_from(&empty_theme, false, "#000000").is_none());

    let c_dark = crate::render_classic::build_classic_palette(ThemeMode::Dark, "follow", (0, 0x78, 0xd7));
    assert_eq!(c_dark.left_bg, (0x2b, 0x2b, 0x2b));
    assert_eq!(c_dark.field_bg, (0x1f, 0x1f, 0x1f));
    assert_eq!(c_dark.right_bg, (0x22, 0x22, 0x22));
    let c_light = crate::render_classic::build_classic_palette(ThemeMode::Light, "follow", (0, 0x78, 0xd7));
    assert_eq!(c_light.left_bg, (0xff, 0xff, 0xff));
    assert_eq!(c_light.field_bg, (0xff, 0xff, 0xff));
    assert_eq!(c_light.right_bg, (0xe6, 0xe6, 0xe6));

    // Warm Cream light modern_colors must NOT bleed when shell mode is Dark
    let warm_theme = tmp.join("warm-cream/shell/theme.json");
    assert!(resolve_shell_theme_tokens_from(&warm_theme, false, "#c85a32").is_none());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn dark_overrides_never_bleed_onto_light_modern_menu_and_sleep_lock_signals_parse_cleanly() {
    use crate::render_modern::resolve_modern_tokens_with;
    use thanksos_common_rs::modern_ui::ModernPaletteId;
    use thanksos_common_rs::themes_gallery::find_theme;

    // 1. Dark overrides (e.g. obsidian) must NOT darken a Light Start Menu token set.
    let obs = find_theme("thanksos-obsidian").unwrap();
    let obs_map = obs.modern_colors_map();
    let tok_light =
        resolve_modern_tokens_with(ModernPaletteId::TitaniumNeon, true, "#000000", &obs_map);
    assert!(tok_light.is_light);
    assert_eq!(
        tok_light.canvas,
        ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, true, "#000000").canvas,
        "dark overrides must never bleed onto Light Modern Start Menu"
    );

    // 2. Exclusive PNG shot creation refuses non-png, existing files, and symlinks
    {
        use std::os::unix::fs::symlink;
        let sdir = env::temp_dir().join(format!("thanksos-sm-shot-sec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sdir);
        fs::create_dir_all(&sdir).unwrap();
        assert!(create_shot_file_exclusive(&sdir.join("bad.txt")).is_err());
        let good = sdir.join("ok.png");
        assert!(create_shot_file_exclusive(&good).is_ok());
        assert!(create_shot_file_exclusive(&good).is_err());
        let sym = sdir.join("link.png");
        symlink(&good, &sym).unwrap();
        assert!(create_shot_file_exclusive(&sym).is_err());
        let _ = fs::remove_dir_all(&sdir);
    }

    // 3. Async search generation staleness & non-blocking worker check
    let fake_sd = vec![SearchHit {
        kind: "file".into(),
        group: "Files".into(),
        title: "async_result.txt".into(),
        subtitle: "Docs".into(),
        path_or_id: "/tmp/async_result.txt".into(),
        icon: String::new(),
        argv: Vec::new(),
        terminal: false,
        searchd_key: "/tmp/async_result.txt".into(),
        from_searchd: true,
    }];
    assert!(
        try_merge_async_search_hits(1, 2, PageMode::Search, "calc", fake_sd.clone(), &[], &[])
            .is_none(),
        "stale search generation must be dropped"
    );
    assert!(
        try_merge_async_search_hits(2, 2, PageMode::Home, "calc", fake_sd.clone(), &[], &[])
            .is_none(),
        "async hits must not apply outside Search page"
    );
    let merged = try_merge_async_search_hits(2, 2, PageMode::Search, "calc", fake_sd, &[], &[])
        .expect("matching generation on Search page should merge");
    assert!(merged.iter().any(|h| h.title == "async_result.txt"));
    // Verify AsyncSearchWorker dispatch never blocks even when searchd socket does not exist
    let t0 = Instant::now();
    let worker = AsyncSearchWorker::new();
    assert!(worker.req_tx.send((1, "nonexistent_query".into())).is_ok());
    assert!(
        t0.elapsed() < Duration::from_millis(50),
        "AsyncSearchWorker queue must stay completely non-blocking"
    );
}

#[test]
fn test_classic_shutdown_confirm_guard_powermain_exclusion_and_modern_nav_clamping() {
    // 1. Destructive power keys require 2 clicks within timeout; non-destructive execute immediately.
    let mut guard = PowerConfirmGuard::default();
    let t0 = Instant::now();
    assert!(is_destructive_power_key("shutdown"));
    assert!(is_destructive_power_key("restart"));
    assert!(is_destructive_power_key("logoff"));
    assert!(!is_destructive_power_key("lock"));
    assert!(!is_destructive_power_key("sleep"));

    // First click on "shutdown" arms without executing!
    assert_eq!(guard.check_and_advance("shutdown", t0), PowerConfirmOutcome::Armed);
    assert_eq!(guard.armed_key(t0), Some("shutdown"));
    // Clicking a different destructive key re-arms instead of confirming shutdown!
    assert_eq!(
        guard.check_and_advance("restart", t0 + Duration::from_millis(500)),
        PowerConfirmOutcome::Armed
    );
    assert_eq!(guard.armed_key(t0 + Duration::from_millis(500)), Some("restart"));
    // Second click on same key within timeout confirms!
    assert_eq!(
        guard.check_and_advance("restart", t0 + Duration::from_millis(1200)),
        PowerConfirmOutcome::Confirmed
    );
    assert_eq!(guard.armed_key(t0 + Duration::from_millis(1200)), None);
    // Expired arming requires a fresh 2-click confirmation!
    assert_eq!(guard.check_and_advance("shutdown", t0), PowerConfirmOutcome::Armed);
    let after_exp = t0 + POWER_CONFIRM_TIMEOUT + Duration::from_millis(50);
    assert_eq!(guard.armed_key(after_exp), None);
    assert_eq!(guard.check_and_advance("shutdown", after_exp), PowerConfirmOutcome::Armed);
    assert_eq!(
        guard.check_and_advance("shutdown", after_exp + Duration::from_millis(200)),
        PowerConfirmOutcome::Confirmed
    );
    // Safe actions ("lock", "sleep") execute on first click!
    assert_eq!(guard.check_and_advance("lock", t0), PowerConfirmOutcome::Confirmed);
    assert_eq!(guard.check_and_advance("sleep", t0), PowerConfirmOutcome::Confirmed);

    // 2. Classic arrow navigation excludes PowerMain so Up + Up + Enter can NEVER hit Shut down!
    let classic_hbs = vec![
        hb_at(0, HitAction::LaunchApp("a.desktop".into())),
        hb_at(56, HitAction::ToggleAllPrograms),
        hb_at(900, HitAction::FocusSearch),
        hb_at(400, HitAction::RightItem("Run...".into())),
        hb_at(900, HitAction::PowerMain),
        hb_at(900, HitAction::PowerMenu),
    ];
    let classic_cands = classic_nav_candidates(&classic_hbs);
    assert!(
        !classic_cands
            .iter()
            .any(|&i| matches!(classic_hbs[i].action, HitAction::PowerMain)),
        "PowerMain must be excluded from Classic default arrow navigation"
    );
    // Up from None -> lands on PowerMenu (5), Up again -> lands on Run... (3), NEVER PowerMain (4)!
    let u1 = classic_nav_step(&classic_cands, None, false);
    assert_eq!(u1, Some(5));
    let u2 = classic_nav_step(&classic_cands, u1, false);
    assert_eq!(u2, Some(3));

    // 3. Modern arrow navigation skips FocusSearch, Scrollbar, header Back, and footer buttons!
    let modern_search_hbs = vec![
        hb_at(0, HitAction::FocusSearch),
        hb_at(60, HitAction::ToggleAllPrograms), // Back button
        hb_at(120, HitAction::LaunchSearch(search_hit("Calculator"))),
        hb_at(180, HitAction::LaunchSearch(search_hit("Calendar"))),
        hb_at(120, HitAction::Scrollbar),
        hb_at(880, HitAction::AccountButton),
        hb_at(880, HitAction::PowerMenu),
    ];
    let mod_cands = modern_nav_candidates(&modern_search_hbs, PageMode::Search, false);
    assert_eq!(mod_cands, vec![2, 3]);

    // 4. Right-click grab guard: only items with context menus return true!
    assert!(has_context_menu(&HitAction::LaunchApp("a".into())));
    assert!(has_context_menu(&HitAction::FocusSearch));
    assert!(has_context_menu(&HitAction::AccountButton));
    assert!(has_context_menu(&HitAction::RightItem("My PC".into())));
    assert!(!has_context_menu(&HitAction::RightItem("Documents".into())));
    assert!(!has_context_menu(&HitAction::PowerMain));
    assert!(!has_context_menu(&HitAction::ToggleAllPrograms));
    assert!(!has_context_menu(&HitAction::Scrollbar));

    // 5. Modern footer username pill `acc_w` stays clamped before right-aligned footer buttons!
    let table = key_table();
    let mut raw_modern = Map::new();
    raw_modern.insert("layout".into(), json!("modern"));
    let cfg_modern = MenuSettings::from_raw(&raw_modern, &table);
    let mspec = cfg_modern.modern_spec();
    let mut msurf = ShmSurface::new_offscreen(mspec.width as u32, mspec.height as u32);
    let mut icons = IconCache::new();
    let mut eng = TextEngine::new(None);
    let mut hbs = Vec::new();
    let mut metrics = SearchTextMetrics::default();
    let mut sb = None;
    crate::render_modern::paint_modern_with_tokens(
        &mut msurf,
        &mut eng,
        &mut icons,
        &cfg_modern,
        ThemeMode::Dark,
        UiStyle::Modern,
        (0x00, 0x78, 0xd7),
        None,
        1.0,
        PageMode::Home,
        "",
        0,
        None,
        &[],
        &[],
        &[],
        None,
        None,
        false,
        "",
        0,
        None,
        None,
        None,
        false,
        None,
        &ModernDragVisual::default(),
        false,
        &mut hbs,
        &mut metrics,
        &mut sb,
    );
    let acc_hb = hbs
        .iter()
        .find(|b| matches!(b.action, HitAction::AccountButton))
        .expect("AccountButton hitbox");
    let min_footer_btn_x = hbs
        .iter()
        .filter(|b| matches!(b.action, HitAction::RightItem(_) | HitAction::PowerMenu))
        .map(|b| b.x)
        .min()
        .expect("footer buttons present");
    assert!(
        acc_hb.x + acc_hb.w <= min_footer_btn_x,
        "AccountButton right edge ({}) must not overlap footer buttons (start x={})",
        acc_hb.x + acc_hb.w,
        min_footer_btn_x
    );
}

#[test]
fn test_live_wallpaper_blur_seq_burst_coalesces_and_never_starves_toggles() {
    let gcfg = glass::GlassConfig {
        glass_enabled: true,
        ..Default::default()
    };
    let mut coalescer = LiveGlassCoalescer::new(gcfg);
    let t0 = Instant::now();

    // Burst 100 consecutive _THANKSOS_WALLPAPER_BLUR_SEQ notifications in one event-loop drain.
    for _ in 0..100 {
        coalescer.on_property_notify(false, true);
        assert!(
            !coalescer.config_dirty,
            "_THANKSOS_WALLPAPER_BLUR_SEQ must never mark config dirty or re-read theme.json"
        );
    }

    // First drain flush executes at most 1 glass refresh.
    let mut refreshes = 0;
    if coalescer.take_due_refresh(true, true, false, t0) {
        refreshes += 1;
    }
    assert_eq!(refreshes, 1, "100 blur_seq ticks must coalesce to 1 refresh");
    assert!(
        !coalescer.take_due_refresh(true, true, false, t0 + Duration::from_millis(5)),
        "must not refresh again within 33 ms cooldown"
    );

    // Second burst within 33 ms cooldown stays deferred without blocking input, then flushes once >=33 ms.
    for _ in 0..100 {
        coalescer.on_property_notify(false, true);
    }
    assert!(!coalescer.take_due_refresh(true, true, false, t0 + Duration::from_millis(16)));
    assert_eq!(
        coalescer.poll_timeout_ms(true, true, t0 + Duration::from_millis(16)),
        Some(17)
    );
    assert!(coalescer.take_due_refresh(true, true, false, t0 + Duration::from_millis(33)));
    assert_eq!(coalescer.poll_timeout_ms(true, true, t0 + Duration::from_millis(33)), None);

    // ToggleAllPrograms pointer clicks activate immediately without starvation.
    let hbs = vec![HitBox::new(
        360,
        80,
        96,
        28,
        HitAction::ToggleAllPrograms,
        HitCursor::Pointer,
    )];
    let mut ptr = PointerInteraction::default();
    ptr.press(MenuLayout::Modern, PageMode::Home, &hbs, 0, 400, 90);
    assert!(matches!(
        ptr.release(&hbs, [0, 0, 500, 600], 1.0, 400, 90),
        PointerReleaseOutcome::Activate(HitAction::ToggleAllPrograms)
    ));
}
