// Tests moved from src/render_classic.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::settings::{key_table, MenuSettings};
use thanksos_common_rs::glass::{
    compute_padded_window_rect, shadow_pad_px, BackdropCapture, GlassConfig, GlassLiveMode,
    GlassStrength, PopupGlassCache,
};
use serde_json::{json, Map};
use std::path::PathBuf;

fn sample_cfg(preset: &str) -> MenuSettings {
    let mut raw = Map::new();
    raw.insert("layout".into(), json!("classic"));
    raw.insert("size".into(), json!(preset));
    MenuSettings::from_raw(&raw, &key_table())
}

fn sample_app(id: &str, name: &str, icon: &str, cat: &str) -> DesktopApp {
    DesktopApp {
        id: id.into(),
        name: name.into(),
        name_en: name.into(),
        generic: String::new(),
        exec: id.into(),
        icon: icon.into(),
        category: cat.into(),
        categories: vec![cat.into()],
        comment: String::new(),
        keywords: String::new(),
        search_alt: String::new(),
        path: PathBuf::from(format!("/usr/share/applications/{id}")),
        workdir: String::new(),
        terminal: false,
        actions: Vec::new(),
    }
}

fn sample_apps() -> Vec<DesktopApp> {
    vec![
        sample_app("steam.desktop", "Steam", "steam", "Games"),
        sample_app("thanksos-devmgr.desktop", "Device Manager", "thanksos-devmgr", "System"),
        sample_app("google-chrome.desktop", "Google Chrome", "google-chrome", "Internet"),
        sample_app("supermpv.desktop", "SuperMPV", "mpv", "Multimedia"),
        sample_app("discord.desktop", "Discord", "discord", "Internet"),
        sample_app("thanksos-settings.desktop", "Settings", "preferences-system", "Settings"),
        sample_app("thanksos-terminal.desktop", "Terminal", "utilities-terminal", "System"),
        sample_app("thanksos-calc.desktop", "Calculator", "accessories-calculator", "Utilities"),
        sample_app("thanksos-notepad.desktop", "Notepad", "accessories-text-editor", "Utilities"),
        sample_app("thanksos-paint.desktop", "Paint", "applications-graphics", "Graphics"),
        sample_app("thanksos-files.desktop", "Explorer", "system-file-manager", "System"),
    ]
}

fn write_bgra_png(path: &str, w: u32, h: u32, bgra: &[u8]) {
    let mut rgba = Vec::with_capacity(bgra.len());
    for px in bgra.as_chunks::<4>().0 {
        rgba.push(px[2]);
        rgba.push(px[1]);
        rgba.push(px[0]);
        rgba.push(255);
    }
    let file = std::fs::File::create(path).expect("create verification png");
    let bw = std::io::BufWriter::new(file);
    let mut enc = png::Encoder::new(bw, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().expect("png header");
    writer.write_image_data(&rgba).expect("png data");
}

#[test]
fn test_classic_left_pane_clearance_and_rails_100_to_200_hidpi() {
    let mut eng = TextEngine::new(None).expect("TextEngine available");
    for preset in ["compact", "normal", "large"] {
        let cfg = sample_cfg(preset);
        for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
            let h = (cfg.height as f32 * scale).round() as i32;
            let lay = compute_classic_left_layout(h, &cfg, scale, UiStyle::Modern);

            // (a) First row comfortable top & left clearance from outer rounded corner
            let top_lpx = lay.list_y as f32 / scale;
            let icon_left_lpx = (lay.list_x + lay.icon_inset_from_pill) as f32 / scale;
            assert!(
                top_lpx >= 10.0,
                "{preset}@{scale}x top clearance {top_lpx:.2} lpx < 10 lpx"
            );
            assert!(
                icon_left_lpx >= 18.0,
                "{preset}@{scale}x icon left clearance {icon_left_lpx:.2} lpx < 18 lpx"
            );
            if preset == "normal" && (scale - 2.0).abs() < f32::EPSILON {
                let top_icon_inset = lay.list_y + (30 * 2 - 24 * 2) / 2;
                let left_icon_inset = lay.list_x + lay.icon_inset_from_pill - 10;
                assert_eq!(
                    top_icon_inset, left_icon_inset,
                    "top_icon_inset ({top_icon_inset}) != left_icon_inset ({left_icon_inset})"
                );
            }

            // (b) All Programs / Back arrow inset inside pill + balanced gap to text
            let tri_left_in_pill_lpx = (lay.allp_tri_x - lay.rail_x0) as f32 / scale;
            assert!(
                tri_left_in_pill_lpx >= 10.0,
                "{preset}@{scale}x tri left clearance {tri_left_in_pill_lpx:.2} lpx < 10 lpx"
            );
            let tri_right = lay.allp_tri_x + lay.allp_tri_size.round() as i32;
            let gap_lpx = (lay.allp_text_x - tri_right) as f32 / scale;
            assert!(
                (8.0..=14.0).contains(&gap_lpx),
                "{preset}@{scale}x arrow->label gap {gap_lpx:.2} lpx out of [8, 14]"
            );

            // (c) Program rows, All Programs/Back pill, dividers, and Search input share exact rails
            assert_eq!(lay.list_x, lay.rail_x0, "{preset}@{scale}x list_x == rail_x0");
            assert_eq!(lay.sb_x0, lay.rail_x0, "{preset}@{scale}x sb_x0 == rail_x0");
            assert_eq!(lay.list_w, lay.rail_w, "{preset}@{scale}x list_w == rail_w");
            assert_eq!(lay.sb_w, lay.rail_w, "{preset}@{scale}x sb_w == rail_w");

            // Dividers never collide with All Programs / Back hover pill
            let p1 = (1.0 * scale).round() as i32;
            let pill_top = lay.allp_y + p1;
            let pill_bot = lay.allp_y + lay.allp_h - p1;
            assert!(
                pill_top - lay.sep_above_y >= (3.0 * scale).round() as i32,
                "{preset}@{scale}x divider above collides with pill"
            );
            assert!(
                lay.sep_below_y - pill_bot >= (3.0 * scale).round() as i32,
                "{preset}@{scale}x divider below collides with pill"
            );

            // EN & UKR labels fit cleanly without ellipsis at 100%-200%
            let right_pad = (10.0 * scale).round() as i32;
            let avail = (lay.list_x + lay.list_w - right_pad - lay.allp_text_x).max(16);
            for lbl in ["All Programs", "Back", "Усі програми", "Назад"] {
                let elided = eng.elide_right(
                    lbl,
                    avail,
                    cfg.font_px as f32,
                    scale,
                    FontRole::UiRegular,
                );
                assert_eq!(elided, lbl, "{preset}@{scale}x label {lbl:?} clipped: {elided:?}");
            }
        }
    }
}

#[test]
fn test_classic_all_programs_and_back_arrow_cap_height_vertical_centering() {
    let cfg = sample_cfg("normal");
    let mut eng = Some(TextEngine::new(None).expect("TextEngine available"));
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let w = (cfg.width as f32 * scale).round() as i32;
        let h = (cfg.height as f32 * scale).round() as i32;
        let lay = compute_classic_left_layout(h, &cfg, scale, UiStyle::Modern);
        let f_lpx = cfg.font_px as f32;
        let (baseline, cap_h) = {
            let e = eng.as_mut().expect("engine");
            (
                e.optical_baseline_y(lay.allp_y, lay.allp_h, f_lpx, scale, FontRole::UiRegular),
                e.cap_height_phys(f_lpx, scale, FontRole::UiRegular),
            )
        };
        let cap_mid = baseline as f32 - cap_h as f32 * 0.5;

        for is_home in [true, false] {
            let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
            surf.clear((16, 20, 28));
            let tri_cy = cap_center_y(&mut eng, lay.allp_y, lay.allp_h, f_lpx, scale);
            draw_triangle(
                &mut surf,
                lay.allp_tri_x as f32,
                tri_cy,
                is_home,
                lay.allp_tri_size,
                (255, 255, 255),
            );
            let mut min_x = i32::MAX;
            let mut min_y = i32::MAX;
            let mut max_y = i32::MIN;
            let px = surf.pixels();
            for py in lay.allp_y..(lay.allp_y + lay.allp_h) {
                for x in lay.rail_x0..(lay.allp_text_x - 2) {
                    let o = ((py * w + x) * 4) as usize;
                    if px[o + 2] > 60 {
                        min_x = min_x.min(x);
                        min_y = min_y.min(py);
                        max_y = max_y.max(py);
                    }
                }
            }
            assert!(min_y <= max_y, "triangle pixels not found at {scale}x home={is_home}");
            let ink_mid = (min_y + max_y) as f32 * 0.5;
            assert!(
                (ink_mid - cap_mid).abs() <= 1.0,
                "{scale}x home={is_home} arrow vertical skew {:.2} px > 1.0 (ink_mid={ink_mid:.2}, cap_mid={cap_mid:.2})",
                (ink_mid - cap_mid).abs()
            );
            assert!(
                min_x >= lay.rail_x0 + (10.0 * scale).floor() as i32,
                "{scale}x home={is_home} arrow min_x={min_x} too close to pill edge {}",
                lay.rail_x0
            );
        }
    }
}

#[test]
fn test_classic_render_optics_verify_pngs() {
    let cfg = sample_cfg("normal");
    let apps = sample_apps();
    let pinned = apps[..6].to_vec();
    let scale = 2.0f32;
    let card_w = (cfg.width as f32 * scale).round() as u32;
    let card_h = (cfg.height as f32 * scale).round() as u32;
    let pad = shadow_pad_px(scale, true, true);
    let pr = compute_padded_window_rect(40, 40, card_w, card_h, 3840, 2160, pad);
    let corner_r = glass::popup_corner_radius(true, card_w as i32, card_h as i32, scale);

    // Rich subtle dark wallpaper backdrop so glass translucency, G2 corners, and shadow read clearly
    let mut bg_bgra = vec![0u8; (pr.win_w as usize) * (pr.win_h as usize) * 4];
    for y in 0..pr.win_h {
        for x in 0..pr.win_w {
            let u = x as f32 / pr.win_w as f32;
            let v = y as f32 / pr.win_h as f32;
            let r = (24.0 + 36.0 * u + 16.0 * (1.0 - v)).round() as u8;
            let g = (38.0 + 48.0 * v + 22.0 * u).round() as u8;
            let b = (68.0 + 70.0 * (1.0 - u * 0.5) + 25.0 * v).round() as u8;
            let o = ((y * pr.win_w + x) * 4) as usize;
            bg_bgra[o] = b;
            bg_bgra[o + 1] = g;
            bg_bgra[o + 2] = r;
            bg_bgra[o + 3] = 255;
        }
    }
    let cap = BackdropCapture {
        width: pr.win_w,
        height: pr.win_h,
        bgra: bg_bgra,
    };
    let glass_cfg = GlassConfig {
        glass_enabled: true,
        glass_strength: GlassStrength::Balanced,
        glass_live_wallpaper: GlassLiveMode::Live144Hz,
    };
    let mut glass_cache = PopupGlassCache::new();
    assert!(glass_cache.prepare_card_from_capture(
        &cap,
        pr.card_ox,
        pr.card_oy,
        card_w,
        card_h,
        corner_r,
        scale,
        false,
        glass_cfg,
    ));

    let mut eng = TextEngine::new(None);
    let mut icons = IconCache::new();
    let render_panel = |eng: &mut Option<TextEngine>,
                        icons: &mut IconCache,
                        page: PageMode,
                        hover_fn: &dyn Fn(&[HitBox]) -> Option<usize>|
     -> ShmSurface {
        let mut hbs = Vec::new();
        let mut metrics = SearchTextMetrics::default();
        let mut sb = None;
        let mut probe_card = ShmSurface::new_offscreen(card_w, card_h);
        paint_classic_with_glass(
            &mut probe_card,
            eng,
            icons,
            &cfg,
            ThemeMode::Dark,
            UiStyle::Modern,
            (0x3a, 0x8d, 0xf5),
            None,
            scale,
            page,
            "",
            0,
            None,
            &[],
            &pinned,
            &apps,
            None,
            0,
            None,
            None,
            None,
            &ClassicDragVisual::default(),
            None,
            false,
            false,
            &mut hbs,
            &mut metrics,
            &mut sb,
            Some(&glass_cache),
        );
        let h_idx = hover_fn(&hbs);
        hbs.clear();
        let mut card = ShmSurface::new_offscreen(card_w, card_h);
        paint_classic_with_glass(
            &mut card,
            eng,
            icons,
            &cfg,
            ThemeMode::Dark,
            UiStyle::Modern,
            (0x3a, 0x8d, 0xf5),
            None,
            scale,
            page,
            "",
            0,
            None,
            &[],
            &pinned,
            &apps,
            None,
            0,
            None,
            h_idx,
            None,
            &ClassicDragVisual::default(),
            None,
            false,
            false,
            &mut hbs,
            &mut metrics,
            &mut sb,
            Some(&glass_cache),
        );
        let mut win = ShmSurface::new_offscreen(pr.win_w, pr.win_h);
        win.pixels_mut().copy_from_slice(&cap.bgra);
        assert!(glass_cache.composite_card_into(&card, &mut win));
        win
    };

    let p_normal = render_panel(&mut eng, &mut icons, PageMode::Home, &|_| None);
    let p_hover_steam = render_panel(&mut eng, &mut icons, PageMode::Home, &|_| Some(0));
    let p_hover_allp = render_panel(&mut eng, &mut icons, PageMode::Home, &|hbs| {
        hbs.iter().position(|b| matches!(b.action, HitAction::ToggleAllPrograms))
    });

    // Composite 3 panels side-by-side at true 200% lossless pixels
    let gap = 24u32;
    let out_w = pr.win_w * 3 + gap * 2;
    let out_h = pr.win_h;
    let mut sheet = vec![20u8; (out_w as usize) * (out_h as usize) * 4];
    for (idx, panel) in [&p_normal, &p_hover_steam, &p_hover_allp].iter().enumerate() {
        let ox = idx as u32 * (pr.win_w + gap);
        let src = panel.pixels();
        for y in 0..pr.win_h {
            let s0 = (y * pr.win_w * 4) as usize;
            let d0 = ((y * out_w + ox) * 4) as usize;
            sheet[d0..d0 + (pr.win_w * 4) as usize]
                .copy_from_slice(&src[s0..s0 + (pr.win_w * 4) as usize]);
        }
    }
    write_bgra_png("/tmp/startmenu_optics_verify.png", out_w, out_h, &sheet);

    let p_back = render_panel(&mut eng, &mut icons, PageMode::AllPrograms, &|hbs| {
        hbs.iter().position(|b| matches!(b.action, HitAction::ToggleAllPrograms))
    });
    write_bgra_png(
        "/tmp/startmenu_back_verify.png",
        pr.win_w,
        pr.win_h,
        p_back.pixels(),
    );

    assert!(std::path::Path::new("/tmp/startmenu_optics_verify.png").exists());
    assert!(std::path::Path::new("/tmp/startmenu_back_verify.png").exists());
}
