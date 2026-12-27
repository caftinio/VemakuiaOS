// Tests moved from src/lang_overlay.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn layout_code_display_mapping_and_fallback() {
    let us = describe_layout("us");
    assert_eq!(us.tag, "ENG");
    assert_eq!(us.name, "English (United States)");
    assert_eq!(us.subtitle, "US keyboard");

    let gb = describe_layout("gb");
    assert_eq!(gb.tag, "ENG");
    assert_eq!(gb.name, "English (United Kingdom)");
    assert_eq!(gb.subtitle, "UK keyboard");

    let ua = describe_layout("ua");
    assert_eq!(ua.tag, "UKR");
    assert_eq!(ua.name, "Українська");
    assert_eq!(ua.subtitle, "Ukrainian keyboard");

    let de = describe_layout("DE");
    assert_eq!(de.tag, "DEU");
    assert_eq!(de.name, "Deutsch");

    let jp = describe_layout("jp");
    assert_eq!(jp.tag, "JPN");
    assert_eq!(jp.name, "日本語");

    // Unknown layout fallback: uppercased 2-3 letter tag + clean layout name.
    let unk = describe_layout("eo");
    assert_eq!(unk.tag, "EO");
    assert_eq!(unk.name, "EO");
    assert_eq!(unk.subtitle, "EO keyboard");

    let long_unk = describe_layout("colemak");
    assert_eq!(long_unk.tag, "COL");
    assert_eq!(long_unk.name, "Colemak");
    assert_eq!(long_unk.subtitle, "COLEMAK keyboard");

    // Empty fallback safely maps to US English.
    assert_eq!(describe_layout("").tag, "ENG");

    // Unknown 2-letter code uses generic fallback without any hardcoded non-supported labels.
    let generic = describe_layout("ru");
    assert_eq!(generic.tag, "RU");
    assert_eq!(generic.name, "RU");
    assert_eq!(generic.subtitle, "RU keyboard");
}

#[test]
fn overlay_cycling_wrap_around_cancel_and_commit() {
    let mut ov = LangOverlayPopup::new();
    let layouts = vec!["us".into(), "ua".into(), "de".into()];

    // Win+Space from group 0 selects group 1.
    ov.begin_cycle(layouts.clone(), 0, 1);
    assert_eq!(ov.original_group(), 0);
    assert_eq!(ov.selected_idx(), 1);
    assert_eq!(ov.mode(), LangOverlayMode::Interactive);

    // Space steps forward: 1 -> 2 -> 0 (wrap).
    assert_eq!(
        ov.handle_key_press_logic(true, false, false, false, false, false),
        LangOverlayAction::Repaint
    );
    assert_eq!(ov.selected_idx(), 2);
    assert_eq!(
        ov.handle_key_press_logic(true, false, false, false, false, false),
        LangOverlayAction::Repaint
    );
    assert_eq!(ov.selected_idx(), 0);

    // Shift+Space steps backward: 0 -> 2 (wrap).
    assert_eq!(
        ov.handle_key_press_logic(true, true, false, false, false, false),
        LangOverlayAction::Repaint
    );
    assert_eq!(ov.selected_idx(), 2);

    // Up / Down arrows also navigate.
    assert_eq!(
        ov.handle_key_press_logic(false, false, true, false, false, false),
        LangOverlayAction::Repaint
    );
    assert_eq!(ov.selected_idx(), 1);
    assert_eq!(
        ov.handle_key_press_logic(false, false, false, true, false, false),
        LangOverlayAction::Repaint
    );
    assert_eq!(ov.selected_idx(), 2);

    // Enter commits current selection (2).
    assert_eq!(
        ov.handle_key_press_logic(false, false, false, false, true, false),
        LangOverlayAction::Commit(2)
    );

    // Escape cancels and restores original_group (0).
    assert_eq!(
        ov.handle_key_press_logic(false, false, false, false, false, true),
        LangOverlayAction::Cancel
    );
    assert_eq!(ov.selected_idx(), 0);

    // Win+Shift+Space from group 0 wraps backward to last layout (2).
    ov.begin_cycle(layouts, 0, -1);
    assert_eq!(ov.selected_idx(), 2);

    // Single layout never panics and stays at index 0.
    ov.begin_cycle(vec!["us".into()], 0, 1);
    assert_eq!(ov.selected_idx(), 0);
    assert_eq!(ov.step(1), LangOverlayAction::None);
    assert_eq!(ov.selected_idx(), 0);
}

#[test]
fn overlay_geometry_clamping_4k_200_and_1080p_100() {
    // 4K 200% HiDPI with bottom taskbar (workarea height = 2080).
    let wa_4k = [0, 0, 3840, 2080];
    let r_4k = compute_overlay_rect(wa_4k, 2, 2.0, UiStyle::Modern);
    assert_eq!(r_4k[2], 536); // 268 lp * 2.0
    assert_eq!(r_4k[0] + r_4k[2], 3840 - 32); // 16 lp * 2.0 right margin
    assert!(r_4k[1] >= 0 && r_4k[1] + r_4k[3] <= 2080);
    assert!((r_4k[1] - (2080 - r_4k[3]) / 2).abs() <= 1);

    // 1080p 100% with bottom taskbar (workarea height = 1040).
    let wa_1080 = [0, 0, 1920, 1040];
    let r_1080 = compute_overlay_rect(wa_1080, 3, 1.0, UiStyle::Classic);
    assert_eq!(r_1080[2], 268);
    assert_eq!(r_1080[0] + r_1080[2], 1920 - 16);
    assert!(r_1080[1] >= 0 && r_1080[1] + r_1080[3] <= 1040);

    // Offset secondary monitor workarea stays inside its bounds.
    let wa_off = [1920, 40, 1920, 1000];
    let r_off = compute_overlay_rect(wa_off, 2, 1.0, UiStyle::Modern);
    assert!(r_off[0] >= wa_off[0] && r_off[0] + r_off[2] <= wa_off[0] + wa_off[2]);
    assert!(r_off[1] >= wa_off[1] && r_off[1] + r_off[3] <= wa_off[1] + wa_off[3]);

    // Tiny screen clamps cleanly without negative coordinates or overflow.
    let wa_tiny = [0, 0, 200, 120];
    let r_tiny = compute_overlay_rect(wa_tiny, 6, 1.0, UiStyle::Classic);
    assert_eq!(r_tiny[0], 0);
    assert_eq!(r_tiny[1], 0);
    assert!(r_tiny[2] <= 200);
    assert!(r_tiny[3] <= 120);
}

#[test]
fn smoke_render_produces_non_empty_pixels_with_accent_on_selected_row() {
    let accent: Rgb = (0x00, 0x78, 0xd7);
    let mut eng = TextEngine::new(None);
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            for scale in [1.0f32, 2.0f32] {
                let mut ov = LangOverlayPopup::new();
                ov.begin_cycle(vec!["us".into(), "ua".into()], 0, 1);
                assert_eq!(ov.selected_idx(), 1);
                let wa = if scale > 1.5 {
                    [0, 0, 3840, 2080]
                } else {
                    [0, 0, 1920, 1040]
                };
                let rect = compute_overlay_rect(wa, ov.layouts.len(), scale, style);
                ov.rect = rect;
                let mut surf = ShmSurface::new_offscreen(rect[2] as u32, rect[3] as u32);
                ov.draw_into(&mut surf, &mut eng, scale, mode, None, accent, style);

                assert_eq!(ov.row_rects.len(), 2);
                let sel_r = ov.row_rects[1];
                let unsel_r = ov.row_rects[0];
                assert!(sel_r[2] > 0 && sel_r[3] > 0);
                assert!(unsel_r[2] > 0 && unsel_r[3] > 0);
                // Hit testing matches row rects.
                assert_eq!(ov.hit_row(sel_r[0] + 4, sel_r[1] + 4), Some(1));
                assert_eq!(ov.hit_row(unsel_r[0] + 4, unsel_r[1] + 4), Some(0));

                // Verify non-empty rendered pixels and accent highlight inside selected row.
                let expected_accent = if style.is_modern() {
                    modern_tokens_for(mode, accent).accent
                } else {
                    popup_colors(mode, None, accent).accent
                };
                let sw = surf.width() as usize;
                let px = surf.pixels();
                let mut accent_hits = 0usize;
                let mut non_zero_pixels = 0usize;
                for y in sel_r[1]..(sel_r[1] + sel_r[3]) {
                    for x in sel_r[0]..(sel_r[0] + sel_r[2]) {
                        let off = (y as usize * sw + x as usize) * 4;
                        let b = px[off];
                        let g = px[off + 1];
                        let r = px[off + 2];
                        if r != 0 || g != 0 || b != 0 {
                            non_zero_pixels += 1;
                        }
                        if (r, g, b) == expected_accent {
                            accent_hits += 1;
                        }
                    }
                }
                assert!(non_zero_pixels > 100, "overlay rendered empty ({style:?} {mode:?} {scale})");
                assert!(
                    accent_hits > 100,
                    "selected row missing accent fill ({style:?} {mode:?} {scale}): hits={accent_hits}"
                );
            }
        }
    }
}
