// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::collections::HashSet;

const SCREENS: [(u32, u32); 6] = [(1366, 768), (1920, 1080), (2560, 1440), (3840, 2160), (800, 600), (5120, 2880)];

#[test]
fn scale_is_integer_100_and_200_percent() {
    assert_eq!(auto_scale(1366, 768), 1);
    assert_eq!(auto_scale(1920, 1080), 1);
    assert_eq!(auto_scale(2560, 1440), 1);
    assert_eq!(auto_scale(3840, 2160), 2);
    assert_eq!(auto_scale(7680, 4320), 4);
    assert_eq!(auto_scale(640, 480), 1);
    assert_eq!(auto_scale(100_000, 100_000), MAX_SCALE);
}

#[test]
fn geometry_matches_the_desktop_formula_and_zooms_exactly() {
    let l1 = Logo::for_screen(1920, 1080);
    assert_eq!((l1.cell, l1.gap, l1.size), (28, 6, 96));
    assert_eq!((l1.x, l1.y), (912, 492));
    let l2 = Logo::for_screen(3840, 2160);
    assert_eq!((l2.cell, l2.gap, l2.size), (56, 12, 192));
    assert_eq!((l2.x, l2.y), (1824, 984));
    // the 200 % emblem is the 100 % one zoomed 2x, pixel for pixel
    for y in 0..192i64 {
        for x in 0..192i64 {
            assert_eq!(
                l2.at_origin().color_at(x, y, BACKGROUND),
                l1.at_origin().color_at(x / 2, y / 2, BACKGROUND)
            );
        }
    }
    // desktop: gap = size / 14, cell = (size - 2 gap) / 3
    assert_eq!(l1.gap, BASE_SIZE / 14);
    assert_eq!(l1.cell, (BASE_SIZE - 2 * l1.gap) / 3);
}

#[test]
fn placement_is_the_efi_stub_centring() {
    for (w, h) in SCREENS {
        let l = Logo::for_screen(w, h);
        assert_eq!(l.x, (i64::from(w) - i64::from(l.size)) / 2, "{w}x{h}");
        assert_eq!(l.y, (i64::from(h) - i64::from(l.size)) / 2, "{w}x{h}");
    }
}

fn frame(w: u32, h: u32) -> (Logo, Vec<Rgb>) {
    let l = Logo::for_screen(w, h);
    let raw = render_raw(w, h, &PixelFormat::XRGB8888, &l).unwrap();
    let px = raw.as_chunks::<4>().0.iter().map(|p| Rgb(p[2], p[1], p[0])).collect();
    (l, px)
}

#[test]
fn only_three_colours_no_antialiasing() {
    for (w, h) in SCREENS {
        let (_, px) = frame(w, h);
        let set: HashSet<Rgb> = px.iter().copied().collect();
        assert_eq!(set, HashSet::from([BACKGROUND, BLUE, YELLOW]), "{w}x{h}");
    }
}

#[test]
fn cells_are_exact_squares_with_90_degree_corners_on_a_3x3_grid() {
    for (w, h) in SCREENS {
        let (l, px) = frame(w, h);
        let at = |x: i64, y: i64| px[(y * i64::from(w) + x) as usize];
        let blue = px.iter().filter(|&&c| c == BLUE).count() as u64;
        let yellow = px.iter().filter(|&&c| c == YELLOW).count() as u64;
        let cell2 = u64::from(l.cell) * u64::from(l.cell);
        assert_eq!(blue, 8 * cell2, "{w}x{h}");
        assert_eq!(yellow, cell2, "{w}x{h}");
        for (i, (cx, cy, e, col)) in l.cells().into_iter().enumerate() {
            let e = i64::from(e);
            // grid pitch
            assert_eq!(cx - l.x, (i as i64 % 3) * i64::from(l.cell + l.gap));
            assert_eq!(cy - l.y, (i as i64 / 3) * i64::from(l.cell + l.gap));
            // the four corner pixels are the cell colour, their outward diagonal neighbours
            // are background: a sharp 90-degree corner, no rounding
            for (x, y, dx, dy) in [(cx, cy, -1, -1), (cx + e - 1, cy, 1, -1), (cx, cy + e - 1, -1, 1), (cx + e - 1, cy + e - 1, 1, 1)] {
                assert_eq!(at(x, y), col);
                assert_eq!(at(x + dx, y + dy), BACKGROUND);
                assert_eq!(at(x + dx, y), BACKGROUND);
                assert_eq!(at(x, y + dy), BACKGROUND);
            }
            // fully filled
            for y in cy..cy + e {
                for x in cx..cx + e {
                    assert_eq!(at(x, y), col);
                }
            }
        }
    }
}

#[test]
fn pixel_formats_pack_correctly() {
    let c = Rgb(0x12, 0x34, 0x56);
    assert_eq!(PixelFormat::XRGB8888.pixel_bytes(c).0, [0x56, 0x34, 0x12, 0x00]);
    assert_eq!(PixelFormat::BGRX8888.pixel_bytes(c).0, [0x00, 0x12, 0x34, 0x56]);
    assert_eq!(PixelFormat::RGBX8888.pixel_bytes(c).0, [0x00, 0x56, 0x34, 0x12]);
    assert_eq!(PixelFormat::XBGR8888.pixel_bytes(c).0, [0x12, 0x34, 0x56, 0x00]);
    let (b, n) = PixelFormat::RGB888.pixel_bytes(c);
    assert_eq!((&b[..n], n), (&[0x56, 0x34, 0x12][..], 3));
    // RGB565 of #38bdf8: r=7, g=47, b=31
    assert_eq!(PixelFormat::RGB565.pack(BLUE), (7 << 11) | (47 << 5) | 31);
    assert_eq!(PixelFormat::RGB565.pixel_bytes(BLUE).1, 2);
    for f in [PixelFormat::XRGB8888, PixelFormat::BGRX8888, PixelFormat::RGBX8888, PixelFormat::RGB888, PixelFormat::RGB565] {
        assert!(f.is_valid());
    }
    let pal = PixelFormat { bits_per_pixel: 4, ..PixelFormat::RGB565 };
    assert!(!pal.is_valid());
}

#[test]
fn paint_respects_pitch_padding_and_no_clear_mode() {
    let (w, h) = (300u32, 200u32);
    let stride = w as usize * 3 + 7;
    let mut buf = vec![0xAAu8; stride * h as usize];
    let l = Logo::for_screen(w, h);
    paint(&mut buf, w, h, stride, &PixelFormat::RGB888, &l, true).unwrap();
    for y in 0..h as usize {
        assert!(buf[y * stride + w as usize * 3..(y + 1) * stride].iter().all(|&b| b == 0xAA), "row {y} padding");
        for x in 0..w as usize {
            let p = &buf[y * stride + x * 3..y * stride + x * 3 + 3];
            let c = l.color_at(x as i64, y as i64, BACKGROUND);
            assert_eq!(p, [c.2, c.1, c.0]);
        }
    }
    // no-clear: only cell pixels change, background and gaps stay untouched
    let mut buf = vec![0x11u8; stride * h as usize];
    paint(&mut buf, w, h, stride, &PixelFormat::RGB888, &l, false).unwrap();
    for y in 0..h as usize {
        for x in 0..w as usize {
            let p = &buf[y * stride + x * 3..y * stride + x * 3 + 3];
            match l.color_at(x as i64, y as i64, BACKGROUND) {
                BACKGROUND => assert_eq!(p, [0x11, 0x11, 0x11]),
                c => assert_eq!(p, [c.2, c.1, c.0]),
            }
        }
    }
}

#[test]
fn paint_rejects_short_buffers_and_bad_formats() {
    let l = Logo::for_screen(64, 64);
    let mut small = vec![0u8; 10];
    assert!(matches!(
        paint(&mut small, 64, 64, 256, &PixelFormat::XRGB8888, &l, true),
        Err(PaintError::BufferTooSmall { .. })
    ));
    let mut buf = vec![0u8; 64 * 64 * 4];
    assert!(paint(&mut buf, 64, 64, 100, &PixelFormat::XRGB8888, &l, true).is_err(), "stride < row");
    let bad = PixelFormat { bits_per_pixel: 1, ..PixelFormat::XRGB8888 };
    assert_eq!(paint(&mut buf, 64, 64, 256, &bad, &l, true), Err(PaintError::UnsupportedFormat(1)));
}

#[test]
fn checked_sizes_never_wrap() {
    let fmt = PixelFormat::XRGB8888;
    let logo = Logo::for_screen(64, 64);
    // a stride * height that wraps (or a row wider than the address space) is refused
    assert_eq!(span_bytes(usize::MAX / 2, 3, 16), None);
    assert_eq!(span_bytes(8, 2, 16), None, "stride shorter than a row");
    assert_eq!(span_bytes(256, 1, 256), Some(256));
    assert_eq!(span_bytes(256, 0, 256), Some(0));
    let mut buf = vec![0u8; 64];
    assert!(paint(&mut buf, 16, 4, usize::MAX / 2, &fmt, &logo, true).is_err());
    assert_eq!(render_raw(u32::MAX, u32::MAX, &fmt, &logo), Err(PaintError::TooLarge), "refused before allocating");
    // rows: full rows when clearing, only the cells otherwise, nothing outside the emblem
    let l = Logo::with_scale(200, 100, 1);
    let rows = Rows::new(200, 100, &fmt, &l, false).unwrap();
    assert_eq!(rows.row_bytes(), 800);
    assert!(rows.row(0).1.is_empty());
    let (_, spans) = rows.row(l.y as u32);
    assert_eq!(spans.len(), 3);
    assert!(spans.iter().all(|&(a, b)| a < b && b <= 800 && a % 4 == 0 && b % 4 == 0));
    let full = Rows::new(200, 100, &fmt, &l, true).unwrap();
    assert_eq!(full.row(0).1, [(0, 800)]);
    assert!(full.row(100).1.is_empty(), "past the last row");
}

#[test]
fn tiny_screen_clips_instead_of_failing() {
    let l = Logo::for_screen(50, 40);
    assert!(l.x < 0 && l.y < 0);
    let raw = render_raw(50, 40, &PixelFormat::XRGB8888, &l).unwrap();
    assert_eq!(raw.len(), 50 * 40 * 4);
}

#[test]
fn bmp_header_and_pixels_are_valid() {
    for (w, h) in SCREENS {
        let l = Logo::for_screen(w, h);
        let b = render_bmp(&l);
        let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let u16_at = |o: usize| u16::from_le_bytes(b[o..o + 2].try_into().unwrap());
        assert_eq!(&b[..2], b"BM");
        assert_eq!(u32_at(2) as usize, b.len());
        assert_eq!(u32_at(10), 54);
        assert_eq!(u32_at(14), 40);
        assert_eq!(u32_at(18), l.size);
        assert_eq!(u32_at(22) as i32, l.size as i32);
        assert_eq!(u16_at(26), 1);
        assert_eq!(u16_at(28), 24);
        assert_eq!(u32_at(30), 0);
        let row = (l.size as usize * 3).div_ceil(4) * 4;
        assert_eq!(u32_at(34) as usize, row * l.size as usize);
        // decode (bottom-up) and compare with the geometry
        for y in 0..l.size as usize {
            let src = 54 + (l.size as usize - 1 - y) * row;
            for x in 0..l.size as usize {
                let p = &b[src + x * 3..src + x * 3 + 3];
                let c = l.at_origin().color_at(x as i64, y as i64, BACKGROUND);
                assert_eq!(p, [c.2, c.1, c.0]);
            }
        }
        // stub-centred bitmap pixels == painter pixels
        let (_, px) = frame(w, h);
        let ox = (i64::from(w) - i64::from(l.size)) / 2;
        let oy = (i64::from(h) - i64::from(l.size)) / 2;
        for y in 0..l.size as i64 {
            for x in 0..l.size as i64 {
                let (sx, sy) = (ox + x, oy + y);
                if sx >= 0 && sy >= 0 && sx < i64::from(w) && sy < i64::from(h) {
                    let src = 54 + (l.size as usize - 1 - y as usize) * row + x as usize * 3;
                    let c = px[(sy * i64::from(w) + sx) as usize];
                    assert_eq!(&b[src..src + 3], [c.2, c.1, c.0]);
                }
            }
        }
    }
}

#[test]
fn modes_parse() {
    assert_eq!(parse_mode("3840x2160"), Some((3840, 2160)));
    assert_eq!(parse_mode("1920,1080\n"), Some((1920, 1080)));
    assert_eq!(parse_mode("0x10"), None);
    assert_eq!(parse_mode("abc"), None);
}

#[cfg(feature = "png")]
#[test]
fn png_round_trips() {
    let (w, h) = (640u32, 360u32);
    let l = Logo::for_screen(w, h);
    let data = render_png(w, h, &l).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(data));
    let mut r = dec.read_info().unwrap();
    let mut out = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut out).unwrap();
    assert_eq!((info.width, info.height), (w, h));
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 3) as usize;
            let c = l.color_at(i64::from(x), i64::from(y), BACKGROUND);
            assert_eq!(&out[i..i + 3], [c.0, c.1, c.2]);
        }
    }
}
