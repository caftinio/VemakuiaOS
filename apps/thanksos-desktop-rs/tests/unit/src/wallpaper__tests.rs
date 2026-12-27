// Tests moved from src/wallpaper.rs (module `tests`). Compiled only in test builds.
use super::*;

fn tmp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-desktop-wp-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn pixbuf_len_never_spans_the_unpadded_last_row() {
    // 3 rows of 5 RGB pixels with a 16-byte stride: 16 + 16 + 15 bytes, not 48.
    assert_eq!(pixbuf_data_len(16, 5, 3, 3), 47);
    assert_eq!(pixbuf_data_len(20, 5, 1, 4), 20);
    assert_eq!(pixbuf_data_len(16, 5, 0, 3), 0);
}

#[test]
fn palette_png_wallpaper_uses_its_real_colour() {
    let dir = tmp_dir("palette");
    let p = dir.join("pal.png");
    {
        let f = std::fs::File::create(&p).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), 4, 4);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_palette(vec![10u8, 200, 30]);
        enc.write_header().unwrap().write_image_data(&[0u8; 16]).unwrap();
    }
    for (w, h) in [(4, 4), (8, 6)] {
        let mut surf = ShmSurface::new_offscreen(w, h);
        let drawn = render_wallpaper_into_surface(&mut surf, "picture", p.to_str().unwrap(), "fill", (0, 0, 0));
        assert_eq!(drawn, Ok(true), "{w}x{h}");
        let px = &surf.pixels()[..4];
        assert_eq!((px[2], px[1], px[0]), (10, 200, 30), "{w}x{h}: BGRA of the palette colour");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn broken_wallpaper_files_never_panic() {
    let dir = tmp_dir("broken");
    let empty = dir.join("empty.png");
    std::fs::write(&empty, b"").unwrap();
    let trunc = dir.join("trunc.png");
    std::fs::write(&trunc, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0").unwrap();
    let missing = dir.join("missing.png");
    let mut surf = ShmSurface::new_offscreen(8, 8);
    for p in [&empty, &trunc, &missing, &dir] {
        let r = render_wallpaper_into_surface(&mut surf, "picture", p.to_str().unwrap(), "fit", (1, 2, 3));
        assert_ne!(r, Ok(true), "{}", p.display());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_rodrigues_hue_matrix_identity_and_luminance_preservation() {
    let id = HueMatrixQ14::from_degrees(0.0);
    assert_eq!(id.rotate_rgb(200, 80, 40), (200, 80, 40));
    let rot120 = HueMatrixQ14::from_degrees(120.0);
    let (r, g, b) = rot120.rotate_rgb(200, 50, 50);
    let sum_in = 200i32 + 50 + 50;
    let sum_out = r as i32 + g as i32 + b as i32;
    assert!((sum_in - sum_out).abs() <= 2);
    let rot73 = HueMatrixQ14::from_degrees(73.0);
    assert_eq!(rot73.rotate_rgb(128, 128, 128), (128, 128, 128));
}

/// A `w × h` BGRA buffer with `f(x, y) -> (r, g, b)`.
fn bgra(w: u32, h: u32, f: impl Fn(u32, u32) -> (u8, u8, u8)) -> Vec<u8> {
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (r, g, b) = f(x, y);
            v.extend_from_slice(&[b, g, r, 255]);
        }
    }
    v
}

#[test]
fn solid_colour_hue_cache_keeps_no_frame_copy_and_matches_the_full_path() {
    let (w, h) = (64u32, 40u32);
    let src = bgra(w, h, |_, _| (200, 60, 30));
    let solid = HueBboxCache::extract_from_bgra(&src, w, h).unwrap();
    assert_eq!(solid.heap_bytes(), 0, "a 4K solid colour used to keep 24.9 MB of RGB24");
    // The same pixels through the general RGB24 path must give identical bytes.
    let full = HueBboxCache {
        x0: 0,
        y0: 0,
        w,
        h,
        rgb24: src.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect(),
        solid: None,
    };
    for deg in [0.0, 2.0, 73.0, 180.0, 359.0] {
        let mut a = vec![0u8; src.len()];
        let mut b = vec![0u8; src.len()];
        solid.apply_hue_to_bgra(&mut a, w, deg);
        full.apply_hue_to_bgra(&mut b, w, deg);
        assert_eq!(a, b, "{deg}°");
    }
}

#[test]
fn picture_hue_cache_is_rgb24_of_the_bbox_only_and_identity_at_zero() {
    let (w, h) = (300u32, 270u32); // >= 256 rows: the banded 4-thread path runs too
    let src = bgra(w, h, |x, y| {
        if x < 10 || y < 5 { (0, 0, 0) } else { ((x * 3) as u8, (y * 5) as u8, (x ^ y) as u8 | 9) }
    });
    let hc = HueBboxCache::extract_from_bgra(&src, w, h).unwrap();
    assert_eq!((hc.x0, hc.y0, hc.w, hc.h), (10, 5, 290, 265));
    assert_eq!(hc.heap_bytes(), 290 * 265 * 3, "3 bytes per bbox pixel, not 4 per screen pixel");
    let mut out = vec![0u8; src.len()];
    for p in out.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
    hc.apply_hue_to_bgra(&mut out, w, 0.0);
    assert_eq!(out, src, "0° gives the wallpaper back bit for bit");
}

#[test]
fn test_bbox_extract_skips_black_margins() {
    let mut bgra = vec![0u8; 10 * 10 * 4];
    bgra[(4 * 10 + 3) * 4 + 2] = 200;
    bgra[(7 * 10 + 6) * 4] = 180;
    let hc = HueBboxCache::extract_from_bgra(&bgra, 10, 10).unwrap();
    assert_eq!((hc.x0, hc.y0, hc.w, hc.h), (3, 4, 4, 4));
}
