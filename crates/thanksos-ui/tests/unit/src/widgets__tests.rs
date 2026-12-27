// Tests moved from src/widgets.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::palette;
use thanksos_common_rs::modern_ui::ModernPaletteId;

fn px(s: &ShmSurface, x: i32, y: i32) -> Rgb {
    let i = ((y as usize) * (s.width() as usize) + x as usize) * 4;
    let p = s.pixels();
    (p[i + 2], p[i + 1], p[i])
}

fn dark() -> ModernTokens {
    palette::tokens_for(ModernPaletteId::TitaniumNeon, false, "#000000")
}

#[test]
fn pill_input_has_round_corners_and_neon_fill() {
    let tok = dark();
    let mut s = ShmSurface::new_offscreen(200, 40);
    s.clear(tok.canvas);
    draw_pill_input(&mut s, 0, 0, 200, 40, &tok, WidgetState::default(), 1.0);
    assert_eq!(px(&s, 0, 0), tok.canvas, "corner stays canvas");
    assert_eq!(px(&s, 100, 20), tok.sidebar, "interior is the input fill");
    assert_eq!(px(&s, 100, 0), tok.border, "top edge is the hairline");
}

#[test]
fn focused_input_uses_accent_border() {
    let tok = dark();
    let mut s = ShmSurface::new_offscreen(200, 40);
    s.clear(tok.canvas);
    let st = WidgetState { focused: true, ..Default::default() };
    draw_pill_input(&mut s, 0, 0, 200, 40, &tok, st, 1.0);
    assert_eq!(px(&s, 100, 0), tok.accent);
}

#[test]
fn primary_button_is_accent_pill() {
    let tok = dark();
    let mut s = ShmSurface::new_offscreen(120, 32);
    s.clear(tok.canvas);
    let ink = draw_button(&mut s, 0, 0, 120, 32, &tok, ButtonKind::Primary, WidgetState::default(), 1.0);
    assert_eq!(ink, tok.accent_ink);
    assert_eq!(px(&s, 60, 16), tok.accent);
    assert_eq!(px(&s, 0, 0), tok.canvas);
}

#[test]
fn button_states_differ() {
    let tok = dark();
    let idle = button_colors(&tok, ButtonKind::Secondary, WidgetState::default());
    let hov = button_colors(&tok, ButtonKind::Secondary, WidgetState::hovered(true));
    let dis = button_colors(&tok, ButtonKind::Secondary, WidgetState { disabled: true, ..Default::default() });
    assert_ne!(idle.0, hov.0);
    assert_ne!(idle.2, dis.2);
    let danger = button_colors(&tok, ButtonKind::Danger, WidgetState::hovered(true));
    assert_eq!(danger.0, tok.danger);
}

#[test]
fn tab_pill_active_has_accent_underline() {
    let tok = dark();
    let mut s = ShmSurface::new_offscreen(100, 30);
    s.clear(tok.canvas);
    draw_tab_pill(&mut s, 0, 0, 100, 30, &tok, true, false, 1.0);
    assert_eq!(px(&s, 50, 28), tok.accent);
    assert_eq!(px(&s, 50, 10), tok.accent_soft);
    assert_eq!(px(&s, 0, 0), tok.canvas);
}

#[test]
fn cut_corners_restores_outer() {
    let mut s = ShmSurface::new_offscreen(60, 40);
    s.clear((1, 2, 3));
    s.fill_rect(10, 10, 40, 20, (200, 100, 50));
    let outer = outer_color(&s, 10, 10, 40, 20).unwrap();
    assert_eq!(outer, (1, 2, 3));
    cut_corners(&mut s, 10, 10, 40, 20, 8, outer);
    assert_eq!(px(&s, 10, 10), (1, 2, 3));
    assert_eq!(px(&s, 49, 29), (1, 2, 3));
    assert_eq!(px(&s, 30, 10), (200, 100, 50), "straight edge untouched");
    assert_eq!(px(&s, 30, 20), (200, 100, 50));
}

#[test]
fn scroll_thumb_is_rounded() {
    let tok = dark();
    let mut s = ShmSurface::new_offscreen(12, 80);
    s.clear(tok.canvas);
    draw_scroll_thumb(&mut s, 0, 0, 12, 80, &tok, true, 1.0);
    assert_eq!(px(&s, 6, 40), tok.muted);
    assert_eq!(px(&s, 1, 0), tok.canvas, "top-left corner is cut");
}

#[test]
fn modern_card_and_pills_use_squircle_corners() {
    let tok = dark();
    let mut s = ShmSurface::new_offscreen(200, 120);
    s.clear(tok.canvas);
    draw_card(&mut s, 0, 0, 200, 120, 1.0, &tok);
    assert_eq!(px(&s, 0, 0), tok.canvas, "card corner cut");
    assert_eq!(px(&s, 100, 60), tok.card, "card body");
    assert_eq!(px(&s, 100, 0), tok.border, "card hairline");
    // 45 degrees into the corner: a circle of r = 12 cuts (3, 3), the squircle keeps it.
    let r = ModernTokens::radius_px(tok.r_card, 200, 120, 1.0);
    assert_eq!(r, 12);
    assert_ne!(px(&s, 3, 3), tok.canvas, "squircle corner is fuller than a circle");
    assert_eq!(px(&s, 100, hairline(1.0)), tok.card, "no top specular line");
    // At 200% scale, no thick top grey specular bar inside dark card
    let mut s2 = ShmSurface::new_offscreen(240, 140);
    s2.clear(tok.canvas);
    draw_card(&mut s2, 10, 10, 220, 120, 2.0, &tok);
    assert_eq!(px(&s2, 120, 10), tok.border);
    assert_eq!(px(&s2, 120, 10 + hairline(2.0)), tok.card);
    // Mirror symmetric.
    for y in 0..120 {
        for x in 0..200 {
            assert_eq!(px(&s, x, y), px(&s, 199 - x, y));
        }
    }
    let mut h = ShmSurface::new_offscreen(120, 32);
    h.clear(tok.canvas);
    draw_hover_pill(&mut h, 0, 0, 120, 32, tok.hover, 8, 1.0);
    assert_eq!(px(&h, 0, 0), tok.canvas);
    assert_eq!(px(&h, 60, 16), tok.hover);
    // Radius 0 keeps the sharp 90 degree box.
    draw_hover_pill(&mut h, 0, 0, 120, 32, tok.accent, 0, 1.0);
    assert_eq!(px(&h, 0, 0), tok.accent);
}
