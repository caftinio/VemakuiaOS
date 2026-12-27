// Tests moved from src/popup.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_overflow_flyout_icons_fill_tray_icon_px() {
    for (scale, style) in [(1.0f32, UiStyle::Classic), (2.0, UiStyle::Classic), (2.0, UiStyle::Modern)] {
        let ico = crate::glyphs::tray_icon_px(scale) as i32;
        // A padded 22 px app pixmap, resolved the way the taskbar hands it to the flyout.
        let mut raw = IconRgba { w: 22, h: 22, rgba: vec![0; 22 * 22 * 4] };
        for y in 3..19 {
            for x in 3..19 {
                let o = (y * 22 + x) * 4;
                raw.rgba[o..o + 4].copy_from_slice(&[230, 20, 20, 255]);
            }
        }
        let icon = crate::glyphs::fit_icon_content(&raw, ico as u32);
        let mut pop = TrayOverflowPopup::new();
        pop.slots = vec![OverflowSlot {
            id: "sampleapp".into(),
            bus: String::new(),
            path: String::new(),
            title: "Sample".into(),
            icon: Some(icon),
            rect: [0; 4],
        }];
        pop.recompute_slot_layout(scale, style);
        let [_, _, w, h] = pop.rect;
        let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
        pop.draw(&mut surf, &mut None, scale, ThemeMode::Dark, None, (0x00, 0x78, 0xd7), style);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for y in 0..h {
            for x in 0..w {
                let o = ((y * w + x) * 4) as usize;
                let b = &surf.pixels()[o..o + 3];
                if b[2] > 200 && b[1] < 60 && b[0] < 60 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                }
            }
        }
        assert_eq!(
            (x1 - x0, y1 - y0),
            (ico, ico),
            "{style:?} at {scale}x: flyout icon must be the full {ico}px tray icon size"
        );
        let [sx, sy, sw, sh] = pop.slots[0].rect;
        assert_eq!((x0 - sx, y0 - sy), ((sw - ico) / 2, (sh - ico) / 2), "centred in its cell");
        let max_box = (38.0 * scale).round() as i32;
        assert!(w <= max_box && h <= max_box, "{style:?} at {scale}x: single-icon box {w}x{h} should be compact (<={max_box})");
    }
}

#[test]
fn test_dual_mode_floating_inset_anchor_positions() {
    // Bottom taskbar at y=2080 on 3840x2160 (200% HiDPI, scale=2.0)
    let anchor = [3600, 2080, 156, 80];
    let (cx, cy) = anchor_popup_pos_styled(
        anchor,
        656,
        800,
        BarEdge::Bottom,
        3840,
        2160,
        4,
        2.0,
        UiStyle::Classic,
    );
    // Classic: 4px screen edge clamp, classic_gap = 4px
    assert_eq!(cx, 3840 - 656 - 4);
    assert_eq!(cy, 2080 - 800 - 4);

    let (mx, my) = anchor_popup_pos_styled(
        anchor,
        656,
        800,
        BarEdge::Bottom,
        3840,
        2160,
        4,
        2.0,
        UiStyle::Modern,
    );
    // Modern: 6 lpx * 2.0 = 12px floating gap from taskbar & screen edge
    assert_eq!(mx, 3840 - 656 - 12);
    assert_eq!(my, 2080 - 800 - 12);
}

#[test]
fn test_modern_tokens_radii_and_flyout_sizes() {
    let dark = modern_tokens_for(ThemeMode::Dark, (0x00, 0x00, 0x00));
    assert_eq!(dark.r_window, 14);
    assert_eq!(dark.r_card, 12);
    assert_eq!(dark.r_tile, 10);
    assert_eq!(dark.r_pill, 999);
    // Near-black accent auto-lifts on dark surface
    assert_eq!(dark.accent, (76, 194, 255));

    let light = modern_tokens_for(ThemeMode::Light, (0x00, 0x78, 0xd7));
    assert!(light.is_light);
    assert_eq!(light.card, (0xff, 0xff, 0xff));

    let clk = ClockFlyoutPopup::new();
    assert_eq!(clk.compute_size(None, 1.0, UiStyle::Classic), (328, 432));
    assert_eq!(clk.compute_size(None, 1.0, UiStyle::Modern), (328, 448));

    let vol = VolumeFlyoutPopup::new();
    assert_eq!(vol.compute_size(1.0, UiStyle::Classic), (330, 108));
    assert_eq!(vol.compute_size(1.0, UiStyle::Modern), (340, 140));

    let bat = BatteryFlyoutPopup::new();
    assert_eq!(bat.compute_size(1.0, UiStyle::Classic), (312, 176));
    assert_eq!(bat.compute_size(1.0, UiStyle::Modern), (324, 192));
}

// ---- volume flyout ----

/// A native snapshot: three outputs, `apps` playback streams.
fn sample_snapshot(apps: usize) -> Snapshot {
    use thanksos_common_rs::pulse::fake::FakeState;
    let mut st = FakeState::default();
    st.server.default_sink = "out.speakers".into();
    st.add_sink(1, "out.speakers", "Speakers", 70);
    st.add_sink(2, "out.headphones", "Headphones", 50);
    st.add_sink(3, "out.display", "Display Audio Digital Stereo Output", 50);
    for i in 0..apps {
        // Rows 0 and 2 belong to the same app.
        let app = ["browser", "voice-app", "browser", "player", "game", "radio"][i % 6];
        st.add_sink_input(40 + i as u32, &format!("Sample {app}"), app, 1, 0);
        let si = st.sink_inputs.last_mut().unwrap();
        si.mute = i == 1;
        si.volume = vec![thanksos_common_rs::pulse::model::raw_of(80 - i as u16), thanksos_common_rs::pulse::model::raw_of(20)];
        si.props.set("application.process.id", "4242");
        si.props.set("application.icon_name", "sample-icon");
    }
    Snapshot {
        server: st.server,
        sinks: st.sinks,
        sources: st.sources,
        sink_inputs: st.sink_inputs,
        source_outputs: st.source_outputs,
    }
}

/// Snapshot with capture devices and recording streams on top of [`sample_snapshot`].
fn capture_snapshot(apps: usize, recs: usize) -> Snapshot {
    use thanksos_common_rs::pulse::fake::FakeState;
    let mut snap = sample_snapshot(apps);
    let mut st = FakeState::default();
    st.add_source(10, "in.mic", "USB Microphone", 70, None);
    st.add_source(11, "in.headset", "Headset Microphone", 100, None);
    st.add_source(12, "out.speakers.monitor", "Monitor of Speakers", 100, Some(1));
    for i in 0..recs {
        st.add_source_output(60 + i as u32, &format!("Rec {i}"), &format!("rec-{i}"), 10, 90);
    }
    // Never listed: a capture of a monitor, a peak meter, the gate's own capture side.
    st.add_source_output(90, "Meter", "meter", 12, 100);
    st.add_source_output(91, "Peaks", "peaks", 10, 100);
    st.source_outputs.last_mut().unwrap().props.set("media.name", "Peak detect");
    st.add_source_output(92, "", "", 10, 100);
    st.source_outputs.last_mut().unwrap().props.set("node.name", "thanksos_mic_gate.capture");
    snap.sources = st.sources;
    snap.source_outputs = st.source_outputs;
    snap.server.default_source = "in.mic".into();
    snap
}

fn capture_mixer(apps: usize, recs: usize) -> VolumeFlyoutPopup {
    let mut vol = VolumeFlyoutPopup::new();
    vol.set_snapshot(&capture_snapshot(apps, recs), &Routes::new());
    vol.noise = Some(NoiseFilterState { on: false, installed: true, suppression: false });
    vol
}

#[test]
fn test_capture_side_lists_real_inputs_and_app_recordings_only() {
    let vol = capture_mixer(1, 2);
    let names: Vec<_> = vol.sources.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["in.mic", "in.headset"], "monitors are no inputs");
    assert!(vol.sources[0].is_default);
    let recs: Vec<_> = vol.recs.iter().map(|r| r.index).collect();
    assert_eq!(recs, [60, 61], "meters, peak detectors and the gate's capture are hidden");
    assert_eq!(vol.mic, Some(MicState { muted: false, level: 70 }));
    assert_eq!(vol.source_label(&vol.recs[0]), "Default");
}

#[test]
fn test_long_lists_scroll_by_wheel_and_keep_rows_inside() {
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let mut vol = capture_mixer(9, 5);
            let (_, h) = lay(&mut vol, scale, style);
            let ctx = format!("{style:?} {scale}");
            let shown: Vec<usize> = (0..9).filter(|&i| vol.streams[i].row_rect[2] > 0).collect();
            assert_eq!(shown, [0, 1, 2, 3, 4], "{ctx}");
            assert!(vol.app_bar_rect[2] > 0 && vol.rec_bar_rect[2] > 0, "{ctx}");
            assert_eq!(vol.recs.iter().filter(|r| r.row_rect[2] > 0).count(), MAX_REC_ROWS, "{ctx}");
            // Recording rows sit between the apps and the input card.
            let last_app = vol.streams[4].track_rect;
            let first_rec = vol.recs[0].output_rect;
            assert!(bottom(last_app) <= first_rec[1], "{ctx}");
            assert!(bottom(vol.recs[2].track_rect) <= vol.mic_rect[1], "{ctx}");
            assert!(bottom(vol.track_rect) <= h, "{ctx}");

            // Wheel on a name line scrolls the list by one row; on a slider it sets volume.
            let r = vol.streams[0].row_rect;
            assert!(vol.handle_wheel(r[0] + 4, r[1] + 2, -1, 5));
            lay(&mut vol, scale, style);
            assert_eq!(vol.app_scroll, 1, "{ctx}");
            assert!(vol.streams[0].row_rect[2] == 0 && vol.streams[5].row_rect[2] > 0, "{ctx}");
            let t = vol.streams[5].track_rect;
            vol.take_actions();
            assert!(vol.handle_wheel(t[0] + 4, t[1] + t[3] / 2, 1, 5));
            assert_eq!(vol.take_actions(), [MixerAction::StreamVolume(45, 80, false)], "{ctx}");
            for _ in 0..20 {
                vol.handle_wheel(vol.app_bar_rect[0], vol.app_bar_rect[1] + 1, -1, 5);
            }
            assert_eq!(vol.app_scroll, 4, "stops at the last row ({ctx})");
        }
    }
}

#[test]
fn test_long_lists_scrollbar_thumb_drag_and_track_jump() {
    for style in [UiStyle::Classic, UiStyle::Modern] {
        let mut vol = capture_mixer(9, 5);
        lay(&mut vol, 1.5, style);

        // App list scrollbar: thumb drag (including off-track X) + release + track click jump
        let app_sb = vol.list_scrollbar(MenuKind::App).expect("app scrollbar");
        vol.handle_press(app_sb.track_x + 1, app_sb.thumb_y + 2);
        assert!(vol.busy());
        let (changed, _) = vol.handle_motion(app_sb.track_x - 30, app_sb.track_y + app_sb.track_h + 40);
        assert!(changed);
        assert_eq!(vol.app_scroll, 9 - MAX_APP_ROWS);
        vol.handle_release(app_sb.track_x - 30, app_sb.track_y + app_sb.track_h + 40);
        assert!(!vol.busy());
        // Track click near top jumps back toward 0
        lay(&mut vol, 1.5, style);
        let app_sb2 = vol.list_scrollbar(MenuKind::App).expect("app scrollbar scrolled");
        vol.handle_press(app_sb2.hit_x + 1, app_sb2.track_y + 2);
        assert_eq!(vol.app_scroll, 0);
        vol.handle_release(app_sb2.hit_x + 1, app_sb2.track_y + 2);

        // Recording list scrollbar: track click jump + thumb drag
        let rec_sb = vol.list_scrollbar(MenuKind::Rec).expect("rec scrollbar");
        vol.handle_press(rec_sb.hit_x + 1, rec_sb.track_y + rec_sb.track_h - 2);
        assert_eq!(vol.rec_scroll, 5 - MAX_REC_ROWS);
        let (changed, _) = vol.handle_motion(rec_sb.track_x + 20, rec_sb.track_y - 20);
        assert!(changed);
        assert_eq!(vol.rec_scroll, 0);
        vol.handle_release(rec_sb.track_x + 20, rec_sb.track_y - 20);
        assert!(!vol.busy());
    }
}

#[test]
fn test_recording_rows_mute_set_volume_and_move() {
    let _guard = crate::tests::LocaleTestGuard::acquire("en");
    for style in [UiStyle::Classic, UiStyle::Modern] {
        let mut vol = capture_mixer(1, 1);
        lay(&mut vol, 1.5, style);
        let (x, y) = mid(vol.recs[0].mute_rect);
        assert_eq!(vol.hover_at(x, y), VolumeHover::RecMute(0));
        vol.handle_click(x, y);
        let t = vol.recs[0].track_rect;
        vol.handle_press(t[0] + t[2] / 2, t[1] + t[3] / 2);
        vol.handle_release(t[0] + t[2] / 2, t[1] + t[3] / 2);
        let (x, y) = mid(vol.recs[0].output_rect);
        vol.handle_click(x, y);
        lay(&mut vol, 1.5, style);
        let menu = vol.menu.as_ref().expect("source list");
        assert_eq!((menu.kind, menu.rows.len()), (MenuKind::Rec, 3), "Default + 2 inputs");
        let (x, y) = mid(menu.rows[2].0);
        vol.handle_click(x, y);
        assert_eq!(
            vol.take_actions(),
            [
                MixerAction::RecMute(60, true),
                MixerAction::RecVolume(60, 50, true),
                MixerAction::MoveRec(60, "in.headset".into()),
            ]
        );
        assert_eq!(vol.source_label(&vol.recs[0]), "Headset Microphone");
    }
}

#[test]
fn test_input_card_selector_slider_and_noise_filter() {
    let _guard = crate::tests::LocaleTestGuard::acquire("en");
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let ctx = format!("{style:?} {scale}");
            let mut vol = capture_mixer(0, 0);
            let (w, _) = lay(&mut vol, scale, style);
            let c = vol.mic_rect;
            for r in [vol.in_header_rect, vol.mic_badge_rect, vol.mic_mute_rect, vol.mic_track_rect, vol.noise_rect] {
                assert!(r[2] > 0 && r[0] >= c[0] && r[0] + r[2] <= c[0] + c[2], "{ctx} {r:?}");
                assert!(r[1] >= c[1] && bottom(r) <= bottom(c), "{ctx} {r:?}");
            }
            assert!(c[0] + c[2] <= w);
            assert!(bottom(vol.in_header_rect) <= vol.mic_track_rect[1], "{ctx}");
            assert!(bottom(vol.mic_track_rect) <= vol.noise_rect[1], "{ctx}");

            // Header opens the device list; a row makes that input the default.
            let (x, y) = (vol.in_header_rect[0] + 4, vol.in_header_rect[1] + 4);
            assert_eq!(vol.hover_at(x, y), VolumeHover::InHeader, "{ctx}");
            vol.handle_click(x, y);
            lay(&mut vol, scale, style);
            assert_eq!(vol.in_rows.len(), 2, "{ctx}");
            assert!(bottom(vol.in_rows[1].0) <= vol.mic_track_rect[1], "list pushes the slider down ({ctx})");
            let (x, y) = mid(vol.in_rows[1].0);
            vol.handle_click(x, y);
            // Slider drag, glyph mutes, the filter row toggles.
            lay(&mut vol, scale, style);
            let t = vol.mic_track_rect;
            vol.handle_press(t[0], t[1] + t[3] / 2);
            vol.handle_motion(t[0] + t[2], 0);
            vol.handle_release(-1, -1);
            let (x, y) = mid(vol.mic_mute_rect);
            vol.handle_click(x, y);
            let (x, y) = mid(vol.noise_rect);
            vol.handle_click(x, y);
            assert_eq!(
                vol.take_actions(),
                [
                    MixerAction::DefaultSource("in.headset".into()),
                    MixerAction::MicVolume(0, false),
                    MixerAction::MicVolume(100, false),
                    MixerAction::MicMute(true),
                    MixerAction::ToggleNoiseFilter,
                ],
                "{ctx}"
            );
            // A filter whose plugin is missing does nothing.
            vol.noise = Some(NoiseFilterState { on: false, installed: false, suppression: true });
            let (x, y) = mid(vol.noise_rect);
            vol.handle_click(x, y);
            assert!(vol.take_actions().is_empty(), "{ctx}");
        }
    }
}

#[test]
fn test_boost_needs_a_second_drag_past_100() {
    let mut vol = capture_mixer(1, 0);
    vol.boost_max = 150;
    lay(&mut vol, 1.0, UiStyle::Classic);
    let t = vol.streams[0].track_rect;
    let x = |v: f32| t[0] + (t[2] as f32 * v / 150.0).round() as i32;
    let y = t[1] + t[3] / 2;
    vol.handle_press(x(80.0), y);
    vol.handle_motion(x(140.0), y);
    assert_eq!(vol.streams[0].level, 100, "held at 100 the first time");
    assert!(vol.boost_warned);
    vol.handle_release(x(140.0), y);
    vol.handle_press(x(80.0), y);
    vol.handle_motion(x(140.0), y);
    assert_eq!(vol.streams[0].level, 140, "the second drag may pass");
    vol.handle_release(x(140.0), y);
    // Without a boost range a slider ends at 100.
    let mut flat = capture_mixer(1, 0);
    lay(&mut flat, 1.0, UiStyle::Classic);
    let t = flat.streams[0].track_rect;
    flat.handle_press(t[0] + t[2] - 1, t[1] + 2);
    flat.handle_motion(t[0] + t[2] + 50, t[1] + 2);
    assert_eq!(flat.streams[0].level, 100);
    assert!(!flat.boost_warned);
}

/// Every corner pixel of `r` is the colour of its edge's middle: drawn square, not rounded.
fn assert_square(surf: &ShmSurface, w: i32, r: [i32; 4], ctx: &str) {
    let [x, y, rw, rh] = r;
    assert!(rw > 2 && rh > 2, "{ctx}: empty {r:?}");
    let left = px_at(surf, w, x, y + rh / 2);
    let right = px_at(surf, w, x + rw - 1, y + rh / 2);
    for (cx, cy, want) in [(x, y, left), (x, y + rh - 1, left), (x + rw - 1, y, right), (x + rw - 1, y + rh - 1, right)] {
        assert_eq!(px_at(surf, w, cx, cy), want, "{ctx}: corner {cx},{cy} of {r:?}");
    }
}

#[test]
fn test_mixer_flyout_has_square_corners_at_every_scale() {
    let hovers = [
        VolumeHover::None,
        VolumeHover::OutRow(1),
        VolumeHover::Output(0),
        VolumeHover::Mute,
        VolumeHover::Mixer,
        VolumeHover::BtStereoLock,
    ];
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for hover in hovers {
                let mut vol = sample_mixer(2);
                vol.sinks.push(AudioSinkEntry {
                    index: 9,
                    name: "bluez_output.AA_BB.a2dp-sink".into(),
                    desc: "Wireless Headphones".into(),
                    is_default: false,
                });
                vol.outputs_open = true;
                vol.hover = hover;
                let (w, h) = vol.compute_size(scale, UiStyle::Classic);
                vol.rect = [0, 0, w, h];
                let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                vol.draw(&mut surf, &mut None, 65, false, scale, mode, None, (0x00, 0x78, 0xd7), UiStyle::Classic);
                let ctx = format!("{mode:?} {scale} {hover:?}");
                let p = |l: f32| (l * scale).round() as i32;
                let (first, last) = (vol.out_rows[0].0, vol.out_rows.last().unwrap().0);
                let mut rects = vec![
                    [0, 0, w, h],
                    [first[0], first[1], first[2], last[1] + last[3] - first[1]],
                ];
                match hover {
                    VolumeHover::OutRow(i) => {
                        let r = vol.out_rows[i].0;
                        rects.push([r[0] + p(3.0), r[1] + p(2.0), r[2] - p(6.0), r[3] - p(4.0)]);
                    }
                    VolumeHover::Output(i) => rects.push(vol.streams[i].output_rect),
                    VolumeHover::Mute => rects.push(vol.mute_rect),
                    VolumeHover::BtStereoLock => rects.push(vol.bt_lock_rect),
                    VolumeHover::Mixer => rects.push(vol.mixer_rect),
                    _ => {}
                }
                for r in rects {
                    assert_square(&surf, w, r, &ctx);
                }
            }
        }
    }
}

#[test]
fn test_mixer_flyout_modern_has_rounded_corners_and_glass_bleed() {
    let _guard = crate::tests::LocaleTestGuard::acquire("en");
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for scale in [1.0, 1.5, 2.0] {
            let mut vol = sample_mixer(2);
            vol.mic = Some(MicState { muted: false, level: 72 });
            vol.outputs_open = true;
            let (w, h) = vol.compute_size(scale, UiStyle::Modern);
            vol.rect = [0, 0, w, h];
            let mut eng = TextEngine::new(None);
            let tok = modern_tokens_for(mode, (0x00, 0x78, 0xd7));

            // 1. Solid Modern mode: outer corners clipped to tok.canvas, positive radius
            let mut solid = ShmSurface::new_offscreen(w as u32, h as u32);
            let r = vol.draw(&mut solid, &mut eng, 65, false, scale, mode, None, (0x00, 0x78, 0xd7), UiStyle::Modern);
            assert!(r > 0, "{mode:?} {scale}: Modern volume flyout must have rounded corners");
            let px = |s: &ShmSurface, x: i32, y: i32| {
                let o = ((y * s.width() as i32 + x) * 4) as usize;
                let b = &s.pixels()[o..o + 3];
                (b[2], b[1], b[0])
            };
            assert_eq!(px(&solid, 0, 0), tok.canvas, "outer top-left corner cleared to canvas");
            assert_ne!(px(&solid, r, r), tok.canvas, "interior inside card");

            // 2. Liquid Glass mode: vivid green backdrop bleeds through frosted glass + shadow pad
            let corner_r = ModernTokens::radius_px(tok.r_window, w, h, scale);
            let pad = glass::shadow_pad_px(scale, true, true);
            let ww = w as u32 + (pad as u32) * 2;
            let wh = h as u32 + (pad as u32) * 2;
            let mut cap_bgra = vec![0u8; (ww as usize) * (wh as usize) * 4];
            for px in cap_bgra.as_chunks_mut::<4>().0.iter_mut() {
                px[0] = 140;
                px[1] = 210;
                px[2] = 20;
                px[3] = 255;
            }
            let cap = glass::BackdropCapture {
                width: ww,
                height: wh,
                bgra: cap_bgra,
            };
            let mut gcache = PopupGlassCache::default();
            assert!(gcache.prepare_card_from_capture(
                &cap,
                pad,
                pad,
                w as u32,
                h as u32,
                corner_r,
                scale,
                mode == ThemeMode::Light,
                GlassConfig {
                    glass_enabled: true,
                    glass_strength: thanksos_common_rs::glass::GlassStrength::Balanced,
                    ..GlassConfig::default()
                },
            ));
            let mut card_s = ShmSurface::new_offscreen(w as u32, h as u32);
            gcache.blit_card_into(&mut card_s);
            vol.draw_with_glass(&mut card_s, &mut eng, 65, false, scale, mode, None, (0x00, 0x78, 0xd7), UiStyle::Modern, Some(&gcache));
            let mut win_s = ShmSurface::new_offscreen(ww, wh);
            assert!(gcache.composite_card_into(&card_s, &mut win_s));
            let p_card = px(&win_s, pad + 8, pad + 8);
            assert!(p_card.1 > p_card.0 && p_card.1 > p_card.2, "green aurora backdrop should bleed through glass: {p_card:?}");
        }
    }
}

#[test]
fn test_overflow_flyout_small_box_clamps_radius_and_has_no_top_bar() {
    for scale in [1.0, 1.5, 2.0] {
        let mut pop = TrayOverflowPopup::new();
        pop.slots = vec![OverflowSlot {
            id: "s".into(),
            bus: String::new(),
            path: String::new(),
            title: "S".into(),
            icon: None,
            rect: [0; 4],
        }];
        pop.recompute_slot_layout(scale, UiStyle::Modern);
        let [_, _, w, h] = pop.rect;
        let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
        let r = pop.draw(&mut surf, &mut None, scale, ThemeMode::Dark, None, (0x00, 0x78, 0xd7), UiStyle::Modern);
        let p = |l: f32| (l * scale).round() as i32;
        assert!(r <= p(12.0) && r <= w.min(h) / 4 + 1, "small 1-icon overflow box radius {r} too big for {w}x{h}");
        // Verify zero stray highlight bar right under the top border!
        let tok = modern_tokens_for(ThemeMode::Dark, (0x00, 0x78, 0xd7));
        let bdr = p(1.0).max(1);
        let o = (((bdr + 1) * w + w / 2) * 4) as usize;
        let b = &surf.pixels()[o..o + 3];
        let below_bdr = (b[2], b[1], b[0]);
        assert_eq!(below_bdr, tok.card, "no stray highlight bar below top border at {scale}x");
    }
}

#[test]
fn test_popup_glass_host_hit_test_offset_with_shadow_pad() {
    let scale = 2.0;
    assert_eq!(glass::shadow_pad_px(scale, true, true), 0);
    let pad = 64;
    let mut vol = sample_mixer(1);
    let (cw_i, ch_i) = vol.compute_size(scale, UiStyle::Modern);
    let cw = cw_i as u32;
    let ch = ch_i as u32;
    let ww = cw + (pad as u32) * 2;
    let wh = ch + (pad as u32) * 2;
    let mut cap_bgra = vec![0u8; (ww as usize) * (wh as usize) * 4];
    for px in cap_bgra.as_chunks_mut::<4>().0.iter_mut() {
        px[0] = 150;
        px[1] = 190;
        px[2] = 20;
        px[3] = 255;
    }
    let cap = glass::BackdropCapture {
        width: ww,
        height: wh,
        bgra: cap_bgra,
    };
    let mut host = PopupGlassHost::default();
    assert!(host.cache.prepare_card_from_capture(
        &cap,
        pad,
        pad,
        cw,
        ch,
        24,
        scale,
        false,
        GlassConfig {
            glass_enabled: true,
            glass_strength: thanksos_common_rs::glass::GlassStrength::Balanced,
            ..GlassConfig::default()
        },
    ));
    vol.rect = [0, 0, cw_i, ch_i];
    vol.layout(cw_i, ch_i, scale, UiStyle::Modern);
    let m = vol.mute_rect;
    let win_mx = m[0] + m[2] / 2 + pad;
    let win_my = m[1] + m[3] / 2 + pad;
    assert_ne!(vol.hover_at(win_mx, win_my), VolumeHover::Mute);
    let (cx, cy) = host.to_card_xy(win_mx, win_my);
    assert_eq!((cx, cy), (m[0] + m[2] / 2, m[1] + m[3] / 2));
    assert!(matches!(vol.handle_click(cx, cy), VolumeFlyoutHit::ToggleMute));
}

#[test]
fn test_mixer_layout_edges_are_snapped_from_their_side() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        for style in [UiStyle::Classic, UiStyle::Modern] {
            let ctx = format!("{style:?} {scale}");
            let mut vol = sample_mixer(3);
            vol.outputs_open = true;
            let (w, h) = lay(&mut vol, scale, style);
            // Rows of the open output list and of the app list meet without a gap or overlap.
            for pair in vol.out_rows.windows(2) {
                assert_eq!(bottom(pair[0].0), pair[1].0[1], "{ctx}");
            }
            for pair in vol.streams.windows(2) {
                assert_eq!(bottom(pair[0].row_rect), pair[1].row_rect[1], "{ctx}");
            }
            // Left and right edges mirror each other: one rounding per edge, from its side.
            let s = |d: f32| snap::snap(d, scale);
            for r in [vol.mixer_rect, vol.streams[0].row_rect, vol.header_rect] {
                assert_eq!(r[0], w - (r[0] + r[2]), "{ctx}: {r:?} is not centred");
            }
            assert_eq!(vol.mixer_rect[0], s(14.0), "{ctx}");
            let inset = if style.is_modern() { 22.0 } else { 14.0 };
            let mute_w = if style.is_modern() { 32.0 } else { 30.0 };
            assert_eq!(vol.mute_rect[0], s(inset), "{ctx}");
            assert_eq!(vol.mute_rect[0] + vol.mute_rect[2], s(inset + mute_w), "{ctx}");
            assert_eq!(vol.track_rect[0], s(inset + mute_w + 8.0), "{ctx}");
            assert_eq!(vol.track_rect[0] + vol.track_rect[2], w - s(inset + 38.0 + 6.0), "{ctx}");
            assert_eq!(h - bottom(vol.track_rect), s(if style.is_modern() { 16.0 } else { 6.0 }), "{ctx}");
            if style.is_modern() {
                let c = vol.output_card_rect;
                assert_eq!((c[0], c[0] + c[2], h - bottom(c)), (s(14.0), w - s(14.0), s(10.0)), "{ctx}");
            }
        }
    }
}

#[test]
fn test_keyboard_noise_toggle_needs_the_plugin() {
    const RETURN: u32 = 0xff0d;
    let mut vol = capture_mixer(1, 0);
    lay(&mut vol, 1.0, UiStyle::Modern);
    vol.focus = Some(Focus::Noise);
    assert!(vol.handle_key(RETURN, false, 5, 50).is_some());
    assert_eq!(vol.take_actions(), [MixerAction::ToggleNoiseFilter]);
    // The plugin went missing while the row had the focus.
    vol.noise = Some(NoiseFilterState { on: false, installed: false, suppression: false });
    assert!(vol.handle_key(RETURN, false, 5, 50).is_none());
    assert!(vol.take_actions().is_empty());
}

#[test]
fn test_keyboard_tab_order_sliders_and_menus() {
    let mut vol = capture_mixer(2, 1);
    lay(&mut vol, 1.0, UiStyle::Classic);
    const TAB: u32 = 0xff09;
    const RIGHT: u32 = 0xff53;
    const END: u32 = 0xff57;
    const DOWN: u32 = 0xff54;
    const RETURN: u32 = 0xff0d;
    assert!(vol.handle_key(RIGHT, false, 5, 50).is_none(), "no focus: not the flyout's key");
    vol.handle_key(TAB, false, 5, 50);
    assert_eq!(vol.focus, Some(Focus::AppOutput(0)));
    vol.handle_key(TAB, false, 5, 50);
    vol.handle_key(TAB, false, 5, 50);
    assert_eq!(vol.focus, Some(Focus::AppSlider(0)));
    assert!(vol.focus_rect().is_some());
    vol.handle_key(RIGHT, false, 5, 50);
    vol.handle_key(END, false, 5, 50);
    // Shift+Tab back to the output selector, open it, pick the second output.
    for _ in 0..2 {
        vol.handle_key(TAB, true, 5, 50);
    }
    assert_eq!(vol.focus, Some(Focus::AppOutput(0)));
    vol.handle_key(RETURN, false, 5, 50);
    assert!(vol.menu.is_some());
    vol.handle_key(DOWN, false, 5, 50);
    vol.handle_key(DOWN, false, 5, 50);
    vol.handle_key(RETURN, false, 5, 50);
    assert!(vol.menu.is_none());
    assert_eq!(
        vol.take_actions(),
        [
            MixerAction::StreamVolume(40, 85, false),
            MixerAction::StreamVolume(40, 100, false),
            MixerAction::Route { key: "browser".into(), sink: Some("out.headphones".into()) },
        ]
    );
    // Master slider through the keyboard, wrapping backwards from the first control.
    vol.focus = None;
    vol.handle_key(TAB, true, 5, 50);
    assert_eq!(vol.focus, Some(Focus::Master));
    assert!(matches!(vol.handle_key(RIGHT, false, 5, 50), Some(VolumeFlyoutHit::SetLevel(55))));
    // Esc closes an open list first.
    vol.outputs_open = true;
    assert!(vol.close_menu());
    assert!(!vol.close_menu());
}

fn px_at(surf: &ShmSurface, w: i32, x: i32, y: i32) -> Rgb {
    let o = ((y * w + x) * 4) as usize;
    let b = &surf.pixels()[o..o + 3];
    (b[2], b[1], b[0])
}

#[test]
fn test_sliders_are_square_and_snapped_at_every_scale() {
    let ink = SliderInk {
        rail: (60, 60, 60),
        fill: (0, 120, 215),
        danger: (232, 17, 35),
        edge: (20, 20, 20),
        disabled: (120, 120, 120),
    };
    let bg = (20, 20, 20);
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        for (value, max) in [(0u16, 100u16), (37, 100), (100, 100), (120, 150), (150, 150)] {
            let track = snap::snap_rect(10.5, 3.25, 173.25, 24.0, scale);
            let w = (track[0] + track[2] + 20) as u32;
            let h = (track[1] + track[3] + 10) as u32;
            let mut surf = ShmSurface::new_offscreen(w, h);
            surf.clear(bg);
            draw_sharp_slider(&mut surf, track, value, max, scale, &ink, true);
            // The thumb: every pixel of its bounding box is outline or fill, so all four
            // corners are drawn (no rounding) and nothing is blended.
            let thumb_fill = if value > 100 { ink.danger } else { ink.fill };
            let mut xs = Vec::new();
            let mut ys = Vec::new();
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let c = px_at(&surf, w as i32, x, y);
                    assert!(
                        [bg, ink.rail, ink.fill, ink.danger, ink.edge, mix_rgb(ink.rail, ink.danger, 0.35)].contains(&c),
                        "foreign colour {c:?} at {x},{y} scale {scale}"
                    );
                    if c == thumb_fill && (y < track[1] + track[3] / 2 - (4.0 * scale) as i32 || y > track[1] + track[3] / 2 + (4.0 * scale) as i32) {
                        xs.push(x);
                        ys.push(y);
                    }
                }
            }
            let (x0, x1) = (*xs.iter().min().unwrap(), *xs.iter().max().unwrap());
            let (y0, y1) = (*ys.iter().min().unwrap(), *ys.iter().max().unwrap());
            let b = snap::snap_border(1.0, scale);
            for (cx, cy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                assert_eq!(px_at(&surf, w as i32, cx, cy), thumb_fill, "inner corner {cx},{cy} at {scale}");
            }
            for (cx, cy) in [(x0 - b, y0 - b), (x1 + b, y0 - b), (x0 - b, y1 + b), (x1 + b, y1 + b)] {
                assert_eq!(px_at(&surf, w as i32, cx, cy), ink.edge, "square outline corner {cx},{cy} at {scale}");
            }
        }
    }
}

fn sample_mixer(apps: usize) -> VolumeFlyoutPopup {
    let routes = Routes::from([("voice-app".to_string(), "out.headphones".to_string())]);
    let mut vol = VolumeFlyoutPopup::new();
    vol.set_snapshot(&sample_snapshot(apps), &routes);
    vol
}

fn lay(vol: &mut VolumeFlyoutPopup, scale: f32, style: UiStyle) -> (i32, i32) {
    let (w, h) = vol.compute_size(scale, style);
    vol.rect = [0, 0, w, h];
    vol.layout(w, h, scale, style);
    (w, h)
}

fn mid(r: [i32; 4]) -> (i32, i32) {
    (r[0] + r[2] / 2, r[1] + r[3] / 2)
}

#[test]
fn test_parse_mixer_streams_and_routes() {
    let _guard = crate::tests::LocaleTestGuard::acquire("en");
    let vol = sample_mixer(9);
    assert_eq!((vol.sinks.len(), vol.streams.len()), (3, 9), "every app is listed, the list scrolls");
    let st = &vol.streams[1];
    assert_eq!((st.index, st.key.as_str(), st.name.as_str()), (41, "voice-app", "Sample voice-app"));
    assert_eq!((st.level, st.muted, st.pid, st.sink), (79, true, 4242, Some(1)));
    assert_eq!(st.route.as_deref(), Some("out.headphones"));
    assert_eq!(vol.output_label(st), "Headphones");
    assert_eq!(vol.output_label(&vol.streams[0]), "Default");
    let mut gone = st.clone();
    gone.route = Some("out.unplugged".into());
    assert_eq!(vol.output_label(&gone), "Default");
    gone.sink = Some(3);
    assert!(vol.output_label(&gone).starts_with("Display Audio"));
    let (s, i) = mixer_from_snapshot(&Snapshot::default(), &Routes::new());
    assert!(s.is_empty() && i.is_empty());
}

fn bottom(r: [i32; 4]) -> i32 {
    r[1] + r[3]
}

/// Unmistakable visual hierarchy + Fitts's law, top to bottom:
/// Apps < Microphone (inset sub-card) < BT batteries & lock < Audio Center <
/// Output divider < Output header (+ open list) < Master speaker slider at the bottom.
#[test]
fn test_volume_flyout_bottom_up_order_apps_output_center_mic_master() {
    let _guard = crate::tests::LocaleTestGuard::acquire("en");
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for apps in [0usize, 1, 3, 6] {
                for (mic, bt, open) in [(false, false, false), (true, false, false), (true, true, false), (true, true, true)] {
                    let mut vol = sample_mixer(apps);
                    if mic {
                        vol.mic = Some(MicState { muted: false, level: 72 });
                    }
                    if bt {
                        vol.sinks.push(AudioSinkEntry {
                            index: 9,
                            name: "bluez_output.AA_BB.a2dp-sink".into(),
                            desc: "Wireless Headphones".into(),
                            is_default: false,
                        });
                        vol.set_device_batteries(vec![DeviceBattery {
                            name: "Wireless Controller".into(),
                            percent: 85,
                            status: "Discharging".into(),
                        }]);
                    }
                    vol.outputs_open = open;
                    let (w, h) = lay(&mut vol, scale, style);
                    let ctx = format!("{style:?} {scale} apps={apps} mic={mic} bt={bt} open={open}");

                    // 1. Apps
                    let mut y = 0;
                    for st in vol.streams.iter().filter(|st| st.row_rect[2] > 0) {
                        assert!(st.output_rect[1] >= y, "{ctx}");
                        assert!(bottom(st.output_rect) <= st.mute_rect[1], "{ctx}");
                        assert!(st.mute_rect[0] + st.mute_rect[2] < st.track_rect[0], "{ctx}");
                        y = bottom(st.track_rect);
                    }
                    if apps > 0 {
                        assert!(y <= vol.sep_y, "{ctx}");
                        y = vol.sep_y;
                    }
                    // 2. Microphone inset sub-card (cleanly separated from Output below)
                    if mic {
                        assert!(y <= vol.mic_rect[1], "{ctx}");
                        y = bottom(vol.mic_rect);
                    } else {
                        assert_eq!(vol.mic_rect, [0; 4], "{ctx}");
                    }
                    // 3. BT batteries & stereo lock
                    for r in [vol.dev_bat_rect, vol.bt_lock_rect] {
                        assert_eq!(r[3] > 0, bt, "{ctx}");
                        if bt {
                            assert!(r[1] >= y, "{ctx}");
                            y = bottom(r);
                        }
                    }
                    // 4. Audio Center pill + Output divider
                    assert!(y <= vol.mixer_rect[1], "{ctx}");
                    assert!(bottom(vol.mixer_rect) <= vol.output_sep_y, "{ctx}");
                    // 5. Open output list (above header when bottom-docked) + Output header
                    let mut y = vol.output_sep_y;
                    assert_eq!(vol.out_rows.len(), if open { 4 } else { 0 }, "{ctx}");
                    for &(r, _) in &vol.out_rows {
                        assert!(r[1] >= y, "{ctx}");
                        y = bottom(r);
                    }
                    assert!(y < vol.header_rect[1], "{ctx}");
                    let y = bottom(vol.header_rect);
                    // 6. Master speaker slider at the bottom
                    assert!(y < vol.track_rect[1] && y < vol.mute_rect[1], "{ctx}");
                    assert!(bottom(vol.track_rect) <= h && bottom(vol.mute_rect) <= h, "{ctx}");
                    if style.is_modern() {
                        if let Some(&(first_out, _)) = vol.out_rows.first() {
                            assert!(vol.output_card_rect[1] <= first_out[1], "{ctx}");
                        }
                        assert!(vol.output_card_rect[1] <= vol.header_rect[1], "{ctx}");
                        assert!(bottom(vol.track_rect) <= bottom(vol.output_card_rect), "{ctx}");
                    }
                    for r in [vol.header_rect, vol.mixer_rect, vol.track_rect, vol.mic_rect, vol.bt_lock_rect] {
                        assert!(r[0] >= 0 && r[0] + r[2] <= w, "{ctx}");
                    }

                    // The master slider AND Output header never move on bottom-docked bars:
                    // same distance from the bottom edge whatever is shown above them.
                    let mut bare = sample_mixer(0);
                    let (_, bh) = lay(&mut bare, scale, style);
                    assert_eq!(h - vol.track_rect[1], bh - bare.track_rect[1], "{ctx}");
                    assert_eq!(h - vol.header_rect[1], bh - bare.header_rect[1], "{ctx}");
                    let out_h = vol.middle_heights(scale, style).0;
                    assert_eq!(h - vol.mixer_rect[1], bh - bare.mixer_rect[1] + out_h, "{ctx}");
                    assert!(h - bottom(vol.track_rect) <= p_of(scale, 10.0) + p_of(scale, 6.0), "{ctx}");
                }
            }
        }
    }
}

/// The whole esport strip (3 apps, mic sub-card, controller battery, BT lock, Output section)
/// renders in both themes and styles at 100-200 % with every section in its own band.
#[test]
fn test_volume_flyout_bottom_up_order_renders_both_themes() {
    let _guard = crate::tests::LocaleTestGuard::acquire("en");
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                let mut vol = sample_mixer(3);
                vol.mic = Some(MicState { muted: false, level: 72 });
                vol.sinks.push(AudioSinkEntry {
                    index: 9,
                    name: "bluez_output.AA_BB.a2dp-sink".into(),
                    desc: "Wireless Headphones".into(),
                    is_default: false,
                });
                vol.set_device_batteries(vec![DeviceBattery {
                    name: "Wireless Controller".into(),
                    percent: 85,
                    status: "Discharging".into(),
                }]);
                let (w, h) = vol.compute_size(scale, style);
                vol.rect = [0, 0, w, h];
                let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                let mut eng = TextEngine::new(None);
                vol.draw(&mut surf, &mut eng, 65, false, scale, mode, None, (0x00, 0x78, 0xd7), style);
                let ctx = format!("{style:?} {mode:?} {scale}");
                if let Some(dir) = std::env::var_os("THANKSOS_AUDIO_ORDER_SHOTS") {
                    let dir = std::path::Path::new(&dir);
                    let name = if style.is_modern() && scale == 2.0 {
                        format!("audio-order-{}.png", if mode == ThemeMode::Dark { "dark" } else { "light" })
                    } else {
                        format!("audio-order-{style:?}-{mode:?}-{scale}.png")
                    };
                    surf.save_png(&dir.join(name)).unwrap();
                }
                let px = |x: i32, y: i32| {
                    let o = ((y * w + x) * 4) as usize;
                    let b = &surf.pixels()[o..o + 3];
                    (b[2], b[1], b[0])
                };
                // Bands, top to bottom, never touch each other.
                let bands = [
                    vol.streams.last().unwrap().row_rect,
                    vol.mic_rect,
                    vol.dev_bat_rect,
                    vol.bt_lock_rect,
                    vol.mixer_rect,
                    vol.header_rect,
                    vol.track_rect,
                ];
                for pair in bands.windows(2) {
                    assert!(bottom(pair[0]) <= pair[1][1], "{ctx}: {:?} overlaps {:?}", pair[0], pair[1]);
                }
                // The master slider's filled part shows the accent, right above the bottom edge.
                let t = vol.track_rect;
                let tok_opt = if style.is_modern() {
                    Some(modern_tokens_for(mode, (0x00, 0x78, 0xd7)))
                } else {
                    None
                };
                let accent = tok_opt.as_ref().map_or_else(
                    || popup_colors(mode, None, (0x00, 0x78, 0xd7)).accent,
                    |t| t.accent,
                );
                assert_eq!(px(t[0] + t[2] / 4, t[1] + t[3] / 2), accent, "{ctx}");
                // The mic badge is drawn in the mic inset sub-card with refined tinted bg.
                let b = vol.mic_badge_rect;
                let light = mode == ThemeMode::Light;
                let want = mic_badge_style(false, light, tok_opt.as_ref()).bg;
                assert_eq!(px(b[0] + p_of(scale, 5.0), b[1] + b[3] / 2), want, "{ctx}");
            }
        }
    }
}

#[test]
fn test_volume_flyout_hits_follow_the_layout() {
    for style in [UiStyle::Classic, UiStyle::Modern] {
        let mut vol = sample_mixer(3);
        lay(&mut vol, 2.0, style);

        let (x, y) = mid(vol.mute_rect);
        assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::ToggleMute));
        assert_eq!(vol.hover_at(x, y), VolumeHover::Mute);
        let (x, y) = mid(vol.mixer_rect);
        assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::OpenMixer));
        let (x, y) = mid(vol.track_rect);
        assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::SetLevel(50)));
        assert_eq!(vol.handle_motion(vol.track_rect[0] + vol.track_rect[2], 0).1, Some(100));
        vol.dragging_slider = false;
        assert!(!vol.handle_wheel(x, y, 1, 5), "wheel on the master row means the master");

        let (x, y) = mid(vol.header_rect);
        assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::StreamChanged));
        assert!(vol.outputs_open, "the header opens the output list");
        lay(&mut vol, 2.0, style);
        let (x, y) = mid(vol.out_rows[1].0);
        assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::SwitchSink));
        assert!(vol.sinks[1].is_default && !vol.outputs_open);
        lay(&mut vol, 2.0, style);

        for i in 0..3 {
            let (x, y) = mid(vol.streams[i].mute_rect);
            let was = vol.streams[i].muted;
            assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::StreamChanged));
            assert_eq!(vol.streams[i].muted, !was);
            assert_eq!(vol.hover_at(x, y), VolumeHover::StreamMute(i));

            let (x, y) = mid(vol.streams[i].track_rect);
            vol.handle_click(x, y);
            assert_eq!((vol.dragging_stream, vol.streams[i].level), (Some(i), 50));
            assert!(vol.handle_motion(0, 0).0);
            assert_eq!(vol.streams[i].level, 0);
            vol.dragging_stream = None;
            assert!(vol.handle_wheel(x, y, 1, 5));
            assert_eq!(vol.streams[i].level, 5);
        }
    }
}

#[test]
fn test_volume_flyout_output_list_picks_for_every_stream_of_the_app() {
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for (apps, scale) in [(1usize, 1.0), (3, 2.0)] {
            let mut vol = sample_mixer(apps);
            let (w, h) = lay(&mut vol, scale, style);
            let (x, y) = mid(vol.streams[0].output_rect);
            assert_eq!(vol.hover_at(x, y), VolumeHover::Output(0));
            vol.handle_click(x, y);
            lay(&mut vol, scale, style);
            let menu = vol.menu.as_ref().expect("list open");
            assert_eq!(menu.rows.len(), 4);
            let [mx, my, mw, mh] = menu.rect;
            assert!(mx >= 0 && my >= 0 && mx + mw <= w && my + mh <= h);

            let (x, y) = mid(menu.rows[2].0);
            assert_eq!(vol.hover_at(x, y), VolumeHover::Option(2));
            assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::StreamChanged));
            assert!(vol.menu.is_none());
            for st in vol.streams.iter().filter(|s| s.key == "browser") {
                assert_eq!((st.route.as_deref(), st.sink), (Some("out.headphones"), Some(2)));
            }

            // Back to the default output
            let (x, y) = mid(vol.streams[0].output_rect);
            vol.handle_click(x, y);
            lay(&mut vol, scale, style);
            let (x, y) = mid(vol.menu.as_ref().unwrap().rows[0].0);
            vol.handle_click(x, y);
            assert_eq!((vol.streams[0].route.clone(), vol.streams[0].sink), (None, Some(1)));

            // A click beside the open list only closes it
            let (x, y) = mid(vol.streams[0].output_rect);
            vol.handle_click(x, y);
            lay(&mut vol, scale, style);
            assert!(matches!(vol.handle_click(0, 0), VolumeFlyoutHit::StreamChanged));
            assert!(vol.menu.is_none());
        }
    }
}

#[test]
fn test_volume_flyout_long_output_list_scrolls() {
    let mut vol = sample_mixer(1);
    for i in 4..24 {
        vol.sinks.push(AudioSinkEntry {
            index: i,
            name: format!("out.{i}"),
            desc: format!("Output {i}"),
            is_default: false,
        });
    }
    lay(&mut vol, 1.0, UiStyle::Classic);
    let (x, y) = mid(vol.streams[0].output_rect);
    vol.handle_click(x, y);
    let (_, h) = lay(&mut vol, 1.0, UiStyle::Classic);
    for _ in 0..60 {
        assert!(vol.handle_wheel(x, y, -1, 5));
        lay(&mut vol, 1.0, UiStyle::Classic);
    }
    let menu = vol.menu.as_ref().unwrap();
    assert_eq!(menu.rows.last().unwrap().1, vol.sinks.len());
    assert!(menu.rect[1] + menu.rect[3] <= h);
    assert_eq!(vol.streams[0].level, 80, "the wheel over the list must not change the volume");
}

#[test]
fn test_volume_flyout_draws_app_icon_and_mute_mark() {
    let render = |style: UiStyle, mode: ThemeMode, muted: bool, open: bool| {
        let mut vol = sample_mixer(3);
        for st in &mut vol.streams {
            st.muted = muted;
            st.icon = Some(IconRgba { w: 40, h: 40, rgba: [0, 200, 80, 255].repeat(1600) });
        }
        let (w, h) = vol.compute_size(2.0, style);
        vol.rect = [0, 0, w, h];
        if open {
            vol.menu = Some(OutputMenu { kind: MenuKind::App, stream: 0, scroll: 0, rect: [0; 4], rows: Vec::new() });
        }
        let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
        let mut eng = TextEngine::new(None);
        vol.draw(&mut surf, &mut eng, 65, false, 2.0, mode, None, (0x00, 0x78, 0xd7), style);
        // Look at the pictures with THANKSOS_TEST_SHOTS=<folder>.
        if let Some(dir) = std::env::var_os("THANKSOS_TEST_SHOTS") {
            let f = format!("volume-{style:?}-{mode:?}-muted{muted}-open{open}.png");
            surf.save_png(&std::path::Path::new(&dir).join(f)).unwrap();
        }
        let [x, y, mw, mh] = vol.streams[0].mute_rect;
        let px = |x: i32, y: i32| {
            let o = ((y * w + x) * 4) as usize;
            let b = &surf.pixels()[o..o + 3];
            (b[2], b[1], b[0])
        };
        (px(x + mw / 2, y + mh / 2), px(x + mw / 2 + 12, y + mh / 2 - 12))
    };
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let green = (0, 200, 80);
            assert_eq!(render(style, mode, false, false), (green, green));
            let (slash, dimmed) = render(style, mode, true, false);
            assert!(slash.0 > 180 && slash.1 < 120, "red slash, got {slash:?}");
            assert_ne!(dimmed, green);
            render(style, mode, false, true);
        }
    }
}

#[test]
fn test_volume_flyout_bt_stereo_lock_and_device_batteries_layout_and_click() {
    for style in [UiStyle::Classic, UiStyle::Modern] {
        let mut vol = sample_mixer(1);
        // Without BT sink or device batteries, extra rows stay hidden.
        let (_, base_h) = lay(&mut vol, 2.0, style);
        assert!(!vol.has_bluetooth_sink());
        assert_eq!(vol.bt_lock_rect, [0; 4]);
        assert_eq!(vol.dev_bat_rect, [0; 4]);

        // Add a Bluetooth sink + a game controller battery.
        vol.sinks.push(AudioSinkEntry {
            index: 9,
            name: "bluez_output.AA_BB_CC.a2dp-sink".into(),
            desc: "Wireless Headphones".into(),
            is_default: false,
        });
        vol.set_device_batteries(vec![DeviceBattery {
            name: "Wireless Controller".into(),
            percent: 85,
            status: "Discharging".into(),
        }]);

        let (w, h) = lay(&mut vol, 2.0, style);
        assert!(vol.has_bluetooth_sink());
        assert!(h > base_h, "flyout must expand cleanly for BT lock + peripheral battery");
        assert!(vol.dev_bat_rect[3] > 0);
        assert!(vol.bt_lock_rect[3] > 0);
        // Above Audio Center and the Output header + master slider.
        assert!(bottom(vol.dev_bat_rect) <= vol.bt_lock_rect[1]);
        assert!(bottom(vol.bt_lock_rect) <= vol.mixer_rect[1]);
        assert!(bottom(vol.mixer_rect) <= vol.output_sep_y);
        assert!(vol.output_sep_y < vol.header_rect[1]);
        assert!(bottom(vol.header_rect) < vol.track_rect[1]);

        let (bx, by) = mid(vol.bt_lock_rect);
        assert_eq!(vol.hover_at(bx, by), VolumeHover::BtStereoLock);
        assert!(!vol.bt_stereo_lock);
        assert!(matches!(vol.handle_click(bx, by), VolumeFlyoutHit::ToggleBtStereoLock));
        assert!(vol.bt_stereo_lock);

        // Render both Dark & Light modes cleanly without panic.
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
            let mut eng = TextEngine::new(None);
            vol.draw(&mut surf, &mut eng, 70, false, 2.0, mode, None, (0x00, 0x78, 0xd7), style);
        }
    }
}

// ---- esport audio strip: outputs, microphone, mouse-up ----

#[test]
fn test_parse_sinks_names_descriptions_and_default() {
    use thanksos_common_rs::pulse::fake::FakeState;
    let mut st = FakeState::default();
    st.add_sink(5, "out.analog", "Speakers", 50);
    st.add_sink(6, "out.usb", "", 50);
    st.add_sink(7, "", "No name, skipped", 50);
    let mut snap = Snapshot { sinks: st.sinks, ..Default::default() };
    snap.server.default_sink = "out.usb".into();
    let (s, _) = mixer_from_snapshot(&snap, &Routes::new());
    assert_eq!(s.len(), 2);
    assert_eq!((s[0].index, s[0].name.as_str(), s[0].desc.as_str(), s[0].is_default), (5, "out.analog", "Speakers", false));
    assert_eq!((s[1].desc.as_str(), s[1].is_default), ("out.usb", true), "no description: the name");
}

#[test]
fn test_parse_mic_source_mute_and_volume() {
    use thanksos_common_rs::pulse::fake::FakeState;
    use thanksos_common_rs::pulse::model::raw_of;
    let mut st = FakeState::default();
    st.add_source(1, "in.headset-mic", "Headset", 80, None);
    st.sources[0].volume = vec![raw_of(80), raw_of(70)];
    st.add_source(2, "in.mic", "Mic", 150, None);
    st.sources[1].mute = true;
    st.add_source(3, "out.speakers.monitor", "Monitor", 100, Some(9));
    let mut snap = Snapshot { sources: st.sources, ..Default::default() };
    let mic = |snap: &mut Snapshot, def: &str| {
        snap.server.default_source = def.into();
        mic_from_snapshot(snap)
    };
    assert_eq!(mic(&mut snap, "in.headset-mic"), Some(MicState { muted: false, level: 80 }));
    assert_eq!(mic(&mut snap, "in.mic"), Some(MicState { muted: true, level: 150 }));
    assert_eq!(mic(&mut snap, ""), None, "no capture source");
    assert_eq!(mic(&mut snap, "out.speakers.monitor"), None, "a monitor is no mic");
    assert_eq!(mic(&mut snap, "in.gone"), None, "the source went away");
}

fn stream(index: i64, key: &str, corked: bool, route: Option<&str>) -> AudioAppStream {
    AudioAppStream {
        index,
        key: key.into(),
        name: key.into(),
        binary: key.into(),
        icon_name: String::new(),
        pid: 0,
        level: 50,
        muted: false,
        corked,
        adjustable: true,
        sink: Some(1),
        route: route.map(Into::into),
        icon: None,
        row_rect: [0; 4],
        mute_rect: [0; 4],
        track_rect: [0; 4],
        output_rect: [0; 4],
    }
}

#[test]
fn test_split_rows_prefers_playing_apps_and_lists_followers() {
    let sinks = vec![
        AudioSinkEntry { index: 1, name: "out.speakers".into(), desc: "Speakers".into(), is_default: true },
        AudioSinkEntry { index: 2, name: "out.headphones".into(), desc: "Headphones".into(), is_default: false },
    ];
    let all = vec![
        stream(10, "paused-a", true, None),
        stream(11, "game", false, None),
        stream(12, "voice", false, Some("out.headphones")),
        stream(13, "paused-b", true, None),
        stream(14, "browser", false, Some("out.unplugged")),
        stream(15, "player", false, None),
        stream(16, "radio", false, None),
    ];
    let (shown, follow) = split_rows(all, &sinks);
    let ids: Vec<i64> = shown.iter().map(|s| s.index).collect();
    assert_eq!(ids, vec![11, 12, 14, 15, 16, 10, 13], "playing apps first, then paused, order kept");
    assert_eq!(follow, vec![10, 11, 13, 14, 15, 16], "pinned to a present output stays put");

    let (shown, _) = split_rows(vec![stream(1, "a", true, None), stream(2, "b", false, None)], &sinks);
    assert_eq!(shown.len(), 2, "with room, paused apps show too");
}

#[test]
fn test_output_switcher_moves_following_streams_and_keeps_pinned_ones() {
    let _guard = crate::tests::LocaleTestGuard::acquire("en");
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut vol = sample_mixer(3);
            let (_, closed_h) = lay(&mut vol, scale, style);
            assert!(vol.out_rows.is_empty());
            let (x, y) = mid(vol.header_rect);
            assert_eq!(vol.hover_at(x, y), VolumeHover::Header);
            vol.handle_click(x, y);
            let (w, h) = lay(&mut vol, scale, style);
            let ctx = format!("{style:?} {scale}");
            assert_eq!(vol.out_rows.len(), 3, "{ctx}");
            assert!(h > closed_h, "the open list grows the flyout ({ctx})");
            // Bottom-docked: out_rows render ABOVE header_rect so header stays stationary.
            let mut y_prev = vol.output_sep_y;
            for &(r, _) in &vol.out_rows {
                assert!(r[1] >= y_prev && r[0] + r[2] <= w, "{ctx}");
                y_prev = r[1] + r[3];
            }
            assert!(
                y_prev < vol.header_rect[1],
                "bottom-docked output list sits strictly above Output header ({ctx})"
            );
            assert!(
                vol.header_rect[1] + vol.header_rect[3] < vol.track_rect[1],
                "Output header sits above master slider ({ctx})"
            );

            // The current output: nothing to switch, the list closes.
            let (x, y) = mid(vol.out_rows[0].0);
            assert_eq!(vol.hover_at(x, y), VolumeHover::OutRow(0));
            assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::StreamChanged));
            assert!(!vol.outputs_open && vol.sinks[0].is_default);

            // Headphones: default switches, following apps go along, the pinned one stays.
            let (x, y) = mid(vol.header_rect);
            vol.handle_click(x, y);
            lay(&mut vol, scale, style);
            let (x, y) = mid(vol.out_rows[1].0);
            assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::SwitchSink));
            assert_eq!(vol.sinks.iter().filter(|s| s.is_default).count(), 1);
            assert!(vol.sinks[1].is_default);
            assert_eq!(vol.streams[0].sink, Some(2), "{ctx}");
            assert_eq!(vol.streams[2].sink, Some(2), "{ctx}");
            assert_eq!(vol.follow_inputs, vec![40, 42]);
            assert_eq!(vol.active_sink_label(), "Headphones");
            assert_eq!(lay(&mut vol, scale, style).1, closed_h, "closed again, compact again");
        }
    }
}

#[test]
fn test_single_output_header_is_not_an_expander() {
    let mut vol = sample_mixer(0);
    vol.sinks.truncate(1);
    lay(&mut vol, 1.0, UiStyle::Modern);
    let (x, y) = mid(vol.header_rect);
    assert_eq!(vol.hover_at(x, y), VolumeHover::None);
    assert!(matches!(vol.handle_click(x, y), VolumeFlyoutHit::None));
    assert!(!vol.outputs_open);
}

#[test]
fn test_mic_row_layout_toggle_and_key() {
    let _guard = crate::tests::LocaleTestGuard::acquire("en");
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for apps in [0usize, 2, 5] {
                let mut vol = sample_mixer(apps);
                let (_, bare_h) = lay(&mut vol, scale, style);
                assert_eq!(vol.mic_rect, [0; 4], "no mic, no row");
                assert!(!vol.toggle_mic());
                vol.mic = Some(MicState { muted: false, level: 80 });
                vol.sinks.push(AudioSinkEntry {
                    index: 9,
                    name: "bluez_output.00_11.a2dp-sink".into(),
                    desc: "Wireless Headphones".into(),
                    is_default: false,
                });
                vol.set_device_batteries(vec![DeviceBattery {
                    name: "Wireless Controller".into(),
                    percent: 60,
                    status: "Discharging".into(),
                }]);
                let (w, h) = lay(&mut vol, scale, style);
                let ctx = format!("{style:?} {scale} {apps}");
                assert!(h > bare_h, "{ctx}");
                let m = vol.mic_rect;
                let b = vol.mic_badge_rect;
                // Mic sub-card < BT rows < Audio Center < Output divider < Output header < Master slider.
                assert!(bottom(m) <= vol.dev_bat_rect[1], "{ctx}");
                assert!(bottom(vol.dev_bat_rect) <= vol.bt_lock_rect[1], "{ctx}");
                assert!(bottom(vol.bt_lock_rect) <= vol.mixer_rect[1], "{ctx}");
                assert!(bottom(vol.mixer_rect) <= vol.output_sep_y, "{ctx}");
                assert!(vol.output_sep_y < vol.header_rect[1], "{ctx}");
                assert!(bottom(vol.header_rect) < vol.track_rect[1], "{ctx}");
                assert!(bottom(vol.track_rect) <= h && m[0] + m[2] <= w, "{ctx}");
                assert!(b[0] > m[0] && b[0] + b[2] <= m[0] + m[2], "{ctx}");
                assert!(b[1] >= m[1] && b[1] + b[3] <= m[1] + m[3], "{ctx}");

                let (x, y) = mid(b);
                assert_eq!(vol.hover_at(x, y), VolumeHover::Mic, "{ctx}");
                vol.handle_click(x, y);
                assert!(vol.mic.unwrap().muted, "{ctx}");
                let y = m[1] + m[3] / 2;
                vol.handle_click(m[0] + p_of(scale, 4.0), y);
                assert!(!vol.mic.unwrap().muted, "the whole row is the button ({ctx})");
                assert!(vol.toggle_mic(), "the [M] key");
                assert!(vol.mic.unwrap().muted);
            }
        }
    }
}

fn p_of(scale: f32, l: f32) -> i32 {
    (l * scale).round() as i32
}

#[test]
fn test_buttons_act_on_release_and_cancel_when_dragged_off() {
    for style in [UiStyle::Classic, UiStyle::Modern] {
        let mut vol = sample_mixer(2);
        vol.mic = Some(MicState { muted: false, level: 100 });
        lay(&mut vol, 1.5, style);
        // The Live / Muted badge is the microphone's button.
        let (mx, my) = mid(vol.mic_badge_rect);
        let (ox, oy) = mid(vol.mixer_rect);

        // Press does nothing yet; release over it acts.
        assert!(matches!(vol.handle_press(mx, my), VolumeFlyoutHit::StreamChanged));
        assert!(!vol.mic.unwrap().muted);
        vol.handle_release(mx, my);
        assert!(vol.mic.unwrap().muted);

        // Dragged off: cancelled, both ways.
        vol.handle_press(mx, my);
        assert!(matches!(vol.handle_release(ox, oy), VolumeFlyoutHit::StreamChanged));
        vol.handle_press(ox, oy);
        assert!(matches!(vol.handle_release(mx, my), VolumeFlyoutHit::StreamChanged));
        assert!(vol.mic.unwrap().muted);
        // Released outside the window (another window got the release).
        vol.handle_press(mx, my);
        vol.handle_release(-1, -1);
        assert!(vol.mic.unwrap().muted);

        let (x, y) = mid(vol.mute_rect);
        assert!(matches!(vol.handle_press(x, y), VolumeFlyoutHit::StreamChanged));
        assert!(matches!(vol.handle_release(x, y), VolumeFlyoutHit::ToggleMute));
        assert!(matches!(vol.handle_press(ox, oy), VolumeFlyoutHit::StreamChanged));
        assert!(matches!(vol.handle_release(ox, oy), VolumeFlyoutHit::OpenMixer));

        let (x, y) = mid(vol.streams[0].mute_rect);
        vol.handle_press(x, y);
        vol.handle_release(ox, oy);
        assert!(!vol.streams[0].muted, "app mute dragged off: cancelled");
        vol.handle_press(x, y);
        vol.handle_release(x, y);
        assert!(vol.streams[0].muted);

        // Sliders follow the press at once and keep dragging until release.
        let t = vol.streams[1].track_rect;
        vol.handle_press(t[0], t[1] + t[3] / 2);
        assert_eq!(vol.streams[1].level, 0);
        vol.handle_motion(t[0] + t[2], 0);
        assert_eq!(vol.streams[1].level, 100);
        assert!(matches!(vol.handle_release(-1, -1), VolumeFlyoutHit::None));
        assert_eq!(vol.dragging_stream, None);
        let (x, y) = mid(vol.track_rect);
        assert!(matches!(vol.handle_press(x, y), VolumeFlyoutHit::SetLevel(50)));
        assert_eq!(vol.handle_motion(vol.track_rect[0], y).1, Some(0));
        vol.handle_release(x, y);
        assert!(!vol.dragging_slider);
    }
}

#[test]
fn test_mic_badge_and_output_list_render_in_both_themes() {
    let _guard = crate::tests::LocaleTestGuard::acquire("en");
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            for scale in [1.0, 1.5, 2.0] {
                for muted in [false, true] {
                    let mut vol = sample_mixer(2);
                    vol.mic = Some(MicState { muted, level: 72 });
                    vol.outputs_open = true;
                    let (w, h) = vol.compute_size(scale, style);
                    vol.rect = [0, 0, w, h];
                    let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                    let mut eng = TextEngine::new(None);
                    vol.draw(&mut surf, &mut eng, 65, false, scale, mode, None, (0x00, 0x78, 0xd7), style);
                    if let Some(dir) = std::env::var_os("THANKSOS_TEST_SHOTS") {
                        let f = format!("audio-strip-{style:?}-{mode:?}-{scale}-mic{muted}.png");
                        surf.save_png(&std::path::Path::new(&dir).join(f)).unwrap();
                    }
                    let px = |x: i32, y: i32| {
                        let o = ((y * w + x) * 4) as usize;
                        let b = &surf.pixels()[o..o + 3];
                        (b[2], b[1], b[0])
                    };
                    let b = vol.mic_badge_rect;
                    let got = px(b[0] + p_of(scale, 5.0), b[1] + b[3] / 2);
                    let light = mode == ThemeMode::Light;
                    let tok_opt = if style.is_modern() {
                        Some(modern_tokens_for(mode, (0x00, 0x78, 0xd7)))
                    } else {
                        None
                    };
                    let st = mic_badge_style(muted, light, tok_opt.as_ref());
                    let ctx = format!("{style:?} {mode:?} {scale} muted={muted}");
                    assert_eq!(got, st.bg, "{ctx}");
                    // Badge ink and status dot read clearly on the badge.
                    assert!(theme::contrast_ratio_rgb(st.bg, st.fg) >= 4.5, "{ctx}");
                    assert!(theme::contrast_ratio_rgb(st.bg, st.dot) >= 3.0, "{ctx}");
                    let dot_d = p_of(scale, 6.0).max(5);
                    let dot_px = px(b[0] + p_of(scale, 9.0) + dot_d / 2, b[1] + b[3] / 2);
                    assert_eq!(dot_px, st.dot, "{ctx}");
                    // The current output is marked with the accent bar.
                    let r0 = vol.out_rows[0].0;
                    let accent = tok_opt.as_ref().map_or_else(
                        || popup_colors(mode, None, (0x00, 0x78, 0xd7)).accent,
                        |t| t.accent,
                    );
                    let bar = px(r0[0] + p_of(scale, 7.0) + 1, r0[1] + r0[3] / 2);
                    assert_eq!(bar, accent, "{ctx}");
                }
            }
        }
    }
}

#[test]
fn test_no_apps_no_mixer_box() {
    for style in [UiStyle::Classic, UiStyle::Modern] {
        let mut vol = sample_mixer(0);
        vol.mic = Some(MicState { muted: false, level: 100 });
        let (_, h) = lay(&mut vol, 1.0, style);
        let base = VolumeFlyoutPopup::new().compute_size(1.0, style).1;
        let mic_h = vol.middle_heights(1.0, style).1;
        assert_eq!(h, base + mic_h, "{style:?}: only the mic row is added");
        assert_eq!(vol.sep_y, 0);
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_volume_flyout_uk_i18n_renders_cleanly_at_1x_and_2x() {
    let _guard = crate::tests::LocaleTestGuard::acquire("uk");
    let empty = VolumeFlyoutPopup::new();
    assert_eq!(empty.active_sink_label(), i18n::tr("Speakers (Default Output)"));

    for style in [UiStyle::Classic, UiStyle::Modern] {
        for scale in [1.0, 2.0] {
            let mut vol = sample_mixer(2);
            vol.mic = Some(MicState { muted: true, level: 80 });
            vol.sinks.push(AudioSinkEntry {
                index: 9,
                name: "bluez_output.AA_BB.a2dp-sink".into(),
                desc: "Wireless Headphones".into(),
                is_default: false,
            });
            vol.set_device_batteries(vec![DeviceBattery {
                name: "Controller".into(),
                percent: 75,
                status: "Discharging".into(),
            }]);
            assert_eq!(vol.output_label(&vol.streams[0]), i18n::tr("Default"));
            let (w, h) = vol.compute_size(scale, style);
            vol.rect = [0, 0, w, h];
            let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
            let mut eng = TextEngine::new(None);
            vol.draw(&mut surf, &mut eng, 70, false, scale, ThemeMode::Dark, None, (0x00, 0x78, 0xd7), style);
            assert!(vol.mic_badge_rect[0] > vol.mic_rect[0]);
            assert!(vol.mic_badge_rect[0] + vol.mic_badge_rect[2] <= vol.mic_rect[0] + vol.mic_rect[2]);
        }
    }
}

#[test]
fn test_battery_brightness_slider_clamps_minimum_to_5_percent() {
    let mut bat = BatteryFlyoutPopup::new();
    bat.bright_track = [20, 100, 200, 26];
    assert_eq!(bat.brightness_for_x(0), 5);
    assert_eq!(bat.brightness_for_x(20), 5);
    assert_eq!(bat.brightness_for_x(24), 5);
    assert_eq!(bat.brightness_for_x(120), 50);
    assert_eq!(bat.brightness_for_x(220), 100);
    assert_eq!(bat.brightness_for_x(300), 100);
}

#[test]
fn test_volume_flyout_bottom_docked_header_stationary_on_toggle() {
    let anchor = [1700, 2080, 48, 80];
    for style in [UiStyle::Classic, UiStyle::Modern] {
        for scale in [1.0, 2.0] {
            let mut vol = sample_mixer(2);
            vol.anchor_edge = BarEdge::Bottom;
            let (w0, h0) = lay(&mut vol, scale, style);
            let (_, y0) = anchor_popup_pos_styled(anchor, w0, h0, BarEdge::Bottom, 3840, 2160, p_of(scale, 2.0), scale, style);
            let hdr_screen_y_closed = y0 + vol.header_rect[1];
            let (hx, hy_closed) = mid(vol.header_rect);
            let click_screen_y = y0 + hy_closed;

            // First click opens the list.
            assert!(matches!(vol.handle_click(hx, hy_closed), VolumeFlyoutHit::StreamChanged));
            assert!(vol.outputs_open);
            let (w1, h1) = lay(&mut vol, scale, style);
            let (_, y1) = anchor_popup_pos_styled(anchor, w1, h1, BarEdge::Bottom, 3840, 2160, p_of(scale, 2.0), scale, style);
            let hdr_screen_y_open = y1 + vol.header_rect[1];
            assert_eq!(
                hdr_screen_y_open, hdr_screen_y_closed,
                "header_rect must not jump when output list opens ({style:?} {scale})"
            );

            // Second click at the EXACT same screen coordinate must hit header_rect and close it
            // instead of switching audio output!
            let local_y_open = click_screen_y - y1;
            assert_eq!(vol.hover_at(hx, local_y_open), VolumeHover::Header);
            assert!(matches!(vol.handle_click(hx, local_y_open), VolumeFlyoutHit::StreamChanged));
            assert!(!vol.outputs_open, "second click at same cursor pos must close output list");
            assert!(vol.sinks[0].is_default, "default sink must remain unchanged");

            // Top-docked keeps out_rows below header_rect.
            vol.anchor_edge = BarEdge::Top;
            vol.outputs_open = true;
            lay(&mut vol, scale, style);
            assert!(vol.out_rows[0].0[1] >= vol.header_rect[1] + vol.header_rect[3]);
        }
    }
}

#[test]
fn test_popup_clear_hover_resets_all_four_flyouts() {
    let mut ov = TrayOverflowPopup::new();
    ov.hover_idx = Some(1);
    assert!(ov.clear_hover());
    assert!(!ov.clear_hover());
    assert_eq!(ov.hover_idx, None);

    let mut vol = sample_mixer(1);
    vol.hover = VolumeHover::Mute;
    assert!(vol.clear_hover());
    assert!(!vol.clear_hover());
    assert_eq!(vol.hover, VolumeHover::None);

    let mut bat = BatteryFlyoutPopup::new();
    bat.hover_item = 2;
    assert!(bat.clear_hover());
    assert!(!bat.clear_hover());
    assert_eq!(bat.hover_item, 0);

    let mut drv = DrivesFlyoutPopup::new();
    drv.hover_idx = Some(0);
    assert!(drv.clear_hover());
    assert!(!drv.clear_hover());
    assert_eq!(drv.hover_idx, None);
}

#[test]
fn test_preview_and_flyouts_press_release_matching_and_scrollable_list() {
    // 1. WindowPreviewPopup: >6 windows switches to compact scrollable list & press-release matches
    let mut prev = WindowPreviewPopup {
        win: None,
        surf: None,
        group_id: "term".into(),
        rect: [0; 4],
        cards: (1..=10)
            .map(|i| PreviewCard {
                xid: i,
                title: format!("Window {i}"),
                active: i == 1,
                icon: None,
                thumb: None,
                card_rect: [0; 4],
                close_rect: [0; 4],
            })
            .collect(),
        hover_card: None,
        hover_close: None,
        pressed: None,
        list_mode: false,
        scroll_offset: 0,
        visible_rows: 0,
        redirected_frames: HashMap::new(),
        thumb_cache: HashMap::new(),
        composite_ok: false,
        anchor_root: [100, 1000, 48, 40],
        anchor_edge: BarEdge::Bottom,
        scr_w: 1920,
        scr_h: 420,
        shaped_radius: 0,
        last_style: UiStyle::Modern,
        last_scale: 1.0,
        last_with_previews: true,
        scrollbar: None,
        dragging_sb: None,
        glass: PopupGlassHost::default(),
    };
    prev.recompute_card_layout(1.0, true, UiStyle::Modern);
    assert!(prev.list_mode, ">6 windows must switch to compact vertical list");
    assert!(prev.visible_rows < 10, "short screen must paginate scrollable list");
    assert!(prev.cards[0].card_rect[2] > 0);
    assert_eq!(prev.cards[9].card_rect[2], 0, "off-screen row must not be hittable");
    let psb = prev.scrollbar.expect("list preview must compute interactive scrollbar");
    assert!(psb.thumb_h >= thanksos_common_rs::scrollbar::VScrollbar::MIN_THUMB_PX);
    assert!(psb.hit_w >= 16);
    assert!(prev.handle_press(psb.track_x + 1, psb.thumb_y + 2, 1));
    assert!(prev.handle_motion(psb.track_x - 40, psb.track_y + psb.track_h + 20));
    assert!(prev.scroll_offset > 0);
    assert_eq!(prev.handle_release(-1, -1, 1), PreviewHit::None);
    prev.scroll_offset = 0;
    prev.recompute_card_layout(1.0, true, UiStyle::Modern);

    // Wheel down scrolls the list so later cards become visible
    assert!(prev.handle_wheel(-1, 1.0, true, UiStyle::Modern));
    assert!(prev.scroll_offset > 0);
    assert_eq!(prev.cards[0].card_rect[2], 0);

    // Press on visible card, release outside -> cancelled
    let vis_idx = prev.scroll_offset;
    let cr = prev.cards[vis_idx].card_rect;
    let clr = prev.cards[vis_idx].close_rect;
    prev.handle_press(cr[0] + 4, cr[1] + 4, 1);
    assert!(prev.has_press());
    assert_eq!(prev.handle_release(-1, -1, 1), PreviewHit::None);
    assert!(!prev.has_press());

    // Matching press+release commits Activate and Close
    prev.handle_press(cr[0] + 4, cr[1] + 4, 1);
    assert_eq!(
        prev.handle_release(cr[0] + 4, cr[1] + 4, 1),
        PreviewHit::Activate(prev.cards[vis_idx].xid)
    );
    prev.handle_press(clr[0] + 4, clr[1] + 4, 1);
    assert_eq!(
        prev.handle_release(clr[0] + 4, clr[1] + 4, 1),
        PreviewHit::Close(prev.cards[vis_idx].xid)
    );

    // 2. ClockFlyoutPopup press-release matching
    let mut clk = ClockFlyoutPopup::new();
    clk.prev_rect = [10, 10, 30, 30];
    clk.next_rect = [50, 10, 30, 30];
    clk.handle_press(20, 20);
    assert!(clk.has_press());
    assert_eq!(clk.handle_release(60, 20), ClockFlyoutHit::None);
    clk.handle_press(20, 20);
    assert_eq!(clk.handle_release(20, 20), ClockFlyoutHit::PrevMonth);

    // 3. BatteryFlyoutPopup press-release matching
    let mut bat = BatteryFlyoutPopup::new();
    bat.mode_rects = [[10, 10, 40, 24], [60, 10, 40, 24], [110, 10, 40, 24]];
    bat.settings_rect = [10, 50, 100, 24];
    assert_eq!(bat.handle_press(20, 20), BatteryFlyoutHit::None);
    assert_eq!(bat.active_profile, "balanced", "press must not mutate profile before release");
    assert_eq!(bat.handle_release(70, 20), BatteryFlyoutHit::None);
    assert_eq!(bat.active_profile, "balanced");
    assert_eq!(bat.handle_press(20, 20), BatteryFlyoutHit::None);
    assert_eq!(bat.handle_release(20, 20), BatteryFlyoutHit::SetProfile("power-saver"));
    assert_eq!(bat.active_profile, "power-saver");

    // 4. DrivesFlyoutPopup press-release matching
    let mut drv = DrivesFlyoutPopup::new();
    drv.eject_rects = vec![[100, 20, 60, 28]];
    drv.handle_press(120, 30);
    assert!(drv.has_press());
    assert_eq!(drv.handle_release(0, 0), DrivesFlyoutHit::None);
    drv.handle_press(120, 30);
    assert_eq!(drv.handle_release(120, 30), DrivesFlyoutHit::Eject(0));
}

/// String literals passed to `call(` in `src` (unescaped). With `pairs`, the first two.
fn literal_args(src: &str, call: &str, pairs: bool) -> Vec<(String, Option<String>)> {
    fn lit(rest: &str) -> Option<(String, &str)> {
        let rest = rest.trim_start().strip_prefix('"')?;
        let mut out = String::new();
        let mut it = rest.char_indices();
        while let Some((i, c)) = it.next() {
            match c {
                '"' => return Some((out, &rest[i + 1..])),
                '\\' => match it.next()?.1 {
                    'n' => out.push('\n'),
                    'u' => {
                        let tail = &rest[i + 2..];
                        let end = tail.find('}')?;
                        out.push(char::from_u32(u32::from_str_radix(&tail[1..end], 16).ok()?)?);
                        for _ in 0..=end {
                            it.next();
                        }
                    }
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        None
    }
    let mut found = Vec::new();
    for (pos, _) in src.match_indices(call) {
        if src[..pos].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some((a, rest)) = lit(&src[pos + call.len()..]) else { continue };
        let b = if pairs { rest.trim_start().strip_prefix(',').and_then(lit).map(|(b, _)| b) } else { None };
        found.push((a, b));
    }
    found
}

/// Letters that exist only in Russian, both cases, spelled as escapes.
const RUSSIAN_ONLY: [char; 8] = ['\u{44b}', '\u{44d}', '\u{451}', '\u{44a}', '\u{42b}', '\u{42d}', '\u{401}', '\u{42a}'];

const TASKBAR_SOURCES: [(&str, &str); 26] = [
    ("arrange.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/arrange.rs"))),
    ("audio_link.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/audio_link.rs"))),
    ("autohide.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/autohide.rs"))),
    ("battery.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/battery.rs"))),
    ("calendar.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/calendar.rs"))),
    ("config.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/config.rs"))),
    ("dbus_hooks.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/dbus_hooks.rs"))),
    ("desktop_launch.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/desktop_launch.rs"))),
    ("edge.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/edge.rs"))),
    ("glyphs.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/glyphs.rs"))),
    ("hwkeys.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/hwkeys.rs"))),
    ("jump.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/jump.rs"))),
    ("lang_overlay.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lang_overlay.rs"))),
    ("lib.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))),
    ("logo_patterns.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/logo_patterns.rs"))),
    ("main.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/main.rs"))),
    ("palette.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/palette.rs"))),
    ("popup.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/popup.rs"))),
    ("shutdown_dialog.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/shutdown_dialog.rs"))),
    ("sni.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/sni.rs"))),
    ("solar.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/solar.rs"))),
    ("super_keys.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/super_keys.rs"))),
    ("sysinfo.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/sysinfo.rs"))),
    ("task_drag.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/task_drag.rs"))),
    ("wall.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wall.rs"))),
    ("xdnd.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/xdnd.rs"))),
];

#[ignore = "locale pack cut"]
#[test]
fn test_every_ui_literal_has_ukrainian_and_no_russian() {
    let mut checked = 0;
    for (file, src) in TASKBAR_SOURCES {
        // The program's own text only, not its tests.
        let code = src.split("\n#[cfg(test)]\n#[path = ").next().unwrap_or(src);
        for (en, _) in literal_args(code, "i18n::tr(", false) {
            checked += 1;
            assert_ne!(i18n::tr_dyn_locale("uk", &en), en.as_str(), "{file}: tr({en:?}) has no Ukrainian");
        }
        for (en, uk) in literal_args(code, "tl(", true) {
            checked += 1;
            let uk = uk.unwrap_or_else(|| panic!("{file}: tl({en:?}) without a Ukrainian text"));
            assert!(uk.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c)), "{file}: {en:?} -> {uk:?}");
            assert!(!uk.chars().any(|c| RUSSIAN_ONLY.contains(&c)), "{file}: {uk:?}");
        }
        for (n, line) in src.lines().enumerate() {
            // Bulgarian names itself with its own letters; that is not Russian.
            if line.contains("\"bg\" =>") {
                continue;
            }
            assert!(!line.chars().any(|c| RUSSIAN_ONLY.contains(&c)), "{file}:{}: {line}", n + 1);
        }
    }
    assert!(checked > 200, "the scan found only {checked} literals");
    for m in [micfx::Mode::Gate, micfx::Mode::Suppression] {
        assert!(!m.device_label("uk").chars().any(|c| RUSSIAN_ONLY.contains(&c)));
    }
}

/// Every label of the mixer flyout fits its box in English and Ukrainian at 100–200 %,
/// measured at the physical font size, and nothing overlaps its neighbour.
#[ignore = "locale pack cut"]
#[test]
fn test_volume_flyout_labels_fit_in_en_and_uk_at_every_scale() {
    let hard = || {
        TextEngine::new(None).map(|mut e| {
            e.set_mode(thanksos_common_rs::text::TextMode::HardPixel);
            e
        })
    };
    let Some(mut e) = hard() else { return };
    for loc in ["en", "uk"] {
        let _guard = crate::tests::LocaleTestGuard::acquire(loc);
        for style in [UiStyle::Classic, UiStyle::Modern] {
            for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
                let ctx = format!("{loc} {style:?} {scale}");
                let p = |l: f32| (l * scale).round() as i32;
                let mut w_of = |t: &str, pt: f32, role: FontRole| e.measure_width(t, pt, scale, role);
                let mut vol = capture_mixer(2, 1);
                vol.mic = Some(MicState { muted: true, level: 80 });
                vol.sinks.push(AudioSinkEntry {
                    index: 9,
                    name: "bluez_output.AA_BB.a2dp-sink".into(),
                    desc: "Wireless Headphones".into(),
                    is_default: false,
                });
                vol.boost_warned = true;
                let (w, h) = vol.compute_size(scale, style);
                vol.rect = [0, 0, w, h];
                let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                let mut eng = hard();
                vol.draw(&mut surf, &mut eng, 70, false, scale, ThemeMode::Dark, None, (0x00, 0x78, 0xd7), style);
                let modern = style.is_modern();

                // Live / Muted badge: both labels fit, inside the header, clear of the tag.
                let b = vol.mic_badge_rect;
                let hdr = vol.in_header_rect;
                let dot_d = p(6.0).max(5);
                let text_x = b[0] + p(9.0) + dot_d + p(4.0);
                let text_w = b[0] + b[2] - p(6.0) - text_x;
                for l in mic_badge_labels(loc) {
                    let tw = w_of(l, 10.0, FontRole::UiBold);
                    assert!(tw <= text_w - 2, "{ctx}: badge {l:?} {tw} > {}", text_w - 2);
                }
                assert!(b[0] + b[2] <= hdr[0] + hdr[2], "{ctx}");
                let tag_w = w_of(tl("Input", "Ввід"), 9.5, FontRole::UiBold);
                let tag_r = hdr[0] + p(if modern { 6.0 } else { 4.0 }) + tag_w + p(12.0);
                // Tag, then at least 40 px of device name, then the list chevron.
                assert!(tag_r + p(8.0) + p(40.0) <= b[0] - p(22.0), "{ctx}: tag {tag_r}, badge {}", b[0]);

                // Noise filter row: label and state never meet, for every filter and state.
                let nr = vol.noise_rect;
                let box_d = p(12.0).max(8);
                let label_x = nr[0] + p(6.0) + box_d + p(8.0);
                for suppression in [false, true] {
                    let nf = NoiseFilterState { on: true, installed: true, suppression };
                    let lw = w_of(nf.label(), 10.5, FontRole::UiRegular);
                    for state in [tl("Not installed", "Не встановлено"), i18n::tr("On"), i18n::tr("Off")] {
                        let sw = w_of(state, 10.0, FontRole::UiBold) + p(12.0);
                        assert!(label_x + lw <= nr[0] + nr[2] - sw, "{ctx}: {:?} + {state:?}", nf.label());
                    }
                }

                // Boost warning across the Audio Center band, and the band's own link text.
                let mr = vol.mixer_rect;
                let warn = tl("Volume above 100% can distort sound", "Гучність понад 100% може спотворювати звук");
                assert!(w_of(warn, 10.0, FontRole::UiBold) <= mr[2] - 2, "{ctx}: boost warning");
                let link = if modern { i18n::tr("Audio Center / Open Sound settings") } else { i18n::tr("Open Sound settings") };
                let room = if modern { mr[2] - 2 } else { mr[2] - p(4.0) };
                assert!(w_of(link, 11.0, FontRole::UiRegular) <= room, "{ctx}: {link:?}");

                // Bluetooth stereo row: label before its switch (modern) or state (classic).
                let br = vol.bt_lock_rect;
                assert!(br[2] > 0, "{ctx}");
                let bt = w_of(i18n::tr("Keep BT Stereo (A2DP)"), 10.5, FontRole::UiRegular);
                let bt_room = if modern {
                    br[2] - p(10.0) - p(8.0) - p(36.0) - p(6.0)
                } else {
                    let sw = [i18n::tr("On"), i18n::tr("Off")]
                        .iter()
                        .map(|t| (w_of(t, 10.0, FontRole::UiBold) + p(12.0)).max(p(36.0)))
                        .max()
                        .unwrap();
                    br[2] - p(4.0) - sw - p(4.0)
                };
                assert!(bt <= bt_room, "{ctx}: BT row {bt} > {bt_room}");

                // Section headers of the app and recording lists.
                for head in [i18n::tr("Apps"), tl("Recording", "Запис")] {
                    assert!(w_of(head, 10.0, FontRole::UiBold) <= w - p(14.0) * 2 - p(20.0), "{ctx}: {head:?}");
                }
            }
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_clock_flyout_dates_read_as_ukrainian_genitive() {
    assert_eq!(long_date_in("uk", (2026, 12, 10), true), "четвер, 10 грудня 2026 р.");
    assert_eq!(long_date_in("uk", (2026, 12, 10), false), "четвер, 10 грудня");
    assert_eq!(long_date_in("uk", (2027, 1, 1), true), "п'ятниця, 1 січня 2027 р.");
    assert_eq!(long_date_in("en", (2026, 12, 10), true), "Thursday, December 10, 2026");
    assert_eq!(long_date_in("en", (2026, 12, 10), false), "Thursday, December 10");
    for m in UK_MONTHS_GENITIVE {
        assert!(m.chars().all(char::is_lowercase) && !m.ends_with('ь'), "{m}");
    }
    for (m, d) in (1..=12).zip([31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]) {
        let s = long_date_in("uk", (2026, m, d), true);
        assert!(!s.contains(i18n::tr_locale("uk", MONTHS_EN[(m - 1) as usize])), "{s}");
        assert!(s.starts_with(|c: char| c.is_lowercase()), "{s}");
    }
    let _guard = crate::tests::LocaleTestGuard::acquire("uk");
    assert_eq!(format_selected_day_heading((2026, 12, 10), 2026), "четвер, 10 грудня");
    assert_eq!(format_selected_day_heading((2027, 12, 10), 2026), "п'ятниця, 10 грудня 2027 р.");
    assert!(today_time_and_full_date().1.ends_with(" р."));
}

#[test]
fn test_clock_footer_widths_keep_the_calendars_link_whole() {
    let def = [92, 100, 96];
    // Everything fits the defaults.
    assert_eq!(fit_footer_widths([80, 90, 70], [70, 80, 60], def, 288, 40), def);
    // Full sizes fit: they share what is left.
    let w = fit_footer_widths([120, 104, 60], [100, 90, 50], def, 288, 40);
    assert_eq!(w.iter().sum::<i32>(), 288);
    assert!(w[0] >= 120 && w[1] >= 104 && w[2] >= 60, "{w:?}");
    // Only the small sizes fit: none below its small width, none above its full one.
    let (full, small) = ([150, 120, 80], [110, 95, 70]);
    let w = fit_footer_widths(full, small, def, 300, 40);
    assert_eq!(w.iter().sum::<i32>(), 300);
    for i in 0..3 {
        assert!(small[i] <= w[i] && w[i] <= full[i], "{w:?}");
    }
    // Not even the small sizes fit: the middle one keeps its small width.
    let w = fit_footer_widths([200, 120, 150], [180, 95, 130], def, 288, 40);
    assert_eq!(w.iter().sum::<i32>(), 288);
    assert_eq!(w[1], 95);
    assert!(w[0] >= 40 && w[2] >= 40, "{w:?}");
}

/// The clock flyout footer shows every label whole in English and Ukrainian at 100–200 %
/// in both styles, and the Calendars link whole in every language. Also with wider UI
/// fonts a user can pick, where the three labels no longer fit at their full size.
#[ignore = "locale pack cut"]
#[test]
fn test_clock_footer_labels_are_never_cut() {
    for family in [None, Some("DejaVu Sans"), Some("Noto Sans")] {
        let mut eng = TextEngine::new(family).map(|mut e| {
            e.set_mode(thanksos_common_rs::text::TextMode::HardPixel);
            e
        });
        if eng.is_none() {
            return;
        }
        for meta in i18n::LOCALES {
            let loc = meta.code;
            if i18n::tr_locale(loc, "Calendars...") == "Calendars..." && loc != "en" {
                continue;
            }
            let _guard = crate::tests::LocaleTestGuard::acquire(loc);
            let every_label = matches!(loc, "en" | "uk");
            let scales: &[f32] = if every_label { &[1.0, 1.25, 1.5, 1.75, 2.0] } else { &[1.0, 1.5, 2.0] };
            for style in [UiStyle::Classic, UiStyle::Modern] {
                for &scale in scales {
                    let ctx = format!("{family:?} {loc} {style:?} {scale}");
                    let mut clk = ClockFlyoutPopup::new();
                    let (w, h) = clk.compute_size(None, scale, style);
                    clk.rect = [0, 0, w, h];
                    let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                    clk.draw(&mut surf, &mut eng, None, None, 1, scale, ThemeMode::Dark, None, (0x00, 0x78, 0xd7), style);
                    let full_pt = if style.is_modern() { 10.5 } else { 11.0 };
                    let rects = [clk.open_clock_rect, clk.calendars_rect, clk.settings_rect];
                    let labels = [i18n::tr("Open Clock"), i18n::tr("Calendars..."), i18n::tr("Date & time")];
                    assert!(rects[0][0] + rects[0][2] < rects[1][0], "{ctx}");
                    assert!(rects[1][0] + rects[1][2] < rects[2][0], "{ctx}");
                    assert!(rects[2][0] + rects[2][2] <= w, "{ctx}");
                    for i in 0..3 {
                        if i != 1 && !every_label {
                            continue;
                        }
                        let pt = footer_label_pt(&mut eng, labels[i], full_pt, rects[i][2], scale);
                        let tw = eng.as_mut().map_or(0, |e| e.measure_width(labels[i], pt, scale, FontRole::UiRegular));
                        assert!(tw <= rects[i][2] - 2, "{ctx}: {:?} {tw} px in {}", labels[i], rects[i][2]);
                    }
                }
            }
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_noise_filter_input_and_unnamed_apps_read_in_ukrainian() {
    use thanksos_common_rs::pulse::fake::FakeState;
    let _guard = crate::tests::LocaleTestGuard::acquire("uk");
    let mut snap = sample_snapshot(0);
    let mut st = FakeState::default();
    st.add_source(5, micfx::Mode::Gate.source_node(), micfx::Mode::Gate.device_description(), 100, None);
    st.add_sink_input(70, "", "", 1, 50);
    st.sink_inputs[0].props = Default::default();
    snap.sources = st.sources;
    snap.sink_inputs = st.sink_inputs;
    let mut vol = VolumeFlyoutPopup::new();
    vol.set_snapshot(&snap, &Routes::new());
    assert_eq!(vol.sources[0].desc, micfx::Mode::Gate.device_label("uk"));
    assert_eq!(vol.streams[0].name, i18n::tr_locale("uk", "Application"));
}
