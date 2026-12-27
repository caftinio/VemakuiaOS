// Tests moved from src/ui/app.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn window_fits_the_monitor() {
    assert_eq!(fit_scale(2.0, 3840, 2160), 2.0);
    assert_eq!(choose_win_h(2.0, 3840, 2160, 2160), WIN_H);
    assert_eq!(fit_scale(1.0, 1920, 1080), 1.0);
    assert_eq!(choose_win_h(1.0, 1920, 1080, 1080), WIN_H);
    assert_eq!(fit_scale(1.25, 1920, 1080), 1.25);
    let s = fit_scale(2.0, 1920, 1080);
    let h_1080 = choose_win_h(2.0, 1920, 1080, 1080) as f32;
    assert!(s < 1.6 && h_1080 * s <= 1080.0 - 112.0, "{s}");
    let s_1366_full = fit_scale(1.25, 1366, 768);
    let h_1366_full = choose_win_h(1.25, 1366, 768, 768) as f32;
    assert_eq!(h_1366_full as i32, WIN_H_COMPACT);
    assert!(
        (h_1366_full + WM_FRAME_H_LPX) * s_1366_full <= 768.0 - FALLBACK_TASKBAR_LPX * 1.25 + 1.0,
        "s={s_1366_full}"
    );

    // Exact scales on common HiDPI / HD workareas with WM_FRAME_H_LPX = 36.0:
    // 1920x1080 @ 150% (60px taskbar -> workarea 1020px) => compact fallback 640 lpx, exact 1.50
    assert_eq!(choose_win_h(1.5, 1920, 1020, 1080), WIN_H_COMPACT);
    assert_eq!(fit_scale_in_workarea(1.5, 1920, 1020, 1080), 1.5);
    // 1280x720 @ 100% (40px taskbar -> workarea 680px) => compact fallback 640 lpx, exact 1.00
    assert_eq!(choose_win_h(1.0, 1280, 680, 720), WIN_H_COMPACT);
    assert_eq!(fit_scale_in_workarea(1.0, 1280, 680, 720), 1.0);
    // 3840x2160 @ 200% (80px taskbar -> workarea 2080px) => full airy 708 lpx, exact 2.00
    assert_eq!(choose_win_h(2.0, 3840, 2080, 2160), WIN_H);
    assert_eq!(fit_scale_in_workarea(2.0, 3840, 2080, 2160), 2.0);

    // 640x480 fallback VGA fits without clipping the right edge / X close button (floor 0.5)
    let s_vga = fit_scale_in_workarea(1.0, 640, 440, 480);
    let h_vga_lpx = choose_win_h(1.0, 640, 440, 480) as f32;
    assert!((0.5..=0.70).contains(&s_vga), "s_vga={s_vga}");
    let w_vga = (WIN_W as f32 * s_vga).round() as u32;
    let h_vga = (h_vga_lpx * s_vga).round() as u32;
    let fw_vga = (WM_FRAME_W_LPX * s_vga).round() as i32;
    let fh_vga = (WM_FRAME_H_LPX * s_vga).round() as i32;
    let (xv, yv) = place_window_in_workarea((0, 0, 640, 440), 480, w_vga, h_vga, s_vga);
    assert!(xv >= 0 && xv + w_vga as i32 + fw_vga <= 640, "xv={xv} w={w_vga} fw={fw_vga}");
    assert!(yv >= 0 && yv + h_vga as i32 + fh_vga <= 440, "yv={yv} h={h_vga} fh={fh_vga}");

    // 1920x1200 @ 1.75x with 70px taskbar (workarea height = 1130 px, 646 lpx @ 1.75x):
    // client height + scaled WM frame fits strictly inside workarea so footer buttons stay visible.
    let s_175 = fit_scale_in_workarea(1.75, 1920, 1130, 1200);
    let h_175_lpx = choose_win_h(1.75, 1920, 1130, 1200) as f32;
    let h_175 = (h_175_lpx * s_175).round() as i32;
    let frame_175 = (WM_FRAME_H_LPX * s_175).round() as i32;
    assert!(h_175 + frame_175 <= 1130, "s={s_175} h={h_175} frame={frame_175}");
    let (px, py) = place_window_in_workarea((0, 0, 1920, 1130), 1200, (WIN_W as f32 * s_175).round() as u32, h_175 as u32, s_175);
    assert!(px >= 0 && py >= 0 && py + h_175 + frame_175 <= 1130);

    // 1366x768 @ 1.0x uses compact 640 lpx and keeps 1.00 scale while fitting cleanly inside workarea (720 px).
    let s_1366 = fit_scale_in_workarea(1.0, 1366, 720, 768);
    let h_1366 = choose_win_h(1.0, 1366, 720, 768);
    assert_eq!(h_1366, WIN_H_COMPACT);
    assert_eq!(s_1366, 1.0);
    assert!((h_1366 as f32 * s_1366).round() as i32 + WM_FRAME_H_LPX as i32 <= 720);

    // Negative-origin left monitor keeps x inside [-1920, -w - frame_w] (never clamped to 0)
    let s_neg = fit_scale_in_workarea(1.5, 1920, 1020, 1080);
    assert_eq!(s_neg, 1.5);
    let w_neg = (WIN_W as f32 * s_neg).round() as u32;
    let h_neg = (choose_win_h(1.5, 1920, 1020, 1080) as f32 * s_neg).round() as u32;
    let fw_neg = (WM_FRAME_W_LPX * s_neg).round() as i32;
    let (nx, ny) = place_window_in_workarea((-1920, 0, 1920, 1020), 1080, w_neg, h_neg, s_neg);
    assert!(nx >= -1920 && nx + w_neg as i32 + fw_neg <= 0, "nx={nx} w={w_neg} fw={fw_neg}");
    assert!(ny >= 0 && ny + h_neg as i32 + (WM_FRAME_H_LPX * s_neg).round() as i32 <= 1020);
}
