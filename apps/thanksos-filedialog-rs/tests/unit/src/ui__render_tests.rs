// Tests moved from src/ui.rs (module `render_tests`). Compiled only in test builds.
use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-fd-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn px(surf: &ShmSurface, x: i32, y: i32) -> (u8, u8, u8) {
    let i = ((y as usize) * (surf.width() as usize) + x as usize) * 4;
    let p = surf.pixels();
    (p[i + 2], p[i + 1], p[i])
}

fn diff(a: (u8, u8, u8), b: (u8, u8, u8)) -> i32 {
    (a.0 as i32 - b.0 as i32)
        .abs()
        .max((a.1 as i32 - b.1 as i32).abs())
        .max((a.2 as i32 - b.2 as i32).abs())
}

#[test]
fn large_folder_shows_a_visible_scrollbar_in_every_view() {
    let _guard = crate::test_locale_guard("en");
    // 2,029 screenshots: 7x4 Medium grid on a 960x560 @ 200% dialog, as seen live.
    let root = temp_dir("bigsb");
    for i in 0..2029 {
        fs::write(root.join(format!("Snip_20261204_{i:06}.png")), b"").unwrap();
    }
    let mut req = DialogRequest::new(DialogMode::Open);
    req.current_folder = Some(root.clone());
    let mut text = TextEngine::new(None).expect("UI font");
    let mut icons = AssetIcons::new();
    for light in [false, true] {
        let mut st = ChooserState::new(req.clone(), DialogSettings::open(), light, (0, 120, 215));
        assert_eq!(st.entries.len(), 2029);
        let pal = Palette::for_mode(light, (0, 120, 215));
        for (w, h, scale) in [(1920u32, 1120u32, 2.0f32), (960, 560, 1.0)] {
            for vm in [ViewMode::Medium, ViewMode::Large, ViewMode::XLarge, ViewMode::Details] {
                for scroll in [0usize, 1000, 2028] {
                    st.view_mode = vm;
                    st.list_scroll = scroll;
                    let mut surf = ShmSurface::new_offscreen(w, h);
                    let out = render_dialog(&mut surf, &mut text, &mut icons, &st, scale);
                    let ctx = format!("{vm:?} light={light} {w}x{h}@{scale} scroll={scroll}");
                    let sb = out.list_scrollbar.unwrap_or_else(|| panic!("no scrollbar: {ctx}"));
                    let lr = &out.list_rect;
                    // Flush with the right edge of the list, inside the window
                    assert_eq!(sb.track_x + sb.track_w, lr.x + lr.w, "{ctx}");
                    assert!(sb.track_x + sb.track_w <= w as i32, "{ctx}");
                    assert!(sb.track_w >= (SCROLL_W as f32 * scale) as i32, "{ctx}");
                    let min_thumb = ((LIST_MIN_THUMB as f32) * scale).round() as i32;
                    assert!(sb.thumb_h >= min_thumb, "thumb {} < {min_thumb}: {ctx}", sb.thumb_h);
                    // Really painted, with contrast against the list background
                    let cx = sb.track_x + sb.track_w / 2;
                    let thumb_px = px(&surf, cx, sb.thumb_y + sb.thumb_h / 2);
                    assert!(diff(thumb_px, pal.bg) >= 50, "thumb invisible {thumb_px:?}: {ctx}");
                    let track_y = if sb.thumb_y - sb.track_y > 4 {
                        sb.track_y + 2
                    } else {
                        sb.thumb_y + sb.thumb_h + 2
                    };
                    let track_px = px(&surf, cx, track_y);
                    assert!(diff(track_px, pal.bg) >= 10, "track invisible {track_px:?}: {ctx}");
                    let edge_px = px(&surf, sb.track_x, track_y);
                    assert!(diff(edge_px, pal.bg) >= 20, "track edge invisible: {ctx}");
                    // Thumb tracks the scroll position
                    if scroll == 0 {
                        assert_eq!(sb.thumb_y, sb.track_y, "{ctx}");
                    } else if scroll == 2028 {
                        assert_eq!(sb.thumb_y + sb.thumb_h, sb.track_y + sb.track_h, "{ctx}");
                    }
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn explorer_folder_sort_and_view_are_honored_read_only_and_dialog_choices_remembered() {
    let _guard = crate::test_locale_guard("en");
    let base = temp_dir("folderprefs");
    let xdg = base.join("xdg"); // fake XDG_CONFIG_HOME
    let shots = base.join("Screenshots");
    let plain = base.join("Plain");
    fs::create_dir_all(&shots).unwrap();
    fs::create_dir_all(&plain).unwrap();
    let now = std::time::SystemTime::now();
    for (name, age_days) in [("Alpha_old.png", 30u64), ("Beta_mid.png", 10), ("Zulu_new.png", 0)] {
        let p = shots.join(name);
        fs::write(&p, b"x").unwrap();
        let f = fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(now - Duration::from_secs(age_days * 86_400)).unwrap();
    }
    fs::write(plain.join("b.txt"), b"x").unwrap();
    fs::write(plain.join("a.txt"), b"x").unwrap();

    let folders = explorer_folders_file(&xdg);
    fs::create_dir_all(folders.parent().unwrap()).unwrap();
    let explorer_json = serde_json::to_string_pretty(&json!({
        fdcore::normalize_path(&shots).to_string_lossy(): {"sort": "date", "desc": true, "view": "large"}
    }))
    .unwrap();
    fs::write(&folders, &explorer_json).unwrap();
    let sig_before = thanksos_common_rs::config::signature(&folders);

    let mut req = DialogRequest::new(DialogMode::Open);
    req.current_folder = Some(plain.clone());
    let mut st = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));
    // Isolate from the real config: own settings + Explorer file in the temp tree
    st.settings = DialogSettings::at(base.join("filedialog.json"));
    st.explorer_folders = folders.clone();
    st.default_view = ViewMode::Details;

    st.navigate(Location::Dir(shots.clone()), true);
    assert_eq!((st.sort_col, st.sort_asc), (SortCol::Date, false));
    assert_eq!(st.view_mode, ViewMode::Large);
    let names: Vec<&str> = st.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Zulu_new.png", "Beta_mid.png", "Alpha_old.png"], "newest first");

    // A folder Explorer knows nothing about: Name A-Z, default view
    st.navigate(Location::Dir(plain.clone()), true);
    assert_eq!((st.sort_col, st.sort_asc), (SortCol::Name, true));
    assert_eq!(st.view_mode, ViewMode::Details);
    assert_eq!(st.entries[0].name, "a.txt");

    // Symlinked / un-normalized path to the same folder still finds Explorer's entry
    let link = base.join("shots-link");
    std::os::unix::fs::symlink(&shots, &link).unwrap();
    st.navigate(Location::Dir(link.clone()), true);
    assert_eq!((st.sort_col, st.sort_asc, st.view_mode), (SortCol::Date, false, ViewMode::Large));
    st.navigate(Location::Dir(plain.join("..").join("Screenshots")), true);
    assert_eq!((st.sort_col, st.sort_asc), (SortCol::Date, false));

    // A sort picked in the dialog is remembered (in the dialog's own config) and wins
    st.navigate(Location::Dir(shots.clone()), true);
    st.toggle_sort(SortCol::Name);
    assert_eq!((st.sort_col, st.sort_asc), (SortCol::Name, true));
    st.navigate(Location::Dir(plain.clone()), true);
    st.navigate(Location::Dir(shots.clone()), true);
    assert_eq!((st.sort_col, st.sort_asc), (SortCol::Name, true));
    assert_eq!(st.view_mode, ViewMode::Large, "Explorer's view still applies");
    assert_eq!(st.entries[0].name, "Alpha_old.png");
    // ... and survives into a new dialog
    let mut req = DialogRequest::new(DialogMode::Open);
    req.current_folder = Some(plain.clone());
    let mut st2 = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));
    st2.settings = DialogSettings::at(base.join("filedialog.json"));
    st2.explorer_folders = folders.clone();
    st2.navigate(Location::Dir(shots.clone()), true);
    assert_eq!((st2.sort_col, st2.sort_asc), (SortCol::Name, true));

    // Explorer's file was only ever read
    assert_eq!(fs::read_to_string(&folders).unwrap(), explorer_json);
    assert_eq!(thanksos_common_rs::config::signature(&folders), sig_before);
    let explorer_dir: Vec<_> = fs::read_dir(folders.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(explorer_dir.len(), 1, "nothing created next to folders.json: {explorer_dir:?}");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn grid_labels_wrap_onto_two_lines_with_ellipsis_only_on_line_two() {
    let mut m = |t: &str| t.chars().count() as i32 * 10;
    // Fits: one line, untouched
    assert_eq!(wrap_label_2("a.png", 100, &mut m), vec!["a.png"]);
    assert_eq!(wrap_label_2("", 100, &mut m), vec![""]);
    // Breaks after the underscore instead of mid-number
    let l = wrap_label_2("Snip_20261204_1732.png", 140, &mut m);
    assert_eq!(l, vec!["Snip_20261204_", "1732.png"]);
    // Too long for two lines: line 1 full, line 2 ellipsized, both fit
    let l = wrap_label_2("Snip_20261204_173243_59_converted_copy.png", 140, &mut m);
    assert_eq!(l.len(), 2);
    assert!(!l[0].contains('\u{2026}'));
    assert!(l[1].ends_with('\u{2026}'));
    assert!(l.iter().all(|x| m(x) <= 140), "{l:?}");
    assert!(l[0].starts_with("Snip_20261204_"));
    // No break characters: character wrap
    let l = wrap_label_2("abcdefghijklmnopqrstuvwxyz", 100, &mut m);
    assert_eq!(l[0], "abcdefghij");
    assert_eq!(l[1].chars().count(), 10);
    assert!(l[1].ends_with('\u{2026}'));
    // Space break drops the space
    assert_eq!(
        wrap_label_2("Holiday photos 2026.jpg", 160, &mut m),
        vec!["Holiday photos", "2026.jpg"]
    );
    // Multibyte names never split inside a char
    let l = wrap_label_2("Знімок_екрана_2026_12_04.png", 120, &mut m);
    assert!(l.len() == 2 && l.iter().all(|x| m(x) <= 120), "{l:?}");
    // Narrow column still makes progress
    let l = wrap_label_2("abc", 5, &mut m);
    assert_eq!(l[0], "a");
}

#[test]
fn theme_tokens_honor_modern_vs_classic_and_warm_pastel_overrides() {
    // 1. Modern Rounded vs Classic Sharp radii
    let p_mod = Palette::for_theme(
        false,
        (0, 120, 215),
        UiStyle::Modern,
        ModernPaletteId::TitaniumNeon,
        &serde_json::Map::new(),
    );
    assert!(p_mod.rounded);
    assert!(p_mod.radius(6, 120, 24, 2.0) > 0);

    let p_cls = Palette::for_theme(
        false,
        (0, 120, 215),
        UiStyle::Classic,
        ModernPaletteId::TitaniumNeon,
        &serde_json::Map::new(),
    );
    assert!(!p_cls.rounded);
    assert_eq!(p_cls.radius(6, 120, 24, 2.0), 0);

    // 2. Cozy Warm light `modern_colors` overrides (Warm Cream)
    let warm_preset = thanksos_common_rs::themes_gallery::find_theme("warm-cream").unwrap();
    let warm_map = warm_preset.modern_colors_map();
    let warm_pal = Palette::for_theme(
        true,
        (0xc8, 0x5a, 0x32),
        UiStyle::Modern,
        ModernPaletteId::TitaniumNeon,
        &warm_map,
    );
    assert_eq!(warm_pal.fd_bottom, warm_preset.surface_bg);
    assert_eq!(warm_pal.bg, warm_preset.card_bg);
    assert!(theme::contrast_ratio_rgb(warm_pal.text, warm_pal.bg) >= 4.5);
    assert!(theme::contrast_ratio_rgb(warm_pal.accent, warm_pal.fd_bottom) >= 3.5);
    assert!(channel_diff(warm_pal.scroll_handle, warm_pal.bg) >= 50);

    // 3. Polarity mismatch safety: light Cozy Warm map must NOT paint onto forced dark mode
    let dark_forced = Palette::for_theme(
        false,
        (0xc8, 0x5a, 0x32),
        UiStyle::Modern,
        ModernPaletteId::TitaniumNeon,
        &warm_map,
    );
    assert!(relative_luminance(dark_forced.bg) < 0.2);
    assert!(theme::contrast_ratio_rgb(dark_forced.text, dark_forced.bg) >= 4.5);

    // 4. Pastel soft preset (Sakura Pastel)
    let sakura = thanksos_common_rs::themes_gallery::find_theme("sakura-pastel").unwrap();
    let sak_pal = Palette::for_theme(
        true,
        (0xd9, 0x6b, 0x90),
        UiStyle::Modern,
        ModernPaletteId::TitaniumNeon,
        &sakura.modern_colors_map(),
    );
    assert_eq!(sak_pal.fd_bottom, sakura.surface_bg);
    assert!(theme::contrast_ratio_rgb(sak_pal.accent, sak_pal.bg) >= 3.5);
}

#[test]
fn i18n_standard_labels_and_double_buffer_offscreen_swap() {
    let _guard = crate::test_locale_guard("en");
    // Default English labels stay 100% compatible with tests
    assert_eq!(DialogMode::Open.default_title(), "Open");
    assert_eq!(DialogMode::Open.default_accept_label(), "Open");
    assert_eq!(DialogMode::Save.default_accept_label(), "Save");
    let home = paths::home_dir();
    assert_eq!(localized_pin_label(&home), i18n::t(MsgKey::Home));
    assert_eq!(localized_pin_label(&home.join("Desktop")), i18n::t(MsgKey::Desktop));
    assert_eq!(localized_pin_label(&home.join("Documents")), i18n::t(MsgKey::Documents));
    assert_eq!(localized_pin_label(&home.join("Downloads")), i18n::t(MsgKey::Downloads));
    assert_eq!(localized_pin_label(&home.join("Pictures")), i18n::t(MsgKey::Pictures));
    // Double-buffered offscreen SHM surface renders cleanly across ping-pong swaps
    let mut surf = ShmSurface::new_offscreen(960, 560);
    surf.enable_double_buffer_offscreen();
    let mut text = TextEngine::new(None).expect("UI font");
    let mut icons = AssetIcons::new();
    let req = DialogRequest::new(DialogMode::Open);
    let st = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));
    let _out1 = render_dialog(&mut surf, &mut text, &mut icons, &st, 1.0);
    surf.swap_buffers();
    let _out2 = render_dialog(&mut surf, &mut text, &mut icons, &st, 1.0);
    assert!(surf.is_double_buffered());
}

#[test]
#[test]
#[ignore = "uk locale test (not available in this VM)"]
fn ukrainian_dialog_buttons_labels_menus_and_widths_resolve_completely() {
    let _guard = crate::test_locale_guard("uk");

    // 1. Primary buttons, titles & bottom-bar labels resolve 100% to Ukrainian
    assert_eq!(DialogMode::Open.default_title(), "Відкрити");
    assert_eq!(DialogMode::Open.default_accept_label(), "Відкрити");
    assert_eq!(DialogMode::Save.default_title(), "Зберегти як");
    assert_eq!(DialogMode::Save.default_accept_label(), "Зберегти");
    assert_eq!(DialogMode::Folder.default_title(), "Виберіть теку");
    assert_eq!(DialogMode::Folder.default_accept_label(), "Виберіть теку");
    assert_eq!(i18n::t(MsgKey::Cancel), "Скасувати");
    assert_eq!(i18n::tr("File name:"), "Ім'я файлу:");
    assert_eq!(i18n::tr("Folder:"), "Тека:");
    assert_eq!(i18n::tr("Save as type:"), "Тип файлу:");
    assert_eq!(i18n::tr("All files"), "Усі файли");
    assert_eq!(i18n::tr("All files (*.*)"), "Усі файли (*.*)");
    assert_eq!(
        FileFilter::new("All Files", vec![(0, "*".into())]).label(),
        "Усі файли (*)"
    );

    let dir = temp_dir("uk-dialog");
    fs::write(dir.join("notes.txt"), b"uk").unwrap();
    let mut req = DialogRequest::new(DialogMode::Save);
    req.current_folder = Some(dir.clone());
    req.current_name = "notes.txt".into();
    let st = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));

    // 2. Sidebar locations & breadcrumbs resolve cleanly
    let nav = st.nav_items();
    let nav_labels: Vec<&str> = nav.iter().map(|n| n.label.as_str()).collect();
    for expected in ["Швидкий доступ", "Нещодавні файли", "Мій ПК", "Мережа", "Кошик"] {
        assert!(
            nav_labels.contains(&expected),
            "sidebar missing '{expected}': {nav_labels:?}"
        );
    }
    assert_eq!(Location::ThisPc.label(), "Мій ПК");
    assert_eq!(Location::Recent.label(), "Нещодавні файли");
    assert_eq!(Location::Network.label(), "Мережа");
    assert_eq!(Location::Trash.label(), "Кошик");
    assert_eq!(
        DriveInfo {
            label: "Local Disk".into(),
            letter: Some("C".into()),
            mount_point: PathBuf::from("/"),
            is_network: false,
            is_os: true,
            total_bytes: 100,
            avail_bytes: 50,
        }
        .display_name(),
        "Локальний диск (C:)"
    );

    // 3. Organize, View, and Background context menus resolve without English leaks
    let collect_menu_labels = |items: &[MenuItem]| -> Vec<String> {
        fn walk(items: &[MenuItem], out: &mut Vec<String>) {
            for it in items {
                match it {
                    MenuItem::Action { label, .. } => out.push(label.clone()),
                    MenuItem::Submenu { label, items, .. } => {
                        out.push(label.clone());
                        walk(items, out);
                    }
                    MenuItem::Separator => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(items, &mut out);
        out
    };
    let org_labels = collect_menu_labels(&build_organize_menu(&st));
    for expected in ["Вирізати", "Копіювати", "Вставити", "Макет", "Панель навігації", "Видалити", "Перейменувати", "Закрити"] {
        assert!(org_labels.iter().any(|l| l == expected), "Organize menu missing '{expected}': {org_labels:?}");
    }
    assert!(!org_labels.iter().any(|l| l == "Layout" || l == "Navigation pane"));

    let view_labels = collect_menu_labels(&build_view_menu(ViewMode::Details));
    for expected in ["Величезні значки", "Великі значки", "Середні значки", "Дрібні значки", "Список", "Деталі"] {
        assert!(view_labels.iter().any(|l| l == expected), "View menu missing '{expected}': {view_labels:?}");
    }
    let bg_labels = collect_menu_labels(&build_list_context_menu(&st, false, true, false));
    for expected in ["Вигляд", "Сортувати за", "Назва", "Дата змінення", "Тип", "Розмір", "Оновити", "Нова тека"] {
        assert!(bg_labels.iter().any(|l| l == expected), "Context menu missing '{expected}': {bg_labels:?}");
    }

    // 4. Offscreen 200% HiDPI render in Save + ThisPc modes succeeds cleanly
    let mut surf = ShmSurface::new_offscreen(1920, 1120);
    let mut text = TextEngine::new(None).expect("UI font");
    let mut icons = AssetIcons::new();
    let out_save = render_dialog(&mut surf, &mut text, &mut icons, &st, 2.0);
    assert!(out_save.name_rect.x > 0 && out_save.organize_rect.w > 0);
    assert_eq!(localized_type_label("Text Document"), "Текстовий документ");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn open_prefills_current_name_and_filter_combo_elides_long_labels() {
    let _guard = crate::test_locale_guard("en");
    let dir = temp_dir("open-prefill-elide");
    fs::write(dir.join("target.txt"), b"x").unwrap();

    let mut req = DialogRequest::new(DialogMode::Open);
    req.current_folder = Some(dir.clone());
    req.current_name = "target.txt".into();
    req.filters = vec![FileFilter::new(
        "Extremely Long Custom Application Document Filter Name",
        vec![
            (0, "*.txt".into()),
            (0, "*.md".into()),
            (0, "*.csv".into()),
            (0, "*.json".into()),
            (0, "*.yaml".into()),
            (0, "*.toml".into()),
        ],
    )];
    let st = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));
    // Security: Open mode must NOT pre-fill name_input from untrusted current_name.
    assert_eq!(st.name_input.text, "");
    assert_eq!(st.focus, FocusTarget::FileList);

    let mut surf = ShmSurface::new_offscreen(720, 480);
    let mut text = TextEngine::new(None).expect("UI font");
    let mut icons = AssetIcons::new();
    let out = render_dialog(&mut surf, &mut text, &mut icons, &st, 1.0);
    let full_lbl = st.current_filter().unwrap().label();
    let avail = (out.filter_rect.w - 26).max(24);
    let elided = text.elide_right(&full_lbl, avail, UI_LPX, 1.0, FontRole::UiRegular);
    assert!(elided.ends_with('\u{2026}'), "expected ellipsis on long filter label: {elided}");
    assert!(text.measure_width(&elided, UI_LPX, 1.0, FontRole::UiRegular) <= avail);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn folder_deselect_clears_stale_subfolder_and_narrow_filter_stays_in_bounds() {
    let _guard = crate::test_locale_guard("en");
    let dir = temp_dir("folder-deselect-clear");
    fs::create_dir_all(dir.join("SubFolderA")).unwrap();

    for mode in [DialogMode::Folder, DialogMode::SaveFiles] {
        let mut req = DialogRequest::new(mode);
        req.current_folder = Some(dir.clone());
        let mut st = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));
        let sub_idx = st
            .entries
            .iter()
            .position(|e| e.is_dir && e.name == "SubFolderA")
            .expect("SubFolderA present");

        // Selecting subfolder fills name_input with its name.
        st.selected.clear();
        st.selected.insert(sub_idx);
        st.sync_selection_to_name();
        assert_eq!(st.name_input.text, "SubFolderA");
        assert!(st.from_selection);

        // Deselecting (e.g. clicking FileListBg) clears the stale subfolder name!
        st.selected.clear();
        st.sync_selection_to_name();
        assert_eq!(st.name_input.text, "", "deselect must clear stale subfolder in {mode:?}");
        assert!(!st.from_selection);
    }

    // Narrow Open window proportionally shrinks filter combo without overflowing right edge,
    // and active AddressEdit emits a clickable HitId::AddrEmpty box.
    let mut req = DialogRequest::new(DialogMode::Open);
    req.current_folder = Some(dir.clone());
    req.filters = vec![FileFilter::new("All files", vec![(0, "*".into())])];
    let mut st = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));
    st.focus = FocusTarget::AddressEdit;
    let mut surf = ShmSurface::new_offscreen(380, 320);
    let mut text = TextEngine::new(None).expect("UI font");
    let mut icons = AssetIcons::new();
    let out = render_dialog(&mut surf, &mut text, &mut icons, &st, 1.0);
    assert!(
        out.filter_rect.x + out.filter_rect.w <= 380,
        "narrow filter combo must stay within window width: {:?}",
        out.filter_rect
    );
    assert!(
        out.hits.iter().any(|hb| hb.id == HitId::AddrEmpty),
        "active AddressEdit must emit clickable HitId::AddrEmpty"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_text_input_mouse_drag_shift_click_double_word_and_triple_all() {
    let mut eng = TextEngine::new(None).expect("UI font");
    let mut inp = TextInput::new("звіт_2026 report.txt");
    let scale = 2.0f32;
    let t0 = Instant::now();

    // Measure pixel x around char 12 ("rep|ort.txt")
    let x10 = eng.measure_width(&inp.text[..inp.byte_idx(10)], UI_LPX, scale, FontRole::UiRegular);
    let x16 = eng.measure_width(&inp.text[..inp.byte_idx(16)], UI_LPX, scale, FontRole::UiRegular);
    let x12 = eng.measure_width(&inp.text[..inp.byte_idx(12)], UI_LPX, scale, FontRole::UiRegular);

    // Click at char 10 and drag to char 16 -> selects "report"
    inp.mouse_press_x(x10, &mut eng, scale, false, t0);
    assert_eq!(inp.cursor, 10);
    assert!(inp.dragging);
    assert!(inp.mouse_drag_x(x16, &mut eng, scale));
    assert_eq!(inp.selected_text().as_deref(), Some("report"));
    inp.mouse_release();
    assert!(!inp.dragging);
    assert_eq!(inp.selected_text().as_deref(), Some("report"));

    // Shift+click at char 12 shrinks selection to 10..12 ("re")
    inp.mouse_press_x(x12, &mut eng, scale, true, t0 + Duration::from_millis(600));
    assert_eq!(inp.selected_text().as_deref(), Some("re"));
    inp.mouse_release();

    // Double-click on Ukrainian word "звіт_2026" selects chars 0..9
    let t1 = t0 + Duration::from_millis(1200);
    let x2 = eng.measure_width(&inp.text[..inp.byte_idx(2)], UI_LPX, scale, FontRole::UiRegular);
    inp.mouse_press_x(x2, &mut eng, scale, false, t1);
    inp.mouse_press_x(x2, &mut eng, scale, false, t1 + Duration::from_millis(100));
    assert_eq!(inp.selected_text().as_deref(), Some("звіт_2026"));

    // Triple-click selects all
    inp.mouse_press_x(x2, &mut eng, scale, false, t1 + Duration::from_millis(200));
    assert_eq!(inp.selected_text().as_deref(), Some("звіт_2026 report.txt"));
}

#[test]
fn test_scale_change_rerenders_cleanly_and_preserves_directory_state() {
    use thanksos_common_rs::monitor_scale::WindowScaleValue;
    let dir = std::env::temp_dir().join(format!("thanksos-fd-scale-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("alpha.txt"), b"a").unwrap();

    let mut req = DialogRequest::new(DialogMode::Open);
    req.current_folder = Some(dir.clone());
    let mut st = ChooserState::new(req, DialogSettings::open(), false, (0, 120, 215));
    st.name_input.set_text("alpha.txt");
    let mut text = TextEngine::new(None).expect("UI font");
    let mut icons = AssetIcons::new();
    let mut ws = WindowScale::detached(7, 2.0);

    for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
        let ch = ws.apply(WindowScaleValue { pct, gen: 1, monitor: 1 }).expect("scale change");
        assert!((ch.new - want).abs() < 1e-4);
        let w = (860.0 * ch.new).round() as u32;
        let h = (560.0 * ch.new).round() as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        let out = render_dialog(&mut surf, &mut text, &mut icons, &st, ch.new);
        assert!(out.list_rect.w > 0 && out.list_rect.h > 0);
        assert_eq!(st.loc.current_dir(), Some(dir.as_path()));
        assert_eq!(st.name_input.text, "alpha.txt");
    }
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui.rs"));
    let code = src.split("\n#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(code.contains("WindowScale::attach(&conn, root, win, scale)"));
    assert!(code.contains("win_scale.on_event(&conn, &ev)"));
    let _ = fs::remove_dir_all(&dir);
}
