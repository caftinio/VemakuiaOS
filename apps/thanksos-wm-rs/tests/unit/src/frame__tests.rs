// Tests moved from src/frame.rs (module `tests`). Compiled only in test builds.
use super::*;

const ALL: Buttons = Buttons { minimize: true, maximize: true };

fn m2() -> Metrics {
    Metrics::new(2.0, 31)
}

fn look(w: i32) -> TitleLook {
    TitleLook {
        w, h: 60, text: "Window title — Вікно".into(), active: true, hung: false, maximized: false,
        buttons: ALL, hover: None, pressed: None, icon: None,
        side: ButtonSide::Right, style: ButtonStyle::Classic, align: TitleAlign::Left, scale_pct: 200,
        glass: None,
    }
}

fn at(s: &ShmSurface, x: i32, y: i32) -> Rgb {
    let o = ((y as u32 * s.width() + x as u32) * 4) as usize;
    let p = s.pixels();
    (p[o + 2], p[o + 1], p[o])
}

#[test]
fn title_paints_never_shrink_the_surface_the_overlay_grew() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/frame.rs"));
    let paint = src.split("pub fn paint(&mut self, conn: &RustConnection, title: Window").nth(1).unwrap();
    let paint = &paint[..paint.find("draw(&mut self.surface").unwrap()];
    assert!(paint.contains("self.surface.height() < h"), "grow only, never ping-pong with the overlay");
    assert!(!paint.contains("self.surface.height() != "));
    assert!(paint.contains("h.max(self.surface.height())"));
}

#[test]
fn the_edge_magnet_reaches_the_same_logical_distance_at_every_scale() {
    let reach = |scale| Metrics::new(scale, 31).px(12);
    assert_eq!([1.0, 1.25, 1.5, 2.0, 3.0].map(reach), [12, 15, 18, 24, 36]);
    assert_eq!([1.0, 2.0].map(|s| Metrics::new(s, 31).px(0)), [0, 0], "off stays off");
    let wa = Rect::new(0, 0, 3840, 2080);
    let x = |scale, x| crate::snap::Magnet::default().pull(Rect::new(x, 300, 800, 600), &[wa], reach(scale));
    assert_eq!([x(1.0, 12), x(1.0, 13), x(1.0, -13)], [0, 13, -13]);
    assert_eq!([x(2.0, 13), x(2.0, 24), x(2.0, 25), x(2.0, -24), x(2.0, -25)], [0, 0, 25, 0, -25]);
}

#[test]
fn metrics_at_200_and_100_percent() {
    let m = m2();
    assert_eq!((m.border, m.title, m.button_w), (2, 62, 92));
    assert_eq!(m.extents(true, false), Extents { left: 2, right: 2, top: 62, bottom: 2 });
    assert_eq!(m.extents(true, true), Extents { left: 0, right: 0, top: 62, bottom: 0 });
    assert_eq!(m.extents(false, false), Extents::NONE);
    assert_eq!(m.title_rect(800, m.extents(true, false)), (2, 2, 796, 60));
    assert_eq!(m.title_rect(800, m.extents(true, true)), (0, 0, 800, 62));
    let m1 = Metrics::new(1.0, 31);
    assert_eq!((m1.border, m1.title, m1.button_w), (1, 31, 46));
}

#[test]
fn hit_regions() {
    let m = m2();
    let e = m.extents(true, false);
    let hit = |x, y| m.hit(x, y, (800, 600), e, ALL, true);
    let edge = |l, r, t, b| Hit::Edge(ResizeEdges::new(l, r, t, b));
    assert_eq!(hit(300, 30), Hit::Title);
    assert_eq!(hit(300, 300), Hit::None);
    assert_eq!(hit(790, 30), Hit::Button(Button::Close));
    assert_eq!(hit(798 - 92 - 1, 30), Hit::Button(Button::Maximize));
    assert_eq!(hit(798 - 2 * 92 - 1, 30), Hit::Button(Button::Minimize));
    assert_eq!(hit(798 - 3 * 92 - 1, 30), Hit::Title);
    assert_eq!(hit(0, 300), edge(true, false, false, false));
    assert_eq!(hit(799, 300), edge(false, true, false, false));
    assert_eq!(hit(400, 599), edge(false, false, false, true));
    assert_eq!(hit(400, 3), edge(false, false, true, false));
    assert_eq!(hit(0, 0), edge(true, false, true, false));
    assert_eq!(hit(799, 0), edge(false, true, true, false));
    assert_eq!(hit(0, 595), edge(true, false, false, true));
    assert_eq!(hit(790, 599), edge(false, true, false, true));
    assert_eq!(hit(780, 3), Hit::Button(Button::Close), "grip strip does not eat the buttons");
    assert_eq!(hit(800, 10), Hit::None);
    // Fixed-size windows have no resize edges, maximized ones none either.
    assert_eq!(m.hit(400, 3, (800, 600), e, ALL, false), Hit::Title);
    let max = m.extents(true, true);
    assert_eq!(m.hit(799, 0, (800, 600), max, ALL, true), Hit::Button(Button::Close));
    assert_eq!(m.hit(0, 0, (800, 600), max, ALL, true), Hit::Title);
    // Without maximize the minimize button moves next to close.
    let no_max = Buttons { minimize: true, maximize: false };
    assert_eq!(m.hit(798 - 92 - 1, 30, (800, 600), e, no_max, true), Hit::Button(Button::Minimize));
}

fn left(m: Metrics) -> Metrics {
    m.with_look(ButtonSide::Left, 0)
}

#[test]
fn left_buttons_hit_close_minimize_maximize_from_the_left_end() {
    let m = left(m2());
    let e = m.extents(true, false);
    let hit = |x, y| m.hit(x, y, (800, 600), e, ALL, true);
    let edge = |l, r, t, b| Hit::Edge(ResizeEdges::new(l, r, t, b));
    // The title strip starts after the 2 px border; each button is 92 px wide.
    assert_eq!(hit(2 + 10, 30), Hit::Button(Button::Close));
    assert_eq!(hit(2 + 91, 30), Hit::Button(Button::Close), "last pixel of close");
    assert_eq!(hit(2 + 92, 30), Hit::Button(Button::Minimize), "first pixel of minimize");
    assert_eq!(hit(2 + 2 * 92 - 1, 30), Hit::Button(Button::Minimize));
    assert_eq!(hit(2 + 2 * 92, 30), Hit::Button(Button::Maximize));
    assert_eq!(hit(2 + 3 * 92 - 1, 30), Hit::Button(Button::Maximize));
    assert_eq!(hit(2 + 3 * 92, 30), Hit::Title, "the title follows the buttons");
    assert_eq!(hit(790, 30), Hit::Title, "nothing at the right end any more");
    assert_eq!(hit(20, 3), Hit::Button(Button::Close), "grip strip does not eat the buttons");
    // Borders and corners are the same on both sides.
    assert_eq!(hit(0, 300), edge(true, false, false, false));
    assert_eq!(hit(799, 300), edge(false, true, false, false));
    assert_eq!(hit(0, 0), edge(true, false, true, false));
    assert_eq!(hit(799, 0), edge(false, true, true, false));
    assert_eq!(hit(400, 3), edge(false, false, true, false));
    // Maximized: no borders, the buttons start at the very left pixel.
    let max = m.extents(true, true);
    assert_eq!(m.hit(0, 0, (800, 600), max, ALL, true), Hit::Button(Button::Close));
    assert_eq!(m.hit(92, 10, (800, 600), max, ALL, true), Hit::Button(Button::Minimize));
    assert_eq!(m.hit(799, 0, (800, 600), max, ALL, true), Hit::Title);
    // Without maximize only close and minimize show.
    let no_max = Buttons { minimize: true, maximize: false };
    assert_eq!(m.hit(2 + 2 * 92, 30, (800, 600), e, no_max, true), Hit::Title);
    let close_only = Buttons { minimize: false, maximize: false };
    assert_eq!(m.hit(2 + 92, 30, (800, 600), e, close_only, true), Hit::Title);
    assert_eq!((ALL.count(), no_max.count(), close_only.count()), (3, 2, 1));
}

#[test]
fn every_title_pixel_hits_the_button_drawn_under_it_on_both_sides() {
    for side in [ButtonSide::Right, ButtonSide::Left] {
        let m = m2().with_look(side, 0);
        let e = m.extents(true, false);
        let (tx, ty, tw, th) = m.title_rect(800, e);
        for b in [Button::Minimize, Button::Maximize, Button::Close] {
            let mut s = ShmSurface::new_offscreen(tw as u32, th as u32);
            let p = Palette::DARK;
            draw(&mut s, None, &p, &m, &TitleLook { w: tw, h: th, hover: Some(b), side, ..look(tw) });
            for x in 0..tw {
                let painted = at(&s, x, th - 1) == p.hover || at(&s, x, th - 1) == CLOSE_HOVER;
                let hit = m.hit(tx + x, ty + th - 1, (800, 600), e, ALL, false);
                assert_eq!(painted, hit == Hit::Button(b), "{side:?} {b:?} at title x {x}");
            }
        }
    }
}

#[test]
fn right_buttons_stay_pixel_identical() {
    // The order the right side always had, drawn where it always was.
    assert_eq!(ALL.list(ButtonSide::Right).collect::<Vec<_>>(), [Button::Close, Button::Maximize, Button::Minimize]);
    assert_eq!(ALL.list(ButtonSide::Left).collect::<Vec<_>>(), [Button::Close, Button::Minimize, Button::Maximize]);
    assert_eq!(m2(), m2().with_look(ButtonSide::Right, 0), "the default look changes nothing");
    let (m, p) = (m2(), Palette::DARK);
    let mut s = ShmSurface::new_offscreen(800, 60);
    draw(&mut s, None, &p, &m, &TitleLook { hover: Some(Button::Close), ..look(800) });
    assert_eq!(at(&s, 800 - 92, 30), CLOSE_HOVER);
    assert_eq!(at(&s, 800 - 93, 30), p.title_active);
}

#[test]
fn left_buttons_draw_close_red_at_the_left_and_move_the_icon_after_them() {
    let (m, p) = (left(m2()), Palette::DARK);
    let icon = Icon::from_argb(1, 1, &[0xff11_22cc], 32).unwrap();
    let mut s = ShmSurface::new_offscreen(800, 60);
    let l = TitleLook { hover: Some(Button::Close), icon: Some(Arc::new(icon)), side: ButtonSide::Left, ..look(800) };
    draw(&mut s, None, &p, &m, &l);
    assert_eq!((at(&s, 0, 0), at(&s, 91, 59)), (CLOSE_HOVER, CLOSE_HOVER));
    assert_eq!(at(&s, 92, 0), p.title_active, "minimize is not lit");
    assert_eq!(at(&s, 799, 0), p.title_active, "nothing at the right end");
    // Icon at 3 buttons + 16 px pad.
    let x0 = 3 * 92 + 16;
    assert_eq!((at(&s, x0, 14), at(&s, x0 + 31, 45)), ((0x11, 0x22, 0xcc), (0x11, 0x22, 0xcc)));
    assert_eq!(at(&s, x0 - 1, 30), p.title_active);
}

#[test]
fn left_button_titles_never_overlap_the_buttons() {
    let Some(mut t) = TextEngine::new(None) else { return };
    let (m, p) = (left(m2()), Palette::DARK);
    let mut s = ShmSurface::new_offscreen(500, 60);
    let l = TitleLook { text: "W".repeat(400), side: ButtonSide::Left, align: TitleAlign::Center, ..look(500) };
    draw(&mut s, Some(&mut t), &p, &m, &l);
    let lit = |x0: i32, x1: i32| (x0..x1).any(|x| (0..60).any(|y| at(&s, x, y) != p.title_active));
    let buttons = 3 * 92;
    assert!(lit(buttons + 16, 500 - 16), "title text missing");
    assert!(!lit(buttons, buttons + 16), "text runs into the buttons");
    assert!(!lit(500 - 14, 500), "text runs off the end");
}

#[test]
fn centred_titles_sit_on_the_bar_middle_when_they_fit() {
    assert_eq!(title_x(TitleAlign::Center, 300, 1000, 1000, 100), 450, "middle of the whole bar");
    assert_eq!(title_x(TitleAlign::Center, 300, 1000, 1000, 400), 300, "exactly fits the bar middle");
    // Too wide for the bar middle: middle of the free room, never into the buttons.
    assert_eq!(title_x(TitleAlign::Center, 300, 1000, 1000, 500), 400);
    assert_eq!(title_x(TitleAlign::Center, 300, 1000, 1000, 900), 300);
    assert_eq!(title_x(TitleAlign::Left, 300, 1000, 1000, 100), 300);
    assert_eq!(title_x(TitleAlign::Right, 300, 1000, 1000, 100), 900);
    assert_eq!(title_x(TitleAlign::Right, 300, 1000, 1000, 900), 300);
}

#[test]
fn corner_radius_scales_and_squares_maximized_snapped_and_fullscreen_frames() {
    let m = m2().with_look(ButtonSide::Right, 8);
    assert_eq!(m.radius, 16, "8 logical px at 200 %");
    assert_eq!(Metrics::new(1.25, 31).with_look(ButtonSide::Right, 8).radius, 10);
    assert_eq!(m2().with_look(ButtonSide::Right, 99).radius, 48, "clamped to 24 logical px");
    assert_eq!(m2().with_look(ButtonSide::Right, -4).radius, 0);
    let e = m.extents(true, false);
    assert_eq!(m.corner_radius_for((800, 600), e, true), 16);
    assert_eq!(m.corner_radius_for((800, 600), e, false), 0, "snapped / tiled");
    assert_eq!(m.corner_radius_for((800, 600), m.extents(true, true), true), 0, "maximized");
    assert_eq!(m.corner_radius_for((800, 600), Extents::NONE, true), 16, "floating CSD");
    assert_eq!(m.corner_radius_for((20, 600), e, true), 10, "never more than half the short side");
    assert_eq!(m2().corner_radius_for((800, 600), e, true), 0, "off by default");
}

#[test]
fn rounded_shape_scanlines_cover_exactly_the_rounded_rectangle() {
    assert!(rounded_shape(800, 600, 0).is_empty(), "square: no shape at all");
    let (w, h, r) = (200, 120, 16);
    let rects = rounded_shape(w, h, r);
    let inside = |x: i32, y: i32| rects.iter().any(|b| x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h);
    // No overlaps, everything in the frame.
    let area: i32 = rects.iter().map(|b| b.w * b.h).sum();
    let mut count = 0;
    for y in 0..h {
        for x in 0..w {
            count += i32::from(inside(x, y));
        }
    }
    assert_eq!(area, count, "the strips never overlap");
    assert!(rects.iter().all(|b| b.x >= 0 && b.y >= 0 && b.x + b.w <= w && b.y + b.h <= h));
    // The four corner pixels are cut, the edges between them are whole.
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1), (2, 2), (w - 3, h - 3)] {
        assert!(!inside(x, y), "corner pixel {x},{y} is cut");
    }
    for (x, y) in [(r, 0), (w - r - 1, 0), (0, r), (w - 1, h - r - 1), (r, h - 1), (w / 2, h / 2)] {
        assert!(inside(x, y), "{x},{y} stays");
    }
    // Pixel centres inside the circle stay, those outside go: checked over the whole corner.
    for y in 0..r {
        for x in 0..r {
            let (dx, dy) = (r as f32 - x as f32 - 0.5, r as f32 - y as f32 - 0.5);
            let d = (dx * dx + dy * dy).sqrt();
            if d < r as f32 - 0.75 {
                assert!(inside(x, y), "{x},{y} lies well inside");
            } else if d > r as f32 + 0.75 {
                assert!(!inside(x, y), "{x},{y} lies well outside");
            }
        }
    }
    // Mirror symmetric in both directions.
    for y in 0..h {
        for x in 0..w {
            assert_eq!(inside(x, y), inside(w - 1 - x, y));
            assert_eq!(inside(x, y), inside(x, h - 1 - y));
        }
    }
    // Rows with the same inset share one strip: far fewer strips than rows.
    assert!(rects.len() < 2 * r as usize + 1);
    // A radius larger than the frame allows is cut to half the short side.
    assert!(!rounded_shape(10, 10, 50).is_empty());
}

#[test]
fn corner_bands_follow_the_curve_and_leave_the_client_alone() {
    let (r, b) = (16, 2);
    let shape = rounded_shape(r * 4, r * 4, r);
    for corner in Corner::ALL {
        let band = corner_band(corner, r, b);
        let on = |x: i32, y: i32| band.iter().any(|q| x >= q.x && x < q.x + q.w && y >= q.y && y < q.y + q.h);
        let (ox, oy) = corner.origin(r * 4, r * 4, r);
        let mut visible = 0;
        for y in 0..r {
            for x in 0..r {
                let shown = shape.iter().any(|q| {
                    let (fx, fy) = (ox + x, oy + y);
                    fx >= q.x && fx < q.x + q.w && fy >= q.y && fy < q.y + q.h
                });
                // Distance of the pixel centre from the shared centre of both curves.
                let cx = if ox == 0 { r as f32 - x as f32 - 0.5 } else { x as f32 + 0.5 };
                let cy = if oy == 0 { r as f32 - y as f32 - 0.5 } else { y as f32 + 0.5 };
                let d = (cx * cx + cy * cy).sqrt();
                if shown && on(x, y) {
                    visible += 1;
                }
                // Deep inside the inner curve the client shows; on the outer rim the border does.
                if d < (r - b) as f32 - 0.75 && cx > 0.0 && cy > 0.0 {
                    assert!(!on(x, y), "{corner:?}: {x},{y} covers the client");
                }
                if shown && d > (r - b) as f32 + 0.75 {
                    assert!(on(x, y), "{corner:?}: {x},{y} lacks the border");
                }
            }
        }
        assert!(visible >= 2 * r, "{corner:?}: a visible band ({visible} px)");
    }
    // The straight edges keep the border width.
    let tl = corner_band(Corner::TopLeft, r, b);
    assert!(tl.iter().any(|q| q.y == 0 && q.w == r), "full top rows");
    assert!(corner_band(Corner::TopLeft, 0, 2).is_empty());
}

#[test]
fn modern_frames_get_the_deep_titanium_tones_and_classic_stays() {
    use thanksos_common_rs::modern_ui::ModernPaletteId;
    let t = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#38bdf8");
    let plain = Palette::modern_frame(&t, ModernPaletteId::TitaniumNeon, false);
    assert_eq!(plain.title_active, (0x0d, 0x14, 0x20));
    assert_eq!(plain.border_inactive, (0x26, 0x38, 0x52));
    assert_ne!(plain.border_active, t.accent, "no accent without accent surfaces");
    let lit = Palette::modern_frame(&t, ModernPaletteId::TitaniumNeon, true);
    assert_eq!(lit.border_active, t.accent);
    assert_ne!(lit.title_active, plain.title_active, "a faint accent tint");
    assert_eq!(lit.title_inactive, plain.title_inactive);
    for p in [plain, lit] {
        assert!(theme::contrast_ratio_rgb(p.text_active, p.title_active) >= 4.5, "{p:?}");
        assert_ne!(p.border(true), p.border(false));
    }
    // Other palettes keep their own title surface.
    let o = ModernTokens::for_palette(ModernPaletteId::OledObsidian, false, "#38bdf8");
    assert_eq!(Palette::modern_frame(&o, ModernPaletteId::OledObsidian, false).title_active, o.sidebar);
    // Classic is untouched.
    assert_eq!(Palette::DARK.title_active, (0, 0, 0));
    assert_eq!(Palette::LIGHT.title_active, (0xff, 0xff, 0xff));
}

#[test]
fn invisible_ring_resizes_from_outside_the_frame() {
    let m = m2();
    assert_eq!((m.ring, m.icon), (12, 32));
    assert_eq!(m.ring_rect(Rect::new(400, 300, 804, 664)), Rect::new(388, 288, 828, 688));
    let hit = |x, y| m.ring_hit(x, y, (804, 664));
    assert_eq!(hit(0, 300), ResizeEdges::new(true, false, false, false));
    assert_eq!(hit(827, 300), ResizeEdges::new(false, true, false, false));
    assert_eq!(hit(400, 11), ResizeEdges::new(false, false, true, false));
    assert_eq!(hit(400, 676), ResizeEdges::new(false, false, false, true));
    assert_eq!(hit(3, 3), ResizeEdges::new(true, false, true, false));
    assert_eq!(hit(30, 3), ResizeEdges::new(true, false, true, false));
    assert_eq!(hit(827, 660), ResizeEdges::new(false, true, false, true));
    // A tiny frame never drags two opposite edges at once.
    for x in 0..m.ring * 2 + 4 {
        for y in 0..m.ring * 2 + 4 {
            let e = m.ring_hit(x, y, (4, 4));
            assert!(!(e.left && e.right) && !(e.top && e.bottom), "{x},{y}");
        }
    }
}

#[test]
fn icon_sits_left_of_the_title() {
    let (m, p) = (m2(), Palette::DARK);
    let icon = Icon::from_argb(1, 1, &[0xff11_22cc], 32).unwrap();
    let mut s = ShmSurface::new_offscreen(800, 60);
    draw(&mut s, None, &p, &m, &TitleLook { icon: Some(Arc::new(icon)), ..look(800) });
    assert_eq!(at(&s, 15, 30), p.title_active);
    assert_eq!((at(&s, 16, 14), at(&s, 47, 45)), ((0x11, 0x22, 0xcc), (0x11, 0x22, 0xcc)));
    assert_eq!((at(&s, 48, 30), at(&s, 20, 13)), (p.title_active, p.title_active));
}

#[test]
fn resize_cursors_match_the_edges() {
    let c = |l, r, t, b| edge_cursor(ResizeEdges::new(l, r, t, b));
    assert_eq!(c(true, false, true, false), CursorKind::ResizeNWSE);
    assert_eq!(c(false, true, false, true), CursorKind::ResizeNWSE);
    assert_eq!(c(false, true, true, false), CursorKind::ResizeNESW);
    assert_eq!(c(true, false, false, true), CursorKind::ResizeNESW);
    assert_eq!(c(true, false, false, false), CursorKind::ResizeEW);
    assert_eq!(c(false, false, true, false), CursorKind::ResizeNS);
}

#[test]
fn close_button_turns_red_on_hover_only() {
    let (m, p) = (m2(), Palette::DARK);
    let mut s = ShmSurface::new_offscreen(800, 60);
    let mut l = look(800);
    draw(&mut s, None, &p, &m, &l);
    assert_eq!(at(&s, 799, 0), p.title_active);
    l.hover = Some(Button::Close);
    draw(&mut s, None, &p, &m, &l);
    assert_eq!(at(&s, 799, 0), CLOSE_HOVER);
    assert_eq!(at(&s, 800 - 93, 0), p.title_active, "neighbour untouched");
    l.pressed = Some(Button::Close);
    draw(&mut s, None, &p, &m, &l);
    assert_eq!(at(&s, 799, 0), CLOSE_PRESSED);
    l.hover = Some(Button::Minimize);
    l.pressed = None;
    draw(&mut s, None, &p, &m, &l);
    assert_eq!(at(&s, 800 - 3 * 92, 0), p.hover);
    assert_eq!(at(&s, 799, 0), p.title_active);
}

#[test]
fn maximize_glyph_changes_to_restore() {
    let (m, p) = (m2(), Palette::DARK);
    let cells = |maximized| {
        let mut s = ShmSurface::new_offscreen(800, 60);
        draw(&mut s, None, &p, &m, &TitleLook { maximized, ..look(800) });
        s.pixels().to_vec()
    };
    assert_ne!(cells(false), cells(true));
}

#[test]
fn title_text_is_drawn_and_never_reaches_the_buttons() {
    let Some(mut t) = TextEngine::new(None) else { return };
    let (m, p) = (m2(), Palette::DARK);
    let mut s = ShmSurface::new_offscreen(500, 60);
    let l = TitleLook { text: "W".repeat(400), ..look(500) };
    draw(&mut s, Some(&mut t), &p, &m, &l);
    let lit = |x0: i32, x1: i32| (x0..x1).any(|x| (0..60).any(|y| at(&s, x, y) != p.title_active));
    let buttons = 500 - 3 * 92;
    assert!(lit(16, buttons - 16), "title text missing");
    assert!(!lit(buttons - 16, buttons), "text runs into the buttons");
    assert!(!lit(0, 14));
}

#[test]
fn palettes_keep_titles_readable_and_borders_distinct() {
    use thanksos_common_rs::modern_ui::ModernPaletteId;
    let mut all = vec![Palette::DARK, Palette::LIGHT];
    for id in ModernPaletteId::ALL {
        all.push(Palette::modern(&ModernTokens::for_palette(id, false, "#38bdf8")));
        all.push(Palette::modern(&ModernTokens::for_palette(id, true, "#38bdf8")));
        for light in [false, true] {
            for accent in [false, true] {
                let t = ModernTokens::for_palette(id, light, "#38bdf8");
                all.push(Palette::modern_frame(&t, id, accent));
            }
        }
    }
    for p in all {
        assert!(theme::contrast_ratio_rgb(p.text_active, p.title_active) >= 4.5, "{p:?}");
        assert!(theme::contrast_ratio_rgb(p.text_inactive, p.title_inactive) >= 4.5, "{p:?}");
        assert_ne!(p.border(true), p.border(false));
        assert_ne!(p.hover, p.title_active);
    }
    assert_eq!(pixel((0x12, 0x34, 0x56)), 0x123456);
}

#[test]
fn format_title_appends_not_responding_without_duplicating() {
    assert_eq!(format_title("Notes", false), "Notes");
    assert_eq!(format_title("Notes", true), "Notes (Not Responding)");
    assert_eq!(format_title("", true), "(Not Responding)");
    assert_eq!(format_title("   ", true), "(Not Responding)");
    assert_eq!(
        format_title("Notes (Not Responding)", true),
        "Notes (Not Responding)"
    );
    assert_eq!(
        format_title("Notes (Not responding)", true),
        "Notes (Not responding)"
    );
}

#[test]
fn hung_title_dims_and_desaturates_text() {
    let dark_dim = dim_hung_ink(Palette::DARK.text_active, Palette::DARK.title_active);
    assert_ne!(dark_dim, Palette::DARK.text_active);
    assert!(dark_dim.0 < Palette::DARK.text_active.0);
    assert!(theme::contrast_ratio_rgb(dark_dim, Palette::DARK.title_active) >= 4.5);

    let light_dim = dim_hung_ink(Palette::LIGHT.text_active, Palette::LIGHT.title_active);
    assert_ne!(light_dim, Palette::LIGHT.text_active);
    assert!(light_dim.0 > Palette::LIGHT.text_active.0);
    assert!(theme::contrast_ratio_rgb(light_dim, Palette::LIGHT.title_active) >= 4.5);

    // Saturated ink becomes desaturated when dimmed toward a neutral background.
    let sat_dim = dim_hung_ink((255, 60, 40), (20, 20, 20));
    assert_eq!(sat_dim.0, sat_dim.1);
    assert_eq!(sat_dim.1, sat_dim.2);

    // Rendered pixels differ between normal and hung title bars.
    let Some(mut t) = TextEngine::new(None) else { return };
    let (m, p) = (m2(), Palette::DARK);
    let mut s_ok = ShmSurface::new_offscreen(600, 60);
    let mut s_hung = ShmSurface::new_offscreen(600, 60);
    let normal = TitleLook { text: format_title("Editor", false), hung: false, ..look(600) };
    let frozen = TitleLook { text: format_title("Editor", true), hung: true, ..look(600) };
    draw(&mut s_ok, Some(&mut t), &p, &m, &normal);
    draw(&mut s_hung, Some(&mut t), &p, &m, &frozen);
    assert_ne!(s_ok.pixels(), s_hung.pixels());
}

const STYLES: [ButtonStyle; 3] = [ButtonStyle::Classic, ButtonStyle::Modern, ButtonStyle::Dots];

#[test]
fn classic_style_keeps_the_old_metrics_and_pixels() {
    assert_eq!(m2(), m2().with_style(ButtonStyle::Classic), "classic is the default");
    let m = m2().with_style(ButtonStyle::Classic);
    assert_eq!((m.cell, m.lead, m.buttons_span(ALL)), (92, 0, 276));
    // Same cells as before on both sides.
    assert_eq!([m.cell_x(0, 800), m.cell_x(1, 800), m.cell_x(2, 800)], [708, 616, 524]);
    let l = m.with_look(ButtonSide::Left, 0);
    assert_eq!([l.cell_x(0, 800), l.cell_x(1, 800), l.cell_x(2, 800)], [0, 92, 184]);
    assert_eq!(m.cell_index(1), Some(0));
    assert_eq!(m.cell_index(92), Some(0));
    assert_eq!(m.cell_index(93), Some(1));
    assert_eq!(m.cell_index(0), None);
}

#[test]
fn every_style_hits_each_button_where_it_is_drawn_on_both_sides() {
    for style in STYLES {
        for side in [ButtonSide::Right, ButtonSide::Left] {
            let m = m2().with_look(side, 0).with_style(style);
            let e = m.extents(true, false);
            let (tx, ty, tw, th) = m.title_rect(800, e);
            for (i, b) in ALL.list(side).enumerate() {
                // The middle of the drawn button.
                let mid = m.cell_x(i as i32, tw) + m.cell / 2;
                assert_eq!(m.hit(tx + mid, ty + th / 2, (800, 600), e, ALL, true), Hit::Button(b), "{style:?} {side:?} {b:?}");
                // Generous target: the whole cell, top to bottom of the strip.
                for x in [m.cell_x(i as i32, tw), m.cell_x(i as i32, tw) + m.cell - 1] {
                    for y in [ty + th / 4, ty + th - 1] {
                        assert_eq!(m.hit(tx + x, y, (800, 600), e, ALL, false), Hit::Button(b), "{style:?} {side:?} {b:?} {x},{y}");
                    }
                }
            }
            // The inset before the first cell still reaches the outermost (close) button.
            let corner = match side { ButtonSide::Right => tx + tw - 1, ButtonSide::Left => tx };
            assert_eq!(m.hit(corner, ty + th / 2, (800, 600), e, ALL, false), Hit::Button(Button::Close), "{style:?} {side:?}");
            // Right after the group: title again.
            let span = m.buttons_span(ALL);
            let past = match side { ButtonSide::Right => tx + tw - span - 1, ButtonSide::Left => tx + span };
            assert_eq!(m.hit(past, ty + th / 2, (800, 600), e, ALL, false), Hit::Title, "{style:?} {side:?}");
            // Maximized: the very corner pixel closes in every style.
            let max = m.extents(true, true);
            let edge = match side { ButtonSide::Right => 799, ButtonSide::Left => 0 };
            assert_eq!(m.hit(edge, 0, (800, 600), max, ALL, true), Hit::Button(Button::Close), "{style:?} {side:?}");
        }
    }
}

#[test]
fn every_lit_pixel_of_a_hovered_button_lies_on_its_own_target() {
    for style in STYLES {
        for side in [ButtonSide::Right, ButtonSide::Left] {
            let m = m2().with_look(side, 0).with_style(style);
            let e = m.extents(true, false);
            let (tx, ty, tw, th) = m.title_rect(800, e);
            let p = Palette::DARK;
            let mut idle = ShmSurface::new_offscreen(tw as u32, th as u32);
            draw(&mut idle, None, &p, &m, &TitleLook { w: tw, h: th, side, style, ..look(tw) });
            for b in [Button::Minimize, Button::Maximize, Button::Close] {
                let mut s = ShmSurface::new_offscreen(tw as u32, th as u32);
                draw(&mut s, None, &p, &m, &TitleLook { w: tw, h: th, hover: Some(b), side, style, ..look(tw) });
                let mut lit = 0;
                for y in 0..th {
                    for x in 0..tw {
                        if at(&s, x, y) == at(&idle, x, y) || style == ButtonStyle::Dots {
                            continue;
                        }
                        lit += 1;
                        let hit = m.hit(tx + x, ty + y, (800, 600), e, ALL, false);
                        assert_eq!(hit, Hit::Button(b), "{style:?} {side:?} {b:?} lit at {x},{y}");
                    }
                }
                assert!(style == ButtonStyle::Dots || lit > 100, "{style:?} {side:?} {b:?}: hover shows");
            }
        }
    }
}

#[test]
fn modern_pills_are_rounded_inset_and_crimson_for_close() {
    for side in [ButtonSide::Right, ButtonSide::Left] {
        let m = m2().with_look(side, 0).with_style(ButtonStyle::Modern);
        let p = Palette::DARK;
        let (w, h) = (800, 60);
        let mut s = ShmSurface::new_offscreen(w as u32, h as u32);
        draw(&mut s, None, &p, &m, &TitleLook { hover: Some(Button::Close), side, style: ButtonStyle::Modern, ..look(w) });
        let (x, y, pw, ph) = pill_rect(&m, 0, w, h);
        assert_eq!(m.radius, 0);
        assert_eq!((pw, ph), (80, 44), "38 x 22 logical px at 200 %");
        // Inset from the bar edges: the bar end and the strip top stay title colour.
        let end = match side { ButtonSide::Right => w - 1, ButtonSide::Left => 0 };
        assert_eq!(at(&s, end, h / 2), p.title_active, "{side:?}: inset from the end");
        assert_eq!(at(&s, x + pw / 2, 0), p.title_active, "{side:?}: inset from the top");
        // Crimson body, rounded corners (the corner pixel is not crimson), white cross.
        assert_eq!(at(&s, x + 4, y + ph / 2), PILL_CLOSE_HOVER, "{side:?}");
        assert_ne!(at(&s, x, y), PILL_CLOSE_HOVER, "{side:?}: rounded corner");
        assert_eq!(at(&s, x + pw / 2, y + ph / 2), (0xff, 0xff, 0xff), "{side:?}: cross centre");
        // Pressed is darker crimson; other buttons get the subtle titanium fill.
        draw(&mut s, None, &p, &m, &TitleLook { hover: Some(Button::Close), pressed: Some(Button::Close), side, style: ButtonStyle::Modern, ..look(w) });
        assert_eq!(at(&s, x + 4, y + ph / 2), PILL_CLOSE_PRESSED);
        draw(&mut s, None, &p, &m, &TitleLook { hover: Some(Button::Minimize), side, style: ButtonStyle::Modern, ..look(w) });
        let idx = ALL.list(side).position(|b| b == Button::Minimize).unwrap() as i32;
        let (mx, my, _, mh) = pill_rect(&m, idx, w, h);
        assert_eq!(at(&s, mx + 4, my + mh / 2), PILL_HOVER_DARK);
        // A light title bar gets the light pill.
        let lp = Palette::LIGHT;
        draw(&mut s, None, &lp, &m, &TitleLook { hover: Some(Button::Minimize), side, style: ButtonStyle::Modern, ..look(w) });
        assert_eq!(at(&s, mx + 4, my + mh / 2), PILL_HOVER_LIGHT);
    }
}

#[test]
fn modern_restore_glyph_differs_from_maximize() {
    let m = m2().with_style(ButtonStyle::Modern);
    let cells = |maximized| {
        let mut s = ShmSurface::new_offscreen(800, 60);
        draw(&mut s, None, &Palette::DARK, &m, &TitleLook { maximized, style: ButtonStyle::Modern, ..look(800) });
        s.pixels().to_vec()
    };
    assert_ne!(cells(false), cells(true));
}

#[test]
fn color_dots_are_round_colored_and_muted_when_inactive() {
    for side in [ButtonSide::Right, ButtonSide::Left] {
        let m = m2().with_look(side, 0).with_style(ButtonStyle::Dots);
        let p = Palette::DARK;
        let (w, h) = (800, 60);
        let mut s = ShmSurface::new_offscreen(w as u32, h as u32);
        let dots = TitleLook { side, style: ButtonStyle::Dots, ..look(w) };
        draw(&mut s, None, &p, &m, &dots);
        for (i, b) in ALL.list(side).enumerate() {
            let (cx, cy, r) = dot_circle(&m, i as i32, w, h);
            assert_eq!(r, 13.0, "13 logical px wide at 200 %");
            let want = match b { Button::Close => DOT_CLOSE, Button::Minimize => DOT_MINIMIZE, Button::Maximize => DOT_MAXIMIZE };
            assert_eq!(at(&s, cx as i32, cy as i32), want, "{side:?} {b:?} centre, no glyph while idle");
            assert_eq!(at(&s, (cx + r - 3.0) as i32, cy as i32), want, "{side:?} {b:?} solid to the rim");
            // Round: the bounding-box corner stays title colour.
            assert_eq!(at(&s, (cx - r) as i32, (cy - r) as i32), p.title_active, "{side:?} {b:?}");
        }
        // Close is the outermost dot on both sides.
        let (cx, _, _) = dot_circle(&m, 0, w, h);
        assert!(match side { ButtonSide::Right => cx > 700.0, ButtonSide::Left => cx < 60.0 }, "{side:?}");
        // A background window shows muted slate dots.
        draw(&mut s, None, &p, &m, &TitleLook { active: false, ..dots.clone() });
        let (cx, cy, _) = dot_circle(&m, 0, w, h);
        assert_eq!(at(&s, cx as i32, cy as i32), DOT_MUTED_DARK);
        // Hovering any dot lights the group and draws dark glyphs inside every dot.
        draw(&mut s, None, &p, &m, &TitleLook { active: false, hover: Some(Button::Minimize), ..dots.clone() });
        for (i, b) in ALL.list(side).enumerate() {
            let (cx, cy, _) = dot_circle(&m, i as i32, w, h);
            let c = at(&s, cx as i32, cy as i32);
            let lum = |c: Rgb| u32::from(c.0) + u32::from(c.1) + u32::from(c.2);
            assert!(lum(c) < lum(DOT_MAXIMIZE.min(DOT_CLOSE)), "{side:?} {b:?}: dark glyph at the centre, got {c:?}");
        }
        // The hovered dot glows: a halo outside its rim.
        let idx = ALL.list(side).position(|b| b == Button::Minimize).unwrap() as i32;
        let (cx, cy, r) = dot_circle(&m, idx, w, h);
        assert_ne!(at(&s, (cx + r + 1.0) as i32, cy as i32), p.title_active, "{side:?}: halo");
    }
    // Light title bars get light muted dots.
    assert_eq!(dot_color(Button::Close, false, false, (0xff, 0xff, 0xff)), DOT_MUTED_LIGHT);
    assert_eq!(dot_color(Button::Close, false, true, (0xff, 0xff, 0xff)), DOT_CLOSE);
}

#[test]
fn titles_never_run_into_modern_or_dot_buttons() {
    let Some(mut t) = TextEngine::new(None) else { return };
    for style in [ButtonStyle::Modern, ButtonStyle::Dots] {
        for side in [ButtonSide::Right, ButtonSide::Left] {
            let m = m2().with_look(side, 0).with_style(style);
            let p = Palette::DARK;
            let mut s = ShmSurface::new_offscreen(500, 60);
            let l = TitleLook { text: "W".repeat(400), side, style, ..look(500) };
            draw(&mut s, Some(&mut t), &p, &m, &l);
            let mut idle = ShmSurface::new_offscreen(500, 60);
            draw(&mut idle, None, &p, &m, &TitleLook { text: String::new(), side, style, ..look(500) });
            let span = m.buttons_span(ALL);
            let (b0, b1) = match side { ButtonSide::Right => (500 - span, 500), ButtonSide::Left => (0, span) };
            for x in b0..b1 {
                for y in 0..60 {
                    assert_eq!(at(&s, x, y), at(&idle, x, y), "{style:?} {side:?}: text over the buttons at {x},{y}");
                }
            }
        }
    }
}

fn covered(rects: &[Rect], x: i32, y: i32) -> bool {
    rects.iter().any(|b| x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h)
}

#[test]
fn squircle_frame_shape_is_symmetric_exact_and_square_at_zero_radius() {
    assert!(squircle_shape(800, 600, 0).is_empty(), "corner_radius 0: no shape, the plain rectangle");
    // n = 2 reproduces the quarter-circle shape bit for bit.
    for r in [4, 9, 16, 48] {
        assert_eq!(rounded_shape_n(300, 200, r, 2.0), rounded_shape(300, 200, r));
        assert_eq!(corner_band_n(Corner::TopRight, r, 2, 2.0), corner_band(Corner::TopRight, r, 2));
    }
    for (w, h, r) in [(200, 120, 16), (641, 333, 48), (90, 31, 15)] {
        let sq = squircle_shape(w, h, r);
        let circle = rounded_shape(w, h, r);
        let area: i32 = sq.iter().map(|b| b.w * b.h).sum();
        let mut count = 0;
        for y in 0..h {
            for x in 0..w {
                let c = covered(&sq, x, y);
                count += i32::from(c);
                assert_eq!(c, covered(&sq, w - 1 - x, y), "{w}x{h} r{r}: x mirror at {x},{y}");
                assert_eq!(c, covered(&sq, x, h - 1 - y), "{w}x{h} r{r}: y mirror at {x},{y}");
                // The squircle keeps every pixel the circle keeps (it is the fuller curve).
                if covered(&circle, x, y) {
                    assert!(c, "{w}x{h} r{r}: {x},{y} kept by the circle");
                }
            }
        }
        assert_eq!(area, count, "strips never overlap");
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            assert!(!covered(&sq, x, y), "corner {x},{y} cut");
        }
        // Pixel centres well inside the superellipse stay, those well outside go.
        let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
        for y in 0..h {
            for x in 0..w {
                let d = sdf_squircle(x as f32 + 0.5 - hw, y as f32 + 0.5 - hh, hw, hh, r as f32, CORNER_EXPONENT);
                if d < -0.75 {
                    assert!(covered(&sq, x, y), "{x},{y} inside");
                } else if d > 0.75 {
                    assert!(!covered(&sq, x, y), "{x},{y} outside");
                }
            }
        }
        // Runs of equal insets merge: at most one strip per corner row.
        assert!(sq.len() <= 2 * r as usize + 1);
    }
}

#[test]
fn squircle_corner_bands_follow_the_curve() {
    let (r, b) = (24, 3);
    let shape = squircle_shape(r * 4, r * 4, r);
    for corner in Corner::ALL {
        let band = squircle_corner_band(corner, r, b);
        let (ox, oy) = corner.origin(r * 4, r * 4, r);
        let mut visible = 0;
        for y in 0..r {
            for x in 0..r {
                let shown = covered(&shape, ox + x, oy + y);
                let on = covered(&band, x, y);
                visible += i32::from(shown && on);
                // Offsets from the shared arc centre, in the superellipse's own norm.
                let cx = if ox == 0 { r as f32 - x as f32 - 0.5 } else { x as f32 + 0.5 };
                let cy = if oy == 0 { r as f32 - y as f32 - 0.5 } else { y as f32 + 0.5 };
                if cx > 0.0 && cy > 0.0 {
                    let n4 = (cx.powi(4) + cy.powi(4)).powf(0.25);
                    if n4 < (r - b) as f32 - 0.75 {
                        assert!(!on, "{corner:?}: {x},{y} covers the client");
                    }
                    if shown && n4 > (r - b) as f32 + 0.75 {
                        assert!(on, "{corner:?}: {x},{y} lacks the border");
                    }
                }
            }
        }
        assert!(visible >= 2 * r, "{corner:?}: {visible} px of border");
    }
    // Mirror images of each other.
    let tl = squircle_corner_band(Corner::TopLeft, r, b);
    let br = squircle_corner_band(Corner::BottomRight, r, b);
    for y in 0..r {
        for x in 0..r {
            assert_eq!(covered(&tl, x, y), covered(&br, r - 1 - x, r - 1 - y));
        }
    }
}

#[test]
fn modern_pill_hover_is_antialiased_and_symmetric_at_every_scale() {
    for scale in [1.0f32, 1.5, 2.0] {
        let m = Metrics::new(scale, 31).with_style(ButtonStyle::Modern);
        let h = (31.0 * scale).round() as i32;
        let w = (400.0 * scale) as i32;
        let p = Palette::DARK;
        let mut s = ShmSurface::new_offscreen(w as u32, h as u32);
        let lk = TitleLook { h, hover: Some(Button::Minimize), style: ButtonStyle::Modern, ..look(w) };
        draw(&mut s, None, &p, &m, &lk);
        let idx = ALL.list(ButtonSide::Right).position(|b| b == Button::Minimize).unwrap() as i32;
        let (x, y, pw, ph) = pill_rect(&m, idx, w, h);
        // Corners are the title colour, the body the pill colour, the curve blended in between.
        assert_eq!(at(&s, x, y), p.title_active, "{scale}: corner pixel cut");
        assert_eq!(at(&s, x + pw / 2, y + 1), PILL_HOVER_DARK, "{scale}: top edge solid");
        let mut rim = 0;
        for yy in y..y + ph {
            for xx in x..x + pw {
                let c = at(&s, xx, yy);
                let mirror = at(&s, 2 * x + pw - 1 - xx, yy);
                let close = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs() <= 1;
                assert!(close(c.0, mirror.0) && close(c.1, mirror.1) && close(c.2, mirror.2), "{scale}: mirror at {xx},{yy}");
                if c != p.title_active && c != PILL_HOVER_DARK && (yy < y + 3 || yy >= y + ph - 3) && (xx < x + 6 || xx >= x + pw - 6) {
                    rim += 1;
                }
            }
        }
        assert!(rim >= 8, "{scale}: anti-aliased corner rim ({rim} blended px)");
        // Every pixel stays between the bar and the pill colour (no overshoot, no halo).
        for xx in x..x + 4 {
            let c = at(&s, xx, y);
            assert!(c.2 >= p.title_active.2 && c.2 <= PILL_HOVER_DARK.2.max(p.title_active.2), "{scale}");
        }
    }
}

#[test]
fn color_dots_are_crisp_antialiased_circles_at_every_scale() {
    for scale in [1.0f32, 1.5, 2.0] {
        let m = Metrics::new(scale, 31).with_style(ButtonStyle::Dots);
        let h = (31.0 * scale).round() as i32;
        let w = (300.0 * scale) as i32;
        let bg = Palette::DARK.title_active;
        let mut s = ShmSurface::new_offscreen(w as u32, h as u32);
        draw(&mut s, None, &Palette::DARK, &m, &TitleLook { h, style: ButtonStyle::Dots, ..look(w) });
        let idx = ALL.list(ButtonSide::Right).position(|b| b == Button::Close).unwrap() as i32;
        let (cx, cy, r) = dot_circle(&m, idx, w, h);
        assert_eq!(at(&s, cx as i32, cy as i32), DOT_CLOSE, "{scale}: solid centre");
        let reach = r.ceil() as i32 + 2;
        let (mut rim, mut checked) = (0, 0);
        for y in (cy as i32 - reach).max(0)..(cy as i32 + reach).min(h) {
            for x in cx as i32 - reach..cx as i32 + reach {
                let c = at(&s, x, y);
                let d = sdf_circle(x as f32 + 0.5, y as f32 + 0.5, cx, cy, r);
                if d < -0.5 {
                    assert_eq!(c, DOT_CLOSE, "{scale}: {x},{y} inside");
                } else if d > 0.5 {
                    assert_eq!(c, bg, "{scale}: {x},{y} outside");
                } else {
                    // The one-pixel rim: exactly the analytic coverage of the dot colour.
                    let cov = aa_coverage(d);
                    let want = mix_rgb(bg, DOT_CLOSE, cov);
                    assert!((i32::from(c.0) - i32::from(want.0)).abs() <= 1, "{scale}: rim {x},{y}");
                    if cov > 0.05 && cov < 0.95 {
                        rim += 1;
                    }
                }
                checked += 1;
            }
        }
        assert!(checked > 0 && rim >= 4, "{scale}: blended rim pixels {rim}");
    }
}

#[test]
fn classic_buttons_and_square_frames_ignore_the_squircle_math() {
    // Classic draws no curve at all: every title pixel is the bar, a flat cell or a glyph colour.
    let m = m2();
    let p = Palette::DARK;
    let w = 600;
    let mut s = ShmSurface::new_offscreen(w as u32, 60);
    draw(&mut s, None, &p, &m, &TitleLook { hover: Some(Button::Close), ..look(w) });
    let x = m.cell_x(0, w);
    assert_eq!(at(&s, x, 0), CLOSE_HOVER, "square close cell corner");
    assert_eq!(at(&s, x + m.button_w - 1, 59), CLOSE_HOVER);
    assert_eq!(aa_coverage(-1.0), 1.0);
    assert_eq!(aa_coverage(1.0), 0.0);
    assert_eq!(m.corner_radius_for((800, 600), m.extents(true, false), true), 0);
}

#[test]
fn title_active_override_sets_exact_rgb_and_keeps_readable_contrast() {
    let dir = std::env::temp_dir().join(format!("thanksos-wm-title-override-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("config.json");
    std::fs::write(&cfg, r##"{"title_active": "#E81123", "title_follow_accent": false}"##).unwrap();

    let look = FrameLook::read_from(std::slice::from_ref(&cfg));
    assert_eq!(look.title_active, Some((0xe8, 0x11, 0x23)));
    assert!(!look.title_follow_accent);

    for base in [
        Palette::DARK,
        Palette::LIGHT,
        Palette::modern_frame(
            &ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#38bdf8"),
            ModernPaletteId::TitaniumNeon,
            false,
        ),
    ] {
        let p = base.apply_title_override(&look, (0x00, 0x78, 0xd7));
        assert_eq!(p.title_active, (0xe8, 0x11, 0x23));
        assert!(theme::contrast_ratio_rgb(p.text_active, p.title_active) >= 4.5, "{p:?}");
        assert!(theme::contrast_ratio_rgb(p.text_active, p.hover) >= 4.5, "{p:?}");
        assert_ne!(p.hover, p.title_active);
        assert_ne!(p.pressed, p.hover);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn title_follow_accent_uses_theme_accent_and_ensures_contrast_across_hues() {
    let look = FrameLook {
        title_active: Some((0x10, 0x7c, 0x10)),
        title_follow_accent: true,
        ..FrameLook::default()
    };
    for accent in [
        (0x00, 0x78, 0xd7),
        (0xe8, 0x11, 0x23),
        (0xff, 0xb9, 0x00),
        (0x14, 0xf1, 0x95),
        (0x00, 0xcc, 0x6a),
        (0x00, 0x00, 0x00),
        (0xff, 0xff, 0xff),
    ] {
        for base in [Palette::DARK, Palette::LIGHT] {
            let p = base.apply_title_override(&look, accent);
            assert_eq!(p.title_active, accent, "follow_accent wins over title_active");
            assert!(theme::contrast_ratio_rgb(p.text_active, p.title_active) >= 4.5, "{accent:?} -> {p:?}");
            assert!(theme::contrast_ratio_rgb(p.text_active, p.hover) >= 4.5, "{accent:?} -> {p:?}");
            assert_ne!(p.hover, p.title_active, "{accent:?}");
        }
    }
}

#[test]
fn null_title_active_without_follow_accent_preserves_theme_defaults() {
    let dir = std::env::temp_dir().join(format!("thanksos-wm-title-reset-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("config.json");
    std::fs::write(&cfg, r#"{"title_active": null, "title_follow_accent": false}"#).unwrap();

    let look = FrameLook::read_from(&[cfg]);
    assert_eq!(look.title_active, None);
    assert!(!look.title_follow_accent);

    let accent = (0xe8, 0x11, 0x23);
    assert_eq!(Palette::DARK.apply_title_override(&look, accent), Palette::DARK);
    assert_eq!(Palette::LIGHT.apply_title_override(&look, accent), Palette::LIGHT);
    let mod_tok = ModernTokens::for_palette(ModernPaletteId::TitaniumNeon, false, "#38bdf8");
    let mod_pal = Palette::modern_frame(&mod_tok, ModernPaletteId::TitaniumNeon, false);
    assert_eq!(mod_pal.apply_title_override(&look, accent), mod_pal);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn modern_g2_aa_corners_produce_smooth_8bit_ramp_with_zero_join_notch() {
    // Classic stays 0 by default; Modern defaults to 10 lpx (20 px at 200%, patch = 22 px).
    assert_eq!(effective_corner_radius_lpx(UiStyle::Classic, 0), 0);
    assert_eq!(effective_corner_radius_lpx(UiStyle::Classic, 8), 8);
    assert_eq!(effective_corner_radius_lpx(UiStyle::Modern, 0), MODERN_CORNER_RADIUS_LPX);
    assert_eq!(effective_corner_radius_lpx(UiStyle::Modern, 12), 12);
    assert_eq!(g2_corner_patch_side(20), 22);

    // Verify the superellipse and the straight-edge join.
    let r20 = 20.0f32;
    let patch20 = g2_corner_patch_side(20);
    let mut prev_oc = 1.0f32;
    let mut saw_subpixel_ease = 0usize;
    for x in (0..patch20).rev() {
        let (oc, _) = corner_pixel_coverage(Corner::TopLeft, x, 0, 20, patch20, 2);
        // Strictly monotonic ease-out from 1.0 -> 0.0 along the top edge with ZERO jump!
        assert!(
            oc <= prev_oc + 1e-5,
            "non-monotonic top edge at x={x}: {oc} > {prev_oc}"
        );
        assert!(
            prev_oc - oc < 0.25,
            "abrupt notch at x={x}: drop {:.3} >= 0.25",
            prev_oc - oc
        );
        if oc > 0.01 && oc < 0.99 {
            saw_subpixel_ease += 1;
        }
        prev_oc = oc;
    }
    assert!(
        saw_subpixel_ease >= 7,
        "G2 ease-in along top edge must span >= 7 smooth subpixel steps, got {saw_subpixel_ease}"
    );
    // At x = patch20 - 1 (past R), curve meets straight edge identically!
    let sd_join = g2_corner_sdf((patch20 - 1) as f32 + 0.5, 0.5, r20);
    assert!((sd_join + 0.5).abs() < 1e-5, "exact straight-edge join sd={sd_join}");

    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let m = Metrics::new(scale, 31)
            .with_look(ButtonSide::Right, effective_corner_radius_lpx(UiStyle::Modern, 0));
        let r = m.radius;
        let patch = g2_corner_patch_side(r);
        let b = m.border;
        assert!(r >= 10, "scale {scale}: radius {r}");
        assert!(patch < m.title, "scale {scale}: G2 patch {patch} fits inside titlebar {}", m.title);

        let backdrop_col = (240u8, 60u8, 20u8);
        let border_col = (40u8, 56u8, 82u8);
        let interior_col = (13u8, 20u8, 32u8);
        let backdrop = vec![backdrop_col; (patch * patch) as usize];

        for corner in Corner::ALL {
            let bgra = render_aa_corner_bgra(
                corner,
                r,
                patch,
                b,
                &backdrop,
                border_col,
                interior_col,
                false,
            );
            let mut intermediate_outer = 0usize;
            let mut distinct_reds = std::collections::HashSet::new();
            for ly in 0..patch {
                for lx in 0..patch {
                    let (oc, ic) = corner_pixel_coverage(corner, lx, ly, r, patch, b);
                    let o = ((ly * patch + lx) * 4) as usize;
                    let px = (bgra[o + 2], bgra[o + 1], bgra[o]);
                    if px.0 > border_col.0 && px.0 < backdrop_col.0 {
                        distinct_reds.insert(px.0);
                    }
                    if oc > 0.02 && oc < 0.98 {
                        intermediate_outer += 1;
                        assert!(
                            px.0 > border_col.0 && px.0 < backdrop_col.0,
                            "scale {scale} {corner:?} ({lx},{ly}) oc={oc:.3} px={px:?}"
                        );

                    } else if oc >= 0.999 && ic <= 0.001 {
                        assert_eq!(px, border_col, "solid border band");
                    } else if ic >= 0.999 {
                        assert_eq!(px, interior_col, "interior pixel");
                    }
                }
            }
            assert!(
                intermediate_outer >= 12,
                "scale {scale} {corner:?}: expected >= 12 G2 AA outer pixels, got {intermediate_outer}"
            );
            assert!(
                distinct_reds.len() >= 8,
                "scale {scale} {corner:?}: expected >= 8 distinct 8-bit AA levels, got {}",
                distinct_reds.len()
            );

            // Piece shape cuts out both exterior holes AND fully-interior pixels.
            let piece_rects = g2_aa_corner_piece_shape(corner, r, patch, b);
            let covers = |x: i32, y: i32| {
                piece_rects.iter().any(|rc| x >= rc.x && x < rc.x + rc.w && y >= rc.y && y < rc.y + rc.h)
            };
            let (vx, vy) = match corner {
                Corner::TopLeft => (0, 0),
                Corner::TopRight => (patch - 1, 0),
                Corner::BottomLeft => (0, patch - 1),
                Corner::BottomRight => (patch - 1, patch - 1),
            };
            assert!(!covers(vx, vy), "{corner:?}: outer vertex cut");
            assert!(!covers(patch - 1 - vx, patch - 1 - vy), "{corner:?}: inner interior cut");
        }
    }
}

#[test]
fn csd_pieces_cover_only_the_fractional_superellipse_rim() {
    let r = 20;
    let patch = g2_corner_patch_side(r);
    let shape = g2_aa_outer_shape(800, 600, r);
    let drag = g2_drag_shape(800, 600, r);
    for corner in Corner::ALL {
        let band = g2_aa_corner_piece_shape(corner, r, patch, 0);
        let (ox, oy) = corner.origin(800, 600, patch);
        for y in 0..patch {
            for x in 0..patch {
                let (u, v) = canonical_corner_xy(corner, x, y, patch);
                let inside = |a: f32, b: f32| {
                    let term = |d: f32| (1.0 - d / 20.0).max(0.0).powf(3.10);
                    term(a) + term(b) <= 1.0
                };
                assert_eq!(covered(&drag, ox + x, oy + y), inside(u as f32 + 0.5, v as f32 + 0.5));
                let (oc, ic) = corner_pixel_coverage(corner, x, y, r, patch, 0);
                assert_eq!(oc, ic);
                assert_eq!(covered(&shape, ox + x, oy + y), oc >= AA_OUTER_CUT_EPS);
                assert_eq!(covered(&band, x, y), (AA_OUTER_CUT_EPS..AA_INNER_SOLID_EPS).contains(&oc));
                if !inside((u + 1) as f32, (v + 1) as f32) {
                    assert_eq!(oc, 0.0, "outside pixel {u},{v}");
                }
            }
        }
    }
}

#[test]
fn extract_corner_backdrop_excludes_own_frame_and_probes_live_outside_pixels() {
    let r = 20;
    let patch = g2_corner_patch_side(r);
    let backdrop = (20u8, 220u8, 240u8);
    let poison = (255u8, 0u8, 255u8);
    for exclude in [BackdropExclude::None, BackdropExclude::DragShape, BackdropExclude::SettledAaShape] {
        for corner in Corner::ALL {
            let w = patch + 2;
            let h = patch + 2;
            let mut rgb = vec![0u8; (w * h * 3) as usize];
            for dy in 0..h {
                for dx in 0..w {
                    let (rx, ry) = (dx - 1, dy - 1);
                    let is_bg = is_true_backdrop_pixel_f(corner, rx, ry, r as f32, patch, exclude);
                    let col = if is_bg { backdrop } else { poison };
                    let i = ((dy * w + dx) * 3) as usize;
                    rgb[i] = col.0;
                    rgb[i + 1] = col.1;
                    rgb[i + 2] = col.2;
                }
            }
            let cap = CornerCapture { x0: -1, y0: -1, w, h, rgb };
            let out = extract_corner_backdrop(corner, r, patch, Some(&cap), exclude, (0, 0, 0));
            for ly in 0..patch {
                for lx in 0..patch {
                    let (oc, _) = corner_pixel_coverage(corner, lx, ly, r, patch, 2);
                    if oc > 0.0 && oc < 1.0 {
                        assert_eq!(
                            out[(ly * patch + lx) as usize],
                            backdrop,
                            "{exclude:?} {corner:?} ({lx},{ly}) must NEVER read own frame pixels"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn t91_shadow_strips_are_disjoint_seam_free_and_hit_255_on_white_edges() {
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let m = Metrics::new(scale, 31).with_look_f(ButtonSide::Right, 23.6);
        let e = m.extents(true, false);
        let r_ssd = m.corner_radius_for_f((800, 600), e, true);
        let r_csd = m.corner_radius_for_f((800, 600), Extents::NONE, true);
        assert!((r_ssd - 23.6 * scale).abs() < 0.05, "scale {scale}: SSD radius {r_ssd} == CSD {r_csd}");
        assert!((r_csd - 23.6 * scale).abs() < 0.05);

        let patch = g2_corner_patch_side_f(r_ssd);
        let outer = Rect::new(200, 150, 800, 600);
        let pads = thanksos_ui::math_ui::t91_shadow_pads(scale);
        let inset_t = patch.min(outer.h / 2 - 1);
        let inset_b = patch.min(outer.h - inset_t - 1);
        let geoms = shadow_strip_geoms(outer, pads, inset_t, inset_b);
        // Strictly zero pairwise overlap across all 4 strips [T, B, L, R]!
        for i in 0..4 {
            for j in (i + 1)..4 {
                assert!(
                    geoms[i].intersect(geoms[j]).is_none(),
                    "scale {scale}: strips {i} and {j} overlap: {:?} vs {:?}",
                    geoms[i],
                    geoms[j]
                );
            }
        }
        // Verify outermost edge fade hits literal 0 alpha (255 on white) at all 4 outer borders
        // AND top/bottom seam with left/right is continuous (diff <= 2 LSB).
        let fade_px = thanksos_ui::math_ui::t91_edge_fade_px(scale);
        let edge_top = thanksos_ui::math_ui::t91_shadow_alpha(
            400.0, -pads.2 as f32 + 0.5, 800.0, 600.0, r_ssd, scale, true,
            thanksos_ui::math_ui::t91_edge_fade_factor(0, fade_px),
        );
        assert_eq!(thanksos_ui::math_ui::t91_apply_shadow_rgb((255, 255, 255), edge_top, 0, 0), (255, 255, 255));
        let seam_y_top = inset_t as f32 - 0.5;
        let seam_y_left = inset_t as f32 + 0.5;
        let a_top = thanksos_ui::math_ui::t91_shadow_alpha(-2.5, seam_y_top, 800.0, 600.0, r_ssd, scale, true, 1.0);
        let a_left = thanksos_ui::math_ui::t91_shadow_alpha(-2.5, seam_y_left, 800.0, 600.0, r_ssd, scale, true, 1.0);
        assert!((a_top - a_left).abs() < 0.03, "scale {scale}: T/L seam jump {a_top} vs {a_left}");
    }
}

#[test]
fn glass_titlebar_reflects_screen_aligned_gradient_shifts_on_move_and_distinguishes_focus() {
    use thanksos_common_rs::glass::{WallpaperBlurPublisher, WALLPAPER_BLUR_FLAG_LIVE};
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("thanksos-wm-glass-unit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let shm_path = dir.join("wallpaper-blur.shm");

    // Publish a vivid cyan -> emerald -> violet horizontal gradient (1920x1080).
    let (sw, sh) = (1920u32, 1080u32);
    let mut wall = vec![0u8; (sw * sh * 4) as usize];
    for y in 0..sh {
        for x in 0..sw {
            let t = x as f32 / (sw - 1) as f32;
            let (r, g, b) = if t < 0.5 {
                let u = t * 2.0;
                ((10.0 * (1.0 - u) + 20.0 * u) as u8, (210.0 * (1.0 - u) + 240.0 * u) as u8, (255.0 * (1.0 - u) + 120.0 * u) as u8)
            } else {
                let u = (t - 0.5) * 2.0;
                ((20.0 * (1.0 - u) + 185.0 * u) as u8, (240.0 * (1.0 - u) + 50.0 * u) as u8, (120.0 * (1.0 - u) + 240.0 * u) as u8)
            };
            let o = ((y * sw + x) * 4) as usize;
            wall[o] = b;
            wall[o + 1] = g;
            wall[o + 2] = r;
            wall[o + 3] = 255;
        }
    }
    let mut pub_shm = WallpaperBlurPublisher::at_path(shm_path.clone());
    pub_shm
        .publish_full(&wall, sw, sh, GlassStrength::Balanced, WALLPAPER_BLUR_FLAG_LIVE)
        .unwrap();

    let m = m2().with_style(ButtonStyle::Modern).with_look(ButtonSide::Right, 10);
    let p = Palette::DARK;
    let tw = 800i32;
    let th = 60i32;

    let mut reader = WallpaperBlurReader::at_path(shm_path);
    let mut missing_reader = WallpaperBlurReader::at_path(dir.join("missing.shm"));

    let render_case = |rd: &mut WallpaperBlurReader, sx: i32, sy: i32, active: bool| -> (bool, ShmSurface) {
        let mut surf = ShmSurface::new_offscreen(tw as u32, th as u32);
        let mut scratch = ShmSurface::new_offscreen(tw as u32, th as u32);
        let lk = TitleLook {
            active,
            style: ButtonStyle::Modern,
            glass: Some(TitleGlassKey {
                screen_x: sx,
                screen_y: sy,
                blur_seq: 1,
                strength: GlassStrength::Balanced.as_u32() as u8,
                corner_r_milli: 20_000,
                border_px: 2,
                g2: true,
                light: false,
            }),
            ..look(tw)
        };
        let ok = draw_glass(&mut surf, &mut scratch, rd, None, &p, &m, &lk, lk.glass.unwrap());
        (ok, surf)
    };

    // Missing SHM returns false cleanly (graceful fallback).
    let (ok_missing, _) = render_case(&mut missing_reader, 100, 120, true);
    assert!(!ok_missing, "missing wallpaper-blur.shm must fall back cleanly");

    // Active window at x=80 (cyan side) -> right edge at x=880 (emerald side).
    let (ok_a, active_left) = render_case(&mut reader, 80, 120, true);
    assert!(ok_a);
    let p_left = at(&active_left, 60, th / 2);
    let p_mid_right = at(&active_left, 560, th / 2);
    assert!(
        p_left.2 as i32 - p_mid_right.2 as i32 >= 8,
        "left {p_left:?} should carry more blue than right {p_mid_right:?}"
    );
    assert!(
        p_mid_right.1 as i32 - p_left.1 as i32 >= 3 || p_left.2 != p_mid_right.2,
        "titlebar must reflect backdrop gradient: left={p_left:?} right={p_mid_right:?}"
    );

    // Top 1px Fresnel specular highlight makes row 0 brighter than row 3 below it.
    let top_px = at(&active_left, tw / 2, 0);
    let below_px = at(&active_left, tw / 2, 3);
    assert!(
        top_px.0 > below_px.0 && top_px.1 > below_px.1 && top_px.2 > below_px.2,
        "top 1px Fresnel specular highlight {top_px:?} must brighten over {below_px:?}"
    );

    // Inactive window at the exact same screen coordinates is dimmer/calmer while remaining glassy.
    let (ok_i, inactive_left) = render_case(&mut reader, 80, 120, false);
    assert!(ok_i);
    let i_left = at(&inactive_left, 60, th / 2);
    let i_mid_right = at(&inactive_left, 560, th / 2);
    assert_ne!(i_left, i_mid_right, "inactive glass titlebar must still carry backdrop gradient");
    assert!(
        p_left.2 > i_left.2,
        "focused cyan glow {p_left:?} must be stronger/more vibrant than unfocused {i_left:?}"
    );

    // Moving horizontally to x=1060 shifts into the emerald -> violet region (higher red, lower cyan).
    let (ok_m, active_moved) = render_case(&mut reader, 1060, 120, true);
    assert!(ok_m);
    let m_right = at(&active_moved, 560, th / 2);
    assert!(
        m_right.0 as i32 > p_mid_right.0 as i32 + 12,
        "moving right into violet region must increase red: old={p_mid_right:?} moved={m_right:?}"
    );

    drop(pub_shm);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn glass_top_corner_patch_bottom_row_matches_straight_edge_without_fresnel_step() {
    use thanksos_common_rs::glass::{WallpaperBlurPublisher, WALLPAPER_BLUR_FLAG_LIVE};
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("thanksos-wm-glass-seam-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let shm_path = dir.join("wallpaper-blur.shm");

    // Rich dark backdrop so any baked top-row Fresnel white glaze creates a large LSB jump.
    let (sw, sh) = (1920u32, 1080u32);
    let mut wall = vec![0u8; (sw * sh * 4) as usize];
    for px in wall.as_chunks_mut::<4>().0 {
        px[0] = 52;
        px[1] = 28;
        px[2] = 18;
        px[3] = 255;
    }
    let mut pub_shm = WallpaperBlurPublisher::at_path(shm_path.clone());
    pub_shm
        .publish_full(&wall, sw, sh, GlassStrength::Balanced, WALLPAPER_BLUR_FLAG_LIVE)
        .unwrap();

    let m = m2().with_style(ButtonStyle::Modern).with_look_f(ButtonSide::Right, 23.6);
    let border = m.border;
    let rf = 23.6 * 2.0;
    let patch = corner_patch_side_for_f(rf, true);
    let outer = Rect::new(200, 140, 900, 620);
    let tw = outer.w - 2 * border;
    let th = patch + 20;

    let mut reader = WallpaperBlurReader::at_path(shm_path);
    let mut probe = ShmSurface::new_offscreen(1, 3);

    for (light, p) in [(false, Palette::DARK), (true, Palette::LIGHT)] {
        for active in [true, false] {
            let tops = sample_glass_top_interiors_with(
                &mut reader,
                &mut probe,
                outer,
                border,
                active,
                light,
                GlassStrength::Balanced,
            )
            .expect("sample glass top interiors");

            let mut surf = ShmSurface::new_offscreen(tw as u32, th as u32);
            let mut scratch = ShmSurface::new_offscreen(tw as u32, th as u32);
            let lk = TitleLook {
                h: th,
                active,
                style: ButtonStyle::Modern,
                glass: Some(TitleGlassKey {
                    screen_x: outer.x + border,
                    screen_y: outer.y + border,
                    blur_seq: 1,
                    strength: GlassStrength::Balanced.as_u32() as u8,
                    corner_r_milli: (rf * 1000.0).round() as i32,
                    border_px: border,
                    g2: true,
                    light,
                }),
                ..look(tw)
            };
            assert!(draw_glass(&mut surf, &mut scratch, &mut reader, None, &p, &m, &lk, lk.glass.unwrap()));

            let backdrop = vec![(0u8, 0u8, 0u8); (patch * patch) as usize];
            let corner_bgra = render_aa_corner_bgra_for_f(
                Corner::TopLeft,
                rf,
                patch,
                border,
                &backdrop,
                p.border(active),
                tops[0],
                false,
                None,
                true,
            );
            let idx = (((patch - 1) * patch + border) * 4) as usize;
            let corner_px = (corner_bgra[idx + 2], corner_bgra[idx + 1], corner_bgra[idx]);
            let straight_px = at(&surf, 0, patch - border);
            let diff = (corner_px.0 as i32 - straight_px.0 as i32)
                .abs()
                .max((corner_px.1 as i32 - straight_px.1 as i32).abs())
                .max((corner_px.2 as i32 - straight_px.2 as i32).abs());
            assert!(
                diff <= 1,
                "light={light} active={active}: bottom row corner ({corner_px:?}) vs straight edge ({straight_px:?}) jumped by {diff} LSB"
            );
        }
    }

    drop(pub_shm);
    let _ = std::fs::remove_dir_all(&dir);
}
