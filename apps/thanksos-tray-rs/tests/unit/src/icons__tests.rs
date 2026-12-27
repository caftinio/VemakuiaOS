// Tests moved from src/icons.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_system_glyphs_non_empty_and_retint() {
    let slots = [
        "symbol.ethernet",
        "symbol.volume-3",
        "symbol.keyboard",
        "symbol.date-time",
        "symbol.brightness",
        "symbol.battery",
        "thanksos:actioncenter",
        "symbol.app",
    ];
    for slot in slots {
        let dark = render_system_glyph(slot, 64, (255, 255, 255));
        let light = render_system_glyph(slot, 64, (0, 0, 0));
        assert_eq!((dark.w, dark.h), (64, 64));
        assert!(
            dark.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 128),
            "{slot} dark empty"
        );
        assert_ne!(dark.rgba, light.rgba, "{slot} did not re-tint");
    }
}

#[test]
fn test_save_rgba_png_valid_signature() {
    let dir = std::env::temp_dir().join(format!("thanksos-tray-png-{}", std::process::id()));
    let p = dir.join("test.png");
    let pm = render_system_glyph("thanksos:actioncenter", 32, (255, 255, 255));
    save_rgba_png(&p, &pm).unwrap();
    let bytes = fs::read(&p).unwrap();
    assert_eq!(&bytes[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut loader = IconLoader::new();
    let decoded = loader.load(&p.to_string_lossy(), 32).unwrap();
    assert_eq!((decoded.w, decoded.h), (32, 32));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_safe_filename() {
    assert_eq!(safe_filename("org.foo/bar baz"), "org.foo_bar_baz");
    assert_eq!(safe_filename(""), "_");
}
