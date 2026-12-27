// Tests moved from src/icons.rs (module `tests`). Compiled only in test builds.
use super::*;

fn write_solid_png(path: &Path, w: u32, h: u32, r: u8, g: u8, b: u8) {
    let f = fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(f, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        data.extend_from_slice(&[r, g, b, 255]);
    }
    writer.write_image_data(&data).unwrap();
}

fn test_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!("/tmp/thanksos-explorer-test-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn pix(w: u32) -> Option<IconPixmap> {
    Some(IconPixmap {
        w,
        h: w,
        rgba: vec![255; (w * w * 4) as usize],
    })
}

#[test]
fn test_pix_cache_evicts_least_recently_painted_not_everything() {
    let mut c: PixCache<u32> = PixCache::new(8, usize::MAX);
    for k in 0..8u32 {
        c.insert(k, pix(4), u64::from(k));
    }
    // Cell 0 is still on screen and repainted in frame 100.
    assert!(c.get(&0, 100).is_some());
    c.insert(8, pix(4), 101);
    assert!(c.len() <= 6, "evicts down to 3/4 of the cap, got {}", c.len());
    assert!(c.get(&0, 102).is_some(), "recently painted thumbnail survives");
    assert!(c.get(&8, 102).is_some(), "newest thumbnail survives");
    assert!(c.get(&1, 102).is_none(), "oldest offscreen thumbnail evicted");
}

#[test]
fn test_pix_cache_respects_byte_budget() {
    let one = 64 * 64 * 4;
    let mut c: PixCache<u32> = PixCache::new(1000, one * 4);
    for k in 0..10u32 {
        c.insert(k, pix(64), u64::from(k));
        assert!(c.bytes <= one * 4);
    }
    c.insert(10, None, 11);
    assert!(c.get(&10, 12).is_some());
    c.clear();
    assert_eq!(c.bytes, 0);
}

#[test]
fn test_png_header_info_and_oversized_routing() {
    let dir = test_dir("pnghdr");
    let p = dir.join("wide.png");
    write_solid_png(&p, 5120, 2, 1, 2, 3);
    assert_eq!(read_png_header(&p), Some((5120, 2, 8)));
    assert!(png_header_info(b"not a png at all, just some text bytes").is_none());
    let mut bad_depth = fs::read(&p).unwrap();
    bad_depth[24] = 3;
    assert!(png_header_info(&bad_depth[..33]).is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_corrupt_and_truncated_pictures_fail_gracefully() {
    let dir = test_dir("corrupt");
    let garbage = dir.join("garbage.png");
    fs::write(&garbage, b"\0\0\0 definitely not a picture").unwrap();
    assert!(decode_media_thumb(&garbage, 96).is_none());

    let good = dir.join("good.png");
    write_solid_png(&good, 300, 200, 200, 30, 30);
    let bytes = fs::read(&good).unwrap();
    let truncated = dir.join("truncated.png");
    fs::write(&truncated, &bytes[..bytes.len() / 3]).unwrap();
    assert!(decode_media_thumb(&truncated, 96).is_none());
    assert!(guarded_decode(|| panic!("decoder bug")).is_none());
    assert!(decode_media_thumb(&good, 96).is_some());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_sixteen_bit_png_decodes_to_rgba8() {
    let dir = test_dir("png16");
    let p = dir.join("deep.png");
    let (w, h) = (320u32, 180u32);
    let f = fs::File::create(&p).unwrap();
    let mut enc = png::Encoder::new(f, w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Sixteen);
    let mut wr = enc.write_header().unwrap();
    let mut data = Vec::with_capacity((w * h * 6) as usize);
    for _ in 0..(w * h) {
        data.extend_from_slice(&[0xff, 0xff, 0x80, 0x00, 0x00, 0x00]);
    }
    wr.write_image_data(&data).unwrap();
    drop(wr);
    let thumb = decode_media_thumb(&p, 96).expect("16-bit PNG thumbnail");
    assert!(thumb.w <= 96 && thumb.h <= 96);
    let c = ((thumb.h / 2 * thumb.w + thumb.w / 2) * 4) as usize;
    assert_eq!(&thumb.rgba[c..c + 4], &[255, 128, 0, 255]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_external_decoder_timeout_kills_hung_process() {
    let mut slow = Command::new("sleep");
    slow.arg("10");
    let t0 = Instant::now();
    assert!(run_capture_with_timeout(slow, Duration::from_millis(150)).is_none());
    assert!(t0.elapsed() < Duration::from_secs(5));

    let mut quick = Command::new("printf");
    quick.arg("ok");
    assert_eq!(run_capture_with_timeout(quick, Duration::from_secs(5)).as_deref(), Some(&b"ok"[..]));
    let mut failing = Command::new("false");
    failing.arg("x");
    assert!(run_capture_with_timeout(failing, Duration::from_secs(5)).is_none());
}

#[test]
fn test_large_folder_scroll_prunes_offscreen_and_decodes_visible_first() {
    let dir = test_dir("bigfolder");
    let files: Vec<PathBuf> = (0..120)
        .map(|i| {
            let p = dir.join(format!("shot-{i:04}.png"));
            write_solid_png(&p, 40, 30, (i % 250) as u8, 90, 160);
            p
        })
        .collect();
    let mut icons = ExplorerIcons::new("classic");

    // Frame A: the top 100 cells are painted.
    icons.begin_thumb_frame();
    for p in &files[..100] {
        assert!(icons.load_thumb(p, 96).is_none());
    }
    icons.end_thumb_frame();

    // User drags the scrollbar to the bottom: only the last 20 cells are painted from now on.
    let visible = &files[100..];
    for _ in 0..3 {
        icons.begin_thumb_frame();
        for p in visible {
            let _ = icons.load_thumb(p, 96);
        }
        icons.end_thumb_frame();
    }
    assert!(
        icons.thumb_queue.len() <= visible.len(),
        "offscreen requests must be pruned, {} still queued",
        icons.thumb_queue.len()
    );

    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        icons.poll_folder_thumbs();
        icons.begin_thumb_frame();
        let ready = visible.iter().filter(|p| icons.load_thumb(p, 96).is_some()).count();
        icons.end_thumb_frame();
        if ready == visible.len() {
            break;
        }
        assert!(Instant::now() < deadline, "visible thumbnails never arrived ({ready}/{})", visible.len());
        thread::sleep(Duration::from_millis(10));
    }

    // Switching folders drops everything still queued from the old folder at once.
    icons.begin_thumb_frame();
    for p in &files[..60] {
        let _ = icons.load_thumb(p, 128);
    }
    icons.end_thumb_frame();
    icons.cancel_pending_folder_thumbs();
    assert_eq!(icons.thumb_queue.len(), 0);
    assert!(icons.thumb_pending.is_empty());
    drop(icons);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_seethrough_folder_preview_composites_peeking_pngs() {
    let dir = PathBuf::from(format!("/tmp/thanksos-explorer-test-fthumb-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let photos = dir.join("Vacation");
    let empty = dir.join("EmptyFolder");
    fs::create_dir_all(&photos).unwrap();
    fs::create_dir_all(&empty).unwrap();

    write_solid_png(&photos.join("cover.png"), 64, 64, 24, 140, 240);
    write_solid_png(&photos.join("sunset.png"), 64, 64, 235, 75, 45);

    let found = scan_folder_media_paths(&photos, 3);
    assert_eq!(found.len(), 2);
    assert!(found[0].ends_with("cover.png"));
    assert!(scan_folder_media_paths(&empty, 3).is_empty());

    let mut icons = ExplorerIcons::new("classic");
    let comp = icons
        .load_folder_preview_sync(&photos, 1, 144)
        .expect("folder with PNGs must produce a see-through preview");
    assert_eq!(comp.w, 144);
    assert_eq!(comp.h, 144);

    // Center of front card must contain the blue cover thumbnail (high blue, low red)
    let cx = (comp.w as usize) / 2 - 4;
    let cy = (comp.h as usize) * 62 / 100;
    let idx = (cy * comp.w as usize + cx) * 4;
    assert!(
        comp.rgba[idx + 2] > 180 && comp.rgba[idx] < 80,
        "expected blue peeking cover thumbnail at ({cx},{cy}), got rgba=({},{},{},{})",
        comp.rgba[idx],
        comp.rgba[idx + 1],
        comp.rgba[idx + 2],
        comp.rgba[idx + 3]
    );

    // Empty folder returns None (uses plain folder icon)
    assert!(icons.load_folder_preview_sync(&empty, 1, 144).is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_video_thumbnail_widescreen_filmstrip_and_cache_key() {
    // 1. Video uses aspect-fill center-crop; still images preserve aspect ratio (decrease)
    assert_eq!(
        ffmpeg_thumb_vf("mp4", 96),
        "scale=96:96:force_original_aspect_ratio=increase,crop=96:96:(iw-96)/2:(ih-96)/2"
    );
    assert_eq!(
        ffmpeg_thumb_vf("mkv", 192),
        "scale=192:192:force_original_aspect_ratio=increase,crop=192:192:(iw-192)/2:(ih-192)/2"
    );
    assert_eq!(
        ffmpeg_thumb_vf("jpg", 96),
        "scale=96:96:force_original_aspect_ratio=decrease"
    );
    assert_eq!(
        ffmpeg_thumb_vf("webp", 128),
        "scale=128:128:force_original_aspect_ratio=decrease"
    );

    // 2. Versioned cache key differs from legacy v1 unversioned key and from the v2 square crop
    let sample_p = Path::new("/tmp/sample_clip.mp4");
    let v2_h = fnv1a64(format!("v2|{}|{}|{}|{}", sample_p.display(), 123, 456, 96).as_bytes());
    assert_ne!(
        thumb_cache_file(sample_p, 123, 456, 96).file_name().and_then(|s| s.to_str()),
        Some(format!("{v2_h:016x}.png").as_str()),
        "video filmstrips must not reuse square-cropped v2 cache files"
    );
    let legacy_h = fnv1a64(format!("{}|{}|{}|{}", sample_p.display(), 123, 456, 96).as_bytes());
    let v2_path = thumb_cache_file(sample_p, 123, 456, 96);
    assert_ne!(
        v2_path.file_name().and_then(|s| s.to_str()),
        Some(format!("{legacy_h:016x}.png").as_str()),
        "thumb_cache_file must use v2 version prefix to invalidate letterboxed thumbs"
    );

    // 3. End-to-end 16:9 synthetic video -> widescreen filmstrip spanning the icon cell
    let dir = PathBuf::from(format!("/tmp/thanksos-explorer-test-vthumb-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let vid = dir.join("wide16x9.mp4");
    let gen = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x2288ee:s=320x180:d=1.5",
            "-c:v",
            "mpeg4",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&vid)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if gen.map(|s| s.success()).unwrap_or(false) && vid.is_file() {
        let mut icons = ExplorerIcons::new("classic");
        // Grid cell at 200 %: Medium icons (96 px icon area) in a ~152 px wide cell.
        let strip_w = filmstrip::strip_width_for_cell(152, 96, 2.0);
        let pix = icons
            .load_thumb_sync(&vid, strip_w)
            .expect("16:9 video must decode into a widescreen filmstrip");
        let g = filmstrip::geometry_for_width(strip_w);
        assert_eq!((pix.w, pix.h), (strip_w, g.h), "full cell width, 16:9 height");
        assert!(pix.w > 96, "wider than the square icon box it used to be cramped into");
        assert!(pix.h <= 96, "fits the icon area above the label");

        let px_at = |x: u32, y: u32| -> (u8, u8, u8, u8) {
            let i = ((y * pix.w + x) * 4) as usize;
            (pix.rgba[i], pix.rgba[i + 1], pix.rgba[i + 2], pix.rgba[i + 3])
        };
        // The whole 16:9 frame is there: blue from bar to bar, top row to bottom row.
        for (x, y) in [(g.bar_w + 1, 1), (pix.w - g.bar_w - 2, 1), (pix.w / 2, pix.h / 2), (g.bar_w + 1, pix.h - 2)] {
            let p = px_at(x, y);
            assert!(p.2 > 160 && p.0 < 90 && p.3 == 255, "blue video frame expected at {x},{y}, got {p:?}");
        }
        // Narrow, crisp, opaque sprocket bars on the outer columns.
        assert_eq!(px_at(0, 0), (22, 24, 28, 255), "left filmstrip bar expected");
        assert_eq!(px_at(pix.w - 1, 0), (22, 24, 28, 255), "right filmstrip bar expected");

        // A second load comes from the disk/memory cache at the same landscape size.
        let again = icons.load_thumb_sync(&vid, strip_w).unwrap();
        assert_eq!((again.w, again.h), (pix.w, pix.h));
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_raster_thumbnails_decode_in_process_and_pdf_uses_safe_tmp() {
    let dir = test_dir("inproc-raster");
    let img = image::RgbaImage::from_pixel(160, 80, image::Rgba([20, 130, 220, 255]));
    let dyn_img = image::DynamicImage::ImageRgba8(img);

    for (fname, fmt) in [
        ("photo.jpg", image::ImageFormat::Jpeg),
        ("anim.gif", image::ImageFormat::Gif),
        ("pic.webp", image::ImageFormat::WebP),
        ("bitmap.bmp", image::ImageFormat::Bmp),
    ] {
        let p = dir.join(fname);
        dyn_img.save_with_format(&p, fmt).unwrap();
        let thumb = decode_media_thumb(&p, 96).expect(fname);
        assert!(thumb.w <= 96 && thumb.h <= 96 && thumb.w > thumb.h);
    }

    // Oversized PNG (> 4096px wide) also stays in-process without ffmpeg
    let wide_png = dir.join("wide.png");
    write_solid_png(&wide_png, 4200, 120, 40, 180, 90);
    let wide_thumb = decode_media_thumb(&wide_png, 96).expect("oversized PNG");
    assert!(wide_thumb.w <= 96 && wide_thumb.h <= 96);

    let safe_dir = paths::safe_tmp_dir("pdf-thumb");
    assert!(safe_dir.to_string_lossy().starts_with("/tmp/thanksos-pdf-thumb-"));
    assert!(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/icons.rs")).contains("\"-protocol_whitelist\", \"file\""));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_thumb_source_size_ok() {
    const MIB_64: u64 = 64 * 1024 * 1024;
    const GIB_8: u64 = 8 * 1024 * 1024 * 1024;
    const GIB_56: u64 = 56 * 1024 * 1024 * 1024;
    const GIB_120: u64 = 120 * 1024 * 1024 * 1024;

    // 0 bytes rejected for image/video/pdf
    assert!(!thumb_source_size_ok("png", 0));
    assert!(!thumb_source_size_ok("mkv", 0));
    assert!(!thumb_source_size_ok("mp4", 0));
    assert!(!thumb_source_size_ok("pdf", 0));

    // 64 MiB image accepted, 64 MiB + 1 rejected
    assert!(thumb_source_size_ok("jpg", MIB_64));
    assert!(!thumb_source_size_ok("jpg", MIB_64 + 1));

    // Large 4K remuxes (56 GiB, 120 GiB) accepted for video
    assert!(thumb_source_size_ok("mkv", GIB_56));
    assert!(thumb_source_size_ok("mp4", GIB_120));

    // 8 GiB PDF accepted, 8 GiB + 1 rejected
    assert!(thumb_source_size_ok("pdf", GIB_8));
    assert!(!thumb_source_size_ok("pdf", GIB_8 + 1));
}

#[test]
fn test_frame_is_mostly_dark_or_flat() {
    let make_solid = |r: u8, g: u8, b: u8| IconPixmap {
        w: 16,
        h: 16,
        rgba: [r, g, b, 255].repeat(256),
    };
    assert!(frame_is_mostly_dark_or_flat(&make_solid(0, 0, 0)));
    assert!(frame_is_mostly_dark_or_flat(&make_solid(8, 8, 8)));
    assert!(frame_is_mostly_dark_or_flat(&make_solid(120, 120, 120)));

    let mut contrast_rgba = Vec::with_capacity(16 * 16 * 4);
    for i in 0..(16 * 16) {
        let v = if i % 8 < 4 { 20 } else { 220 };
        contrast_rgba.extend_from_slice(&[v, v, v, 255]);
    }
    let normal = IconPixmap {
        w: 16,
        h: 16,
        rgba: contrast_rgba,
    };
    assert!(!frame_is_mostly_dark_or_flat(&normal));
}

#[test]
fn test_video_thumb_cache_key_bumped() {
    let p = Path::new("/tmp/movie.mkv");
    let new_key = thumb_cache_file(p, 1700000000, 123456, 96);
    let old_h = fnv1a64(format!("film4|{}|{}|{}|{}", p.to_string_lossy(), 1700000000, 123456, 96).as_bytes());
    let old_key = thumb_cache_dir().join(format!("{old_h:016x}.png"));
    assert_ne!(new_key, old_key);
}
