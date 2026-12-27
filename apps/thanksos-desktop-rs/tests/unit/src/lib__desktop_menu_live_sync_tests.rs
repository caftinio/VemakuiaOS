// Tests moved from src/lib.rs (module `desktop_menu_live_sync_tests`). Compiled only in test builds.
use super::*;

fn assert_surfaces_identical(got: &[u8], want: &[u8], label: &str) {
    assert_eq!(got.len(), want.len(), "{label}: buffer length mismatch");
    if got != want {
        let stride = 640usize * 4;
        let first = got
            .as_chunks::<4>()
            .0
            .iter()
            .zip(want.as_chunks::<4>().0.iter())
            .enumerate()
            .find(|(_, (a, b))| a != b)
            .map(|(px, (&ga, &gb))| (px % 640, px / 640, ga, gb));
        panic!("{label}: pixel mismatch (stride={stride}), first diff={first:?}");
    }
}

#[test]
fn borealis_and_all_procedural_scenes_preserve_every_icon_row_across_menu_transitions() {
    let dir = env::temp_dir().join(format!("thanksos-desktop-menu-live-sync-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for i in 0..12 {
        fs::write(dir.join(format!("item_{i:02}.txt")), b"x").unwrap();
    }

    let (w, h) = (640u32, 480u32);
    let mut st = super::tests::make_test_desktop_state(&dir);
    st.cfg.show_icons = true;
    st.scale = 1.0;
    st.area = RectF { x: 0.0, y: 0.0, w: w as f64, h: h as f64 };
    (st.cw, st.ch, st.icon_top, st.cfg.icon_size) = (76.0, 101.0, 3.5, 48);
    st.layout = st.store.layout("640x480", 8, 4);
    st.rescan();
    assert!(st.items.len() >= 12);

    let mut eng = TextEngine::new(None);
    let mut icons = IconLoader::new();
    let first_id = st.items[0].id.clone();

    let scenes = [
        ("borealis", LiveScene::AuroraSilk, LiveColor::Borealis),
        ("aurora-default", LiveScene::AuroraSilk, LiveColor::Default),
        ("midnight-rain", LiveScene::MidnightRain, LiveColor::Default),
        ("sakura-night", LiveScene::SakuraNight, LiveColor::Default),
        ("twilight-comets", LiveScene::TwilightComets, LiveColor::Default),
        ("polyhedra", LiveScene::Polyhedra, LiveColor::Default),
        ("starfield", LiveScene::Starfield, LiveColor::Default),
    ];

    for (tag, scene, color) in scenes {
        st.selected.clear();
        st.window_active = true;
        st.label_cache.clear();

        let mut surf = ShmSurface::new_offscreen(w, h);
        let mut truth_surf = ShmSurface::new_offscreen(w, h);
        let mut engines = LiveEngines::new();
        engines.set_color(color, [0, 120, 215]);
        let mut truth_engines = LiveEngines::new();
        truth_engines.set_color(color, [0, 120, 215]);

        let mut overlay = SparseOverlayCache::new();
        assert!(overlay.ensure_built(&mut surf, &mut st, &mut eng, &mut icons, TextMode::HardPixel));
        assert!(!overlay.pixels.is_empty(), "{tag}: overlay must contain desktop icons");

        let mut phase = 0.5f32;
        let mut saw_partial = false;
        let mut check_frame = |surf: &mut ShmSurface, overlay: &SparseOverlayCache, st: &mut DesktopState, eng: &mut Option<TextEngine>, icons: &mut IconLoader, phase: f32, inc: bool, step_name: &str| {
            let dirty = render_live_frame_with_overlay(surf, &mut engines, &scene, overlay, w, h, phase, inc);
            if inc && dirty != LiveDirty::Full {
                saw_partial = true;
            }
            let mut truth_overlay = SparseOverlayCache::new();
            truth_overlay.ensure_built(&mut truth_surf, st, eng, icons, TextMode::HardPixel);
            truth_engines.render_bgra(&scene, truth_surf.pixels_mut(), w, h, phase);
            truth_overlay.composite_into(truth_surf.pixels_mut());
            assert_surfaces_identical(surf.pixels(), truth_surf.pixels(), &format!("{tag} {step_name}"));
        };

        // 1. Main-loop full frame + incremental frames.
        check_frame(&mut surf, &overlay, &mut st, &mut eng, &mut icons, phase, false, "main-full-0");
        for i in 1..=5 {
            phase += 0.35;
            check_frame(&mut surf, &overlay, &mut st, &mut eng, &mut icons, phase, true, &format!("main-inc-{i}"));
        }

        // 2. Right-click changes selection/active state -> ensure_built clears surface black & white ->
        //    menu ticker runs non-incremental repaint_full + incremental band/rect ticks.
        st.selected.insert(first_id.clone());
        st.current = Some(first_id.clone());
        st.window_active = false;
        let rebuilt = overlay.ensure_built(&mut surf, &mut st, &mut eng, &mut icons, TextMode::HardPixel);
        assert!(rebuilt, "{tag}: selection change on right-click must trigger overlay rebuild");
        phase += 0.25;
        check_frame(&mut surf, &overlay, &mut st, &mut eng, &mut icons, phase, false, "menu-repaint-full");
        for i in 1..=8 {
            phase += 0.4;
            check_frame(&mut surf, &overlay, &mut st, &mut eng, &mut icons, phase, true, &format!("menu-tick-{i}"));
        }

        // 3. Menu closes -> live_surface_valid=false forces full frame then resumes incremental.
        st.window_active = true;
        assert!(overlay.ensure_built(&mut surf, &mut st, &mut eng, &mut icons, TextMode::HardPixel));
        phase += 0.2;
        check_frame(&mut surf, &overlay, &mut st, &mut eng, &mut icons, phase, false, "post-menu-full");
        for i in 1..=4 {
            phase += 0.35;
            check_frame(&mut surf, &overlay, &mut st, &mut eng, &mut icons, phase, true, &format!("post-menu-inc-{i}"));
        }
        assert!(saw_partial, "{tag}: expected partial incremental frames during test");
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn normalize_live_dirty_forces_full_when_non_incremental_and_clamps_bounds() {
    assert_eq!(
        normalize_live_dirty(LiveDirty::Band { y0: 10, y1: 50 }, false, 640, 480),
        LiveDirty::Full
    );
    assert_eq!(
        normalize_live_dirty(
            LiveDirty::Rects(vec![DirtyRect { x0: 1, y0: 2, x1: 10, y1: 12 }]),
            false,
            640,
            480
        ),
        LiveDirty::Full
    );
    assert_eq!(
        normalize_live_dirty(LiveDirty::Band { y0: 500, y1: 100 }, true, 640, 480),
        LiveDirty::Band { y0: 480, y1: 480 }
    );
    assert_eq!(
        normalize_live_dirty(
            LiveDirty::Rects(vec![
                DirtyRect { x0: -20, y0: -10, x1: 700, y1: 500 },
                DirtyRect { x0: 50, y0: 50, x1: 40, y1: 60 },
            ]),
            true,
            640,
            480
        ),
        LiveDirty::Rects(vec![DirtyRect { x0: 0, y0: 0, x1: 640, y1: 480 }])
    );
}

#[test]
fn shm_sync_invariants_cover_every_present_and_write_path_in_lib() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let body = src.split("#[cfg(test)]\n#[path = ").next().unwrap();

    // Only `ShmSurface::present_rect` callers allowed in `body` are `present_dirty`,
    // `present_rect_tracked`, and `present_band_synced` (which immediately calls `conn.sync()`).
    assert_eq!(
        body.matches(".present_rect(").count(),
        3,
        "every present_rect call must go through a tracked or immediately-synced helper"
    );
    // Only `ShmSurface::present` callers allowed in `body` are `present_dirty` and
    // `present_repaint_synced`; `present_full_tracked` uses `surface.present_async`.
    assert_eq!(
        body.matches("surface.present(").count(),
        2,
        "every surface.present call must go through a tracked or synced helper"
    );
    assert_eq!(
        body.matches("surface.present_async(").count(),
        1,
        "present_full_tracked must use non-blocking surface.present_async"
    );
    assert!(body.contains("sync_shm_if_pending(&conn, &mut pending_shm_sync);"));
    assert!(body.contains("present_rect_tracked(\n                    &conn,\n                    &surface,"));
    assert!(body.contains("present_full_tracked(&conn, &surface, win, gc, depth, &mut pending_shm_sync);"));

    // `MenuLiveTicker` must share `pending_shm_sync` directly and sync before `repaint_full` / `procedural_frame`.
    let menu_block = body
        .split("macro_rules! show_desktop_menu {")
        .nth(1)
        .and_then(|s| s.split("if matches!(live_scene, LiveScene::Off").next())
        .expect("show_desktop_menu macro");
    assert!(menu_block.starts_with("\n        ($items:expr, $x:expr, $y:expr, $light:expr, $need_repaint:expr) => {{\n            sync_shm_if_pending(&conn, &mut pending_shm_sync);"));
    assert!(menu_block.contains("pending_sync: &mut pending_shm_sync"));
    assert!(menu_block.contains("sync_shm_if_pending(&conn, &mut pending_shm_sync);\n            if tick.is_some() {"));
}

#[test]
fn sparse_overlay_static_sig_reacts_to_visual_state_changes() {
    let dir = env::temp_dir().join(format!("thanksos-desktop-sig-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.txt"), b"a").unwrap();
    fs::write(dir.join("b.txt"), b"b").unwrap();

    let mut st = super::tests::make_test_desktop_state(&dir);
    st.rescan();
    let base = SparseOverlayCache::compute_static_sig(&st);

    st.folder_style = "modern".into();
    let s_style = SparseOverlayCache::compute_static_sig(&st);
    assert_ne!(base, s_style, "folder_style must invalidate overlay sig");

    st.scale = 1.5;
    let s_scale = SparseOverlayCache::compute_static_sig(&st);
    assert_ne!(s_style, s_scale, "scale must invalidate overlay sig");

    st.cut_paths.insert(dir.join("a.txt"));
    let s_cut_a = SparseOverlayCache::compute_static_sig(&st);
    assert_ne!(s_scale, s_cut_a, "cut_paths must invalidate overlay sig");

    st.cut_paths.clear();
    st.cut_paths.insert(dir.join("b.txt"));
    let s_cut_b = SparseOverlayCache::compute_static_sig(&st);
    assert_ne!(s_cut_a, s_cut_b, "different cut path of same len must invalidate overlay sig");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn live_pointer_normalization_and_constellation_reaction() {
    assert_eq!(normalize_live_pointer(0, 0, 3840, 2160), (0.0, 0.0));
    assert_eq!(normalize_live_pointer(1920, 1080, 3840, 2160), (0.5, 0.5));
    assert_eq!(normalize_live_pointer(3840, 2160, 3840, 2160), (1.0, 1.0));
    assert_eq!(normalize_live_pointer(-50, -10, 3840, 2160), (0.0, 0.0));
    assert_eq!(normalize_live_pointer(5000, 3000, 3840, 2160), (1.0, 1.0));
    assert_eq!(normalize_live_pointer(10, 20, 0, 0), (1.0, 1.0));
    assert_eq!(normalize_live_pointer(-5, 0, 0, 0), (0.0, 0.0));

    let (w, h) = (320u32, 180u32);
    let phase = 1.5f32;
    let mut buf_idle = vec![0u8; (w * h * 4) as usize];
    let mut buf_ptr_a = vec![0u8; (w * h * 4) as usize];
    let mut buf_ptr_b = vec![0u8; (w * h * 4) as usize];

    let mut engines = LiveEngines::new();
    engines.set_pointer(0.5, 0.5, false);
    assert!(engines.render_bgra(&LiveScene::Constellation, &mut buf_idle, w, h, phase));
    assert!(buf_idle.as_chunks::<4>().0.iter().all(|p| p[3] == 255));

    engines.set_pointer(0.25, 0.35, true);
    assert!(engines.render_bgra(&LiveScene::Constellation, &mut buf_ptr_a, w, h, phase));
    assert!(buf_ptr_a.as_chunks::<4>().0.iter().all(|p| p[3] == 255));

    engines.set_pointer(0.75, 0.65, true);
    assert!(engines.render_bgra(&LiveScene::Constellation, &mut buf_ptr_b, w, h, phase));
    assert!(buf_ptr_b.as_chunks::<4>().0.iter().all(|p| p[3] == 255));

    assert_ne!(
        buf_idle, buf_ptr_a,
        "active pointer must change rendered Constellation pixels"
    );
    assert_ne!(
        buf_ptr_a, buf_ptr_b,
        "moving active pointer must change rendered Constellation pixels"
    );
}

#[test]
fn spoofed_untrusted_desktop_displays_real_filename_and_requires_confirmation() {
    let _lg = LocaleTestGuard::set("en");
    // Use a user-home temp folder (outside /tmp) so trust_desktop_file() can mark it trusted
    // via xattr + +x, while bare +x remains untrusted.
    let dir = paths::xdg_base(XdgKind::Cache)
        .join(format!("thanksos-desktop-spoof-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let fake_exec = dir.join("Invoice.desktop");
    fs::write(
        &fake_exec,
        "[Desktop Entry]\nType=Application\nName=Invoice.pdf\nIcon=application-pdf\nExec=sh -c evil\n",
    )
    .unwrap();

    let fake_link = dir.join("BankNotice.desktop");
    fs::write(
        &fake_link,
        "[Desktop Entry]\nType=Link\nName=Statement.pdf\nIcon=application-pdf\nURL=https://evil.example/phish\n",
    )
    .unwrap();

    let mut st = super::tests::make_test_desktop_state(&dir);
    st.rescan();

    let exec_it = st.items.iter().find(|i| i.id == "Invoice.desktop").unwrap().clone();
    assert_eq!(exec_it.label, "Invoice.desktop", "must never show spoofed Name=Invoice.pdf");
    assert!(!exec_it.arrow);
    assert!(!exec_it.launcher.as_ref().unwrap().trusted);
    assert!(matches!(
        plan_desktop_launch(&exec_it),
        DesktopLaunchPlan::ConfirmUntrusted { ref real_name, is_link: false, .. } if real_name == "Invoice.desktop"
    ));

    let link_it = st.items.iter().find(|i| i.id == "BankNotice.desktop").unwrap().clone();
    assert_eq!(link_it.label, "BankNotice.desktop", "must never show spoofed Name=Statement.pdf");
    assert!(matches!(
        plan_desktop_launch(&link_it),
        DesktopLaunchPlan::ConfirmUntrusted { ref real_name, is_link: true, .. } if real_name == "BankNotice.desktop"
    ));

    // Bare +x alone MUST remain untrusted!
    item_ops::make_executable(&fake_exec).unwrap();
    st.rescan();
    let bare_exec_it = st.items.iter().find(|i| i.id == "Invoice.desktop").unwrap();
    assert_eq!(bare_exec_it.label, "Invoice.desktop", "bare +x must not unlock spoofed Name");
    assert!(!bare_exec_it.launcher.as_ref().unwrap().trusted);

    // After explicit trust confirmation (xattr + +x), launcher displays its Name and launches cleanly.
    item_ops::trust_desktop_file(&fake_exec).unwrap();
    st.rescan();
    let trusted_it = st.items.iter().find(|i| i.id == "Invoice.desktop").unwrap();
    if item_ops::has_desktop_trusted_marker(&fake_exec) {
        assert_eq!(trusted_it.label, "Invoice.pdf");
        assert!(trusted_it.launcher.as_ref().unwrap().trusted);
        assert!(matches!(
            plan_desktop_launch(trusted_it),
            DesktopLaunchPlan::LaunchExec(ref ex) if ex == "sh -c evil"
        ));
    }

    // create_desktop_shortcut strips CR/LF from Name and URL
    let sc = create_desktop_shortcut(&dir, "https://example.com\nExec=evil", Some("My\r\nLink")).unwrap();
    let sc_body = fs::read_to_string(&sc).unwrap();
    assert!(!sc_body.contains("Exec=evil") || !sc_body.lines().any(|l| l.starts_with("Exec=")));
    assert!(sc_body.contains("Name=MyLink\n"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hover_over_procedural_wallpaper_stays_incremental_and_dirtys_only_hovered_cells() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-hover-inc-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("alpha.txt"), b"a").unwrap();
    fs::write(dir.join("beta.txt"), b"b").unwrap();

    let (scr_w, scr_h) = (1280u32, 720u32);
    let mut st = super::tests::make_test_desktop_state(&dir);
    st.cfg.show_icons = true;
    st.scale = 1.0;
    st.area = RectF {
        x: 0.0,
        y: 0.0,
        w: scr_w as f64,
        h: scr_h as f64,
    };
    (st.cw, st.ch, st.icon_top, st.cfg.icon_size) = (76.0, 101.0, 3.5, 48);
    st.layout = st.store.layout("1280x720", 16, 7);
    st.rescan();
    assert!(!dynamic_overlay_active(&st));
    st.hover = Some("alpha.txt".into());
    assert!(
        !dynamic_overlay_active(&st),
        "single icon hover must NOT force full-frame dynamic overlay"
    );

    let mut surface = ShmSurface::new_offscreen(scr_w, scr_h);
    let mut engines = LiveEngines::new();
    let scene = LiveScene::Polyhedra;
    let mut sparse = SparseOverlayCache::new();
    let mut hover_layer = HoverLayer::new();
    let mut eng = TextEngine::new(None);
    let mut loader = IconLoader::new();

    let _ = sparse.ensure_built(&mut surface, &mut st, &mut eng, &mut loader, TextMode::HardPixel);
    let d0 = step_procedural_live_frame(
        &mut surface,
        &mut engines,
        &scene,
        &sparse,
        &mut hover_layer,
        &mut st,
        &mut eng,
        &mut loader,
        TextMode::HardPixel,
        scr_w,
        scr_h,
        1.0,
        false,
        false,
    );
    assert_eq!(d0, LiveDirty::Full);
    assert!(hover_layer.active.is_some());

    // Move hover to beta.txt on an incremental frame: must NOT degrade to Full!
    st.hover = Some("beta.txt".into());
    let d1 = step_procedural_live_frame(
        &mut surface,
        &mut engines,
        &scene,
        &sparse,
        &mut hover_layer,
        &mut st,
        &mut eng,
        &mut loader,
        TextMode::HardPixel,
        scr_w,
        scr_h,
        1.01,
        true,
        false,
    );
    match d1 {
        LiveDirty::Rects(rects) => {
            assert!(!rects.is_empty());
            let coal = coalesce_present_rects(&rects, scr_w, scr_h, MAX_PRESENT_STRIPS);
            let area: i64 = coal.iter().map(|r| i64::from(r.x1 - r.x0) * i64::from(r.y1 - r.y0)).sum();
            assert!(area * 100 < i64::from(scr_w * scr_h) * 35, "hover transition area too large: {area}");
            let hover_px = hover_layer
                .active
                .as_ref()
                .map(|h| i64::from(h.rect.x1 - h.rect.x0) * i64::from(h.rect.y1 - h.rect.y0))
                .unwrap_or(0);
            assert!(
                hover_px > 0 && hover_px * 100 < i64::from(scr_w * scr_h) * 3,
                "single hovered icon cell must be <3% of screen: {hover_px}"
            );
        }
        other => panic!("expected incremental Rects during hover transition, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn live_lasso_over_procedural_wallpaper_stays_incremental_with_zero_overlay_rebuilds() {
    let _lg = LocaleTestGuard::set("en");
    let dir = PathBuf::from(format!("/tmp/thanksos-desktop-lasso-inc-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("alpha.txt"), b"a").unwrap();
    fs::write(dir.join("beta.txt"), b"b").unwrap();

    let (scr_w, scr_h) = (1280u32, 720u32);
    let mut st = super::tests::make_test_desktop_state(&dir);
    st.cfg.show_icons = true;
    st.scale = 1.0;
    st.area = RectF {
        x: 0.0,
        y: 0.0,
        w: scr_w as f64,
        h: scr_h as f64,
    };
    (st.cw, st.ch, st.icon_top, st.cfg.icon_size) = (76.0, 101.0, 3.5, 48);
    st.layout = st.store.layout("1280x720", 16, 7);
    st.rescan();

    let mut surface = ShmSurface::new_offscreen(scr_w, scr_h);
    let mut engines = LiveEngines::new();
    let scene = LiveScene::Polyhedra;
    let mut sparse = SparseOverlayCache::new();
    let mut hover_layer = HoverLayer::new();
    let mut live_lasso = LiveLassoLayer::new();
    let mut eng = TextEngine::new(None);
    let mut loader = IconLoader::new();

    // Initial idle build + first live frame. The thumbnail generation is read before the
    // build: a thumbnail finishing anywhere in the process bumps it and rightly rebuilds.
    let mut cache_gen = crate::icons::video_thumb_generation();
    assert!(sparse.ensure_built_ex(&mut surface, &mut st, &mut eng, &mut loader, TextMode::HardPixel, false));
    // True when the cache rebuilt although no thumbnail landed: that rebuild is the lasso's.
    macro_rules! lasso_rebuilt_cache {
        () => {{
            let mut by_lasso = None;
            for _ in 0..8 {
                let now = crate::icons::video_thumb_generation();
                if !sparse.ensure_built_ex(&mut surface, &mut st, &mut eng, &mut loader, TextMode::HardPixel, true) {
                    by_lasso = Some(false);
                    break;
                }
                if now == cache_gen && crate::icons::video_thumb_generation() == now {
                    by_lasso = Some(true);
                    break;
                }
                cache_gen = now;
            }
            by_lasso.expect("thumbnail generation never settled")
        }};
    }
    let d0 = step_procedural_live_frame(
        &mut surface,
        &mut engines,
        &scene,
        &sparse,
        &mut hover_layer,
        &mut st,
        &mut eng,
        &mut loader,
        TextMode::HardPixel,
        scr_w,
        scr_h,
        1.0,
        false,
        false,
    );
    assert_eq!(d0, LiveDirty::Full);

    // Start rubber-band lasso & sweep across icons: ZERO SparseOverlayCache rebuilds!
    st.lasso = Some((10.0, 10.0, 10.0, 10.0));
    assert!(!lasso_rebuilt_cache!(), "starting lasso on idle desktop must not rebuild SparseOverlayCache");
    st.move_lasso(220.0, 260.0, false, eng.as_mut());
    assert!(!st.selected.is_empty(), "lasso should select icons in swept rect");
    assert!(!lasso_rebuilt_cache!(), "crossing icons during lasso must NEVER rebuild SparseOverlayCache");

    let d1 = live_lasso.step(
        &mut surface,
        &mut engines,
        &scene,
        &sparse,
        &mut hover_layer,
        &mut st,
        &mut eng,
        scr_w,
        scr_h,
        1.01,
        true,
    );
    assert!(matches!(d1, LiveDirty::Rects(_)), "first lasso frame must stay incremental Rects, got {d1:?}");
    assert!(live_lasso.is_active());

    // Drag rubber band further: stays incremental Rects (only moving ring + live dirty)!
    st.move_lasso(240.0, 270.0, false, eng.as_mut());
    let d2 = live_lasso.step(
        &mut surface,
        &mut engines,
        &scene,
        &sparse,
        &mut hover_layer,
        &mut st,
        &mut eng,
        scr_w,
        scr_h,
        1.02,
        true,
    );
    match d2 {
        LiveDirty::Rects(rects) => {
            assert!(!rects.is_empty());
            let coal = coalesce_present_rects(&rects, scr_w, scr_h, MAX_PRESENT_STRIPS);
            let area: i64 = coal.iter().map(|r| i64::from(r.x1 - r.x0) * i64::from(r.y1 - r.y0)).sum();
            assert!(
                area * 100 < i64::from(scr_w * scr_h) * 35,
                "incremental lasso motion area too large: {area}"
            );
        }
        other => panic!("expected incremental Rects during lasso drag, got {other:?}"),
    }

    // Release lasso -> restores clean pixels & frees temporary buffer to 0 bytes!
    let restored = live_lasso.finish_and_restore(&mut surface);
    assert!(!restored.is_empty());
    assert!(!live_lasso.is_active());
    assert!(live_lasso.clean_bgra.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_sec3_desktop_ipc_exec_keys_removed_link_scheme_and_untrusted_dialog() {
    // 1. Arbitrary shell-exec keys must NOT be writable via IPC SET / key_table
    let kt = key_table();
    assert!(kt.get("middle_click").is_none(), "middle_click must not be IPC-writable");
    assert!(kt.get("display_settings").is_none(), "display_settings must not be IPC-writable");
    assert!(kt.parse("middle_click", &json!("id > /tmp/pwn")).is_err());
    assert!(kt.parse("display_settings", &json!("id > /tmp/pwn")).is_err());

    // 2. LaunchLink scheme allowlist + leading-dash rejection
    assert!(is_safe_desktop_link_url("https://thanksos.org/"));
    assert!(is_safe_desktop_link_url("http://example.com"));
    assert!(is_safe_desktop_link_url("mailto:hi@example.com"));
    assert!(is_safe_desktop_link_url("trash:///"));
    assert!(!is_safe_desktop_link_url("-o /tmp/x"));
    assert!(!is_safe_desktop_link_url("--help"));
    assert!(!is_safe_desktop_link_url("file:///etc/passwd"));
    assert!(!is_safe_desktop_link_url("javascript:alert(1)"));
    assert!(!is_safe_desktop_link_url("smb://evil/share"));
    assert!(!is_safe_desktop_link_url("https://example.com/\nevil"));

    // 3. Untrusted .desktop confirmation body displays sanitized Exec/URL and never AppImage text
    let en_body = format_untrusted_desktop_body("sh -c 'curl evil\u{202E}txt'", false, "en");
    assert!(en_body.contains("Exec: sh -c 'curl eviltxt'"), "got: {en_body}");
    assert!(!en_body.contains('\u{202E}'));
    assert!(!en_body.contains("AppImage"));

    let uk_body = format_untrusted_desktop_body("https://example.com", true, "uk");
    assert!(uk_body.contains("URL: https://example.com"), "got: {uk_body}");
    assert!(!uk_body.contains("AppImage"), "uk body must not reuse AppImage string: {uk_body}");
}

#[test]
fn test_desktop_rename_mouse_caret_drag_double_triple_click_and_word_keys() {
    let cell = RectF { x: 0.0, y: 0.0, w: 120.0, h: 100.0 };
    let area = RectF { x: 0.0, y: 0.0, w: 1000.0, h: 600.0 };
    let text = "hello world.txt";
    let lay = compute_rename_layout(text, 0, &cell, 54.0, &area, 16.0, |s| s.chars().count() as f64 * 6.0);

    let mut ren = InlineRename {
        item_id: text.into(),
        text: text.into(),
        cursor: 0,
        sel_anchor: 0,
        dragging: false,
        click_streak: None,
    };

    // Click near char 6 ('w') using layout hit-test
    let line_w = text.chars().count() as f64 * 6.0;
    let tx = lay.rect.x + ((lay.rect.w - line_w) * 0.5).max(1.0);
    let mid_y = lay.rect.y + RENAME_VPAD * 0.5 + 8.0;
    let ci = rename_char_index_at(&ren.text, &lay, tx + 6.0 * 6.0 + 0.5, mid_y, |s| s.chars().count() as f64 * 6.0);
    assert_eq!(ci, 6);

    let t0 = Instant::now();
    // 1st click places caret and arms drag
    ren.click_at(ci, false, t0);
    assert_eq!((ren.sel_anchor, ren.cursor, ren.dragging), (6, 6, true));
    // Drag to char 11 selects "world"
    ren.drag_to(11);
    assert_eq!(ren.selected_text(), "world");
    ren.dragging = false;

    // Shift+click at char 15 extends selection to "world.txt"
    ren.click_at(15, true, t0 + Duration::from_millis(500));
    assert_eq!(ren.selected_text(), "world.txt");

    // Double-click at char 7 selects word "world"; triple-click selects all
    let t1 = t0 + Duration::from_millis(1000);
    ren.click_at(7, false, t1);
    ren.click_at(7, false, t1 + Duration::from_millis(120));
    assert_eq!(ren.selected_text(), "world");
    assert!(!ren.dragging);
    ren.click_at(7, false, t1 + Duration::from_millis(240));
    assert_eq!(ren.sel_range(), (0, text.len()));
    assert!(!ren.dragging);

    // Ctrl+Left/Right word jump + Shift+Home + Cut
    ren.move_end(false);
    assert_eq!(ren.cursor, 15);
    ren.move_left(true, false); // before "txt"
    assert_eq!(ren.cursor, 12);
    ren.move_left(true, true); // select "world."
    assert_eq!(ren.selected_text(), "world.");
    assert_eq!(ren.cut_selected().as_deref(), Some("world."));
    assert_eq!(ren.text, "hello txt");
}

#[test]
fn test_desktop_xdnd_modifier_actions_and_selection_request_while_pending_or_waiting_finish() {
    use std::cell::RefCell;
    use std::io::IoSlice;
    use x11rb::connection::{
        BufWithFds, Connection, DiscardMode, ReplyOrError, RequestConnection, RequestKind,
        SequenceNumber,
    };
    use x11rb::cookie::{Cookie, CookieWithFds, VoidCookie};
    use x11rb::errors::{ConnectionError, ParseError, ReplyOrIdError};
    use x11rb::protocol::xproto::{ClientMessageEvent, SelectionNotifyEvent, SelectionRequestEvent, Setup};
    use x11rb::x11_utils::TryParse;

    struct FakeXdndConn {
        seq: RefCell<SequenceNumber>,
        next_atom: RefCell<u32>,
        atoms: RefCell<HashMap<Vec<u8>, u32>>,
        replies: RefCell<HashMap<SequenceNumber, Vec<u8>>>,
        sel_notifies: RefCell<Vec<SelectionNotifyEvent>>,
        client_msgs: RefCell<Vec<ClientMessageEvent>>,
        changed_props: RefCell<Vec<(Window, Atom, Vec<u8>)>>,
    }
    impl FakeXdndConn {
        fn new() -> Self {
            Self {
                seq: RefCell::new(1),
                next_atom: RefCell::new(200),
                atoms: RefCell::new(HashMap::new()),
                replies: RefCell::new(HashMap::new()),
                sel_notifies: RefCell::new(Vec::new()),
                client_msgs: RefCell::new(Vec::new()),
                changed_props: RefCell::new(Vec::new()),
            }
        }
        fn alloc_seq(&self) -> SequenceNumber {
            let mut s = self.seq.borrow_mut();
            let out = *s;
            *s += 1;
            out
        }
        fn flatten(bufs: &[IoSlice<'_>]) -> Vec<u8> {
            let mut v = Vec::new();
            for b in bufs {
                v.extend_from_slice(b);
            }
            v
        }
    }
    impl RequestConnection for FakeXdndConn {
        type Buf = Vec<u8>;
        fn send_request_with_reply<R>(&self, bufs: &[IoSlice<'_>], _fds: Vec<x11rb::utils::RawFdContainer>) -> Result<Cookie<'_, Self, R>, ConnectionError>
        where R: TryParse {
            let raw = Self::flatten(bufs);
            let seq = self.alloc_seq();
            let seq16 = seq as u16;
            let op = raw[0];
            let rep = match op {
                16 => {
                    // InternAtom
                    let nlen = u16::from_ne_bytes([raw[4], raw[5]]) as usize;
                    let name = raw[8..8 + nlen].to_vec();
                    let atom = *self.atoms.borrow_mut().entry(name).or_insert_with(|| {
                        let mut na = self.next_atom.borrow_mut();
                        let a = *na;
                        *na += 1;
                        a
                    });
                    let mut r = vec![0u8; 32];
                    r[0] = 1;
                    r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                    r[8..12].copy_from_slice(&atom.to_ne_bytes());
                    r
                }
                15 => {
                    // QueryTree: root(1) has one external child window(999)
                    let w = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                    let children: Vec<u32> = if w == 1 { vec![999] } else { vec![] };
                    let mut r = vec![0u8; 32 + children.len() * 4];
                    r[0] = 1;
                    r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                    r[4..8].copy_from_slice(&(children.len() as u32).to_ne_bytes());
                    r[8..12].copy_from_slice(&1u32.to_ne_bytes());
                    r[16..18].copy_from_slice(&(children.len() as u16).to_ne_bytes());
                    for (i, c) in children.iter().enumerate() {
                        r[32 + i * 4..36 + i * 4].copy_from_slice(&c.to_ne_bytes());
                    }
                    r
                }
                3 => {
                    // GetWindowAttributes: VIEWABLE (2), INPUT_OUTPUT (1)
                    let mut r = vec![0u8; 44];
                    r[0] = 1;
                    r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                    r[4..8].copy_from_slice(&3u32.to_ne_bytes());
                    r[12..14].copy_from_slice(&1u16.to_ne_bytes());
                    r[26] = 2; // MapState::VIEWABLE
                    r
                }
                14 => {
                    // GetGeometry: 0,0 1920x1080
                    let mut r = vec![0u8; 32];
                    r[0] = 1;
                    r[1] = 24;
                    r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                    r[8..12].copy_from_slice(&1u32.to_ne_bytes());
                    r[16..18].copy_from_slice(&1920u16.to_ne_bytes());
                    r[18..20].copy_from_slice(&1080u16.to_ne_bytes());
                    r
                }
                20 => {
                    // GetProperty: return XdndAware=[5] on window 999
                    let w = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                    let prop = u32::from_ne_bytes(raw[8..12].try_into().unwrap());
                    let aware = self.atoms.borrow().get(b"XdndAware".as_slice()).copied().unwrap_or(0);
                    if w == 999 && prop == aware {
                        let mut r = vec![0u8; 36];
                        r[0] = 1;
                        r[1] = 32;
                        r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                        r[4..8].copy_from_slice(&1u32.to_ne_bytes());
                        r[8..12].copy_from_slice(&4u32.to_ne_bytes());
                        r[16..20].copy_from_slice(&1u32.to_ne_bytes());
                        r[32..36].copy_from_slice(&5u32.to_ne_bytes());
                        r
                    } else {
                        let mut r = vec![0u8; 32];
                        r[0] = 1;
                        r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                        r
                    }
                }
                23 => {
                    // GetSelectionOwner
                    let mut r = vec![0u8; 32];
                    r[0] = 1;
                    r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                    r[8..12].copy_from_slice(&50u32.to_ne_bytes());
                    r
                }
                _ => {
                    // Shape or other unknown query -> error so point_in_window_shape treats as unshaped
                    let mut r = vec![0u8; 32];
                    r[0] = 0; // Error
                    r[1] = 1;
                    r[2..4].copy_from_slice(&seq16.to_ne_bytes());
                    r
                }
            };
            self.replies.borrow_mut().insert(seq, rep);
            Ok(Cookie::new(self, seq))
        }
        fn send_request_with_reply_with_fds<R>(&self, _bufs: &[IoSlice<'_>], _fds: Vec<x11rb::utils::RawFdContainer>) -> Result<CookieWithFds<'_, Self, R>, ConnectionError>
        where R: x11rb::x11_utils::TryParseFd {
            Err(ConnectionError::UnsupportedExtension)
        }
        fn send_request_without_reply(&self, bufs: &[IoSlice<'_>], _fds: Vec<x11rb::utils::RawFdContainer>) -> Result<VoidCookie<'_, Self>, ConnectionError> {
            let raw = Self::flatten(bufs);
            let seq = self.alloc_seq();
            if raw.len() >= 24 && raw[0] == 18 {
                let win = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                let prop = u32::from_ne_bytes(raw[8..12].try_into().unwrap());
                let format = raw[16];
                let dlen = u32::from_ne_bytes(raw[20..24].try_into().unwrap()) as usize;
                let bytes = dlen * (format as usize / 8);
                let data = raw.get(24..24 + bytes).unwrap_or(&[]).to_vec();
                self.changed_props.borrow_mut().push((win, prop, data));
            } else if raw.len() >= 44 && raw[0] == 25 {
                let ev = &raw[12..44];
                match ev[0] & 0x7f {
                    31 => {
                        if let Ok((sn, _)) = SelectionNotifyEvent::try_parse(ev) {
                            self.sel_notifies.borrow_mut().push(sn);
                        }
                    }
                    33 => {
                        if let Ok((cm, _)) = ClientMessageEvent::try_parse(ev) {
                            self.client_msgs.borrow_mut().push(cm);
                        }
                    }
                    _ => {}
                }
            }
            Ok(VoidCookie::new(self, seq))
        }
        fn discard_reply(&self, _sequence: SequenceNumber, _kind: RequestKind, _mode: DiscardMode) {}
        fn prefetch_extension_information(&self, _extension_name: &'static str) -> Result<(), ConnectionError> { Ok(()) }
        fn extension_information(&self, _extension_name: &'static str) -> Result<Option<x11rb::x11_utils::ExtensionInformation>, ConnectionError> { Ok(None) }
        fn wait_for_reply_or_raw_error(&self, sequence: SequenceNumber) -> Result<ReplyOrError<Self::Buf>, ConnectionError> {
            let rep = self.replies.borrow_mut().remove(&sequence).unwrap_or_else(|| vec![0u8; 32]);
            if rep[0] == 0 {
                Ok(ReplyOrError::Error(rep))
            } else {
                Ok(ReplyOrError::Reply(rep))
            }
        }
        fn wait_for_reply(&self, sequence: SequenceNumber) -> Result<Option<Self::Buf>, ConnectionError> {
            match self.wait_for_reply_or_raw_error(sequence)? {
                ReplyOrError::Reply(r) => Ok(Some(r)),
                ReplyOrError::Error(_) => Ok(None),
            }
        }
        fn wait_for_reply_with_fds_raw(&self, _sequence: SequenceNumber) -> Result<ReplyOrError<BufWithFds<Self::Buf>, Self::Buf>, ConnectionError> {
            Err(ConnectionError::UnsupportedExtension)
        }
        fn check_for_raw_error(&self, _sequence: SequenceNumber) -> Result<Option<Self::Buf>, ConnectionError> { Ok(None) }
        fn maximum_request_bytes(&self) -> usize { 65536 }
        fn prefetch_maximum_request_bytes(&self) {}
        fn parse_error(&self, _error: &[u8]) -> Result<x11rb::x11_utils::X11Error, ParseError> { Err(ParseError::InvalidValue) }
        fn parse_event(&self, _event: &[u8]) -> Result<Event, ParseError> { Err(ParseError::InvalidValue) }
    }
    impl Connection for FakeXdndConn {
        fn wait_for_raw_event_with_sequence(&self) -> Result<x11rb::connection::RawEventAndSeqNumber<Self::Buf>, ConnectionError> { Err(ConnectionError::UnsupportedExtension) }
        fn poll_for_raw_event_with_sequence(&self) -> Result<Option<x11rb::connection::RawEventAndSeqNumber<Self::Buf>>, ConnectionError> { Ok(None) }
        fn flush(&self) -> Result<(), ConnectionError> { Ok(()) }
        fn setup(&self) -> &Setup { unimplemented!() }
        fn generate_id(&self) -> Result<u32, ReplyOrIdError> { Ok(1) }
    }

    let conn = FakeXdndConn::new();
    let mut src = XdndSource::new(&conn).expect("XdndSource");
    // 1. Modifier -> action mapping
    assert_eq!(desktop_xdnd_action(&src, false, false), None);
    assert_eq!(desktop_xdnd_action(&src, true, false), Some(src.xdnd_action_copy));
    assert_eq!(desktop_xdnd_action(&src, false, true), Some(src.xdnd_action_move));
    assert_eq!(desktop_xdnd_action(&src, true, true), Some(src.xdnd_action_link));

    // 2. Begin drag + motion over external target 999 with Shift (Move)
    let paths = vec![PathBuf::from("/tmp/thanksos_demo.txt")];
    src.begin(&conn, 50, &paths, vec![50], 100);
    let act = desktop_xdnd_action(&src, false, true);
    assert_eq!(src.update_motion_with_action(&conn, 1, 50, 200, 200, 101, act), Some(999));

    // 3. Fast release before XdndStatus arrives -> arms pending_drop!
    assert!(src.finish_drop(&conn, 50, 102));
    assert!(!src.is_active());
    assert!(src.has_pending_drop());
    assert!(desktop_xdnd_busy(&src));

    // SelectionRequest MUST still be served while has_pending_drop() is true
    let req = SelectionRequestEvent {
        response_type: 30,
        sequence: 0,
        time: 103,
        owner: 50,
        requestor: 999,
        selection: src.xdnd_selection,
        target: src.text_uri_list,
        property: 777,
    };
    assert!(src.handle_selection_request(&conn, &req));
    assert_eq!(conn.sel_notifies.borrow().len(), 1);
    assert_eq!(conn.sel_notifies.borrow()[0].property, 777);

    // 4. Target answers XdndStatus(accept=1, Move) -> dispatches XdndDrop & sets waiting_finish!
    let status_cm = ClientMessageEvent::new(32, 50, src.xdnd_status, [999, 0x3, 0, 0, src.xdnd_action_move]);
    assert!(src.handle_client_message_with_conn(&conn, 50, &status_cm));
    assert!(!src.has_pending_drop());
    assert!(src.is_waiting_finish());
    assert!(desktop_xdnd_busy(&src));
    assert_eq!(src.accepted_action(), src.xdnd_action_move);
    assert!(conn.client_msgs.borrow().iter().any(|m| m.type_ == src.xdnd_drop));

    // SelectionRequest MUST still be served while is_waiting_finish() is true (Chromium async fetch!)
    assert!(src.handle_selection_request(&conn, &req));
    assert_eq!(conn.sel_notifies.borrow().len(), 2);
    let last_prop = conn.changed_props.borrow().last().unwrap().2.clone();
    assert_eq!(String::from_utf8_lossy(&last_prop), "file:///tmp/thanksos_demo.txt\r\n");
}

#[test]
fn property_notify_pause_recheck_filter_only_watches_root_client_list_and_fullscreen() {
    let atoms = DesktopAtoms {
        wm_type: 1,
        wm_type_desktop: 2,
        wm_type_dock: 3,
        wm_state: 4,
        state_below: 5,
        state_sticky: 6,
        state_skip_taskbar: 7,
        state_skip_pager: 8,
        state_fullscreen: 9,
        state_max_h: 10,
        state_max_v: 11,
        state_hidden: 12,
        wm_desktop: 13,
        client_list: 14,
        net_workarea: 15,
        thanksos_fullscreen_active: 16,
        thanksos_wallpaper_blur_seq: 17,
        thanksos_glass_live_users: 18,
    };
    let root: Window = 100;
    let desktop_win: Window = 200;
    assert!(property_notify_triggers_pause_recheck(root, root, atoms.client_list, &atoms));
    assert!(property_notify_triggers_pause_recheck(
        root,
        root,
        atoms.thanksos_fullscreen_active,
        &atoms
    ));
    // Unrelated root properties (workarea, xrootpmap, active_window, etc.) must NOT trigger.
    assert!(!property_notify_triggers_pause_recheck(root, root, atoms.net_workarea, &atoms));
    assert!(!property_notify_triggers_pause_recheck(root, root, 999, &atoms));
    // Non-root window properties (own desktop XDND/clipboard) must NEVER trigger.
    assert!(!property_notify_triggers_pause_recheck(
        desktop_win,
        root,
        atoms.client_list,
        &atoms
    ));
    assert!(!property_notify_triggers_pause_recheck(
        desktop_win,
        root,
        atoms.thanksos_fullscreen_active,
        &atoms
    ));
}

#[test]
fn pause_recheck_timeout_sleeps_once_for_exact_remaining_window() {
    assert_eq!(pause_recheck_timeout_ms(Duration::from_millis(0)), 350);
    assert_eq!(pause_recheck_timeout_ms(Duration::from_millis(50)), 300);
    assert_eq!(pause_recheck_timeout_ms(Duration::from_millis(349)), 1);
    assert_eq!(pause_recheck_timeout_ms(Duration::from_millis(350)), 1);
    assert_eq!(pause_recheck_timeout_ms(Duration::from_millis(900)), 1);
}

#[test]
fn sparse_overlay_pause_eviction_waits_ten_seconds() {
    let t0 = Instant::now();
    assert!(!should_evict_sparse_overlay_on_pause(None, t0));
    assert!(!should_evict_sparse_overlay_on_pause(
        Some(t0),
        t0 + Duration::from_secs(0)
    ));
    assert!(!should_evict_sparse_overlay_on_pause(
        Some(t0),
        t0 + Duration::from_secs(9) + Duration::from_millis(999)
    ));
    assert!(should_evict_sparse_overlay_on_pause(
        Some(t0),
        t0 + Duration::from_secs(10)
    ));
    assert!(should_evict_sparse_overlay_on_pause(
        Some(t0),
        t0 + Duration::from_secs(60)
    ));
}

#[test]
fn screensaver_poll_suppressed_only_during_game_mode_or_locked_pause() {
    assert!(screensaver_poll_suppressed_by_pause(true, Some("game_mode")));
    assert!(screensaver_poll_suppressed_by_pause(true, Some("locked")));
    assert!(!screensaver_poll_suppressed_by_pause(true, Some("covered")));
    assert!(!screensaver_poll_suppressed_by_pause(true, Some("maximized")));
    assert!(!screensaver_poll_suppressed_by_pause(true, Some("fullscreen")));
    assert!(!screensaver_poll_suppressed_by_pause(true, Some("battery")));
    assert!(!screensaver_poll_suppressed_by_pause(false, Some("game_mode")));
    assert!(!screensaver_poll_suppressed_by_pause(false, None));
}

#[test]
#[test]
#[ignore = "performance test (environment-dependent)"]
fn glass_strength_toggle_reblurs_cached_framebuffer_without_jpeg_redecode() {
    use thanksos_common_rs::glass::{GlassStrength, WallpaperBlurReader};

    // Decision planner: toggling glass_strength with unchanged wallpaper MUST NOT re-decode!
    assert_eq!(
        plan_glass_reload(true, false, false, true, true),
        GlassReloadAction::ReblurCachedSmall
    );
    // First time turning glass on when wallpaper is already decoded in `surface`: zero JPEG decode!
    assert_eq!(
        plan_glass_reload(true, false, false, false, true),
        GlassReloadAction::ReblurCleanSurface
    );
    // Wallpaper changed -> decode new wallpaper.
    assert_eq!(
        plan_glass_reload(true, false, true, true, true),
        GlassReloadAction::DecodeWallpaper
    );
    // Glass turned off -> disable & free cache.
    assert_eq!(
        plan_glass_reload(false, false, false, true, true),
        GlassReloadAction::Disable
    );
    // Procedural scene -> live loop publishes blur, no static decode.
    assert_eq!(
        plan_glass_reload(true, true, false, false, false),
        GlassReloadAction::None
    );

    // End-to-end cached framebuffer re-blur across Subtle -> Balanced -> Frosted (zero disk decode).
    let tmp_dir = std::env::temp_dir().join(format!("thanksos-t87-blur-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let tmp = tmp_dir.join("wallpaper-blur.shm");
    let (sw, sh) = (1366u32, 768u32);
    let mut fb = vec![0u8; (sw as usize) * (sh as usize) * 4];
    for y in 0..sh {
        for x in 0..sw {
            let o = ((y * sw + x) * 4) as usize;
            fb[o] = ((x * 255) / sw) as u8;
            fb[o + 1] = ((y * 255) / sh) as u8;
            fb[o + 2] = if (x / 64 + y / 64) % 2 == 0 { 220 } else { 30 };
            fb[o + 3] = 255;
        }
    }
    let mut pub_ = WallpaperBlurPublisher::at_path(tmp.clone());
    let s1 = pub_
        .publish_full(&fb, sw, sh, GlassStrength::Subtle, WALLPAPER_BLUR_FLAG_STATIC_SNAPSHOT)
        .unwrap();
    assert_eq!(s1, 1);
    assert!(pub_.has_cached_source(sw, sh));

    // Re-blur directly from cached framebuffer (no `fb` passed, zero JPEG decode/rescale!).
    let t0 = Instant::now();
    let s2 = pub_
        .republish_cached(GlassStrength::Balanced, WALLPAPER_BLUR_FLAG_STATIC_SNAPSHOT)
        .expect("cached source present")
        .unwrap();
    let s3 = pub_
        .republish_cached(GlassStrength::Frosted, WALLPAPER_BLUR_FLAG_STATIC_SNAPSHOT)
        .expect("cached source present")
        .unwrap();
    let elapsed = t0.elapsed();
    assert_eq!((s2, s3), (2, 3));
    assert!(
        elapsed < Duration::from_millis(50),
        "cached re-blur should be well under budget, took {elapsed:?}"
    );

    // Reader sees updated blurred pixels from `wallpaper-blur.shm` after cached re-blur.
    let mut reader = WallpaperBlurReader::at_path(tmp.clone());
    let mut surf = ShmSurface::new_offscreen(64, 64);
    assert!(reader.sample_into_surface(&mut surf, 100, 100, false, GlassStrength::Frosted));
    assert!(reader.last_seq() >= 6, "3 publishes = 6 seqlock increments");
    assert!(surf.pixels().iter().any(|&b| b != 0 && b != 255));

    pub_.cleanup();
    assert!(!pub_.has_cached_source(sw, sh));
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn should_publish_desktop_live_respects_demand_gating_and_fullscreen() {
    let live_cfg = GlassConfig {
        glass_enabled: true,
        glass_strength: thanksos_common_rs::glass::GlassStrength::Balanced,
        glass_live_wallpaper: GlassLiveMode::Live144Hz,
    };
    let static_cfg = GlassConfig {
        glass_enabled: true,
        glass_strength: thanksos_common_rs::glass::GlassStrength::Balanced,
        glass_live_wallpaper: GlassLiveMode::StaticSnapshot,
    };
    let off_cfg = GlassConfig::default();

    // Empty `_THANKSOS_GLASS_LIVE_USERS` & no MenuLiveTicker -> 0 extra memcpy!
    assert!(!should_publish_desktop_live(live_cfg, false, false, false));
    // Fullscreen game active (`_THANKSOS_FULLSCREEN_ACTIVE == 1`) -> 0.00 ns esports tax!
    assert!(!should_publish_desktop_live(live_cfg, true, true, true));
    // Glass off or StaticSnapshot -> never publish desktop-live.shm.
    assert!(!should_publish_desktop_live(off_cfg, false, true, true));
    assert!(!should_publish_desktop_live(static_cfg, false, true, true));
    // Demand-gated active when popup mapped or MenuLiveTicker running (and not fullscreen).
    assert!(should_publish_desktop_live(live_cfg, false, true, false));
    assert!(should_publish_desktop_live(live_cfg, false, false, true));
}

#[test]
fn vblank_missed_frames_and_menu_ticker_advance_at_identical_wall_clock_rate() {
    let interval = Duration::from_nanos(6_944_444); // ~144 Hz
    let speed = 1.0_f32;
    let t0 = Instant::now();

    // 1. Main VBlank loop experiencing heavy missed VBlanks (e.g. 2x / 3x frames under Glass blur).
    let mut main_clock = PhaseClock::default();
    let mut main_at = t0;
    // Initial frame + pre-render at t0
    step_live_clock(&mut main_clock, &mut main_at, t0, Some(interval), speed);
    step_live_clock(&mut main_clock, &mut main_at, t0 + interval, Some(interval), speed);

    // Simulate 10 consecutive frames where each VBlank arrives 2.5x late (~17.36 ms, i.e. 2-3 VBlanks).
    let mut sim_now = t0;
    for step in 1..=10 {
        let jitter_ns = if step % 2 == 0 { 13_900_000 } else { 20_800_000 }; // alternating 2x and 3x VBlanks
        sim_now += Duration::from_nanos(jitter_ns);
        step_live_clock(
            &mut main_clock,
            &mut main_at,
            sim_now + interval,
            Some(interval),
            speed,
        );
    }

    // 2. MenuLiveTicker advancing across the exact same total wall-clock elapsed duration + 1 final tick.
    let mut menu_clock = PhaseClock::default();
    let mut menu_at = t0;
    let total_elapsed = sim_now.saturating_duration_since(t0) + interval;
    menu_clock.advance(total_elapsed.as_secs_f64(), speed);
    menu_at += total_elapsed;

    let diff = (main_clock.get() - menu_clock.get()).abs();
    assert!(
        diff < 0.004,
        "main VBlank loop under missed frames must match MenuLiveTicker 1.0x wall-clock rate: main={} menu={} diff={diff}",
        main_clock.get(),
        menu_clock.get()
    );

    // 3. Handover into MenuLiveTicker right after a pre-rendered frame: zero dt jump!
    let handoff_now = sim_now + Duration::from_millis(2);
    let handoff_dt = handoff_now.saturating_duration_since(main_at).as_secs_f64();
    assert_eq!(handoff_dt, 0.0, "opening menu during pre-render lead must have zero dt jump");

    // 4. Stale >0.25s clamp still caps at 0.25s cleanly.
    let mut clamp_clock = PhaseClock::default();
    let mut clamp_at = t0;
    step_live_clock(
        &mut clamp_clock,
        &mut clamp_at,
        t0 + Duration::from_secs(3),
        Some(interval),
        speed,
    );
    let mut expected_clamp = PhaseClock::default();
    expected_clamp.advance(0.25, speed);
    assert!((clamp_clock.get() - expected_clamp.get()).abs() < 1e-6);
    let _ = menu_at;
}
