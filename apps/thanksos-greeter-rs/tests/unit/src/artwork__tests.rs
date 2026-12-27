// Tests moved from src/artwork.rs (module `tests`). Compiled only in test builds.
use super::*;

/// Longest run of identical RGB pixels along row `y` between `x0..x1`.
fn longest_run(img: &RgbImage, y: u32, x0: u32, x1: u32) -> u32 {
    let px = |x: u32| {
        let o = ((y * img.w + x) * 3) as usize;
        [img.data[o], img.data[o + 1], img.data[o + 2]]
    };
    let (mut best, mut run) = (1, 1);
    for x in x0 + 1..x1 {
        run = if px(x) == px(x - 1) { run + 1 } else { 1 };
        best = best.max(run);
    }
    best
}

#[test]
fn native_default_picture_gradient_is_dithered_not_banded() {
    let pic = RgbImage::default_picture(3840, 2160);
    assert_eq!((pic.w, pic.h), (3840, 2160));
    assert_eq!(pic.data.len(), 3840 * 2160 * 3);
    // Beam-free, glow-free strip at the bottom right: the ramp changes < 1 level per ~100 px
    // there, so without dither the runs of one colour are ~100 px long.
    let run = longest_run(&pic, 2100, 3000, 3800);
    assert!(run <= 16, "gradient banded: {run} identical pixels in a row");
}

#[test]
fn upscaled_ramp_is_dithered_and_one_to_one_blit_is_exact() {
    // 2-pixel wide ramp 10 -> 11 stretched across 800 px must mix both levels, not step once.
    let ramp = RgbImage { w: 2, h: 1, data: vec![10, 10, 10, 11, 11, 11] };
    let mut surf = ShmSurface::new_offscreen(800, 1);
    ramp.blit_band_bgra(&mut surf, 800, 1, 0, 1, 0, 1);
    let row = surf.pixels_mut();
    let mid: Vec<u8> = (200..600).map(|x| row[x * 4]).collect();
    assert!(mid.contains(&10) && mid.contains(&11));
    assert!(mid.windows(2).filter(|w| w[0] != w[1]).count() > 40, "no dither mixing");

    // Native-size blit leaves every byte untouched.
    let pic = RgbImage::default_picture(64, 36);
    let mut surf = ShmSurface::new_offscreen(64, 36);
    pic.blit_band_bgra(&mut surf, 64, 36, 0, 36, 0, 36);
    let out = surf.pixels_mut();
    for i in 0..64 * 36 {
        assert_eq!([out[i * 4 + 2], out[i * 4 + 1], out[i * 4]], pic.data[i * 3..i * 3 + 3]);
    }
}

#[test]
fn resize_area_averages_every_source_pixel() {
    let mut img = RgbImage::solid(8, 8, (0, 0, 0));
    // One bright pixel in a 4x4 block must survive point sampling's blind spots.
    let o = (3 * 8 + 3) * 3;
    img.data[o..o + 3].copy_from_slice(&[160, 160, 160]);
    let small = img.resize_area(2, 2);
    assert_eq!(small.data[0], 10);
    assert_eq!(small.data[3], 0);
}

#[test]
#[ignore = "timing probe: cargo test --release -p thanksos-greeter-rs time_native -- --ignored --nocapture"]
fn time_native_default_picture() {
    let t = std::time::Instant::now();
    let pic = RgbImage::default_picture(3840, 2160);
    let t_pic = t.elapsed();
    let t = std::time::Instant::now();
    let _ = pic.acrylic_blur(3840, 2160, 120.0);
    let t_acr = t.elapsed();
    let t = std::time::Instant::now();
    let _ = RgbImage::default_picture(384, 216);
    let t_old = t.elapsed();
    eprintln!("default_picture 3840x2160: {t_pic:?}, acrylic_blur: {t_acr:?}, old 384x216: {t_old:?}");
}
