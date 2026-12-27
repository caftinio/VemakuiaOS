// Tests moved from src/render.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::env;

#[test]
fn test_thumb_phys_size_200pct_native_1to1() {
    // 480x220 image at 200% scale: k = min(288/480, 120/220, 0.5) = 0.5 -> 240x110 logical = 480x220 phys!
    let (w, h) = thumb_phys_size(480, 220, 576, 2.0);
    assert_eq!((w, h), (480, 220));
    // Oversized 1920x1080 image at 200% scale: constrained by THUMB_MAX_H=120 logical -> 213x120 logical = 426x240 phys
    let (w2, h2) = thumb_phys_size(1920, 1080, 576, 2.0);
    assert_eq!(h2, 240);
    assert!(w2 <= 576);
}

#[test]
fn test_layout_dynamic_height_and_hit_test() {
    let _lg = crate::test_locale_guard("en");
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-layout-ut-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 10, 10, 16);
    let mut te = TextEngine::new(None);

    // Classic empty store height = (HEAD_H + 110) * 2 = 312 phys at 200%
    let empty = PopupLayout::build(&st, "", FilterTab::All, &mut te, 2.0, 2160, false);
    assert_eq!(empty.width, 720);
    assert_eq!(empty.height, 312);
    assert!(!empty.header_enabled);

    st.add_text("First item");
    st.add_text("Second item");
    let lay = PopupLayout::build(&st, "", FilterTab::All, &mut te, 2.0, 2160, false);
    assert_eq!(lay.cards.len(), 2);
    assert!(lay.header_enabled);
    assert_eq!(lay.header_label, "Clear all");
    assert!(lay.height < sc(POPUP_MAX_H, 2.0));

    // Hit test Clear all
    let cr = lay.clear_rect;
    assert_eq!(lay.hit_test(cr.x + 5, cr.y + 5, 0), Some(HitTarget::Clear));
    // Hit test card 0 and its "..." button
    let c0 = lay.card_rect(0, 0).expect("card 0");
    assert_eq!(lay.hit_test(c0.x + 10, c0.y + 10, 0), Some(HitTarget::Card(0)));
    let m0 = lay.more_rect(c0);
    assert_eq!(lay.hit_test(m0.x + 5, m0.y + 5, 0), Some(HitTarget::More(0)));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "requires fonts for exact text metrics (not available in this VM)"]
fn test_pin_mark_stays_inside_one_line_and_tall_cards() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-pin-mark-ut-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 10, 10, 16);
    let mut te = TextEngine::new(None);
    st.add_text("fn main() {\n    let x = 42;\n    run(x);\n}");
    st.add_text("short");
    assert!(st.pin_index(0, true).is_ok());
    assert!(st.pin_index(1, true).is_ok());
    let lay = PopupLayout::build(&st, "", FilterTab::All, &mut te, 2.0, 2160, false);
    assert_eq!(lay.cards.len(), 2);
    let glyph_half = 5.2 * 2.0; // draw_pin_glyph reaches 5.2 logical px below its centre
    for ci in 0..2 {
        let rc = lay.card_rect(ci, 0).expect("card");
        let mr = lay.more_rect(rc);
        let cy = pin_mark_cy(rc, mr, 2.0);
        assert!(cy + glyph_half <= rc.bottom() as f32, "card {ci}: pin mark leaves the card");
        assert!(cy - glyph_half > mr.y as f32 + mr.h as f32 * 0.5, "card {ci}: pin mark over the dots");
    }
    // The tall card keeps the original spot 14 logical px under the button.
    let tall = (0..2)
        .map(|ci| lay.card_rect(ci, 0).expect("card"))
        .max_by_key(|r| r.h)
        .expect("tall card");
    let tm = lay.more_rect(tall);
    assert_eq!(pin_mark_cy(tall, tm, 2.0), tm.bottom() as f32 + 28.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_card_for_item_id_follows_pinned_card() {
    let dir = env::temp_dir().join(format!("thanksos-rust-lab-follow-ut-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 10, 10, 16);
    let mut te = TextEngine::new(None);
    for t in ["alpha", "beta", "gamma", "delta"] {
        st.add_text(t);
    }
    let lay = PopupLayout::build(&st, "", FilterTab::All, &mut te, 2.0, 2160, false);
    // Newest first: delta, gamma, beta, alpha.  Pin "beta" (card 2).
    let idx = lay.cards[2].item_idx;
    let id = st.items[idx].id.clone();
    assert_eq!(st.items[idx].preview, "beta");
    assert!(st.pin_index(idx, true).is_ok());
    let lay = PopupLayout::build(&st, "", FilterTab::All, &mut te, 2.0, 2160, false);
    assert_eq!(lay.card_for_item_id(&st, &id), Some(0));
    // Filtered out -> no card to follow.
    let lay = PopupLayout::build(&st, "gam", FilterTab::All, &mut te, 2.0, 2160, false);
    assert_eq!(lay.card_for_item_id(&st, &id), None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_modern_layout_tabs_and_inline_pills() {
    let _lg = crate::test_locale_guard("en");
    let dir =
        env::temp_dir().join(format!("thanksos-rust-lab-modern-layout-ut-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut st = ClipStore::open(dir.clone(), 10, 10, 16);
    let mut te = TextEngine::new(None);

    st.add_text("Unpinned note");
    st.add_text("Pinned favorite");
    assert!(st.pin_index(0, true).is_ok());

    let lay = PopupLayout::build(&st, "", FilterTab::All, &mut te, 2.0, 2160, true);
    assert!(lay.modern);
    assert_eq!(lay.width, sc(MOD_POPUP_W, 2.0));
    assert_eq!(lay.cards.len(), 2);
    assert!(lay.tab_rects.len() >= 3);
    assert!(lay.search_clear_rect.is_none());

    // Clear pill hit test
    let cr = lay.clear_rect;
    assert_eq!(lay.hit_test(cr.x + 5, cr.y + 5, 0), Some(HitTarget::Clear));

    // Filter tab hit test
    let (_, pinned_rc) = lay
        .tab_rects
        .iter()
        .copied()
        .find(|(t, _)| *t == FilterTab::Pinned)
        .expect("Pinned tab");
    assert_eq!(
        lay.hit_test(pinned_rc.x + 6, pinned_rc.y + 6, 0),
        Some(HitTarget::Tab(FilterTab::Pinned))
    );

    // Card inline Pin / Delete / More pill hit tests
    let c0 = lay.card_rect(0, 0).expect("card 0");
    let p0 = lay.pin_rect(c0);
    let d0 = lay.delete_rect(c0);
    let m0 = lay.more_rect(c0);
    assert_eq!(lay.hit_test(p0.x + 4, p0.y + 4, 0), Some(HitTarget::Pin(0)));
    assert_eq!(lay.hit_test(d0.x + 4, d0.y + 4, 0), Some(HitTarget::Delete(0)));
    assert_eq!(lay.hit_test(m0.x + 4, m0.y + 4, 0), Some(HitTarget::More(0)));
    assert_eq!(lay.hit_test(c0.x + 12, c0.bottom() - 8, 0), Some(HitTarget::Card(0)));

    // Pinned tab filters to pinned items only
    let lay_pin = PopupLayout::build(&st, "", FilterTab::Pinned, &mut te, 2.0, 2160, true);
    assert_eq!(lay_pin.cards.len(), 1);

    // Active search exposes SearchClear pill
    let lay_f = PopupLayout::build(&st, "fav", FilterTab::All, &mut te, 2.0, 2160, true);
    let scr = lay_f.search_clear_rect.expect("search clear pill");
    assert_eq!(lay_f.hit_test(scr.x + 4, scr.y + 4, 0), Some(HitTarget::SearchClear));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_relative_time_formatting() {
    let _lg = crate::test_locale_guard("en");
    let now = 1_700_000_000.0;
    assert_eq!(format_relative_time(now - 10.0, now), "Just now");
    assert_eq!(format_relative_time(now - 180.0, now), "3m ago");
    assert_eq!(format_relative_time(now - 7200.0, now), "2h ago");
    assert_eq!(format_relative_time(now - 86_400.0 * 5.0, now), "5d ago");
    assert_eq!(format_relative_time(0.0, now), "");
}
