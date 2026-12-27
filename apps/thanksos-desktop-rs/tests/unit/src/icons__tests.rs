// Tests moved from src/icons.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::os::unix::fs::symlink;

fn solid_pixmap(w: u32, h: u32, r: u8, g: u8, b: u8) -> IconPixmap {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        rgba.extend_from_slice(&[r, g, b, 255]);
    }
    IconPixmap { w, h, rgba }
}

#[test]
fn test_compose_folder_preview_produces_peeking_pixels() {
    let base = synthesize_folder_base(96);
    let pics = vec![
        solid_pixmap(64, 64, 24, 140, 240),
        solid_pixmap(64, 64, 235, 75, 45),
    ];

    let classic = compose_folder_preview(&base, &pics, "classic");
    let esports = compose_folder_preview(&base, &pics, "esports");
    assert_eq!((classic.w, classic.h), (96, 96));
    assert_eq!((esports.w, esports.h), (96, 96));
    assert_ne!(classic.rgba, base.rgba, "folder preview must differ from plain folder");
    assert_ne!(esports.rgba, base.rgba, "esports folder preview must differ from plain folder");
    assert_ne!(classic.rgba, esports.rgba, "classic rounded vs esports chamfered must differ");

    // Front-most card (pics[0] = blue) should be visible inside the folder face
    let cx = (classic.w as usize) / 2 - 4;
    let cy = (classic.h as usize) * 62 / 100;
    let idx = (cy * classic.w as usize + cx) * 4;
    assert!(
        classic.rgba[idx + 2] > 180 && classic.rgba[idx] < 80,
        "expected blue peeking cover thumbnail at ({cx},{cy}), got rgba=({},{},{},{})",
        classic.rgba[idx],
        classic.rgba[idx + 1],
        classic.rgba[idx + 2],
        classic.rgba[idx + 3]
    );
}

#[test]
fn test_wide_image_thumb_box_fits_without_cropping() {
    // 200% desktop: 152 px cell, 96 px icons -> 140x96 preview box.
    let (bw, bh) = image_thumb_box(152, 96);
    assert_eq!((bw, bh), (140, 96));
    let (fw, fh) = fit_into_box(1920, 1080, bw, bh);
    assert_eq!((fw, fh), (140, 79), "16:9 fills the width");
    assert_eq!(fit_into_box(1080, 1920, bw, bh), (54, 96), "9:16 keeps full height");
    assert_eq!(fit_into_box(512, 512, bw, bh), (96, 96), "1:1 stays square");
    // 140x79 vs the old 96x54 stamp: more than double the area.
    assert!(fw * fh > 2 * 96 * 54);
    // Never narrower than the square icon, even in a cramped cell.
    assert_eq!(image_thumb_box(80, 96), (96, 96));
    assert_eq!(fit_into_box(0, 10, 140, 96), (1, 1));
}

#[test]
fn test_image_thumb_cache_key_includes_box_and_skips_old_square_cache() {
    let p = Path::new("/tmp/nonexistent-shot.jpg");
    let a = image_thumb_cache_path(p, 140, 96);
    assert_ne!(a, image_thumb_cache_path(p, 96, 96));
    assert_ne!(a, thumb_cache_path(p, 96));
    let name = a.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with("img2_") && name.ends_with("_140x96.png"), "{name}");
}

#[test]
fn test_png_image_thumb_decodes_to_wide_box_with_exact_aspect() {
    let base = std::env::temp_dir().join(format!(
        "thanksos-desktop-img-thumb-{}-{}",
        std::process::id(),
        TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    for (name, sw, sh, want) in [
        ("wide.png", 320u32, 180u32, (140u32, 79u32)),
        ("tall.png", 180, 320, (54, 96)),
        ("square.png", 200, 200, (96, 96)),
    ] {
        let p = base.join(name);
        let rgba: Vec<u8> = (0..sw * sh).flat_map(|_| [20u8, 40, 200, 255]).collect();
        assert!(write_rgba_png(&p, sw, sh, &rgba));
        let (w, h, px) = decode_image_thumb_box(&p, "png", 140, 96).expect("decode");
        assert_eq!((w, h), want, "{name}");
        assert_eq!(px.len(), (w * h * 4) as usize);
        // Uniform color survives the area resample (no cropping, no edge darkening).
        assert_eq!(&px[..4], &[20, 40, 200, 255]);
        assert_eq!(&px[px.len() - 4..], &[20, 40, 200, 255]);
    }
    assert!(load_image_thumb(&base.join("missing.svg"), 140, 96).is_none(), "vector stays an icon");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_image_thumb_frame_is_drawn_outside_the_picture() {
    let mut surf = ShmSurface::new_offscreen(40, 30);
    let black = IconPixmap { w: 20, h: 10, rgba: [0u8, 0, 0, 255].repeat(200) };
    blit_image_thumb_framed(&mut surf, 10, 10, &black, 255);
    let px = |s: &ShmSurface, x: usize, y: usize| {
        let o = (y * s.width() as usize + x) * 4;
        s.pixels()[o..o + 3].to_vec()
    };
    assert_eq!(px(&surf, 15, 15), vec![0, 0, 0], "picture pixels untouched");
    let edge = px(&surf, 9, 15);
    assert!(edge.iter().all(|&c| c >= 40), "hairline lightens the left edge: {edge:?}");
    assert_eq!(px(&surf, 15, 9), px(&surf, 15, 20), "top and bottom hairlines match");
    assert_eq!(px(&surf, 5, 5), vec![0, 0, 0], "nothing outside the frame");
}

#[test]
fn test_video_strip_cache_key_tracks_strip_width() {
    let p = Path::new("/tmp/nonexistent-clip.mp4");
    let a = video_thumb_cache_path(p, 146);
    let b = video_thumb_cache_path(p, 70);
    assert_ne!(a, b);
    let name = a.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with("vid4_"), "older cache must never be reused: {name}");
    assert!(name.ends_with("_146.png"));
}

#[test]
fn test_scan_folder_media_paths_priorities_and_fallbacks() {
    let base = std::env::temp_dir().join(format!(
        "thanksos-desktop-scan-test-{}-{}",
        std::process::id(),
        TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&base);

    // 1. Cover prioritized first, regular images next, hidden & symlink skipped
    let photos = base.join("Photos");
    fs::create_dir_all(&photos).unwrap();
    let target_outside = base.join("outside.png");
    fs::write(&target_outside, b"png").unwrap();
    fs::write(photos.join("alpha.jpg"), b"img1").unwrap();
    fs::write(photos.join("cover.png"), b"cov").unwrap();
    fs::write(photos.join("beta.webp"), b"img2").unwrap();
    fs::write(photos.join(".hidden.png"), b"hid").unwrap();
    let _ = symlink(&target_outside, photos.join("linked.png"));

    let found = scan_folder_media_paths(&photos, 3);
    assert_eq!(found.len(), 3);
    assert!(found[0].ends_with("cover.png"), "cover image must be first: {found:?}");
    assert!(
        found.iter().all(|p| !p.to_string_lossy().contains(".hidden") && !p.to_string_lossy().contains("linked")),
        "hidden files and symlinks must be skipped: {found:?}"
    );

    // 2. Video fallback picks largest non-sample video when no images exist
    let vids = base.join("Videos");
    fs::create_dir_all(&vids).unwrap();
    fs::write(vids.join("small.mov"), vec![0u8; 32]).unwrap();
    fs::write(vids.join("main_clip.mp4"), vec![0u8; 256]).unwrap();
    fs::write(vids.join("sample_huge.mkv"), vec![0u8; 1024]).unwrap();

    let vfound = scan_folder_media_paths(&vids, 3);
    assert_eq!(vfound.len(), 1);
    assert!(vfound[0].ends_with("main_clip.mp4"), "expected largest non-sample video: {vfound:?}");

    // 3. 1-level subfolder fallback when root has no direct media
    let nested = base.join("Album");
    let sub = nested.join("Disc1");
    fs::create_dir_all(&sub).unwrap();
    fs::write(nested.join("notes.txt"), b"text").unwrap();
    fs::write(sub.join("poster.png"), b"poster").unwrap();

    let nfound = scan_folder_media_paths(&nested, 3);
    assert_eq!(nfound.len(), 1);
    assert!(nfound[0].ends_with("poster.png"), "expected subfolder fallback image: {nfound:?}");

    // 4. Empty folder returns empty
    let empty = base.join("Empty");
    fs::create_dir_all(&empty).unwrap();
    assert!(scan_folder_media_paths(&empty, 3).is_empty());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_video_and_folder_cache_paths_use_versioned_prefixes() {
    let p = Path::new("/tmp/thanksos_clip.mov");
    let vp = video_thumb_cache_path(p, 96);
    let vname = vp.file_name().unwrap().to_string_lossy();
    assert!(vname.starts_with("vid4_") && vname.ends_with("_96.png"), "got {vname}");

    let (fp, _mt) = folder_preview_cache_path(Path::new("/tmp/thanksos_dir"), "esports", 96);
    let fname = fp.file_name().unwrap().to_string_lossy();
    assert!(
        fname.starts_with("folder_v1_") && fname.ends_with("_esports_96.png"),
        "got {fname}"
    );
}

#[test]
fn test_folder_preview_and_video_filmstrip_jobs_end_to_end() {
    let base = std::env::temp_dir().join(format!(
        "thanksos-desktop-e2e-thumbs-{}-{}",
        std::process::id(),
        TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&base);
    let photos = base.join("Photos");
    let empty = base.join("EmptyDir");
    fs::create_dir_all(&photos).unwrap();
    fs::create_dir_all(&empty).unwrap();

    // Write a real blue PNG into `Photos/cover.png`
    let blue = solid_pixmap(64, 64, 24, 140, 240);
    assert!(write_rgba_png(&photos.join("cover.png"), blue.w, blue.h, &blue.rgba));

    // 1. Folder job produces composited peeking preview PNG and bumps generation
    let out_folder = base.join("folder_v1_out.png");
    let gen_before = video_thumb_generation();
    PENDING_THUMB_JOBS.fetch_add(1, Ordering::Relaxed);
    run_thumb_job(ThumbJob::Folder {
        dir: photos.clone(),
        dir_mtime: 123,
        out_path: out_folder.clone(),
        folder_style: "classic".into(),
        target_px: 96,
        base_pack: None,
    });
    assert!(out_folder.is_file(), "folder preview PNG must be written");
    assert!(video_thumb_generation() > gen_before, "VIDEO_THUMB_GEN must increment");
    let decoded = icon_loader::decode_icon_file(&out_folder, 96).expect("decode folder preview");
    assert_eq!((decoded.w, decoded.h), (96, 96));
    let cx = (decoded.w as usize) / 2 - 4;
    let cy = (decoded.h as usize) * 62 / 100;
    let idx = (cy * decoded.w as usize + cx) * 4;
    assert!(
        decoded.rgba[idx + 2] > 180 && decoded.rgba[idx] < 80,
        "expected blue peeking cover on folder preview, got rgba=({},{},{},{})",
        decoded.rgba[idx],
        decoded.rgba[idx + 1],
        decoded.rgba[idx + 2],
        decoded.rgba[idx + 3]
    );

    // 2. Empty folder job marks EMPTY_FOLDER_CACHE without creating a PNG
    let out_empty = base.join("folder_v1_empty.png");
    PENDING_THUMB_JOBS.fetch_add(1, Ordering::Relaxed);
    run_thumb_job(ThumbJob::Folder {
        dir: empty.clone(),
        dir_mtime: 456,
        out_path: out_empty.clone(),
        folder_style: "classic".into(),
        target_px: 96,
        base_pack: None,
    });
    assert!(!out_empty.is_file());
    assert!(is_known_empty_folder(&empty, 456));

    // 3. Widescreen filmstrip video job (when ffmpeg exists)
    let vid = base.join("clip.mov");
    let mk_vid = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x28b45a:s=320x180:d=1",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&vid)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if mk_vid && vid.is_file() {
        let out_vid = base.join("vid3_out.png");
        let vgen_before = video_thumb_generation();
        PENDING_THUMB_JOBS.fetch_add(1, Ordering::Relaxed);
        run_thumb_job(ThumbJob::Video {
            src: vid.clone(),
            out_path: out_vid.clone(),
            strip_w: 146,
        });
        assert!(out_vid.is_file(), "video filmstrip PNG must be written");
        assert!(video_thumb_generation() > vgen_before, "VIDEO_THUMB_GEN must increment");
        let vpix = icon_loader::decode_png_bytes_native(&fs::read(&out_vid).unwrap()).expect("decode video thumb");
        // Widescreen strip: the full requested width, 16:9 frame between narrow bars.
        let g = filmstrip::geometry_for_width(146);
        assert_eq!((vpix.w, vpix.h), (146, g.h));
        assert!(vpix.w > vpix.h, "video preview must be landscape, not a square crop");
        let w = vpix.w as usize;
        let px = |x: usize, y: usize| {
            let o = (y * w + x) * 4;
            (vpix.rgba[o], vpix.rgba[o + 1], vpix.rgba[o + 2], vpix.rgba[o + 3])
        };
        // Outer columns are dark opaque filmstrip bars.
        assert_eq!(px(0, 0), (22, 24, 28, 255));
        assert_eq!(px(w - 1, 0), (22, 24, 28, 255));
        // The green 16:9 frame spans from bar to bar and top to bottom (nothing cropped away).
        let gw = g.bar_w as usize;
        for (x, y) in [(gw + 1, 1), (w - gw - 2, 1), (w / 2, g.h as usize / 2), (gw + 1, g.h as usize - 2)] {
            let (r, gg, _, a) = px(x, y);
            assert!(gg > 140 && r < 80 && a == 255, "expected green frame at {x},{y}, got {:?}", px(x, y));
        }
    }

    let _ = fs::remove_dir_all(&base);
}
