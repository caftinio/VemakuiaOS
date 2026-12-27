// Tests moved from src/assets.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

#[test]
fn test_find_png_in_source_prefers_exact_and_larger_nearest() {
    let dir = env::temp_dir().join(format!(
        "thanksos-rust-lab-assets-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let set_dir = dir.join("Icons");
    let full = set_dir.join("png-full");
    fs::create_dir_all(&full).unwrap();

    let p24 = full.join("plane_24.png");
    let p48 = full.join("plane_48.png");
    fs::write(&p24, b"png").unwrap();
    fs::write(&p48, b"png").unwrap();

    let src = set_dir.join("plane");
    // Asking for 32 -> nearest larger is 48
    assert_eq!(find_png_in_source(&src, 32), Some(p48));
    // Asking for 24 -> exact 24
    assert_eq!(find_png_in_source(&src, 24), Some(p24));

    // Direct file path
    let direct = dir.join("custom.png");
    fs::write(&direct, b"png").unwrap();
    assert_eq!(find_png_in_source(&direct, 32), Some(direct));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_read_user_choices_valid_and_invalid() {
    let dir = env::temp_dir().join(format!(
        "thanksos-rust-lab-icons-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("icons.json");
    fs::write(
        &file,
        r#"{"format":1,"slots":{"osd.airplane-on":{"source":"/tmp/a.png","tint":false}}}"#,
    )
    .unwrap();
    let map = read_user_choices(&file);
    assert_eq!(
        map.get("osd.airplane-on"),
        Some(&SlotChoice {
            source: "/tmp/a.png".into(),
            tint: Some(false),
        })
    );

    // Wrong format -> empty
    fs::write(&file, r#"{"format":99,"slots":{}}"#).unwrap();
    assert!(read_user_choices(&file).is_empty());

    let _ = fs::remove_dir_all(&dir);
}
