// Tests moved from src/ui/warning.rs (module `tests`). Compiled only in test builds.
use super::*;

fn dlg(notice_only: bool, note: bool) -> Dialog {
    Dialog {
        title: "This EFI partition is shared with another system".into(),
        text: "ThanksOS is about to use the EFI partition /dev/sda1.\n\nTo keep the two systems apart, stop here.".into(),
        note: note.then(|| ("NVIDIA graphics driver is not active".into(), "Detected NVIDIA graphics device(s).".into())),
        notice_only,
    }
}

#[test]
fn layout_buttons_and_answers() {
    let Some(mut text) = TextEngine::new(None) else { return };
    for s in [1.0, 1.5, 2.0] {
        let d = dlg(false, true);
        let l = measure(&mut text, s, &d);
        let stop = l.stop.expect("stop button");
        assert!(stop.x + stop.w <= l.cont.x, "stop left of continue");
        assert_eq!(l.cont.x + l.cont.w, DLG_W - PAD);
        assert!(l.note.is_some_and(|n| n.y + n.h <= l.cont.y));
        assert_eq!(l.h, l.cont.y + BTN_H + PAD);
        assert_eq!(hit(&l, (l.cont.x + 5) as f32, (l.cont.y + 5) as f32), Some(CONTINUE));
        assert_eq!(hit(&l, (stop.x + 5) as f32, (stop.y + 5) as f32), Some(STOP));
        assert_eq!(hit(&l, 2.0, 2.0), None);
        // the notice has one OK button and no Stop
        let n = dlg(true, false);
        let ln = measure(&mut text, s, &n);
        assert!(ln.stop.is_none() && ln.note.is_none());
        assert_eq!(n.continue_label_for("en"), "OK");
        assert_eq!(n.continue_label(), thanksos_common_rs::i18n::t(thanksos_common_rs::i18n::MsgKey::Ok));
        assert!(ln.h < l.h);
    }
}

#[ignore = "locale pack cut"]
#[test]
fn dialog_fits_height_and_negative_origin_workarea() {
    // Tall dialog (e.g. 520 lpx) at 200% on a 1920x1080 workarea (wa_h=1020) must shrink s so buttons never clip
    let s = fit_dialog_scale(2.0, 1920, 1020, 1080, 520);
    let h = (520.0 * s).round() as i32;
    let frame_h = (WM_FRAME_H_LPX * s).round() as i32;
    assert!(h + frame_h <= 1020, "s={s} h={h} frame_h={frame_h}");
    // Negative-origin left monitor (-1920, 0, 1920, 1020) clamps to wa.x = -1920, NOT 0
    let wa = thanksos_common_rs::x11::Rect { x: -1920, y: 0, width: 1920, height: 1020 };
    let w = (DLG_W as f32 * s).round() as u32;
    let (px, py) = place_dialog_in_workarea(wa, 1080, w, h as u32, s);
    let frame_w = (WM_FRAME_W_LPX * s).round() as i32;
    assert!(px >= wa.x && px + w as i32 + frame_w <= wa.x + wa.width, "px={px} w={w}");
    assert!(py >= wa.y && py + h + frame_h <= wa.y + wa.height, "py={py} h={h}");
    // Localized OK label across English and Ukrainian
    let n = dlg(true, false);
    assert_eq!(n.continue_label_for("en"), "OK");
    assert!(!n.continue_label_for("uk").is_empty());
    assert!(!dlg(false, false).stop_label_for("en").is_empty());
}

#[test]
fn renders_offscreen_at_200_percent() {
    let Some(mut text) = TextEngine::new(None) else { return };
    let d = dlg(false, true);
    let s = 2.0;
    let l = measure(&mut text, s, &d);
    let mut surf = ShmSurface::new_offscreen((DLG_W as f32 * s) as u32, (l.h as f32 * s) as u32);
    let mut p = Painter { surf: &mut surf, text: &mut text, s, pal: Palette::new(false), modern: false, pointer: None, pressed: None, clip_y: None };
    render(&mut p, &d, &l);
    // the emblem's centre tile is gold, the continue button accent blue
    let px = |surf: &ShmSurface, x: i32, y: i32| {
        let o = ((y as u32 * surf.width() + x as u32) * 4) as usize;
        let b = &surf.pixels()[o..o + 3];
        (b[2], b[1], b[0])
    };
    let c = ((PAD + EMBLEM / 2) as f32 * s) as i32;
    assert_eq!(px(&surf, c, c), hex(0xffd700));
    let bx = ((l.cont.x + 4) as f32 * s) as i32;
    let by = ((l.cont.y + 4) as f32 * s) as i32;
    assert_eq!(px(&surf, bx, by), Palette::new(false).accent);
}

#[test]
fn escape_and_close_abort_destructive_warnings() {
    use super::super::keys::{XK_ESCAPE, XK_KP_ENTER, XK_RETURN};
    let warn = dlg(false, false);
    assert_eq!(answer_for_key(&warn, XK_ESCAPE), Some(STOP));
    assert_eq!(answer_for_close(&warn), STOP);
    assert_eq!(answer_for_key(&warn, XK_RETURN), Some(CONTINUE));
    assert_eq!(answer_for_key(&warn, XK_KP_ENTER), Some(CONTINUE));

    let notice = dlg(true, false);
    assert_eq!(answer_for_key(&notice, XK_ESCAPE), Some(CONTINUE));
    assert_eq!(answer_for_close(&notice), CONTINUE);
    assert_eq!(answer_for_key(&notice, XK_RETURN), Some(CONTINUE));
}
