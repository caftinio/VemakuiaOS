// Tests moved from src/ui.rs (module `manual_qa_regressions`). Compiled only in test builds.
use super::*;

// Keysyms of the physical "d" key on a `us,ua` keymap: [g1 lower, g1 upper, g2 lower, g2 upper].
const D_KEY: [u32; 4] = [0x64, 0x44, 0x06d7, 0x06f7];
const GROUP2: u16 = 1 << 13;
const SHIFT: u16 = 1;
const LOCK: u16 = 2;

#[test]
fn ukrainian_group_types_cyrillic_not_latin() {
    assert_eq!(decode_key_char(&D_KEY, 0), Some('d'));
    assert_eq!(decode_key_char(&D_KEY, GROUP2), Some('в'));
    assert_eq!(decode_key_char(&D_KEY, GROUP2 | SHIFT), Some('В'));
    assert_eq!(decode_key_char(&D_KEY, GROUP2 | LOCK), Some('В'));
    assert_eq!(decode_key_char(&D_KEY, GROUP2 | LOCK | SHIFT), Some('в'));
    assert_eq!(decode_key_char(&D_KEY, SHIFT), Some('D'));
    // A key without a second-group column falls back to the first group.
    assert_eq!(decode_key_char(&[0x31, 0x21], GROUP2), Some('1'));
    // A layout-only (single group) Ukrainian keymap types Cyrillic too.
    assert_eq!(decode_key_char(&[0x06c9, 0x06e9], 0), Some('и'));
    // Non-printing keys type nothing.
    assert_eq!(decode_key_char(&[0xff0d], 0), None);
}

#[test]
fn cyrillic_keysyms_cover_ukrainian_letters_only() {
    // Decoding goes through the shared `thanksos_common_rs::xkb` table.
    for (sym, ch) in [
        (0x06a4, 'є'), (0x06a6, 'і'), (0x06a7, 'ї'), (0x06ad, 'ґ'),
        (0x06b4, 'Є'), (0x06b6, 'І'), (0x06b7, 'Ї'), (0x06bd, 'Ґ'),
        (0x06b0, '№'), (0x06c0, 'ю'), (0x06c1, 'а'), (0x06e0, 'Ю'),
        (0x06f6, 'Ж'), (0x0100_0491, 'ґ'),
    ] {
        assert_eq!(decode_key_char(&[sym], 0), Some(ch), "keysym {sym:#x}");
    }
    // Letters outside the Ukrainian alphabet are not typed.
    for sym in [0x06a3, 0x06d9, 0x06dc, 0x06df, 0x06f9, 0x06fc, 0x06ff, 0x06a0, 0x0700] {
        assert_eq!(decode_key_char(&[sym], 0), None, "keysym {sym:#x}");
    }
}

#[test]
fn altgr_types_ukrainian_ghe_with_upturn() {
    // The "u" key on `us,ua`: g1 u/U, g2 г/Г, g1 level 3/4 empty, g2 level 3/4 ґ/Ґ.
    const U_KEY: [u32; 8] = [0x75, 0x55, 0x06c7, 0x06e7, 0, 0, 0x06ad, 0x06bd];
    const MOD5: u16 = 1 << 7;
    assert_eq!(decode_key_char(&U_KEY, GROUP2), Some('г'));
    assert_eq!(decode_key_char(&U_KEY, GROUP2 | MOD5), Some('ґ'));
    assert_eq!(decode_key_char(&U_KEY, GROUP2 | MOD5 | SHIFT), Some('Ґ'));
    assert_eq!(decode_key_char(&U_KEY, 0), Some('u'));
}

#[test]
fn malformed_key_rows_never_panic() {
    assert_eq!(decode_key_char(&[], 0), None);
    assert_eq!(decode_key_char(&[], u16::MAX), None);
    assert_eq!(decode_key_char(&[0], GROUP2 | SHIFT | LOCK), None);
    // Group 4 on a one-group row falls back to group 1.
    assert_eq!(decode_key_char(&[0x61, 0x41], 3 << 13), Some('a'));
    // Control code points from Unicode keysyms are not typed.
    assert_eq!(decode_key_char(&[0x0100_0007], 0), None);
    assert_eq!(decode_key_char(&[0x0110_ffff + 1], 0), None);
}

#[test]
fn hover_repaints_only_when_the_hovered_element_changes() {
    let h = HitMap {
        body_rect: Rect::new(0, 100, 800, 400),
        tiles: vec![("a".into(), Rect::new(10, 110, 100, 80)), ("b".into(), Rect::new(120, 110, 100, 80))],
        refresh_btn: Rect::new(700, 10, 40, 40),
        ..Default::default()
    };
    // Moving inside one tile: same signature, no repaint.
    assert_eq!(h.hover_sig(20, 120), h.hover_sig(90, 180));
    // Tile to tile, tile to empty body, body to toolbar button: repaint.
    assert_ne!(h.hover_sig(20, 120), h.hover_sig(130, 120));
    assert_ne!(h.hover_sig(20, 120), h.hover_sig(400, 300));
    assert_ne!(h.hover_sig(400, 300), h.hover_sig(710, 20));
    // Off-window (-1, -1) after LeaveNotify is a valid, empty signature.
    assert_eq!(h.hover_sig(-1, -1), HoverSig::default());
}

#[test]
fn idle_loop_blocks_and_busy_loop_polls() {
    let z = Duration::ZERO;
    assert_eq!(main_loop_timeout(false, true, z), -1);
    assert_eq!(main_loop_timeout(true, true, z), BUSY_POLL_MS);
    assert_eq!(main_loop_timeout(true, false, z), BUSY_POLL_MS);
    // inotify missing: poll the theme files every 400 ms, never with a 0 / negative wait.
    assert_eq!(main_loop_timeout(false, false, z), 400);
    assert_eq!(main_loop_timeout(false, false, Duration::from_millis(150)), 250);
    assert_eq!(main_loop_timeout(false, false, Duration::from_secs(9)), 1);
}

#[test]
fn search_folds_cyrillic_case() {
    assert!(matches_filter("Навушники Звук", &"навушники".to_lowercase()));
    assert!(matches_filter("ПРИНТЕР У ЗАЛІ", &"Залі".to_lowercase()));
    assert!(!matches_filter("Клавіатура", "миша"));
}

#[test]
fn reveal_scrolls_only_as_far_as_needed() {
    // Body spans window y 100..500.
    assert_eq!(scroll_to_reveal(0, 150, 300, 100, 500), 0); // already visible
    assert_eq!(scroll_to_reveal(0, 450, 650, 100, 500), 150); // below: bottom edge lands at 500
    assert_eq!(scroll_to_reveal(300, 150, 300, 100, 500), 50); // above: top edge lands at 100
    assert_eq!(scroll_to_reveal(200, 50, 120, 100, 500), 0); // never negative
    // Taller than the view: keep the top edge visible.
    assert_eq!(scroll_to_reveal(0, 600, 1200, 100, 500), 500);
}
