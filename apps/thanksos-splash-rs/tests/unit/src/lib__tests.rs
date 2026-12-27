// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_bootlogo::{Rgb, BACKGROUND, BLUE, YELLOW};
use std::collections::HashSet;
use std::io::Read;
use std::sync::atomic::{AtomicU32, Ordering};

fn bf(offset: u32, length: u32) -> FbBitfield {
    FbBitfield { offset, length, msb_right: 0 }
}

fn var(w: u32, h: u32, bpp: u32, r: (u32, u32), g: (u32, u32), b: (u32, u32), t: (u32, u32)) -> FbVarScreeninfo {
    FbVarScreeninfo {
        xres: w,
        yres: h,
        xres_virtual: w,
        yres_virtual: h * 2,
        bits_per_pixel: bpp,
        red: bf(r.0, r.1),
        green: bf(g.0, g.1),
        blue: bf(b.0, b.1),
        transp: bf(t.0, t.1),
        ..Default::default()
    }
}

fn fix(line_length: u32, smem_len: u32) -> FbFixScreeninfo {
    FbFixScreeninfo {
        type_: FB_TYPE_PACKED_PIXELS,
        visual: FB_VISUAL_TRUECOLOR,
        line_length,
        smem_len,
        ..Default::default()
    }
}

struct TempFb {
    path: PathBuf,
}

impl TempFb {
    fn new(len: usize, fillb: u8) -> (TempFb, File) {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "thanksos-splash-test-{}-{}.fb",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, vec![fillb; len]).unwrap();
        let f = OpenOptions::new().read(true).write(true).open(&path).unwrap();
        (TempFb { path }, f)
    }
    fn bytes(&self) -> Vec<u8> {
        let mut v = Vec::new();
        File::open(&self.path).unwrap().read_to_end(&mut v).unwrap();
        v
    }
}

impl Drop for TempFb {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn decode(px: &[u8], v: &FbVarScreeninfo) -> Rgb {
    let mut word = 0u32;
    for (i, b) in px.iter().enumerate() {
        word |= u32::from(*b) << (8 * i);
    }
    let get = |c: FbBitfield| {
        let raw = (word >> c.offset) & ((1u32 << c.length) - 1);
        (raw << (8 - c.length)) as u8
    };
    Rgb(get(v.red), get(v.green), get(v.blue))
}

/// Paints a fake mmap'd framebuffer (a temp file) and checks every visible pixel.
fn check_format(v: FbVarScreeninfo, pad: u32) {
    let bpp = v.bits_per_pixel / 8;
    let stride = v.xres * bpp + pad;
    let smem = stride * v.yres_virtual;
    let (fb, file) = TempFb::new(smem as usize, 0x5a);
    let (l, logo) = paint_file(&file, &v, &fix(stride, smem), &Options::default()).unwrap();
    drop(file);
    let mem = fb.bytes();
    let mut seen = HashSet::new();
    for y in 0..v.yres as usize {
        let row = l.offset + y * stride as usize;
        for x in 0..v.xres as usize {
            let p = &mem[row + x * bpp as usize..row + (x + 1) * bpp as usize];
            let want = logo.color_at(x as i64, y as i64, BACKGROUND);
            let got = decode(p, &v);
            if v.bits_per_pixel == 16 {
                // 5/6-bit channels: compare after the same truncation
                let t = |c: u8, n: u32| (c >> (8 - n)) << (8 - n);
                assert_eq!(got, Rgb(t(want.0, v.red.length), t(want.1, v.green.length), t(want.2, v.blue.length)));
            } else {
                assert_eq!(got, want, "({x},{y}) bpp {}", v.bits_per_pixel);
            }
            seen.insert(want);
        }
        // pitch padding untouched
        assert!(mem[row + (v.xres * bpp) as usize..row + stride as usize].iter().all(|&b| b == 0x5a));
    }
    assert_eq!(seen, HashSet::from([BACKGROUND, BLUE, YELLOW]));
    // the off-screen page (yoffset = 0 here, page 2 below) stays untouched
    let page2 = &mem[(stride * v.yres) as usize..];
    assert!(page2.iter().all(|&b| b == 0x5a));
}

#[test]
fn xrgb8888_efifb_simpledrm() {
    check_format(var(640, 360, 32, (16, 8), (8, 8), (0, 8), (24, 0)), 0);
}

#[test]
fn bgrx8888_with_pitch_padding() {
    check_format(var(320, 200, 32, (8, 8), (16, 8), (24, 8), (0, 0)), 64);
}

#[test]
fn rgbx8888() {
    check_format(var(320, 240, 32, (24, 8), (16, 8), (8, 8), (0, 0)), 0);
}

#[test]
fn rgb888_24bit_fallback() {
    check_format(var(333, 222, 24, (16, 8), (8, 8), (0, 8), (0, 0)), 3);
}

#[test]
fn rgb565_16bit_fallback() {
    check_format(var(320, 240, 16, (11, 5), (5, 6), (0, 5), (0, 0)), 0);
}

#[test]
fn panned_page_is_painted_at_its_offset() {
    let v = FbVarScreeninfo { yoffset: 100, ..var(200, 100, 32, (16, 8), (8, 8), (0, 8), (24, 0)) };
    let stride = 200 * 4;
    let smem = stride * 200;
    let (fb, file) = TempFb::new(smem as usize, 0x77);
    let (l, logo) = paint_file(&file, &v, &fix(stride, smem), &Options::default()).unwrap();
    drop(file);
    assert_eq!(l.offset, 100 * stride as usize);
    let mem = fb.bytes();
    assert!(mem[..l.offset].iter().all(|&b| b == 0x77), "page 0 untouched");
    let (cx, cy, _, col) = logo.cells()[4];
    let i = l.offset + cy as usize * stride as usize + cx as usize * 4;
    assert_eq!(decode(&mem[i..i + 4], &v), col);
}

#[test]
fn no_clear_leaves_background_pixels() {
    let v = var(400, 300, 32, (16, 8), (8, 8), (0, 8), (24, 0));
    let stride = 1600;
    let (fb, file) = TempFb::new((stride * 600) as usize, 0x33);
    let opts = Options { clear: false, scale: Some(2) };
    let (_, logo) = paint_file(&file, &v, &fix(stride, stride * 600), &opts).unwrap();
    drop(file);
    assert_eq!(logo.scale, 2);
    let mem = fb.bytes();
    for y in 0..300usize {
        for x in 0..400usize {
            let i = y * stride as usize + x * 4;
            match logo.color_at(x as i64, y as i64, BACKGROUND) {
                BACKGROUND => assert_eq!(&mem[i..i + 4], [0x33; 4]),
                c => assert_eq!(decode(&mem[i..i + 4], &v), c),
            }
        }
    }
}

#[test]
fn layout_refuses_what_it_cannot_paint() {
    let v = var(640, 480, 32, (16, 8), (8, 8), (0, 8), (24, 0));
    assert!(layout(&v, &FbFixScreeninfo { visual: 3, ..fix(2560, 2560 * 480) }).is_err(), "pseudocolor");
    assert!(layout(&v, &FbFixScreeninfo { type_: 1, ..fix(2560, 2560 * 480) }).is_err(), "planes");
    assert!(layout(&v, &fix(2000, 2560 * 480)).is_err(), "short line length");
    assert!(layout(&v, &fix(2560, 2560 * 100)).is_err(), "short memory");
    assert!(layout(&FbVarScreeninfo { bits_per_pixel: 8, ..v }, &fix(2560, 2560 * 480)).is_err(), "8 bpp channels overflow");
    let off = FbVarScreeninfo { yoffset: 481, ..v };
    assert!(layout(&off, &fix(2560, 2560 * 960)).is_err(), "panned past the virtual page");
    assert!(layout(&FbVarScreeninfo { yoffset: 480, ..v }, &fix(2560, 2560 * 480)).is_err(), "second page outside the memory");
    // a driver that reports no memory size is refused, never guessed
    assert!(layout(&v, &fix(2560, 0)).unwrap_err().to_string().contains("no framebuffer memory size"));
    assert!(layout(&FbVarScreeninfo { xres: 0, ..v }, &fix(2560, 2560 * 960)).is_err());
}

#[test]
fn panning_is_checked_against_the_virtual_page_and_the_scanline() {
    let v = var(640, 480, 32, (16, 8), (8, 8), (0, 8), (24, 0));
    let f = fix(2560, 2560 * 960);
    // second page of a double-buffered framebuffer: fine
    let l = layout(&FbVarScreeninfo { yoffset: 480, ..v }, &f).unwrap();
    assert_eq!(l.offset, 480 * 2560);
    // a horizontal pan that would run each row into the next scanline (fits the memory)
    let wide = FbVarScreeninfo { xoffset: 8, xres_virtual: 648, ..v };
    let e = layout(&wide, &f).unwrap_err().to_string();
    assert!(e.contains("crosses into the next scanline"), "{e}");
    // the same pan with a wider line is fine
    assert_eq!(layout(&wide, &fix(2592, 2592 * 960)).unwrap().offset, 32);
    // panning beyond the virtual width / height
    assert!(layout(&FbVarScreeninfo { xoffset: 1, ..v }, &f).is_err(), "xres_virtual == xres: no room to pan");
    assert!(layout(&FbVarScreeninfo { yoffset: 481, ..v }, &f).is_err());
    // values that would wrap 32-bit (and, multiplied, 64-bit) arithmetic
    for bad in [
        FbVarScreeninfo { yoffset: u32::MAX, ..v },
        FbVarScreeninfo { xoffset: u32::MAX, xres_virtual: u32::MAX, ..v },
        FbVarScreeninfo { xres: u32::MAX, xres_virtual: u32::MAX, ..v },
        FbVarScreeninfo { yres: u32::MAX, yres_virtual: u32::MAX, ..v },
    ] {
        assert!(layout(&bad, &fix(u32::MAX, u32::MAX)).is_err(), "{bad:?}");
    }
    assert!(layout(&v, &fix(u32::MAX, u32::MAX)).is_err(), "4 GiB rows do not fit in 4 GiB");
    assert!(layout(&v, &fix(2560, u32::MAX)).is_ok(), "more memory than needed is fine");
}

#[test]
fn mapping_writes_are_bounds_checked_volatile_copies() {
    let (fb, file) = TempFb::new(4096 + 3, 0);
    let mut m = Mapping::map(&file, 4096 + 3).unwrap();
    assert_eq!(m.len(), 4099);
    // unaligned start and length: byte edges + 8-byte words in the middle
    let src: Vec<u8> = (0..100u8).collect();
    m.write(5, &src).unwrap();
    m.write(4099 - 3, &[7, 8, 9]).unwrap();
    assert!(m.write(4097, &[1, 2, 3]).is_err(), "past the end");
    assert!(m.write(usize::MAX, &[1]).is_err(), "offset overflow");
    m.write(4099, &[]).unwrap();
    drop(m);
    drop(file);
    let mem = fb.bytes();
    assert_eq!(&mem[5..105], &src[..]);
    assert!(mem[..5].iter().all(|&b| b == 0) && mem[105..4096].iter().all(|&b| b == 0));
    assert_eq!(&mem[4096..], [7, 8, 9]);
    assert!(Mapping::map(&File::open(&fb.path).unwrap(), 0).is_err());
}

#[test]
fn device_names() {
    assert_eq!(device_path("fb0"), Some(PathBuf::from("/dev/fb0")));
    assert_eq!(device_path("fb12"), Some(PathBuf::from("/dev/fb12")));
    assert_eq!(device_path("/dev/fb1"), Some(PathBuf::from("/dev/fb1")));
    assert_eq!(device_path("fb"), None);
    assert_eq!(device_path("fbx"), None);
    assert_eq!(device_path("../fb0"), None);
    assert_eq!(device_path("/dev/../etc/x"), None);
}

#[test]
fn missing_device_is_a_clean_error() {
    let e = paint_device(Path::new("/nonexistent/fb9"), &Options::default()).unwrap_err();
    assert!(e.to_string().starts_with("open:"));
}
