// Tests moved from src/pictures.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn prepare_crops_scales_to_448_and_remembers_recent() {
    let tmp = std::env::temp_dir().join(format!(
        "thanksos-accounts-pic-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    let cache = tmp.join("cache");
    let recent = tmp.join("recent");
    fs::create_dir_all(&tmp).unwrap();

    // Create a non-square 120x80 source PNG
    let src = tmp.join("wide.png");
    let img = image::RgbaImage::from_fn(120, 80, |x, y| {
        image::Rgba([(x % 255) as u8, (y % 255) as u8, 200, 255])
    });
    img.save(&src).unwrap();

    let prepared = prepare_into(&src, "alice", &cache, &recent).expect("prepare ok");
    assert!(prepared.is_file());
    let decoded = image::open(&prepared).expect("decode prepared png");
    assert_eq!(decoded.width(), AVATAR_SIZE);
    assert_eq!(decoded.height(), AVATAR_SIZE);

    let recent_files: Vec<_> = fs::read_dir(&recent)
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("png"))
        .collect();
    assert_eq!(recent_files.len(), 1);

    // Invalid image file returns a clear error
    let bad = tmp.join("not-an-image.png");
    fs::write(&bad, b"hello world").unwrap();
    assert!(prepare_into(&bad, "alice", &cache, &recent).is_err());

    // Oversized input file is rejected BEFORE decoding (memory-bomb guard).
    let big = tmp.join("too-big.png");
    let f = fs::File::create(&big).unwrap();
    f.set_len(AVATAR_MAX_INPUT_BYTES + 1).unwrap();
    let err = prepare_into(&big, "alice", &cache, &recent).unwrap_err();
    assert!(err.contains("too large"), "{err}");

    // Crafted PNG header claiming 20000x20000 pixels is rejected before full decode.
    let mut bomb = vec![
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, // PNG signature
        0x00, 0x00, 0x00, 0x0d, // IHDR length = 13
        b'I', b'H', b'D', b'R',
    ];
    bomb.extend_from_slice(&20_000u32.to_be_bytes());
    bomb.extend_from_slice(&20_000u32.to_be_bytes());
    bomb.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    let bomb_path = tmp.join("bomb.png");
    fs::write(&bomb_path, &bomb).unwrap();
    assert!(prepare_into(&bomb_path, "alice", &cache, &recent).is_err());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn avatar_initials_handle_ukrainian_empty_and_odd_names() {
    assert_eq!(avatar_initials("Олена Петренко"), "ОП");
    assert_eq!(avatar_initials("ґанна"), "Ґ");
    assert_eq!(avatar_initials(""), "?");
    assert_eq!(avatar_initials("   \t "), "?");
    assert_eq!(avatar_initials("a b c d"), "AB");
    // German sharp s upper-cases to two letters; still no panic.
    assert_eq!(avatar_initials("ß"), "SS");
}

#[test]
fn blit_icon_circle_survives_corrupt_pixmaps_and_off_surface_targets() {
    let mut surf = ShmSurface::new_offscreen(40, 40);
    // Buffer far shorter than w*h*4 (corrupt / truncated cache entry).
    let short = IconPixmap { w: 64, h: 64, rgba: vec![255; 16] };
    blit_icon_circle(&mut surf, &short, 0, 0, 32, false);
    // Absurd dimensions whose byte count overflows usize.
    let huge = IconPixmap { w: u32::MAX, h: u32::MAX, rgba: Vec::new() };
    blit_icon_circle(&mut surf, &huge, 0, 0, 32, true);
    let ok = IconPixmap { w: 2, h: 2, rgba: [200, 200, 200, 255].repeat(4) };
    for (x, y, size) in [(-100, -100, 32), (39, 39, 32), (0, 0, 0), (0, 0, -5), (-1, -1, 1)] {
        blit_icon_circle(&mut surf, &ok, x, y, size, false);
    }
    blit_icon_circle(&mut surf, &ok, 4, 4, 32, false);
    assert!(surf.pixels().contains(&200));
}
