// Tests moved from src/glyphs.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn draw_doc_badge_icon_ukrainian_utf8_extension_never_panics() {
    let mut surf = ShmSurface::new_offscreen(128, 128);
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    // Cyrillic extensions > 4 bytes ("УКР" = 6 bytes, "ТЕКСТ" = 10 bytes) must not panic.
    for ext in ["УКР", "ТЕКСТ", "ЇЖАК", "ІЄЇҐ", "DOCX", "HTML5"] {
        draw_doc_badge_icon(&mut surf, &mut text, 8, 8, 64, ext, 2.0);
    }
}
