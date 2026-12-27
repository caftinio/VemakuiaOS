// Tests moved from src/status_info.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::io::Cursor;

fn dims(bytes: &[u8]) -> Option<Dims> {
    header_dimensions(&mut Cursor::new(bytes))
}

/// Real files written by the encoders the app ships with.
#[test]
fn encoded_pictures_report_their_size() {
    use image::ImageFormat as F;
    let img = image::RgbImage::from_pixel(321, 123, image::Rgb([9, 80, 200]));
    for f in [F::Png, F::Jpeg, F::WebP, F::Gif, F::Bmp] {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img.clone()).write_to(&mut out, f).unwrap();
        let bytes = out.into_inner();
        assert_eq!(dims(&bytes), Some((321, 123)), "{f:?}");
        assert_eq!(dims(&bytes[..9.min(bytes.len())]), None, "cut {f:?}");
    }
}

#[test]
fn hand_made_headers() {
    // Lossy WebP.
    let mut v = b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a".to_vec();
    v.extend([0x80, 0x07 | 0x40, 0x38, 0x04]); // scaling bits are not part of the size
    assert_eq!(dims(&v), Some((1920, 1080)));
    // Extended WebP: 24-bit sizes minus one.
    let mut v = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
    v.extend([0xff, 0x0e, 0x00, 0x6f, 0x08, 0x00]);
    assert_eq!(dims(&v), Some((3840, 2160)));
    // BMP stored from the top, and the old 12-byte header.
    let mut v = b"BM".to_vec();
    v.extend([0; 12]);
    v.extend(40u32.to_le_bytes());
    v.extend(640i32.to_le_bytes());
    v.extend((-480i32).to_le_bytes());
    assert_eq!(dims(&v), Some((640, 480)));
    let mut v = b"BM".to_vec();
    v.extend([0; 12]);
    v.extend(12u32.to_le_bytes());
    v.extend([64, 0, 32, 0]);
    assert_eq!(dims(&v), Some((64, 32)));
    // Broken or foreign files.
    for bad in [&b""[..], b"BM", b"GIF89a", b"\xff\xd8", b"\xff\xd8\xff\xda\0\x02", b"plain text, no picture at all....."] {
        assert_eq!(dims(bad), None, "{bad:?}");
    }
}

/// The frame header can come after a large profile: it must be skipped, not read.
#[test]
fn jpeg_is_skipped_through_not_read() {
    struct Counting<R>(R, usize);
    impl<R: Read> Read for Counting<R> {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(b)?;
            self.1 += n;
            Ok(n)
        }
    }
    impl<R: Seek> Seek for Counting<R> {
        fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
            self.0.seek(p)
        }
    }
    let mut v = vec![0xff, 0xd8];
    for _ in 0..20 {
        v.extend([0xff, 0xe2, 0xff, 0xff]);
        v.extend(vec![0xc0; 65533]);
    }
    v.extend([0xff, 0xff, 0xc2, 0, 17, 8]); // a fill byte, then a progressive frame header
    v.extend(4000u16.to_be_bytes());
    v.extend(6000u16.to_be_bytes());
    let mut r = Counting(Cursor::new(v), 0);
    assert_eq!(header_dimensions(&mut r), Some((6000, 4000)));
    assert!(r.1 < 1024, "{} bytes read", r.1);
}

fn entry(name: &str, is_dir: bool, size: u64) -> DirEntryItem {
    DirEntryItem {
        name: name.into(),
        name_lower: name.to_lowercase(),
        path: PathBuf::from("/nonexistent").join(name),
        is_dir,
        is_symlink: false,
        is_appimage: false,
        is_archive: false,
        is_video: false,
        is_image: name.ends_with(".png"),
        size,
        mtime: 1_796_290_000,
        kind_label: if is_dir { "File folder" } else { "TXT File" }.into(),
        icon_name: String::new(),
        trash_orig: None,
        trash_info: None,
        archive_member: None,
    }
}

#[test]
fn status_text() {
    let _i18n_guard = crate::test_locale_guard("en");
    const MB: u64 = 1024 * 1024;
    let (pic, txt, dir) = (entry("a.png", false, 5 * MB), entry("b.txt", false, 3 * MB), entry("d", true, 4096));
    let mut vid = entry("clip.mp4", false, 842 * MB);
    vid.is_video = true;
    vid.kind_label = "MP4 Video".into();
    let size = fs_ops::fmt_size;
    let when = fs_ops::fmt_mtime(pic.mtime);
    let free = Some(896 * 1024 * MB);
    // Nothing selected: optional total size of folder files + free space, or just count where there is no drive.
    assert_eq!(segments(251, None, &[], free, None), ["251 items", "896 GB free"]);
    assert_eq!(
        segments(13, Some(2_587_717_795), &[], Some(742 * 1024 * MB), None),
        ["13 items", &size(2_587_717_795), "742 GB free"]
    );
    assert_eq!(segments(1, None, &[], None, None), ["1 item"]);
    // One file (image, text, video).
    let one = format!("1 item selected  {}", size(5 * MB));
    assert_eq!(segments(251, Some(8 * MB), &[&pic], free, Some(Some((3840, 2160)))), ["251 items", &one, "3840 × 2160", &when]);
    assert_eq!(segments(251, Some(8 * MB), &[&pic], free, None), ["251 items", &one, &when], "size still unknown");
    let one = format!("1 item selected  {}", size(3 * MB));
    assert_eq!(segments(251, Some(8 * MB), &[&txt], free, Some(None)), ["251 items", &one, "TXT File", &when]);
    let one_vid = format!("1 item selected  {}", size(842 * MB));
    assert_eq!(
        segments(13, Some(850 * MB), &[&vid], free, Some(None)),
        ["13 items", &one_vid, "MP4 Video", &when]
    );
    // One folder: no size, nothing is walked.
    let m = format!("Modified: {when}");
    assert_eq!(segments(251, None, &[&dir], free, Some(None)), ["251 items", "1 item selected", &m]);
    // Several: the files' sizes only.
    let sum = format!("3 items selected  {}", size(8 * MB));
    assert_eq!(segments(251, Some(8 * MB), &[&pic, &txt, &dir], free, Some(None)), ["251 items", &sum]);
    assert_eq!(segments(251, None, &[&dir, &dir], free, Some(None)), ["251 items", "2 items selected"]);
    // Unknown date.
    let undated = DirEntryItem { mtime: 0, ..dir.clone() };
    assert_eq!(segments(2, None, &[&undated], None, None), ["2 items", "1 item selected"]);
}

#[ignore = "locale pack cut"]
#[test]
fn status_text_localizes_items_count_uk_and_de() {
    assert_eq!(segments_for("uk", 251, None, &[], None, None), [i18n::format_items_count("uk", 251)]);
    assert_eq!(segments_for("uk", 251, None, &[], None, None)[0], "251 елементів");
    assert_eq!(segments_for("de", 251, None, &[], None, None), [i18n::format_items_count("de", 251)]);
    assert_eq!(segments_for("de", 251, None, &[], None, None)[0], "251 Elemente");

    let _uk_guard = crate::test_locale_guard("uk");
    assert_eq!(segments(17, None, &[], None, None), ["17 елементів"]);
}

#[test]
fn probe_answers_beside_the_window_thread() {
    let dir = std::env::temp_dir().join(format!("thanksos-status-info-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p.png");
    image::RgbImage::new(40, 30).save(&file).unwrap();
    let mut probe = StatusProbe::new();
    let mut wait = |ask: &mut dyn FnMut(&mut StatusProbe) -> bool| {
        let t = Instant::now();
        while !ask(&mut probe) {
            assert!(t.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(1));
            probe.poll();
        }
    };
    wait(&mut |p| p.free_space(&dir).is_some());
    let pic = DirEntryItem { path: file, ..entry("p.png", false, 1) };
    wait(&mut |p| p.dimensions(&pic) == Some(Some((40, 30))));
    let gone = entry("gone.png", false, 1);
    wait(&mut |p| p.dimensions(&gone) == Some(None));
    assert_eq!(probe.dimensions(&entry("b.txt", false, 1)), Some(None), "not asked at all");
    assert!(!probe.is_waiting());
    fs::remove_dir_all(&dir).unwrap();
}
