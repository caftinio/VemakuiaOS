// Tests moved from src/shutdown_dialog.rs (module `tests`). Compiled only in test builds.
use super::*;

fn words(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn five_tiles_in_order_with_their_keys() {
    let keys: String = TILES.iter().map(|t| t.key).collect();
    assert_eq!(keys, "SRZLK");
    assert_eq!(TILES[0].act, Act::Shutdown, "Shut down is first and focused by default");
    assert!(TILES.iter().all(|t| !t.desc.is_empty() && !t.label.is_empty()));
}

#[test]
fn letters_fire_at_once_from_the_physical_key() {
    let k = |c: char| key_command(c as u32, false, false, false);
    assert_eq!(k('s'), KeyCmd::Fire(Act::Shutdown));
    assert_eq!(k('r'), KeyCmd::Fire(Act::Restart));
    assert_eq!(k('z'), KeyCmd::Fire(Act::Sleep));
    assert_eq!(k('l'), KeyCmd::Fire(Act::SignOut));
    assert_eq!(k('k'), KeyCmd::Fire(Act::Lock));
    assert_eq!(k('u'), KeyCmd::Fire(Act::SwitchUser));
    assert_eq!(k('S'), KeyCmd::Fire(Act::Shutdown));
    assert_eq!(k('q'), KeyCmd::Nothing);
    // Alt still held from Alt+F4 does not block; Ctrl / Super do.
    assert_eq!(key_command('s' as u32, false, true, false), KeyCmd::Fire(Act::Shutdown));
    assert_eq!(key_command('s' as u32, false, false, true), KeyCmd::Nothing);
}

#[test]
fn enter_space_navigation_and_cancel() {
    let k = |ks: u32, shift: bool, alt: bool| key_command(ks, shift, alt, false);
    assert_eq!(k(XK_RETURN, false, false), KeyCmd::FireFocused);
    assert_eq!(k(XK_KP_ENTER, false, false), KeyCmd::FireFocused);
    assert_eq!(k(XK_SPACE, false, false), KeyCmd::FireFocused);
    assert_eq!(k(XK_RIGHT, false, false), KeyCmd::Move(1));
    assert_eq!(k(XK_LEFT, false, false), KeyCmd::Move(-1));
    assert_eq!(k(XK_TAB, false, false), KeyCmd::Move(1));
    assert_eq!(k(XK_TAB, true, false), KeyCmd::Move(-1));
    assert_eq!(k(XK_ISO_LEFT_TAB, true, false), KeyCmd::Move(-1));
    assert_eq!(k(XK_ESCAPE, false, false), KeyCmd::Cancel);
    assert_eq!(k(XK_F4, false, true), KeyCmd::Cancel);
    assert_eq!(k(XK_F4, false, false), KeyCmd::Nothing);
    assert_eq!(moved(0, -1), 4);
    assert_eq!(moved(4, 1), 0);
    assert_eq!(moved(2, 1), 3);
}

#[test]
fn every_tile_runs_a_real_command() {
    assert_eq!(Act::Sleep.argv(), words(&["systemctl", "suspend"]));
    assert_eq!(Act::Lock.argv(), words(&["thanksos-lockscreen", "--lock"]));
    assert_eq!(Act::SwitchUser.argv(), words(&["thanksos-lockscreen", "--switch-user"]));
    for (a, how) in [(Act::Shutdown, Leave::Poweroff), (Act::Restart, Leave::Reboot), (Act::SignOut, Leave::Logout)] {
        assert_eq!(a.leave(), Some(how));
        assert!(!a.argv().is_empty());
    }
    for t in TILES {
        assert!(!t.act.argv().is_empty(), "{:?}", t.act);
    }
}

#[test]
fn action_words_and_arguments() {
    assert_eq!(Act::from_word("reboot"), Some(Act::Restart));
    assert_eq!(Act::from_word("logout"), Some(Act::SignOut));
    assert_eq!(Act::from_word("poweroff"), Some(Act::Shutdown));
    assert_eq!(Act::from_word("suspend"), Some(Act::Sleep));
    assert_eq!(Act::from_word("switch-user"), Some(Act::SwitchUser));
    assert_eq!(Act::from_word("nope"), None);
    let a = |v: &[&str]| parse_args(&words(v));
    assert_eq!(a(&[]), Ok(DialogArgs::default()));
    assert_eq!(a(&["restart"]).unwrap().action.as_deref(), Some("restart"));
    let shot = a(&["--shot", "/tmp/x.png", "--theme", "light"]).unwrap();
    assert_eq!(shot.shot, Some(PathBuf::from("/tmp/x.png")));
    assert_eq!(shot.light, Some(true));
    assert_eq!(a(&["--theme", "dark", "--dry-run"]).unwrap().light, Some(false));
    assert!(a(&["--dry-run"]).unwrap().dry_run);
    assert!(a(&["--shot"]).is_err());
    assert!(a(&["--theme", "blue"]).is_err());
    assert!(a(&["a", "b"]).is_err());
    assert!(a(&["--what"]).is_err());
}

#[test]
fn layout_fits_one_row_and_hits() {
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let l = layout(scale);
        assert_eq!((l.w, l.h), (px(LOG_W, scale), px(LOG_H, scale)));
        for pair in l.tiles.windows(2) {
            assert!(pair[0].x + pair[0].w < pair[1].x, "gap between tiles at {scale}");
            assert_eq!(pair[0].y, pair[1].y, "one row");
        }
        let last = l.tiles[4];
        assert!(last.x + last.w <= l.w - px(PAD, scale) + 1);
        assert!(l.cancel.x + l.cancel.w <= l.w && l.cancel.y + l.cancel.h <= l.h);
        let t2 = l.tiles[2];
        assert_eq!(l.hit(t2.x + 1, t2.y + 1), Some(Hit::Tile(2)));
        assert_eq!(l.hit(l.cancel.x + 2, l.cancel.y + 2), Some(Hit::Cancel));
        assert_eq!(l.hit(1, 1), None);
    }
}

#[test]
fn description_follows_hover_then_focus_and_drag_off_shows_released() {
    let _lg = crate::tests::LocaleTestGuard::acquire("en");
    let mut v = View {
        focus: 0,
        hover: None,
        pressed: None,
        light: false,
        accent: "#000000".into(),
        version: "26.04".into(),
    };
    assert_eq!(v.description(), (Some("Shut down"), TILES[0].desc));
    v.hover = Some(Hit::Tile(2));
    assert_eq!(v.description().1, TILES[2].desc);
    v.hover = Some(Hit::Cancel);
    assert_eq!(v.description(), (None, CANCEL_DESC));
    v.pressed = Some(Hit::Tile(1));
    v.hover = Some(Hit::Tile(1));
    assert!(v.shows_pressed(Hit::Tile(1)));
    v.hover = Some(Hit::Tile(3));
    assert!(!v.shows_pressed(Hit::Tile(1)), "dragged off");
}

#[test]
fn monitor_under_pointer_then_primary() {
    let a = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    let b = Rect { x: 1920, y: 0, w: 3840, h: 2160 };
    let mons = [(a, false), (b, true)];
    assert_eq!(pick_monitor(&mons, Some((100, 100))), Some(a));
    assert_eq!(pick_monitor(&mons, Some((3000, 100))), Some(b));
    assert_eq!(pick_monitor(&mons, None), Some(b));
    assert_eq!(pick_monitor(&mons, Some((-5, -5))), Some(b));
    assert_eq!(pick_monitor(&[(a, false)], None), Some(a));
    assert_eq!(pick_monitor(&[], None), None);
}

#[test]
fn version_tag_from_os_release() {
    assert_eq!(version_from_os_release("NAME=x\nVERSION_ID=\"26.04\"\n").as_deref(), Some("26.04"));
    assert_eq!(version_from_os_release("VERSION_ID=1.2").as_deref(), Some("1.2"));
    assert_eq!(version_from_os_release("VERSION_ID=\"\"\nNAME=x"), None);
}

#[test]
fn logo_is_nine_sharp_squares_in_two_colours() {
    let mut surf = ShmSurface::new_offscreen(64, 64);
    surf.clear((0, 0, 0));
    draw_logo(&mut surf, 2, 2, 60);
    let px = surf.pixels();
    let at = |x: usize, y: usize| {
        let o = (y * 64 + x) * 4;
        (px[o + 2], px[o + 1], px[o])
    };
    let (gap, sq) = (60 / 12, (60 - 2 * (60 / 12)) / 3);
    let total = sq * 3 + gap * 2;
    let x0 = 2 + (60 - total) / 2;
    let x0 = x0 as usize;
    let (sq, gap) = (sq as usize, gap as usize);
    // Every corner pixel of every square is filled: zero rounding.
    for r in 0..3 {
        for c in 0..3 {
            let want = if r == 1 && c == 1 { LOGO_CENTER } else { LOGO_OUTER };
            let (x, y) = (x0 + c * (sq + gap), x0 + r * (sq + gap));
            for (cx, cy) in [(x, y), (x + sq - 1, y), (x, y + sq - 1), (x + sq - 1, y + sq - 1)] {
                assert_eq!(at(cx, cy), want, "square {r},{c} corner {cx},{cy}");
            }
        }
    }
    assert_eq!(at(x0 + sq, x0), (0, 0, 0), "gap between squares");
}

#[test]
fn renders_both_themes_offscreen() {
    let Some(mut text) = TextEngine::new(None) else { return };
    for light in [false, true] {
        let l = layout(2.0);
        let mut surf = ShmSurface::new_offscreen(l.w as u32, l.h as u32);
        let view = View {
            focus: 0,
            hover: Some(Hit::Tile(1)),
            pressed: None,
            light,
            accent: "#000000".into(),
            version: "26.04".into(),
        };
        render(&mut surf, &mut text, 2.0, &view);
        let px = surf.pixels();
        let distinct: std::collections::HashSet<[u8; 4]> =
            px.as_chunks::<4>().0.iter().map(|c| [c[0], c[1], c[2], c[3]]).collect();
        assert!(distinct.len() > 20, "drawn something ({light})");
    }
}
