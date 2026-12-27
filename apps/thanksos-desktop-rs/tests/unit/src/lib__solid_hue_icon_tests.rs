// Tests moved from src/lib.rs (module `solid_hue_icon_tests`). Compiled only in test builds.
use super::*;

const W: u32 = 96;
const H: u32 = 64;

fn px(s: &ShmSurface, x: u32, y: u32) -> (u8, u8, u8) {
    let o = ((y * W + x) * 4) as usize;
    let d = s.pixels();
    (d[o + 2], d[o + 1], d[o])
}

/// Stand-in for `draw_desktop_overlay` with icons shown: bright icon + label pixels.
fn draw_fake_icons(s: &mut ShmSurface) {
    let d = s.pixels_mut();
    for y in 8..40u32 {
        for x in 8..40u32 {
            let o = ((y * W + x) * 4) as usize;
            d[o..o + 4].copy_from_slice(&[0x20, 0xc0, 0xf0, 0xff]);
        }
    }
    for x in 50..90u32 {
        let o = ((50 * W + x) * 4) as usize;
        d[o..o + 4].copy_from_slice(&[0xff, 0xff, 0xff, 0xff]);
    }
}

fn assert_uniform(s: &ShmSurface, want: (u8, u8, u8), why: &str) {
    for y in 0..H {
        for x in 0..W {
            assert_eq!(px(s, x, y), want, "{why}: icon pixel left at {x},{y}");
        }
    }
}

#[test]
fn hiding_icons_on_a_solid_hue_shift_desktop_leaves_only_the_background() {
    // The live config: Solid colour, live "off", leftover `wallpaper_hue_shift: "fast"`.
    assert_eq!(LiveScene::parse("off", "fast"), LiveScene::HueShift);
    for bg in [(0u8, 0u8, 0u8), (0x11, 0x22, 0x33)] {
        let mut s = ShmSurface::new_offscreen(W, H);
        assert!(!render_wallpaper_into_surface(&mut s, "color", "", "fill", bg).unwrap());
        // Frame 1, icons shown: wallpaper, then the overlay on top.
        let mut hc = hue_cache_from_clean_surface(&s, "color", bg, W, H);
        paint_hue_frame(&mut s, hc.as_ref().unwrap(), bg, W, H, 0.0);
        draw_fake_icons(&mut s);
        assert_ne!(px(&s, 10, 10), bg);
        // Every later rebuild of the cache happens while icons are on screen: it must
        // still come from the colour, never from those pixels.
        hc = clean_hue_cache(&mut s, "color", "", "fill", bg, W, H);
        let hc = hc.expect("solid colour always gives a cache, black too");
        assert_eq!(hc.heap_bytes(), 0, "built from the colour, no pixels kept");
        // The user hides the icons (show_icons = false): hue ticks draw no overlay.
        assert_uniform(
            &{
                let mut f = ShmSurface::new_offscreen(W, H);
                f.pixels_mut().copy_from_slice(s.pixels());
                paint_hue_frame(&mut f, &hc, bg, W, H, 0.0);
                f
            },
            bg,
            "0 degrees",
        );
        for deg in [15.0, 90.0, 180.0, 300.0] {
            paint_hue_frame(&mut s, &hc, bg, W, H, deg);
            let want = px(&s, 0, 0);
            assert_uniform(&s, want, &format!("{deg} degrees"));
            if bg == (0, 0, 0) {
                assert_eq!(want, bg);
            }
        }
    }
}

#[test]
fn the_old_scrape_from_an_icon_surface_would_stamp_the_icons_back() {
    // Documents the bug the clean cache fixes: extracting from the on-screen pixels.
    let bg = (0u8, 0u8, 0u8);
    let mut s = ShmSurface::new_offscreen(W, H);
    s.clear(bg);
    draw_fake_icons(&mut s);
    let scraped = HueBboxCache::extract_from_bgra(s.pixels(), W, H).unwrap();
    s.clear(bg);
    paint_hue_frame(&mut s, &scraped, bg, W, H, 0.0);
    assert_ne!(px(&s, 10, 10), bg, "scraped cache paints the hidden icons again");
    let clean = clean_hue_cache(&mut s, "color", "", "fill", bg, W, H).unwrap();
    paint_hue_frame(&mut s, &clean, bg, W, H, 0.0);
    assert_uniform(&s, bg, "clean cache");
}
