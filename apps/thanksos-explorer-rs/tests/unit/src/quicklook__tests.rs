// Tests moved from src/quicklook.rs (module `tests`). Compiled only in test builds.
use super::*;
use image::ImageFormat;
use thanksos_common_rs::theme::UiStyle;
use thanksos_common_rs::themes_gallery::{apply_theme_to_config_dir, find_theme};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "thanksos-quicklook-test-{label}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_sample_image(path: &Path, w: u32, h: u32, fmt: ImageFormat) {
    let mut img = image::RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let a = if fmt == ImageFormat::Png && x < w / 4 {
                128
            } else {
                255
            };
            img.put_pixel(
                x,
                y,
                image::Rgba([
                    ((x * 255) / w.max(1)) as u8,
                    ((y * 255) / h.max(1)) as u8,
                    180,
                    a,
                ]),
            );
        }
    }
    let dyn_img = if fmt == ImageFormat::Jpeg || fmt == ImageFormat::Bmp {
        image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(img).to_rgb8())
    } else {
        image::DynamicImage::ImageRgba8(img)
    };
    let mut f = File::create(path).unwrap();
    dyn_img.write_to(&mut f, fmt).unwrap();
}

fn rgb_at(s: &ShmSurface, x: i32, y: i32) -> Rgb {
    let i = ((y as usize) * (s.width() as usize) + x as usize) * 4;
    let p = s.pixels();
    (p[i + 2], p[i + 1], p[i])
}

#[test]
fn images_decode_all_formats_with_exact_dims_and_aspect_fit() {
    let dir = temp_dir("images");
    let mut icons = ExplorerIcons::new("classic");
    let mut cache = QuickLookCache::default();

    // 1. 4K 3840x2160 PNG (note: flat solid RGBA encodes/decodes rapidly)
    let png_4k = dir.join("wall_4k.png");
    {
        let f = File::create(&png_4k).unwrap();
        let mut enc = png::Encoder::new(f, 3840, 2160);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        let row_bytes = vec![64u8; 3840 * 2160 * 4];
        w.write_image_data(&row_bytes).unwrap();
    }
    let (kind, pill) = load_quick_look_for_path(
        &png_4k,
        None,
        &mut icons,
        Some(&mut cache),
        640,
        400,
        Duration::from_millis(20),
    );
    assert!(pill.contains("3840 × 2160"), "pill must show exact dims: {pill}");
    match kind {
        QuickLookKind::Image {
            pix,
            orig_w,
            orig_h,
            has_alpha,
        } => {
            assert_eq!((orig_w, orig_h), (3840, 2160));
            assert!(pix.w <= 640 && pix.h <= 400);
            // 16:9 fit into 640x400 gives 640x360
            assert_eq!((pix.w, pix.h), (640, 360));
            assert!(has_alpha);
        }
        other => panic!("expected Image for 4K PNG, got {other:?}"),
    }

    // 2. JPG, JPEG, WEBP, BMP, GIF, ICO
    for (fname, w, h, fmt) in [
        ("photo.jpg", 320, 180, ImageFormat::Jpeg),
        ("photo.jpeg", 240, 160, ImageFormat::Jpeg),
        ("anim.webp", 200, 100, ImageFormat::WebP),
        ("bitmap.bmp", 160, 120, ImageFormat::Bmp),
        ("loop.gif", 120, 90, ImageFormat::Gif),
        ("app.ico", 48, 48, ImageFormat::Ico),
    ] {
        let p = dir.join(fname);
        write_sample_image(&p, w, h, fmt);
        let (k, hp) = load_quick_look_for_path(
            &p,
            None,
            &mut icons,
            Some(&mut cache),
            500,
            380,
            Duration::from_millis(20),
        );
        assert!(hp.contains(&format!("{w} × {h}")), "{fname} pill: {hp}");
        match k {
            QuickLookKind::Image {
                pix,
                orig_w,
                orig_h,
                ..
            } => {
                assert_eq!((orig_w, orig_h), (w, h), "{fname}");
                assert!(pix.w <= 500 && pix.h <= 380);
            }
            other => panic!("expected Image for {fname}, got {other:?}"),
        }
    }

    // 3. SVG vector graphic rasterized directly in Rust with aspect-preserved bounds
    let svg = dir.join("diagram.svg");
    fs::write(
        &svg,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="400" viewBox="0 0 800 400">
            <rect x="20" y="20" width="760" height="360" fill="#2c7be5"/>
        </svg>"##,
    )
    .unwrap();
    let (k_svg, p_svg) = load_quick_look_for_path(
        &svg,
        None,
        &mut icons,
        Some(&mut cache),
        600,
        420,
        Duration::from_millis(20),
    );
    assert!(p_svg.contains("800 × 400"), "svg pill: {p_svg}");
    match k_svg {
        QuickLookKind::Image {
            pix,
            orig_w,
            orig_h,
            has_alpha,
        } => {
            assert_eq!((orig_w, orig_h), (800, 400));
            assert!(pix.w > pix.h, "2:1 SVG should crop square padding: {}x{}", pix.w, pix.h);
            assert!(has_alpha);
        }
        other => panic!("expected Image for SVG, got {other:?}"),
    }

    // 4. Corrupt image falls back gracefully to Metadata without panicking
    let bad_png = dir.join("corrupt.png");
    fs::write(&bad_png, b"not really a png").unwrap();
    let (k_bad, _) = load_quick_look_for_path(
        &bad_png,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_millis(20),
    );
    assert!(matches!(k_bad, QuickLookKind::Metadata { .. }));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn text_code_config_32kb_bound_utf8_lossy_and_tinting() {
    let dir = temp_dir("text");
    let mut icons = ExplorerIcons::new("classic");
    let mut cache = QuickLookCache::default();

    // 1. All supported text/code/config extensions load as Text
    for ext in [
        "txt", "rs", "py", "json", "toml", "md", "sh", "yaml", "log", "c", "h", "html", "css",
        "js", "ts", "ini", "conf",
    ] {
        let p = dir.join(format!("sample.{ext}"));
        let body = match ext {
            "md" => "# Main Heading\n<!-- hidden comment -->\nBody line\n",
            "rs" | "c" | "h" | "js" | "ts" | "css" => {
                "// line comment\n/* block\n   comment */\n#include <stdio.h>\nfn main() {}\n"
            }
            "py" | "sh" | "yaml" => "#!/usr/bin/env bash\n# shell comment\nkey: value\n",
            "toml" | "ini" | "conf" => "[section]\n# config comment\n; semicolon\nkey = 1\n",
            "html" => "<!DOCTYPE html>\n<!-- html comment -->\n<p>hi</p>\n",
            _ => "hello\nworld\n",
        };
        fs::write(&p, body).unwrap();
        let (kind, _pill) = load_quick_look_for_path(
            &p,
            None,
            &mut icons,
            Some(&mut cache),
            500,
            380,
            Duration::from_millis(20),
        );
        match kind {
            QuickLookKind::Text { lines, truncated, .. } => {
                assert!(!truncated, "{ext} small file should not be truncated");
                assert!(!lines.is_empty());
                if ext == "md" {
                    assert_eq!(lines[0].kind, TextLineKind::Heading);
                    assert_eq!(lines[1].kind, TextLineKind::Comment);
                    assert_eq!(lines[2].kind, TextLineKind::Normal);
                } else if ext == "toml" {
                    assert_eq!(lines[0].kind, TextLineKind::Heading);
                    assert_eq!(lines[1].kind, TextLineKind::Comment);
                    assert_eq!(lines[2].kind, TextLineKind::Comment);
                    assert_eq!(lines[3].kind, TextLineKind::Normal);
                } else if ext == "rs" {
                    assert_eq!(lines[0].kind, TextLineKind::Comment);
                    assert_eq!(lines[1].kind, TextLineKind::Comment);
                    assert_eq!(lines[2].kind, TextLineKind::Comment);
                    assert_eq!(lines[4].kind, TextLineKind::Normal);
                }
            }
            other => panic!("expected Text for .{ext}, got {other:?}"),
        }
    }

    // 2. Huge 96 KB file is strictly bounded at 32 KB and fast (< 20 ms)
    let big = dir.join("huge.log");
    {
        let mut f = File::create(&big).unwrap();
        let line = b"2026-12-06 INFO quicklook streaming safety line with enough bytes\n";
        for _ in 0..1600 {
            f.write_all(line).unwrap();
        }
    }
    let big_sz = fs::metadata(&big).unwrap().len();
    assert!(big_sz > 90_000);
    let t0 = Instant::now();
    let (k_big, pill_big) = load_quick_look_for_path(
        &big,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_millis(20),
    );
    assert!(t0.elapsed() < Duration::from_millis(50));
    assert!(pill_big.contains("32 KB"), "truncated pill: {pill_big}");
    match k_big {
        QuickLookKind::Text {
            lines,
            truncated,
            total_bytes,
        } => {
            assert!(truncated);
            assert_eq!(total_bytes, big_sz);
            let total_chars: usize = lines.iter().map(|l| l.text.len() + 1).sum();
            assert!(total_chars <= MAX_TEXT_BYTES + 128);
        }
        other => panic!("expected Text for huge.log, got {other:?}"),
    }

    // 3. Invalid UTF-8 bytes & multi-byte emoji split across 32 KB boundary decode lossily
    let lossy = dir.join("lossy.txt");
    let mut raw = Vec::new();
    while raw.len() + 64 < MAX_TEXT_BYTES - 1 {
        raw.extend_from_slice(&[b'a'; 63]);
        raw.push(b'\n');
    }
    while raw.len() < MAX_TEXT_BYTES - 1 {
        raw.push(b'b');
    }
    raw.extend_from_slice("🚀".as_bytes()); // straddles 32 KB boundary!
    raw.extend_from_slice(b"\nvalid after\n");
    fs::write(&lossy, &raw).unwrap();
    let (k_lossy, _) = load_quick_look_for_path(
        &lossy,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_millis(20),
    );
    match k_lossy {
        QuickLookKind::Text {
            lines, truncated, ..
        } => {
            assert!(truncated);
            assert!(lines.last().unwrap().text.contains('\u{FFFD}'));
        }
        other => panic!("expected lossy Text, got {other:?}"),
    }

    let bad_utf8 = dir.join("mixed.txt");
    fs::write(&bad_utf8, b"// comment\nhello \xff\xfe world\n").unwrap();
    let (k_bad_utf8, _) = load_quick_look_for_path(
        &bad_utf8,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_millis(20),
    );
    match k_bad_utf8 {
        QuickLookKind::Text { lines, .. } => {
            assert_eq!(lines.len(), 2);
            assert!(lines[1].text.contains('\u{FFFD}'));
        }
        other => panic!("expected lossy Text for mixed.txt, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn binary_safety_and_metadata_cards() {
    let dir = temp_dir("binary");
    let mut icons = ExplorerIcons::new("classic");
    let mut cache = QuickLookCache::default();

    // NUL-containing binary disguised as .txt must NOT render as text
    let fake_txt = dir.join("disguised.txt");
    fs::write(&fake_txt, b"MZ\x90\x00\x03\x00\x00\x00\x04\x00").unwrap();
    let (k1, _) = load_quick_look_for_path(
        &fake_txt,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_millis(20),
    );
    assert!(matches!(k1, QuickLookKind::Metadata { .. }));

    // PDF, MP4, MP3, unknown .bin render Metadata card (never run external pdftotext/ffprobe)
    for (fname, bytes) in [
        ("manual.pdf", b"%PDF-1.7\n1 0 obj\n".as_slice()),
        ("clip.mp4", b"\x00\x00\x00\x18ftypmp42".as_slice()),
        ("song.mp3", b"ID3\x03\x00\x00\x00\x00".as_slice()),
        ("blob.bin", b"\x7fELF\x02\x01\x01\x00".as_slice()),
    ] {
        let p = dir.join(fname);
        fs::write(&p, bytes).unwrap();
        let (kind, pill) = load_quick_look_for_path(
            &p,
            None,
            &mut icons,
            Some(&mut cache),
            500,
            380,
            Duration::from_millis(20),
        );
        assert!(!pill.is_empty());
        match kind {
            QuickLookKind::Metadata {
                type_label,
                size,
                path_display,
                ..
            } => {
                assert!(!type_label.is_empty());
                assert_eq!(size, bytes.len() as u64);
                assert!(path_display.ends_with(fname));
            }
            other => panic!("expected Metadata for {fname}, got {other:?}"),
        }
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn archives_and_folders_preview_loaders() {
    let _i18n_guard = crate::test_locale_guard("en");
    let dir = temp_dir("arc-folder");
    let mut icons = ExplorerIcons::new("classic");
    let mut cache = QuickLookCache::default();

    // 1. Folder preview: subfolders, natural file ordering, empty folder
    let folder = dir.join("Project");
    fs::create_dir_all(folder.join("src")).unwrap();
    fs::create_dir_all(folder.join("assets")).unwrap();
    fs::write(folder.join("file10.txt"), b"ten").unwrap();
    fs::write(folder.join("file2.txt"), b"two").unwrap();
    let (k_dir, p_dir) = load_quick_look_for_path(
        &folder,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_millis(20),
    );
    assert_eq!(p_dir, "4 items");
    match k_dir {
        QuickLookKind::Folder {
            item_count,
            dir_count,
            file_count,
            entries,
            ..
        } => {
            assert_eq!((item_count, dir_count, file_count), (4, 2, 2));
            assert!(entries[0].is_dir && entries[1].is_dir);
            assert_eq!(entries[0].name, "assets");
            assert_eq!(entries[1].name, "src");
            assert_eq!(entries[2].name, "file2.txt");
            assert_eq!(entries[3].name, "file10.txt");
        }
        other => panic!("expected Folder, got {other:?}"),
    }

    let empty = dir.join("Empty");
    fs::create_dir_all(&empty).unwrap();
    let (k_empty, p_empty) = load_quick_look_for_path(
        &empty,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_millis(20),
    );
    assert_eq!(p_empty, "0 items");
    assert!(matches!(k_empty, QuickLookKind::Folder { item_count: 0, .. }));

    // 2. Archive previews (.tar, .tar.gz, .zip)
    let tgz = dir.join("bundle.tar.gz");
    let tar_st = std::process::Command::new("tar")
        .args(["-czf"])
        .arg(&tgz)
        .args(["-C"])
        .arg(&dir)
        .arg("Project")
        .status()
        .unwrap();
    assert!(tar_st.success());
    let (k_tgz, p_tgz) = load_quick_look_for_path(
        &tgz,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_secs(3),
    );
    match k_tgz {
        QuickLookKind::Archive {
            file_count,
            dir_count,
            total_bytes,
            entries,
            loading,
            error,
            ..
        } => {
            assert!(!loading);
            assert!(error.is_none());
            assert_eq!(file_count, 2);
            assert!(dir_count >= 1);
            assert_eq!(total_bytes, 6);
            assert!(!entries.is_empty());
        }
        other => panic!("expected Archive for .tar.gz, got {other:?}"),
    }
    assert!(p_tgz.contains("2 files"));

    let zip_p = dir.join("pack.zip");
    let zip_st = std::process::Command::new("zip")
        .args(["-qr"])
        .arg(&zip_p)
        .args(["file2.txt", "file10.txt"])
        .current_dir(&folder)
        .status()
        .unwrap();
    assert!(zip_st.success());
    let (k_zip, p_zip) = load_quick_look_for_path(
        &zip_p,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_secs(3),
    );
    match k_zip {
        QuickLookKind::Archive {
            file_count,
            total_bytes,
            entries,
            loading,
            error,
            ..
        } => {
            assert!(!loading);
            assert!(error.is_none());
            assert_eq!(file_count, 2);
            assert_eq!(total_bytes, 6);
            assert_eq!(entries.len(), 2);
        }
        other => panic!("expected Archive for .zip, got {other:?}"),
    }
    assert!(p_zip.contains("2 files"));

    // Plain .tar, .tgz, .tar.zst, .7z
    let plain_tar = dir.join("plain.tar");
    assert!(std::process::Command::new("tar")
        .args(["-cf"])
        .arg(&plain_tar)
        .args(["-C", folder.to_str().unwrap(), "file2.txt", "file10.txt"])
        .status()
        .unwrap()
        .success());
    let tgz_short = dir.join("short.tgz");
    fs::copy(&tgz, &tgz_short).unwrap();
    for extra_arc in [&plain_tar, &tgz_short] {
        let (ka, _) = load_quick_look_for_path(
            extra_arc,
            None,
            &mut icons,
            Some(&mut cache),
            500,
            380,
            Duration::from_secs(3),
        );
        assert!(matches!(ka, QuickLookKind::Archive { file_count: 2, loading: false, error: None, .. }));
    }
    if let Ok(sz_bin) = archive_fs::find_7z() {
        let p7z = dir.join("pack.7z");
        let st7 = std::process::Command::new(sz_bin)
            .args(["a", "-bd", "--"])
            .arg(&p7z)
            .args(["file2.txt", "file10.txt"])
            .current_dir(&folder)
            .stdout(std::process::Stdio::null())
            .status();
        if st7.is_ok_and(|s| s.success()) {
            let (k7, _) = load_quick_look_for_path(
                &p7z,
                None,
                &mut icons,
                Some(&mut cache),
                500,
                380,
                Duration::from_secs(3),
            );
            assert!(matches!(k7, QuickLookKind::Archive { file_count: 2, loading: false, error: None, .. }));
        }
    }
    if std::process::Command::new("zstd").arg("--version").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success()) {
        let tzst = dir.join("pack.tar.zst");
        let stz = std::process::Command::new("tar")
            .args(["--zstd", "-cf"])
            .arg(&tzst)
            .args(["-C", folder.to_str().unwrap(), "file2.txt", "file10.txt"])
            .status();
        if stz.is_ok_and(|s| s.success()) {
            let (kz, _) = load_quick_look_for_path(
                &tzst,
                None,
                &mut icons,
                Some(&mut cache),
                500,
                380,
                Duration::from_secs(3),
            );
            assert!(matches!(kz, QuickLookKind::Archive { file_count: 2, loading: false, error: None, .. }));
        }
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offscreen_render_themes_hit_rects_and_scrolling() {
    let dir = temp_dir("render");
    let cfg_dir = dir.join("cfg");
    fs::create_dir_all(&cfg_dir).unwrap();
    let theme_json = cfg_dir.join("shell").join("theme.json");

    let code_p = dir.join("main.rs");
    let mut src = String::from("// Quick-Look comment\nfn main() {\n");
    for i in 0..80 {
        src.push_str(&format!("    let line_{i} = {i};\n"));
    }
    src.push_str("}\n");
    fs::write(&code_p, &src).unwrap();

    let pdf_p = dir.join("guide.pdf");
    fs::write(&pdf_p, b"%PDF-1.7\n").unwrap();

    let mut text = TextEngine::new(None).expect("TextEngine");
    let mut icons = ExplorerIcons::new("classic");
    let mut cache = QuickLookCache::default();

    let code_entry = fs_ops::entry_from_path(&code_p).unwrap();
    let mut ql_text = QuickLookState::from_entry(&code_entry, &mut icons, &mut cache, 0, 2, 600, 400);

    let pdf_entry = fs_ops::entry_from_path(&pdf_p).unwrap();
    let ql_meta = QuickLookState::from_entry(&pdf_entry, &mut icons, &mut cache, 1, 2, 600, 400);

    // Render across Dark Modern, Light Modern, Warm Cream, Sakura Pastel, and Classic Sharp
    let wc = find_theme("warm-cream").unwrap();
    apply_theme_to_config_dir(wc, &cfg_dir).unwrap();
    let pal_warm = ExplorerPalette::from_theme_file(&theme_json);

    let sak = find_theme("sakura-pastel").unwrap();
    apply_theme_to_config_dir(sak, &cfg_dir).unwrap();
    let pal_sakura = ExplorerPalette::from_theme_file(&theme_json);

    let pal_dark = ExplorerPalette::for_style(false, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Modern);
    let pal_light = ExplorerPalette::for_style(true, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Modern);
    let pal_sharp = ExplorerPalette::for_style(false, thanksos_common_rs::theme::DEFAULT_ACCENT, UiStyle::Classic);

    for (label, pal) in [
        ("dark-modern", &pal_dark),
        ("light-modern", &pal_light),
        ("warm-cream", &pal_warm),
        ("sakura-pastel", &pal_sakura),
        ("classic-sharp", &pal_sharp),
    ] {
        let mut surf = ShmSurface::new_offscreen(1000, 640);
        surf.clear(pal.bg);
        let mut out = LayoutOutput::default();
        render_quick_look_overlay(
            &mut surf,
            &mut text,
            &mut icons,
            pal,
            1.0,
            &ql_text,
            Some("quicklook:open"),
            (0, 0, 1000, 640),
            &mut out,
        );

        let (cx, cy, cw, ch) = out.quicklook_rect.expect("quicklook card rect");
        assert!(cw >= 400 && ch >= 300, "{label} card size: {cw}x{ch}");
        // Scrim dimmed pixels outside the card
        assert_ne!(rgb_at(&surf, 8, 8), pal.bg, "{label} backdrop must dim");
        // Hit rects registered cleanly
        for id in [
            "quicklook:backdrop",
            "quicklook:card",
            "quicklook:open",
            "quicklook:close",
            "quicklook:scroll",
        ] {
            assert!(out.hits.iter().any(|h| h.id == id), "{label} missing hit {id}");
        }
        assert!(out.quicklook_max_scroll > 0, "{label} 83-line file must scroll");
        // Warm Cream card keeps warm paper header/card surfaces
        if label == "warm-cream" {
            let c_body = rgb_at(&surf, cx + cw / 2, cy + ch - 40);
            assert!(c_body.0 > c_body.2, "Warm Cream card must stay warm-toned: {c_body:?}");
        }
        // Classic Sharp corner pixel is sharp (not rounded away to scrim)
        if label == "classic-sharp" {
            assert_eq!(rgb_at(&surf, cx, cy), pal.border);
        }
    }

    // Scrolling updates rendered pixels
    let mut s0 = ShmSurface::new_offscreen(1000, 640);
    s0.clear(pal_dark.bg);
    let mut o0 = LayoutOutput::default();
    render_quick_look_overlay(&mut s0, &mut text, &mut icons, &pal_dark, 1.0, &ql_text, None, (0, 0, 1000, 640), &mut o0);

    ql_text.scroll = 15.min(o0.quicklook_max_scroll);
    let mut s1 = ShmSurface::new_offscreen(1000, 640);
    s1.clear(pal_dark.bg);
    let mut o1 = LayoutOutput::default();
    render_quick_look_overlay(&mut s1, &mut text, &mut icons, &pal_dark, 1.0, &ql_text, None, (0, 0, 1000, 640), &mut o1);
    assert_ne!(s0.pixels(), s1.pixels(), "scrolling Quick-Look text must change rendered pixels");

    // Metadata card emits body Open pill button hit rect too
    let mut sm = ShmSurface::new_offscreen(1000, 640);
    sm.clear(pal_warm.bg);
    let mut om = LayoutOutput::default();
    render_quick_look_overlay(&mut sm, &mut text, &mut icons, &pal_warm, 1.0, &ql_meta, None, (0, 0, 1000, 640), &mut om);
    assert!(om.hits.iter().any(|h| h.id == "quicklook:open_body"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_text_preview_refuses_fifo_without_blocking_and_decode_handles_corrupt_image() {
    let dir = temp_dir("fifo-and-img");
    let fifo = dir.join("hang_test.log");
    let fifo_c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    let rc = unsafe { libc::mkfifo(fifo_c.as_ptr(), 0o600) };
    assert_eq!(rc, 0, "mkfifo must succeed");

    let t0 = Instant::now();
    assert!(
        load_text_preview(&fifo, "log", 0).is_none(),
        "FIFO must never open/block text preview"
    );
    let mut icons = ExplorerIcons::new("classic");
    let mut cache = QuickLookCache::default();
    let (kind, _pill) = load_quick_look_for_path(
        &fifo,
        None,
        &mut icons,
        Some(&mut cache),
        500,
        380,
        Duration::from_millis(50),
    );
    assert!(t0.elapsed() < Duration::from_millis(500));
    assert!(matches!(kind, QuickLookKind::Metadata { .. }));

    // Oversized header PNG must not panic or overflow RGBA buffer
    let bad_png = dir.join("bad.png");
    fs::write(&bad_png, b"\x89PNG\r\n\x1a\nnot-a-valid-ihdr").unwrap();
    assert!(decode_raster_rgba(&bad_png).is_none());

    let _ = fs::remove_dir_all(&dir);
}
