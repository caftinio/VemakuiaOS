// Tests moved from src/widgets.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::keymap::{install_for_test, TextKeymap};

#[test]
fn text_boxes_type_ukrainian_letters_in_the_ukrainian_layout() {
    // keycode 10: a/A + ф/Ф, keycode 11: g/G + п/П, keycode 12: AltGr level г -> ґ.
    install_for_test(TextKeymap::from_parts(
        10,
        6,
        vec![
            0x61, 0x41, 0x06c6, 0x06e6, 0, 0, //
            0x67, 0x47, 0x06d0, 0x06f0, 0, 0, //
            0x75, 0x55, 0x06c7, 0x06e7, 0x06ad, 0x06bd,
        ],
    ));
    let g2 = 1u16 << 13;
    let mut t = TextInputState::new("", 64);
    assert!(t.type_key(10, g2));
    assert!(t.type_key(11, g2 | 1));
    assert!(t.type_key(12, g2 | 0x80));
    assert!(t.type_key(10, 0));
    assert_eq!(t.text, "фПґa");
    assert!(!t.type_key(200, 0), "keys without a character type nothing");

    let mut off = TextInputState::new("x", 64);
    off.enabled = false;
    assert!(!off.type_key(10, g2));
    assert_eq!(off.text, "x");
}

#[test]
fn table_scrollbar_and_narrow_columns_respect_bounds() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let pal = Palette::for_mode(thanksos_common_rs::theme::ThemeMode::Dark, "#000000");
    let tbl_rect = Rect::new(10, 10, 180, 160);
    let mut st = TableState {
        selected: Some(0),
        scroll: 20,
        hovered: None,
        sb_drag: None,
        sb_hover: false,
        sb_geom: None,
    };
    let rows: Vec<TableRowData> = (0..30)
        .map(|i| TableRowData {
            cells: vec![format!("Drive {i}"), "On".into()],
            disabled: false,
            icon: None,
        })
        .collect();
    let sb = st.compute_sb(tbl_rect, true, rows.len(), 1.0).expect("table sb");
    assert!(sb.hit_w >= 16, "hit width {} < 16", sb.hit_w);
    assert!(sb.thumb_h >= VScrollbar::min_thumb_px(sb.track_w, sb.track_h));

    // Clamp scroll on resize-grow
    let tall = Rect::new(10, 10, 180, 1200);
    let vis_tall = st.visible_count(tall, true, 1.0);
    st.ensure_visible(rows.len(), vis_tall);
    assert_eq!(st.scroll, 0);

    // Render narrow table at multiple widths: must not panic or bleed
    let mut surf = ShmSurface::new_offscreen(200, 200);
    draw_table(&mut surf, &mut text, tbl_rect, &["Name", "State"], &[295, 100], &rows, &st, 1.0, &pal);
    let by = text.optical_baseline_y(10, 30, UI_FONT_LPX, 1.0, FontRole::UiRegular);
    assert!(by > 10 && by < 40);
}
