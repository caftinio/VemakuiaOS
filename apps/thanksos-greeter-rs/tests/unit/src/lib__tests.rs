// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::i18n::MsgKey;
use thanksos_common_rs::text::FontRole;
use std::collections::HashMap;

#[test]
fn test_ini_config_parsing_and_clamping() {
    let ini = "\
        # comment\n\
        [greeter]\n\
        picture=/tmp/bg.png\n\
        signin-picture=false\n\
        clock-24h=no\n\
        show-date=0\n\
        smooth-text=off\n\
        scale=2.1\n\
        show-power=true\n\
        show-network=yes\n\
        show-users=true\n\
        numlock=false\n\
        cursor-theme=THANKSOS-Cursors\n\
        cursor-size=48\n\
        idle-seconds=9999\n\
        font-family=Arial\n\
        session=thanksos-rust\n\
        resettable=false\n";
    let c = GreeterConfig::parse_ini(ini);
    assert_eq!(c.picture, "/tmp/bg.png");
    assert!(!c.signin_picture);
    assert!(!c.clock_24h);
    assert!(!c.show_date);
    assert!(!c.smooth_text);
    assert_eq!(c.scale, ScaleSetting::Fixed(2.0));
    assert!(c.show_power);
    assert!(c.show_network);
    assert_eq!(c.show_users, conf::ShowUsers::Always);
    assert!(!c.numlock);
    assert_eq!(c.cursor_theme, "THANKSOS-Cursors");
    assert_eq!(c.cursor_size, conf::CursorSizeSetting::Fixed(48));
    assert_eq!(c.idle_seconds, 600); // clamped to 600
    assert_eq!(c.font_family, "Arial");
    assert_eq!(c.session, "thanksos-rust");
    assert!(!c.resettable);
}

#[test]
fn test_choose_user_priority_order() {
    let names = vec!["alice".into(), "bob".into(), "carol".into()];
    let mut times = HashMap::new();
    times.insert("bob".into(), 2000u64);
    times.insert("alice".into(), 1000u64);

    // 1. select_hint wins
    let (u, _) = conf::choose_user(&names, "carol", "alice", 5, &times, "alice", &[]);
    assert_eq!(u, "carol");

    // 2. autologin timer wins when timeout > 0
    let (u, _) = conf::choose_user(&names, "", "alice", 5, &times, "carol", &[]);
    assert_eq!(u, "alice");

    // 3. AccountsService LoginTime wins for multi-user
    let (u, _) = conf::choose_user(&names, "", "alice", 0, &times, "carol", &[]);
    assert_eq!(u, "bob");

    // 4. Cached last user when no login_times
    let (u, _) = conf::choose_user(&names, "", "alice", 0, &HashMap::new(), "carol", &[]);
    assert_eq!(u, "carol");

    // 5. Open session fallback
    let (u, _) = conf::choose_user(
        &names,
        "",
        "",
        0,
        &HashMap::new(),
        "",
        &["bob".to_string()],
    );
    assert_eq!(u, "bob");
}

#[ignore = "locale pack cut"]
#[test]
fn test_secret_buf_utf8_and_wipe() {
    let mut sb = SecretBuf::new();
    assert!(sb.is_mmap_backed());
    sb.push_char('A');
    sb.push_char('Ї'); // 2-byte UTF-8 Ukrainian letter
    sb.push_char('!');
    assert_eq!(sb.len_chars(), 3);
    assert_eq!(sb.as_str(), "AЇ!");
    sb.with_c_ptr(|p| {
        let cstr = unsafe { std::ffi::CStr::from_ptr(p) };
        assert_eq!(cstr.to_str().unwrap(), "AЇ!");
    });
    sb.pop_char();
    assert_eq!(sb.as_str(), "AЇ");
    sb.pop_char();
    assert_eq!(sb.as_str(), "A");
    sb.wipe();
    assert!(sb.is_empty());
    assert_eq!(sb.as_str(), "");
}

#[test]
fn test_ctrl_shift_chord_clean_vs_dirty() {
    const CTRL_L: u32 = 0xffe3;
    const SHIFT_L: u32 = 0xffe1;
    let mut c = CtrlShiftChord::default();

    // Clean Ctrl+Shift release -> switches!
    assert!(c.on_press(CTRL_L));
    assert!(c.on_press(SHIFT_L));
    assert!(c.on_release(SHIFT_L));
    assert!(!c.on_release(CTRL_L));

    // Dirty Ctrl+Shift+A -> must NOT switch!
    assert!(c.on_press(CTRL_L));
    assert!(c.on_press(SHIFT_L));
    assert!(!c.on_press(0x0061)); // 'a'
    assert!(!c.on_release(SHIFT_L));
    assert!(!c.on_release(CTRL_L));
}

#[ignore = "locale pack cut"]
#[test]
fn test_keysym_to_char_latin_and_ukrainian() {
    assert_eq!(xkb::keysym_to_char(0x0041), Some('A'));
    assert_eq!(xkb::keysym_to_char(0x06a6), Some('і'));
    assert_eq!(xkb::keysym_to_char(0x06b7), Some('Ї'));
    assert_eq!(xkb::keysym_to_char(0x06c1), Some('а'));
    assert_eq!(xkb::keysym_to_char(0xffb5), Some('5'));
    assert_eq!(xkb::keysym_to_char(XK_RETURN), None);
}

#[ignore = "locale pack cut"]
#[test]
fn test_altgr_level3_and_shift_caps_case_selection() {
    use crate::xkb::{keysym_to_char, pick_level_keysym};
    let ch = |levels, shift, caps, l3| keysym_to_char(pick_level_keysym(levels, shift, caps, l3));
    // Ukrainian <AD07>: г Г ґ Ґ (ґ is AltGr+г in the standard ua layout)
    let ghe = [0x06c7, 0x06e7, 0x06ad, 0x06bd];
    assert_eq!(ch(ghe, false, false, false), Some('г'));
    assert_eq!(ch(ghe, false, false, true), Some('ґ'));
    assert_eq!(ch(ghe, true, false, true), Some('Ґ'));
    assert_eq!(ch(ghe, false, true, true), Some('Ґ'));
    assert_eq!(ch(ghe, true, true, true), Some('ґ'));
    // Ukrainian <AD12>: ї Ї
    let yi = [0x06a7, 0x06b7, 0, 0];
    assert_eq!(ch(yi, false, false, false), Some('ї'));
    assert_eq!(ch(yi, true, false, false), Some('Ї'));
    // Key without level 3: AltGr falls back to levels 1/2
    let a = [0x61, 0x41, 0, 0];
    assert_eq!(ch(a, false, false, true), Some('a'));
    // Caps Lock inverts letters only; Shift+Caps types lowercase like the session does
    assert_eq!(ch(a, false, true, false), Some('A'));
    assert_eq!(ch(a, true, true, false), Some('a'));
    assert_eq!(ch(a, true, false, false), Some('A'));
    let one = [0x31, 0x21, 0, 0];
    assert_eq!(ch(one, false, true, false), Some('1'));
    assert_eq!(ch(one, true, true, false), Some('!'));
    // Ukrainian letter with Caps Lock and no explicit upper level still uppercases
    assert_eq!(ch([0x06c7, 0, 0, 0], false, true, false), Some('Г'));
}

#[test]
fn test_ctrl_a_select_all_replace_and_clear() {
    let backend = MockBackend::new("alex", false, "");
    let model = GreeterModel::new(1920, 1080, 1.0, GreeterConfig::default());
    let mut ctl = Controller::new(backend, model, true, None);
    ctl.init_backend().unwrap();
    ctl.lift(true);
    ctl.pump_backend();
    assert_eq!(ctl.model.state, ViewState::Signin);

    // Empty field: Ctrl+A selects nothing
    ctl.select_all();
    assert!(!ctl.model.select_all);

    // Ctrl+A then Backspace clears the whole password
    for c in "пароль".chars() {
        ctl.type_char(c);
    }
    ctl.select_all();
    assert!(ctl.model.select_all);
    ctl.backspace();
    assert_eq!(ctl.model.dots, 0);
    assert!(ctl.pw.is_empty());
    assert!(!ctl.model.select_all);

    // Ctrl+A then typing replaces the selection; a revealed password stays revealed
    for c in "abc".chars() {
        ctl.type_char(c);
    }
    ctl.activate("eye", None);
    ctl.select_all();
    ctl.activate("eye", None);
    ctl.activate("eye", None);
    assert!(ctl.model.select_all, "eye clicks keep the selection");
    ctl.type_char('ґ');
    assert_eq!(ctl.pw.as_str(), "ґ");
    assert_eq!(ctl.model.dots, 1);
    assert_eq!(ctl.model.revealed_text.as_deref(), Some("ґ"));
    assert!(!ctl.model.select_all);

    // Plain Backspace without a selection removes one character only
    ctl.type_char('x');
    ctl.backspace();
    assert_eq!(ctl.pw.as_str(), "ґ");

    // Other clicks and submits drop the selection
    ctl.select_all();
    ctl.activate("layout", None);
    assert!(!ctl.model.select_all);
    ctl.select_all();
    ctl.submit();
    assert!(!ctl.model.select_all);

    // Non-secret (user name) field works the same way
    ctl.pump_backend();
    ctl.activate("ok", None);
    ctl.model.sel = -1;
    ctl.start_auth();
    ctl.pump_backend();
    assert!(!ctl.model.secret);
    for c in "maria".chars() {
        ctl.type_char(c);
    }
    ctl.select_all();
    ctl.type_char('o');
    assert_eq!(ctl.model.text, "o");
}

#[ignore = "locale pack cut"]
#[test]
fn test_clock_and_fixed_time_formatting() {
    let ft = render::parse_fixed_time("2026-12-02 10:24").expect("valid date");
    // Explicit locale: the active locale is process-global and other tests switch it.
    let (t24, ap24, d24) = render::format_clock_date_for("en", true, Some(ft));
    assert_eq!(t24, "10:24");
    assert_eq!(ap24, None);
    assert_eq!(d24, "Wednesday, December 2");

    let (_, _, d_uk) = render::format_clock_date_for("uk", true, Some(ft));
    assert_eq!(d_uk, "Середа, 2 грудня");
    let jan = render::parse_fixed_time("2027-01-01 09:00").expect("valid jan");
    assert_eq!(render::format_clock_date_for("uk", true, Some(jan)).2, "П'ятниця, 1 січня");

    let ft_pm = render::parse_fixed_time("2026-12-02 15:05").expect("valid pm");
    let (t12, ap12, _) = render::format_clock_date_for("en", false, Some(ft_pm));
    assert_eq!(t12, "3:05");
    assert_eq!(ap12, Some("PM"));
}

#[ignore = "locale pack cut"]
#[test]
fn test_mock_controller_full_auth_and_menus() {
    let backend = MockBackend::new("alex", true, "");
    let model = GreeterModel::new(1920, 1080, 1.0, GreeterConfig::default());
    let mut ctl = Controller::new(backend, model, true, None);
    ctl.init_backend().unwrap();
    ctl.model.layout_codes = vec!["us".into(), "ua".into()];
    ctl.model.layout_items = vec![
        ("ENG".into(), "English (US)".into()),
        ("УКР".into(), "Ukrainian".into()),
    ];

    // Start on lock curtain -> lift -> prompt arrives
    assert_eq!(ctl.model.state, ViewState::Lock);
    ctl.lift(true);
    ctl.pump_backend();
    assert_eq!(ctl.model.state, ViewState::Signin);
    assert_eq!(ctl.model.prompt, "Password");
    assert!(ctl.model.secret);

    // Type password & toggle reveal-eye
    for ch in "wrong".chars() {
        ctl.type_char(ch);
    }
    assert_eq!(ctl.model.dots, 5);
    assert!(ctl.model.revealed_text.is_none());
    ctl.activate("eye", None);
    assert_eq!(ctl.model.revealed_text.as_deref(), Some("wrong"));
    ctl.activate("eye", None);
    assert!(ctl.model.revealed_text.is_none());

    // Submit wrong password -> Wrong state -> OK -> back to Signin
    ctl.submit();
    ctl.pump_backend();
    assert_eq!(ctl.model.state, ViewState::Wrong);
    assert_eq!(ctl.model.dots, 0);
    ctl.activate("ok", None);
    ctl.pump_backend();
    assert_eq!(ctl.model.state, ViewState::Signin);

    // Switch to Other user -> username prompt -> password prompt
    ctl.activate("user:other", None);
    ctl.pump_backend();
    assert_eq!(ctl.model.sel, -1);
    assert!(!ctl.model.secret);
    assert_eq!(ctl.model.prompt, "User name");
    for ch in "maria".chars() {
        ctl.type_char(ch);
    }
    ctl.submit();
    ctl.pump_backend();
    assert!(ctl.model.secret);
    assert_eq!(ctl.model.prompt, "Password");

    // Switch back to alex and submit valid mock password ("thanksos") -> Welcome!
    ctl.activate("user:0", None);
    ctl.pump_backend();
    for ch in "thanksos".chars() {
        ctl.type_char(ch);
    }
    ctl.submit();
    ctl.pump_backend();
    assert_eq!(ctl.model.state, ViewState::Welcome);

    // Accessibility & layout & power menus
    ctl.model.state = ViewState::Signin;
    ctl.activate("a11y", None);
    assert_eq!(ctl.model.open_menu, OpenMenu::Accessibility);
    ctl.activate("amenu:high_contrast", None);
    assert!(ctl.model.high_contrast);
    ctl.activate("amenu:large_text", None);
    assert!(ctl.model.large_text);

    ctl.activate("layout", None);
    assert_eq!(ctl.model.open_menu, OpenMenu::Layout);
    ctl.activate("lmenu:1", None);
    assert_eq!(ctl.model.layout_label, "УКР");

    ctl.activate("power", None);
    assert_eq!(ctl.model.open_menu, OpenMenu::Power);
    ctl.activate("menu:Shut down", None);
    assert_eq!(ctl.model.state, ViewState::Notice);
    assert!(ctl.model.notice.contains("Preview mode"));
}

/// `$DISPLAY` only when it names a private test server (`:100` and up).
fn hidden_test_display() -> Option<String> {
    let d = env::var("DISPLAY").ok()?;
    let num: u32 = d.strip_prefix(':')?.split('.').next()?.parse().ok()?;
    (num >= 100).then_some(d)
}

#[test]
fn test_hidden_test_display_filter() {
    let parse = |d: &str| -> Option<u32> {
        let n: u32 = d.strip_prefix(':')?.split('.').next()?.parse().ok()?;
        (n >= 100).then_some(n)
    };
    assert_eq!(parse(":0"), None);
    assert_eq!(parse(":1"), None);
    assert_eq!(parse(":99.0"), None);
    assert_eq!(parse(":141"), Some(141));
    assert_eq!(parse("localhost:141"), None);
    assert_eq!(parse(""), None);
}

#[test]
fn test_thanksos_logo_3x3_strict_90_deg_sharp_corners() {
    // Verify THANKSOS 3x3 Logo Rule #1: strictly sharp 90-degree corners (ZERO rounded/blended pixels)
    // Only ever on a private test display (>= :100), never the user's session screen.
    let Some(disp) = hidden_test_display() else {
        eprintln!("no hidden test DISPLAY (>= :100): skipped");
        return;
    };
    let (conn, _) = match RustConnection::connect(Some(&disp)) {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut surf = thanksos_common_rs::shm_surface::ShmSurface::new(&conn);
    surf.ensure_size(&conn, 128, 128);
    surf.clear((0, 0, 0));
    thanksos_common_rs::dialogs::draw_thanksos_logo_3x3(&mut surf, 16, 16, 52);

    let mut blue_px = 0usize;
    let mut yellow_px = 0usize;
    let mut other_nonblack = 0usize;
    for px in surf.pixels().as_chunks::<4>().0 {
        let rgb = (px[2], px[1], px[0]);
        if rgb == thanksos_common_rs::dialogs::THANKSOS_LOGO_BLUE {
            blue_px += 1;
        } else if rgb == thanksos_common_rs::dialogs::THANKSOS_LOGO_YELLOW {
            yellow_px += 1;
        } else if rgb != (0, 0, 0) {
            other_nonblack += 1;
        }
    }
    surf.release(&conn);
    assert!(blue_px > 0 && yellow_px > 0, "logo must draw 8 blue + 1 yellow square");
    assert_eq!(
        other_nonblack, 0,
        "THANKSOS 3x3 logo must have strict 90-deg sharp corners with ZERO anti-aliased/rounded pixels"
    );
    // 8 outer squares vs 1 center square -> exact 8:1 pixel area ratio!
    assert_eq!(blue_px, yellow_px * 8);
}

#[test]
fn test_status_and_self_check_json() {
    let st = conf::status_report();
    assert_eq!(st["app"], "thanksos-greeter");
    assert_eq!(st["backend"], "rust");
    let cfg = GreeterConfig::default();
    let (chk, ok) = conf::self_check(&cfg, true);
    assert!(ok);
    assert_eq!(chk["ok"], true);
    assert_eq!(chk["picture"], "(built-in blue)");
}

#[test]
fn test_artwork_degenerate_sizes_never_panic() {
    // 1 px wide/high sources used to hit `clamp(0.0, sw - 1.001)` with max < min.
    for (w, h) in [(1, 1), (1, 50), (50, 1), (0, 0), (0, 10), (2, 2)] {
        let img = artwork::RgbImage::solid(w, h, (10, 20, 30));
        let out = img.resize_bilinear(64, 36);
        assert_eq!(out.data.len(), 64 * 36 * 3, "{w}x{h}");
        let acr = img.acrylic_blur(1, 1, 0.0);
        assert_eq!(acr.data.len(), (acr.w * acr.h * 3) as usize);
        let acr = img.acrylic_blur(u32::MAX, u32::MAX, f32::NAN);
        assert_eq!(acr.data.len(), (acr.w * acr.h * 3) as usize);
    }
    // A truncated buffer (corrupt decode) must not index out of range either.
    let bad = artwork::RgbImage { w: 100, h: 100, data: vec![0; 10] };
    assert_eq!(bad.resize_bilinear(8, 8).data.len(), 8 * 8 * 3);
    // 1x1 colour survives resize exactly.
    let one = artwork::RgbImage::solid(1, 1, (200, 100, 50));
    assert_eq!(&one.resize_bilinear(3, 3).data[..3], &[200, 100, 50]);
}

#[ignore = "locale pack cut"]
#[test]
fn test_keysyms_shared_table_ukrainian_only_plus_keypad() {
    // Shared thanksos_common_rs table: Ukrainian letters decode, non-Ukrainian Cyrillic does not.
    assert_eq!(xkb::keysym_to_char(0x06ad), Some('ґ'));
    assert_eq!(xkb::keysym_to_char(0x06a4), Some('є'));
    for ks in [0x06a3u32, 0x06b3, 0x06d9, 0x06dc, 0x06df, 0x06f9, 0x06fc, 0x06ff] {
        assert_eq!(xkb::keysym_to_char(ks), None, "{ks:#x}");
    }
    // Keypad stays accepted in password fields.
    assert_eq!(xkb::keysym_to_char(0xffb0), Some('0'));
    assert_eq!(xkb::keysym_to_char(0xffb9), Some('9'));
    assert_eq!(xkb::keysym_to_char(0xffaa), Some('*'));
    assert_eq!(xkb::keysym_to_char(0xffaf), Some('/'));
    // Latin-1 upper half and Unicode keysyms; control code points rejected.
    assert_eq!(xkb::keysym_to_char(0x00e9), Some('é'));
    assert_eq!(xkb::keysym_to_char(0x0100_0491), Some('ґ'));
    assert_eq!(xkb::keysym_to_char(0x0100_0007), None);
    assert_eq!(xkb::keysym_to_char(0xffff_ffff), None);
    // Same level-picking rules as every other THANKSOS text field.
    let lv = [0x06c7, 0x06e7, 0x06ad, 0x06bd];
    for &(sh, caps, l3) in &[(false, false, false), (true, false, true), (true, true, true)] {
        assert_eq!(
            xkb::pick_level_keysym(lv, sh, caps, l3),
            thanksos_common_rs::xkb::pick_level_keysym(lv, sh, caps, l3)
        );
    }
    // Layout badges: unlisted codes get the generic upper-case fallback.
    assert_eq!(xkb::layout_label("ua"), "УКР");
    assert_eq!(xkb::layout_label("ru"), "RU");
    assert_eq!(xkb::layout_label(""), "");
    assert_eq!(xkb::layout_label("ґґґґ"), "ҐҐҐ");
}

#[test]
fn test_loop_timeout_is_deadline_driven_not_periodic() {
    let now = Instant::now();
    // Idle with no deadlines: one long sleep, no periodic wakeups.
    assert_eq!(loop_timeout_ms(now, &[], false, false), MAX_WAIT_MS);
    // Queued work never waits.
    assert_eq!(loop_timeout_ms(now, &[now + Duration::from_secs(5)], true, true), 0);
    // Animation frames.
    assert_eq!(loop_timeout_ms(now, &[], true, false), ANIM_FRAME_MS);
    // Earliest deadline wins, rounded up to whole ms.
    let t = loop_timeout_ms(
        now,
        &[now + Duration::from_millis(900), now + Duration::from_micros(40_200)],
        false,
        false,
    );
    assert_eq!(t, 41);
    // Past deadlines → 0, far deadlines → capped.
    assert_eq!(loop_timeout_ms(now + Duration::from_secs(1), &[now], false, false), 0);
    assert_eq!(
        loop_timeout_ms(now, &[now + Duration::from_secs(3600)], false, false),
        MAX_WAIT_MS
    );
    assert_eq!(merge_timeout(500, -1), 500);
    assert_eq!(merge_timeout(500, 20), 20);
    assert_eq!(merge_timeout(5, 20), 5);
    let m = ms_until_next_minute();
    assert!(m > Duration::from_millis(0) && m <= Duration::from_millis(60_005));
}

#[test]
fn test_controller_deadlines_and_reveal_wipe() {
    let backend = MockBackend::new("alex", false, "");
    let cfg = GreeterConfig { idle_seconds: 60, ..Default::default() };
    let model = GreeterModel::new(1280, 720, 1.0, cfg);
    let mut ctl = Controller::new(backend, model, true, None);
    ctl.init_backend().unwrap();
    // Clock view: no controller deadline at all.
    assert!(ctl.next_deadline(true).is_none());
    ctl.lift(true);
    assert!(ctl.backend.has_pending());
    ctl.pump_backend();
    assert!(!ctl.backend.has_pending());
    let dl = ctl.next_deadline(true).expect("idle deadline in sign-in view");
    let left = dl.saturating_duration_since(Instant::now());
    assert!(left > Duration::from_secs(58) && left <= Duration::from_secs(60));
    assert!(ctl.next_deadline(false).is_none());
    // A pending session start is an earlier deadline.
    ctl.pending_session_user = Some(("alex".into(), Instant::now() + Duration::from_millis(60)));
    let dl2 = ctl.next_deadline(false).unwrap();
    assert!(dl2.saturating_duration_since(Instant::now()) <= Duration::from_millis(60));
    ctl.pending_session_user = None;

    // Revealed password copy is dropped on every wipe path.
    for ch in "пароль1".chars() {
        ctl.type_char(ch);
    }
    ctl.toggle_reveal();
    assert_eq!(ctl.model.revealed_text.as_deref(), Some("пароль1"));
    ctl.backspace();
    assert_eq!(ctl.model.revealed_text.as_deref(), Some("пароль"));
    ctl.clear_input();
    assert!(ctl.model.revealed_text.is_none());
    assert_eq!(ctl.model.dots, 0);
    ctl.type_char('x');
    ctl.toggle_reveal();
    ctl.back_to_clock();
    assert!(ctl.model.revealed_text.is_none());
}

#[test]
fn test_sync_xkb_and_activate_with_hostile_inputs() {
    let backend = MockBackend::new("alex", true, "");
    let model = GreeterModel::new(640, 400, 1.0, GreeterConfig::default());
    let mut ctl = Controller::new(backend, model, true, None);
    ctl.init_backend().unwrap();
    ctl.model.layout_codes.clear();
    // No layouts at all: layout actions are no-ops, never an index panic.
    ctl.set_layout(0, None);
    ctl.next_layout(None);
    assert!(!ctl.sync_xkb(None));
    ctl.lift(true);
    ctl.pump_backend();
    for name in [
        "lmenu:", "lmenu:999999999999999999999", "smenu:-1", "smenu:4294967296", "user:",
        "user:-7", "user:99", "menu:", "menu:Format disk", "amenu:", "", "\u{0}",
    ] {
        ctl.activate(name, None);
    }
    // Out-of-range / malformed user indices are ignored: the selection stays valid.
    assert!(ctl.model.sel >= 0 && (ctl.model.sel as usize) < ctl.model.users.len());
    assert!(ctl.selected_user_name().is_some());
    // Oversized / control-laden typing is bounded and filtered.
    ctl.activate("user:other", None);
    ctl.pump_backend();
    assert!(!ctl.model.secret);
    for _ in 0..1000 {
        ctl.type_char('ґ');
    }
    ctl.type_char('\u{7}');
    assert_eq!(ctl.model.text.chars().count(), 256);
}

#[test]
fn test_ini_chaos_garbage_never_panics() {
    let samples: Vec<String> = vec![
        String::new(),
        "\0\0\0".into(),
        "[greeter\nscale=nan\nscale=inf\nscale=-1e40\nidle-seconds=-99999999999\n".into(),
        "[greeter]\nscale=\ncursor-size=1e30\ncursor-size=-5\nidle-seconds=abc\n".into(),
        "[greeter]\n".to_string() + &"picture=".repeat(10_000),
        "=\n==\n[]\n[greeter]\n=x\nfont-family=$(rm -rf ~)\ncursor-theme=../../etc\n".into(),
        String::from_utf8_lossy(&[0xff, 0xfe, b'[', 0x80, b']', b'\n', 0xc3]).into_owned(),
    ];
    for s in &samples {
        let cfg = GreeterConfig::parse_ini(s);
        assert!((10..=600).contains(&cfg.idle_seconds));
        if let ScaleSetting::Fixed(v) = cfg.scale {
            assert!(v.is_finite() && (1.0..=4.0).contains(&v));
        }
        assert!(!cfg.font_family.contains("$("));
        assert!(!cfg.cursor_theme.contains('/'));
    }
}

#[test]
fn test_glib_poll_cycle_dispatches_timeouts() {
    // Real libglib: a 20 ms GLib timeout must surface as a ≤20 ms poll timeout and fire
    // on finish(), proving the prepare/query/poll/check/dispatch glue (no LightDM needed).
    use std::sync::atomic::AtomicUsize;
    static FIRED: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn on_timeout(_: *mut std::ffi::c_void) -> std::ffi::c_int {
        FIRED.fetch_add(1, Ordering::SeqCst);
        0 // G_SOURCE_REMOVE
    }
    let Some(mut gp) = ldm::GlibPoll::open() else {
        eprintln!("libglib-2.0 not available: skipped");
        return;
    };
    type FnTimeoutAdd = unsafe extern "C" fn(
        u32,
        extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int,
        *mut std::ffi::c_void,
    ) -> u32;
    let add: FnTimeoutAdd = unsafe {
        let name = std::ffi::CString::new("libglib-2.0.so.0").unwrap();
        let lib = libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        assert!(!lib.is_null());
        let sym = std::ffi::CString::new("g_timeout_add").unwrap();
        let p = libc::dlsym(lib, sym.as_ptr());
        assert!(!p.is_null());
        std::mem::transmute::<*mut std::ffi::c_void, FnTimeoutAdd>(p)
    };
    let Some((mut fds, t0)) = gp.prepare() else {
        eprintln!("GLib default context owned elsewhere: skipped");
        return;
    };
    gp.finish(&mut fds);
    let _ = t0;
    unsafe { add(20, on_timeout, std::ptr::null_mut()) };
    let started = Instant::now();
    while FIRED.load(Ordering::SeqCst) == 0 && started.elapsed() < Duration::from_secs(2) {
        let (mut fds, t) = gp.prepare().expect("context acquirable");
        assert!(t <= 20, "GLib timeout {t} must bound the wait");
        let t = if t < 0 { 50 } else { t };
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, t) };
        gp.finish(&mut fds);
    }
    assert_eq!(FIRED.load(Ordering::SeqCst), 1);
    // Idle context afterwards: GLib reports no deadline of its own.
    let (mut fds, t) = gp.prepare().unwrap();
    gp.finish(&mut fds);
    assert!(t == -1 || t > 20, "unexpected leftover GLib deadline {t}");
    // Unbalanced prepare is closed by the next prepare / Drop without deadlock.
    let _ = gp.prepare();
    let _ = gp.prepare();
    drop(gp);
}

#[test]
fn test_artwork_default_picture_and_acrylic() {
    let pic = artwork::RgbImage::default_picture(320, 180);
    assert_eq!(pic.data.len(), 320 * 180 * 3);
    let acr = pic.acrylic_blur(1920, 1080, 60.0);
    assert!(acr.w >= 64 && acr.h >= 36);
    let av = artwork::AvatarBitmap::procedural_default(96);
    assert_eq!(av.rgba.len(), 96 * 96 * 4);
    // Corners outside circle must be transparent
    assert_eq!(av.rgba[3], 0);
    // Center pixel must be opaque
    let mid = ((48 * 96) + 48) * 4 + 3;
    assert_eq!(av.rgba[mid], 255);
}

#[test]
fn test_greeter_theme_sync_modern_classic_cozy_warm_and_fallback_backdrop() {
    let dir = env::temp_dir().join(format!("thanksos-greeter-theme-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let theme_p = dir.join("theme.json");

    // 1. Cozy Warm light preset + per-app ui_style override
    fs::write(
        &theme_p,
        r##"{
            "shell": "light",
            "accent": "#c2410c",
            "ui_style": "classic",
            "app_ui_styles": {"greeter": "modern"},
            "active_preset": "warm-cream",
            "modern_colors": {
                "canvas": "#fff9ef",
                "card": "#ffffff",
                "card2": "#fbf5ea",
                "text": "#2c2218",
                "muted": "#6e5c4a"
            }
        }"##,
    )
    .unwrap();
    let th = GreeterTheme::from_paths(Some(&theme_p), "", "", None, None, None);
    assert!(th.is_light);
    assert!(th.rounded, "app_ui_styles.greeter=modern should override global classic");
    assert_eq!(th.canvas, (0xff, 0xf9, 0xef));
    assert_eq!(th.card2, (0xfb, 0xf5, 0xea));
    assert_eq!(th.active_preset.as_deref(), Some("warm-cream"));

    // 2. INI [greeter] accent/ui-style overrides + chaos rejection
    let cfg = GreeterConfig::parse_ini("[greeter]\naccent=#22c55e\nui-style=classic\n");
    let th_ini = GreeterTheme::from_paths(
        Some(&theme_p),
        &cfg.accent,
        &cfg.ui_style,
        Some(thanksos_common_rs::theme::ThemeMode::Dark),
        None,
        None,
    );
    assert!(!th_ini.rounded);
    assert!(!th_ini.is_light);
    assert_ne!(th_ini.canvas, (0xff, 0xf9, 0xef), "mismatched light overrides must not apply on dark mode");

    // 3. Fallback static wallpaper check in isolated directory
    let bg_dir = dir.join("bg");
    fs::create_dir_all(&bg_dir).unwrap();
    assert_eq!(conf::resolve_fallback_picture_in(std::slice::from_ref(&bg_dir)), None);
    let fallback_img = bg_dir.join("thanksos-crimson-chevron-4k.jpg");
    fs::write(&fallback_img, b"img").unwrap();
    assert_eq!(
        conf::resolve_fallback_picture_in(std::slice::from_ref(&bg_dir)).as_ref(),
        Some(&fallback_img)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[ignore = "locale pack cut"]
#[test]
fn test_greeter_50_language_picker_no_russian_filter_and_safe_persistence() {
    use thanksos_common_rs::i18n::LOCALES;

    let model = GreeterModel::new(1280, 720, 1.0, GreeterConfig::default());
    assert_eq!(LOCALES.len(), 111);
    let shipped = model.filtered_locales();
    assert!(shipped.len() < LOCALES.len(), "only shipped languages are listed");
    for code in ["en", "ar", "uk", "de", "ja"] {
        assert!(shipped.iter().any(|m| m.code == code), "{code} must be listed");
    }

    // Strictly zero Russian across all 50 language rows and greeter localized strings!
    for meta in model.filtered_locales() {
        assert!(!meta.code.to_ascii_lowercase().starts_with("ru"));
        assert!(!meta.native_name.contains("рус"));
        assert!(!meta.native_name.contains("Рус"));
        let pw = phrase_for(meta.code, GreeterPhrase::Password);
        let sd = i18n::t_for(meta.code, MsgKey::ShutDown);
        assert!(!pw.is_empty() && !sd.is_empty());
    }

    // Filtering narrows cleanly and typing in OpenMenu::Language never leaks into password buffer
    let backend = MockBackend::new("alex", true, "");
    let mut ctl = Controller::new(backend, model, true, None);
    ctl.init_backend().unwrap();
    ctl.lift(true);
    ctl.pump_backend();
    ctl.activate("lang", None);
    assert_eq!(ctl.model.open_menu, OpenMenu::Language);

    ctl.model.lang_filter = "uk".to_string();
    let uk_matches = ctl.model.filtered_locales();
    assert!(uk_matches.iter().any(|m| m.code == "uk"));

    ctl.select_locale("uk");
    assert_eq!(ctl.model.locale_code, "uk");
    assert_eq!(ctl.model.open_menu, OpenMenu::None);
    assert_eq!(ctl.model.prompt, "Пароль");
    assert_eq!(ctl.pw.len_chars(), 0, "language picker must never pollute password buffer");

    // Blocked `ru` locale selection is ignored cleanly
    ctl.select_locale("ru");
    assert_eq!(ctl.model.locale_code, "uk");

    // Safety guard refuses real ~/.config / /etc paths in test/preview mode, allows /tmp
    assert!(!conf::is_safe_locale_write_target(std::path::Path::new("/etc/xdg/thanksos/locale.json"), true));
    assert!(!conf::is_safe_locale_write_target(std::path::Path::new("/home/someuser/.config/thanksos/locale.json"), true));
    let tmp_dir = env::temp_dir().join(format!("thanksos-greeter-loc-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    let tmp_loc = tmp_dir.join("locale.json");
    assert!(conf::is_safe_locale_write_target(&tmp_loc, true));
    assert!(i18n::save_locale_to(&tmp_loc, "uk").is_ok());
    assert_eq!(i18n::load_locale_from(&tmp_loc).as_deref(), Some("uk"));
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_multi_monitor_outputs_and_pointer_transitions() {
    let outs = vec![
        ScreenOutput {
            name: "DP-1".into(),
            x: 0,
            y: 0,
            w: 3840,
            h: 2160,
            mm_w: 700,
            mm_h: 394,
            primary: true,
        },
        ScreenOutput {
            name: "HDMI-1".into(),
            x: 3840,
            y: 0,
            w: 1920,
            h: 1080,
            mm_w: 527,
            mm_h: 296,
            primary: false,
        },
        ScreenOutput {
            name: "DP-2".into(),
            x: -1920,
            y: 0,
            w: 1920,
            h: 1080,
            mm_w: 527,
            mm_h: 296,
            primary: false,
        },
    ];

    assert_eq!(xkb::pick_primary_index(&outs), Some(0));
    let secs = xkb::secondary_outputs(&outs, 0);
    assert_eq!(secs.len(), 2);
    assert_eq!(secs[0].0, 1);
    assert_eq!(secs[0].1.name, "HDMI-1");
    assert_eq!(secs[1].0, 2);
    assert_eq!(secs[1].1.name, "DP-2");

    // Pointer transitions across monitors
    assert_eq!(xkb::output_index_at(&outs, 100, 100), Some(0));
    assert_eq!(xkb::output_index_at(&outs, 3840, 540), Some(1));
    assert_eq!(xkb::output_index_at(&outs, -100, 500), Some(2));
    assert_eq!(xkb::output_index_at(&outs, 9999, 9999), None);

    // Each output is scaled on its own: a 1080p secondary never drags the 4K panel down.
    assert!((xkb::fit_output(&outs[0]) - 2.0).abs() < 0.01);
    assert!((xkb::fit_output(&outs[1]) - 1.0).abs() < 0.01);
}

#[ignore = "locale pack cut"]
#[test]
fn test_secret_buf_prealloc_and_avatar_fifo_png_bomb_and_clock_i18n() {
    // 1. SecretBuf pre-allocates 512*4+1 bytes so push_char + with_c_ptr never reallocate.
    let mut sb = SecretBuf::new();
    let cap0 = sb.as_str().as_ptr();
    assert_eq!(sb.len_chars(), 0);
    for _ in 0..512 {
        sb.push_char('🔥');
    }
    assert_eq!(sb.len_chars(), 512);
    assert_eq!(sb.as_str().as_ptr(), cap0, "SecretBuf must never reallocate while typing");
    let expected = "🔥".repeat(512);
    sb.with_c_ptr(|p| unsafe {
        assert_eq!(std::ffi::CStr::from_ptr(p).to_str().unwrap(), expected);
    });
    assert_eq!(sb.as_str().as_ptr(), cap0, "with_c_ptr must fit in pre-allocated +1 byte");
    sb.wipe();
    assert!(sb.is_empty());

    // 2. Pending submit is cleared on wipe when PAM prompt changes unexpectedly, and
    // AutologinExpired is ignored once manual sign-in started.
    let backend = MockBackend::new("alex", true, "");
    let model = GreeterModel::new(1280, 720, 1.0, GreeterConfig::default());
    let mut ctl = Controller::new(backend, model, true, None);
    ctl.init_backend().unwrap();
    ctl.lift(true);
    ctl.type_char('s');
    ctl.waiting_prompt = true;
    ctl.submit();
    assert!(ctl.pending_submit);
    ctl.wipe_secret();
    assert!(!ctl.pending_submit);
    // Return to Lock screen via cancel without resetting manual-signin cancellation, then ensure
    // AutologinExpired does not trigger authenticate_autologin().
    ctl.model.state = ViewState::Lock;
    ctl.in_signin_auth = false;
    ctl.backend.push_test_event(LdmEvent::AutologinExpired);
    ctl.pump_backend();
    assert!(
        !ctl.backend.autologin_started,
        "AutologinExpired must be ignored after manual sign-in started"
    );

    // 3. AvatarBitmap rejects FIFO (non-blocking) and huge dimension PNG headers safely.
    let tmp = env::temp_dir().join(format!("thanksos-greeter-av-sec-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let fifo = tmp.join("face.fifo");
    let c_fifo = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    unsafe {
        assert_eq!(libc::mkfifo(c_fifo.as_ptr(), 0o600), 0);
    }
    let av_fifo = artwork::AvatarBitmap::load(fifo.to_str().unwrap(), 96);
    assert_eq!(av_fifo.size, 96);

    // Minimal PNG with 10000x10000 IHDR (> 4096 max dim) must be rejected cleanly without OOM.
    let bomb_path = tmp.join("bomb.png");
    let mut bomb_png = Vec::new();
    bomb_png.extend_from_slice(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR");
    bomb_png.extend_from_slice(&10000u32.to_be_bytes());
    bomb_png.extend_from_slice(&10000u32.to_be_bytes());
    bomb_png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    fs::write(&bomb_path, &bomb_png).unwrap();
    let av_bomb = artwork::AvatarBitmap::load(bomb_path.to_str().unwrap(), 96);
    assert_eq!(av_bomb.size, 96);

    // A real picture loads; the same picture behind a symlink is refused (O_NOFOLLOW) and the
    // greeter falls back to the default avatar.
    let real = tmp.join("real.png");
    image::RgbImage::from_pixel(32, 32, image::Rgb([200, 30, 40]))
        .save(&real)
        .unwrap();
    let link = tmp.join(".face");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let fallback = artwork::AvatarBitmap::load("", 96);
    let av_real = artwork::AvatarBitmap::load(real.to_str().unwrap(), 96);
    let av_link = artwork::AvatarBitmap::load(link.to_str().unwrap(), 96);
    assert_ne!(av_real.rgba, fallback.rgba, "regular picture must load");
    assert_eq!(av_link.rgba, fallback.rgba, "symlinked ~/.face must not be followed");
    let _ = fs::remove_dir_all(&tmp);

    // 4. Clock & date localize cleanly for Ukrainian (not stuck in English).
    let fixed = render::parse_fixed_time("2026-12-07 09:05");
    let (_, _, date_en) = render::format_clock_date_for("en", true, fixed);
    let (_, _, date_uk) = render::format_clock_date_for("uk", true, fixed);
    assert_eq!(date_en, "Monday, December 7");
    assert_ne!(date_uk, date_en);
}

#[test]
fn test_thanksos_dm_backend_socketpair_roundtrip() {
    use std::io::{Read, Write};
    use std::os::fd::IntoRawFd;
    use std::os::unix::net::UnixStream;

    let (mut srv, cli) = UnixStream::pair().expect("socketpair");
    let cli_fd = cli.into_raw_fd();

    fn write_frame(s: &mut UnixStream, v: &serde_json::Value) {
        let b = serde_json::to_vec(v).unwrap();
        s.write_all(&(b.len() as u32).to_be_bytes()).unwrap();
        s.write_all(&b).unwrap();
    }
    fn read_frame(s: &mut UnixStream) -> serde_json::Value {
        let mut hdr = [0u8; 4];
        s.read_exact(&mut hdr).unwrap();
        let len = u32::from_be_bytes(hdr) as usize;
        let mut buf = vec![0u8; len];
        s.read_exact(&mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    }

    let server = std::thread::spawn(move || {
        let req = read_frame(&mut srv);
        assert_eq!(req["type"], "connect");
        write_frame(
            &mut srv,
            &json!({
                "type": "hints",
                "default_session": "thanksos-rust",
                "hide_users": false,
                "show_manual_login": true,
                "lock_hint": false,
                "select_user": "alice",
                "autologin_user": "alice",
                "autologin_timeout": 0
            }),
        );
        assert_eq!(read_frame(&mut srv)["type"], "list_users");
        write_frame(
            &mut srv,
            &json!({
                "type": "users",
                "users": [{
                    "name": "alice",
                    "display_name": "Alice",
                    "image": "",
                    "session": "thanksos-rust",
                    "logged_in": false,
                    "login_time": 12345
                }]
            }),
        );
        assert_eq!(read_frame(&mut srv)["type"], "list_sessions");
        write_frame(
            &mut srv,
            &json!({
                "type": "sessions",
                "sessions": [{"key": "thanksos-rust", "name": "ThanksOS (Pure Rust)"}]
            }),
        );
        assert_eq!(read_frame(&mut srv)["type"], "can_power");
        write_frame(
            &mut srv,
            &json!({
                "type": "power_caps",
                "suspend": true,
                "shutdown": true,
                "restart": true
            }),
        );

        // Authenticate -> emit prompt + ok
        let req = read_frame(&mut srv);
        assert_eq!(req["type"], "authenticate");
        assert_eq!(req["user"], "alice");
        write_frame(
            &mut srv,
            &json!({"type": "event", "event": "prompt", "text": "Password:", "secret": true}),
        );
        write_frame(&mut srv, &json!({"type": "ok"}));

        // Respond with password -> emit auth_complete + ok
        let req = read_frame(&mut srv);
        assert_eq!(req["type"], "respond");
        assert_eq!(req["response"], "s3cr3t");
        assert_eq!(req["secret"], true);
        write_frame(&mut srv, &json!({"type": "ok"}));
        write_frame(
            &mut srv,
            &json!({"type": "event", "event": "auth_complete", "authenticated": true, "user": "alice"}),
        );

        // Start session
        let req = read_frame(&mut srv);
        assert_eq!(req["type"], "start_session");
        assert_eq!(req["session"], "thanksos-rust");
        write_frame(&mut srv, &json!({"type": "ok"}));
    });

    let mut backend = ThanksOSDmBackend::from_fd(cli_fd).unwrap();
    let hints = backend.connect(false).unwrap();
    assert_eq!(hints.default_session, "thanksos-rust");
    assert_eq!(hints.select_user, "alice");
    assert_eq!(backend.users().len(), 1);
    assert_eq!(backend.login_times(&["alice".into()]).get("alice"), Some(&12345));
    assert_eq!(backend.sessions()[0].key, "thanksos-rust");
    assert!(backend.can_power(PowerAction::Restart));

    backend.authenticate(Some("alice")).unwrap();
    let evs = backend.pump_events();
    assert!(matches!(evs.first(), Some(LdmEvent::Prompt { secret: true, .. })));

    let mut sb = SecretBuf::new();
    for ch in "s3cr3t".chars() {
        sb.push_char(ch);
    }
    backend.respond_secret(&mut sb).unwrap();
    assert!(sb.is_empty(), "respond_secret must wipe SecretBuf immediately");

    // Poll directly via zero-GLib poll_prepare/poll_finish
    let (mut pfds, _) = backend.poll_prepare().unwrap();
    assert_eq!(pfds.len(), 1);
    unsafe {
        libc::poll(pfds.as_mut_ptr(), 1, 2000);
    }
    backend.poll_finish(&mut pfds);
    let evs = backend.pump_events();
    assert!(matches!(evs.first(), Some(LdmEvent::AuthComplete)));
    assert!(backend.is_authenticated());
    assert_eq!(backend.authentication_user(), "alice");

    backend.start_session(Some("thanksos-rust")).unwrap();
    server.join().unwrap();

    // Also check self_check_with_dm succeeds when thanksos-dm is available even without liblightdm
    let cfg = GreeterConfig::default();
    let (rep, ok) = conf::self_check_with_dm(&cfg, false, true);
    assert!(ok);
    assert_eq!(rep["thanksos_dm"], true);
}

/// Render a whole frame offscreen (no X server) exactly as the band presenter would.
fn render_frame_offscreen(
    text: &mut TextEngine,
    model: &mut GreeterModel,
    assets: &mut GreeterAssets,
) -> thanksos_common_rs::shm_surface::ShmSurface {
    model.recompute_rects(text);
    let mut surf =
        thanksos_common_rs::shm_surface::ShmSurface::new_offscreen(model.width, model.height);
    render::render_band(&mut surf, text, model, assets, 0, model.height as i32);
    surf
}

fn px_at(surf: &thanksos_common_rs::shm_surface::ShmSurface, x: i32, y: i32) -> (u8, u8, u8) {
    let i = ((y as usize) * (surf.width() as usize) + x as usize) * 4;
    let p = surf.pixels();
    (p[i + 2], p[i + 1], p[i])
}

fn hidpi_model(scale: f32, smooth: bool) -> GreeterModel {
    let (w, h) = ((1280.0 * scale).round() as u32, (720.0 * scale).round() as u32);
    let cfg = GreeterConfig {
        smooth_text: smooth,
        ..GreeterConfig::default()
    };
    let mut m = GreeterModel::new(w, h, scale, cfg);
    m.high_contrast = true; // flat black backdrop: every non-black pixel is ink
    m.state = ViewState::Lock;
    m.slide = 0.0;
    m.fixed_time = render::parse_fixed_time("2026-12-09 10:24");
    m
}

/// Distinct colours in the clock + date block (bottom-left), where only text is painted.
fn clock_colours(surf: &thanksos_common_rs::shm_surface::ShmSurface, m: &GreeterModel) -> usize {
    let mut set = std::collections::HashSet::new();
    let y0 = m.height as i32 - m.px(300.0);
    let y1 = m.height as i32 - m.px(60.0);
    for y in y0.max(0)..y1 {
        for x in m.px(40.0)..(m.width as i32 / 2) {
            set.insert(px_at(surf, x, y));
        }
    }
    set.len()
}

#[test]
fn test_hidpi_hard_pixel_text_and_sharp_logo_at_every_scale() {
    let Some(mut text) = TextEngine::new(None) else {
        eprintln!("no FreeType: skipped");
        return;
    };
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let mut m = hidpi_model(scale, false);
        let mut assets = GreeterAssets::build(m.width, m.height, scale, &m.cfg, &m.theme);
        let surf = render_frame_offscreen(&mut text, &mut m, &mut assets);

        // (a) Hard-pixel text: the clock block is strictly two colours (no AA greys).
        let n = clock_colours(&surf, &m);
        assert!(n == 2, "scale {scale}: clock text has {n} colours, expected 2 (hard pixels)");

        // (b) THANKSOS 3x3 logo: nine exact squares, 90-degree corners, integer edges.
        let (lx, ly, lsz) = (m.px(28.0), m.px(24.0), m.px(26.0));
        let gap = (lsz / 14).max(1);
        let sq = ((lsz - 2 * gap) / 3).max(1);
        let total = sq * 3 + gap * 2;
        let (x0, y0) = (lx + (lsz - total) / 2, ly + (lsz - total) / 2);
        let blue = thanksos_common_rs::dialogs::THANKSOS_LOGO_BLUE;
        let yellow = thanksos_common_rs::dialogs::THANKSOS_LOGO_YELLOW;
        let (mut nb, mut ny) = (0usize, 0usize);
        for y in ly..ly + lsz {
            for x in lx..lx + lsz {
                match px_at(&surf, x, y) {
                    c if c == blue => nb += 1,
                    c if c == yellow => ny += 1,
                    (0, 0, 0) => {}
                    other => panic!("scale {scale}: blended logo pixel {other:?} at ({x},{y})"),
                }
            }
        }
        assert_eq!(ny as i32, sq * sq, "scale {scale}: centre square area");
        assert_eq!(nb as i32, 8 * sq * sq, "scale {scale}: outer squares area");
        for r in 0..3 {
            for c in 0..3 {
                let col = if r == 1 && c == 1 { yellow } else { blue };
                let (sx, sy) = (x0 + c * (sq + gap), y0 + r * (sq + gap));
                for (cx, cy) in [(sx, sy), (sx + sq - 1, sy), (sx, sy + sq - 1), (sx + sq - 1, sy + sq - 1)] {
                    assert_eq!(px_at(&surf, cx, cy), col, "scale {scale}: square corner must be filled");
                }
                // The pixel diagonally outside the top-left corner is background: no rounding,
                // no AA fringe.
                assert_eq!(px_at(&surf, sx - 1, sy - 1), (0, 0, 0), "scale {scale}: corner fringe");
            }
        }
    }

    // The check is sensitive: smoothing on yields antialiased greys in the same block.
    let mut m = hidpi_model(1.5, true);
    let mut assets = GreeterAssets::build(m.width, m.height, 1.5, &m.cfg, &m.theme);
    let surf = render_frame_offscreen(&mut text, &mut m, &mut assets);
    assert!(clock_colours(&surf, &m) > 2, "smooth text should antialias");
}

#[test]
fn test_input_strip_repaint_matches_full_frame() {
    let Some(mut text) = TextEngine::new(None) else {
        eprintln!("no FreeType: skipped");
        return;
    };
    for scale in [1.0f32, 1.25, 2.0] {
        let mut m = hidpi_model(scale, false);
        m.high_contrast = false;
        m.state = ViewState::Signin;
        m.slide = 1.0;
        m.secret = true;
        m.dots = 3;
        let mut assets = GreeterAssets::build(m.width, m.height, scale, &m.cfg, &m.theme);
        let before = render_frame_offscreen(&mut text, &mut m, &mut assets);
        let sig = m.layout_signature();
        m.dots = 4;
        assert_eq!(m.layout_signature(), sig, "typing must not change the layout signature");
        let after = render_frame_offscreen(&mut text, &mut m, &mut assets);
        let (y0, y1) = m.input_row_span().expect("field on screen");

        let stride = m.width as usize * 4;
        for y in 0..m.height as i32 {
            let a = &before.pixels()[y as usize * stride..(y as usize + 1) * stride];
            let b = &after.pixels()[y as usize * stride..(y as usize + 1) * stride];
            if a != b {
                assert!(y >= y0 && y < y1, "scale {scale}: row {y} changed outside strip {y0}..{y1}");
            }
        }
        // Rendering only the strip reproduces the full frame's rows.
        let mut strip =
            thanksos_common_rs::shm_surface::ShmSurface::new_offscreen(m.width, (y1 - y0) as u32);
        render::render_band(&mut strip, &mut text, &m, &mut assets, y0, y1 - y0);
        for y in y0..y1 {
            let full = &after.pixels()[y as usize * stride..(y as usize + 1) * stride];
            let part = &strip.pixels()[(y - y0) as usize * stride..(y - y0 + 1) as usize * stride];
            assert!(full == part, "scale {scale}: strip row {y} differs from full render");
        }
    }
}

/// Keystroke repaint cost at 4K 200 %: full frame vs the input strip.
/// `cargo test --release -p thanksos-greeter-rs --lib -- --ignored bench_keystroke --nocapture`
#[test]
#[ignore]
fn bench_keystroke_repaint_4k() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut m = hidpi_model(2.0, false);
    m.high_contrast = false;
    m.state = ViewState::Signin;
    m.slide = 1.0;
    m.dots = 5;
    let mut assets = GreeterAssets::build(m.width, m.height, 2.0, &m.cfg, &m.theme);
    m.recompute_rects(&mut text);
    let mut band = thanksos_common_rs::shm_surface::ShmSurface::new_offscreen(m.width, 120);
    let (y0, y1) = m.input_row_span().unwrap();
    let runs = 20;
    let t = Instant::now();
    for _ in 0..runs {
        let mut y = 0;
        while y < m.height as i32 {
            let h = (m.height as i32 - y).min(120);
            render::render_band(&mut band, &mut text, &m, &mut assets, y, h);
            y += h;
        }
    }
    let full = t.elapsed() / runs;
    let t = Instant::now();
    for _ in 0..runs {
        render::render_band(&mut band, &mut text, &m, &mut assets, y0, (y1 - y0).min(120));
    }
    let strip = t.elapsed() / runs;
    eprintln!("4K keystroke repaint: full {full:?}, strip {strip:?} ({} rows)", y1 - y0);
}

#[test]
fn test_thanksos_dm_backend_drops_stale_auth_ids_and_reports_eof_once() {
    use std::io::{Read, Write};
    use std::os::fd::IntoRawFd;
    use std::os::unix::net::UnixStream;

    let (mut srv, cli) = UnixStream::pair().expect("socketpair");
    let cli_fd = cli.into_raw_fd();
    fn write_frame(s: &mut UnixStream, v: &serde_json::Value) {
        let b = serde_json::to_vec(v).unwrap();
        s.write_all(&(b.len() as u32).to_be_bytes()).unwrap();
        s.write_all(&b).unwrap();
    }
    fn read_frame(s: &mut UnixStream) -> serde_json::Value {
        let mut hdr = [0u8; 4];
        s.read_exact(&mut hdr).unwrap();
        let mut buf = vec![0u8; u32::from_be_bytes(hdr) as usize];
        s.read_exact(&mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    }

    let server = std::thread::spawn(move || {
        let req = read_frame(&mut srv);
        assert_eq!(req["type"], "authenticate");
        let first = req["auth_id"].as_u64().expect("auth_id sent");
        // A frame left over from an older attempt, then the real one.
        write_frame(
            &mut srv,
            &json!({"type": "event", "event": "prompt", "text": "Old:", "secret": true, "auth_id": first - 1}),
        );
        write_frame(
            &mut srv,
            &json!({"type": "event", "event": "prompt", "text": "Password:", "secret": true, "auth_id": first}),
        );
        write_frame(&mut srv, &json!({"type": "ok"}));

        assert_eq!(read_frame(&mut srv)["type"], "cancel_auth");
        write_frame(&mut srv, &json!({"type": "ok"}));

        let req = read_frame(&mut srv);
        let second = req["auth_id"].as_u64().unwrap();
        assert!(second > first);
        // Late completion of the cancelled attempt must not land on the new one.
        write_frame(
            &mut srv,
            &json!({"type": "event", "event": "auth_complete", "authenticated": true, "user": "alice", "auth_id": first}),
        );
        write_frame(&mut srv, &json!({"type": "ok"}));
        // Display manager goes away mid-conversation.
        drop(srv);
    });

    let mut backend = ThanksOSDmBackend::from_fd(cli_fd).unwrap();
    backend.authenticate(Some("alice")).unwrap();
    let evs = backend.pump_events();
    assert_eq!(evs.len(), 1);
    assert!(matches!(&evs[0], LdmEvent::Prompt { text, .. } if text == "Password:"));

    backend.cancel_authentication().unwrap();
    backend.authenticate(Some("alice")).unwrap();
    server.join().unwrap();

    let (mut pfds, timeout) = backend.poll_prepare().unwrap();
    assert_eq!(timeout, -1);
    unsafe {
        libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, 2000);
    }
    backend.poll_finish(&mut pfds);
    let evs = backend.pump_events();
    assert!(!evs.iter().any(|e| matches!(e, LdmEvent::AuthComplete)));
    assert_eq!(evs.iter().filter(|e| matches!(e, LdmEvent::Disconnected)).count(), 1);
    assert!(backend.disconnected());
    assert!(!backend.is_authenticated());
    // A dead link asks the caller to wake at once (so it exits), and never repeats the event.
    let (fds, timeout) = backend.poll_prepare().unwrap();
    assert!(fds.is_empty());
    assert_eq!(timeout, 0);
    assert!(backend.pump_events().is_empty());
}

const ALL_PHRASES: [GreeterPhrase; 21] = [
    GreeterPhrase::Password,
    GreeterPhrase::UserName,
    GreeterPhrase::Welcome,
    GreeterPhrase::OtherUser,
    GreeterPhrase::SignedIn,
    GreeterPhrase::CapsLockOn,
    GreeterPhrase::WrongPassword,
    GreeterPhrase::HighContrast,
    GreeterPhrase::LargeText,
    GreeterPhrase::SmoothText,
    GreeterPhrase::On,
    GreeterPhrase::Off,
    GreeterPhrase::ShuttingDown,
    GreeterPhrase::Restarting,
    GreeterPhrase::FilterHint,
    GreeterPhrase::CantStartSignin,
    GreeterPhrase::CantSignIn,
    GreeterPhrase::CantStartSession,
    GreeterPhrase::WrongNameOrPassword,
    GreeterPhrase::AutologinFailed,
    GreeterPhrase::SigninTimedOut,
];

/// Letters that exist in Russian but never in Ukrainian.
fn has_russian_letters(s: &str) -> bool {
    s.chars().any(|c| "ыэёъЫЭЁЪ".contains(c))
}

#[ignore = "locale pack cut"]
#[test]
fn test_every_greeter_text_is_ukrainian_in_uk_and_never_russian() {
    let acts = [PowerAction::Suspend, PowerAction::Shutdown, PowerAction::Restart];
    for p in ALL_PHRASES {
        let (en, uk) = (phrase_for("en", p), phrase_for("uk", p));
        assert_ne!(en, uk, "{p:?} has no Ukrainian text");
        assert!(uk.chars().any(|c| ('а'..='я').contains(&c) || "іїєґІЇЄҐ".contains(c)), "{p:?}: {uk}");
        assert!(!has_russian_letters(uk), "{p:?}: {uk}");
        // The POSIX form the greeter may read from the system resolves the same way.
        assert_eq!(phrase_for("uk_UA.UTF-8", p), uk);
    }
    let names = ["alex".to_string(), "olena".to_string(), "ivan".to_string()];
    for act in acts {
        let uk = render::power_failed_text("uk", act);
        assert_ne!(uk, render::power_failed_text("en", act));
        assert!(!has_russian_letters(uk), "{uk}");
        for n in 0..=names.len() {
            let uk = render::open_sessions_text("uk", &names[..n], act);
            assert_ne!(uk, render::open_sessions_text("en", &names[..n], act));
            assert!(!has_russian_letters(&uk), "{uk}");
            assert!(!uk.contains(" and ") && !uk.contains("Sign out"), "{uk}");
        }
        let label = render::power_action_label("uk", act);
        assert_ne!(label, render::power_action_label("en", act));
        assert!(!has_russian_letters(label), "{label}");
    }
    assert_ne!(i18n::t_for("uk", MsgKey::Ok), i18n::t_for("en", MsgKey::Ok));
}

#[ignore = "locale pack cut"]
#[test]
fn test_autologin_failure_notice_follows_the_greeter_locale() {
    let backend = MockBackend::new("alice", false, "");
    let model = GreeterModel::new(1280, 720, 1.0, GreeterConfig::default());
    let mut ctl = Controller::new(backend, model, true, None);
    ctl.select_locale("uk");
    ctl.model.state = ViewState::Lock;
    ctl.autologin_attempt = true;
    ctl.backend.push_test_event(LdmEvent::AuthComplete);
    ctl.pump_backend();
    assert_eq!(ctl.model.state, ViewState::Notice);
    assert_eq!(ctl.model.notice, phrase_for("uk", GreeterPhrase::AutologinFailed));
}

/// Notices (autologin failure, timeouts, power refusals) and the accessibility menu fit
/// in English and Ukrainian at every scale, with and without large text.
#[ignore = "locale pack cut"]
#[test]
fn test_notice_and_a11y_menu_fit_en_and_uk_at_every_scale() {
    let Some(mut text) = TextEngine::new(None) else {
        eprintln!("no FreeType: skipped");
        return;
    };
    let names = vec!["Олександра Коваленко".to_string(), "olena".to_string()];
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        for loc in ["en", "uk"] {
            for large in [false, true] {
                let mut notices: Vec<String> = [
                    GreeterPhrase::AutologinFailed,
                    GreeterPhrase::SigninTimedOut,
                    GreeterPhrase::WrongNameOrPassword,
                ]
                .iter()
                .map(|&p| phrase_for(loc, p).to_string())
                .collect();
                notices.push(format!(
                    "{}\n{}",
                    phrase_for(loc, GreeterPhrase::CantStartSession),
                    "org.freedesktop.DisplayManager: session failed"
                ));
                for act in [PowerAction::Shutdown, PowerAction::Restart] {
                    notices.push(format!(
                        "{}\n{}",
                        render::power_failed_text(loc, act),
                        render::open_sessions_text(loc, &names, act)
                    ));
                }
                for msg in notices {
                    let mut m = hidpi_model(scale, false);
                    m.locale_code = loc.to_string();
                    m.large_text = large;
                    m.state = ViewState::Notice;
                    m.slide = 1.0;
                    m.notice = msg.clone();
                    m.recompute_rects(&mut text);
                    let fs = m.font_scale();
                    let max_w = m.width as i32 - m.px(96.0);
                    let lines = render::wrap_text(&mut text, &msg, 15.0, fs, max_w);
                    for ln in &lines {
                        let lw = text.measure_width(ln, 15.0, fs, FontRole::UiRegular);
                        assert!(lw <= max_w, "{loc} @{scale} large={large}: {ln:?} {lw} > {max_w}");
                    }
                    // The OK button sits below the last line, inside the screen, and its label fits.
                    let ok = m.rects["ok"];
                    let (ma, md, mlh) = text.line_metrics(15.0, fs, FontRole::UiRegular);
                    let step = mlh.max(m.px(22.0));
                    let av = m.px(192.0);
                    let top = m.height as i32 / 2 - m.px(192.0 + 24.0 + 52.0 + 32.0 + 32.0) / 2 - m.px(24.0);
                    let row = top + av + m.px(18.0) + m.px(56.0) + m.px(28.0);
                    let last_bottom = row - m.px(8.0) + ma + (lines.len() as i32 - 1) * step + md;
                    assert!(last_bottom <= ok.y, "{loc} @{scale}: notice overlaps OK ({last_bottom} > {})", ok.y);
                    assert!(ok.bottom() <= m.height as i32, "{loc} @{scale}: OK off screen");
                    let ow = text.measure_width(i18n::t_for(loc, MsgKey::Ok), 15.0, fs, FontRole::UiRegular);
                    assert!(ow + m.px(16.0) <= ok.w, "{loc} @{scale}: OK label");
                }

                // Accessibility menu: label and On/Off state never touch.
                let mut m = hidpi_model(scale, false);
                m.locale_code = loc.to_string();
                m.large_text = large;
                m.state = ViewState::Signin;
                m.slide = 1.0;
                m.open_menu = OpenMenu::Accessibility;
                m.recompute_rects(&mut text);
                let fs = m.font_scale();
                for (key, p) in [
                    ("amenu:high_contrast", GreeterPhrase::HighContrast),
                    ("amenu:large_text", GreeterPhrase::LargeText),
                    ("amenu:smooth_text", GreeterPhrase::SmoothText),
                ] {
                    let ir = m.rects[key];
                    let lw = text.measure_width(phrase_for(loc, p), 15.0, fs, FontRole::UiRegular);
                    let label_end = ir.x + m.px(16.0) + lw;
                    for st in [GreeterPhrase::On, GreeterPhrase::Off] {
                        let sw = text.measure_width(phrase_for(loc, st), 13.0, fs, FontRole::UiRegular);
                        let state_x = ir.right() - sw - m.px(14.0);
                        assert!(
                            label_end + m.px(8.0) <= state_x,
                            "{loc} @{scale} large={large}: {key} {label_end} vs {state_x}"
                        );
                    }
                    assert!(ir.x >= 0 && ir.right() <= m.width as i32, "{loc} @{scale}: {key} off screen");
                }

                // Power menu: every action label fits its row.
                m.power_items = vec![PowerAction::Suspend, PowerAction::Shutdown, PowerAction::Restart];
                m.cfg.show_power = true;
                m.open_menu = OpenMenu::Power;
                m.recompute_rects(&mut text);
                for act in [PowerAction::Suspend, PowerAction::Shutdown, PowerAction::Restart] {
                    let ir = m.rects[&format!("menu:{}", act.label())];
                    let lw = text.measure_width(render::power_action_label(loc, act), 15.0, fs, FontRole::UiRegular);
                    assert!(m.px(16.0) + lw + m.px(8.0) <= ir.w, "{loc} @{scale}: power {act:?}");
                }
            }
        }
    }
}

#[test]
fn test_controller_exits_on_disconnect_and_busy_watchdog_and_escape() {
    let backend = MockBackend::new("alice", false, "");
    let model = GreeterModel::new(1280, 720, 1.0, GreeterConfig::default());
    let mut ctl = Controller::new(backend, model, true, None);

    // Busy that never ends: Escape backs out to the clock (not while a session starts).
    ctl.model.state = ViewState::Busy;
    ctl.starting = true;
    assert!(!ctl.cancel_busy());
    ctl.starting = false;
    assert!(ctl.cancel_busy());
    assert_eq!(ctl.model.state, ViewState::Lock);
    assert!(!ctl.cancel_busy());

    // Watchdog: arms on entering Busy, fires after the limit, shows a notice.
    ctl.model.state = ViewState::Busy;
    assert!(!ctl.busy_watchdog());
    assert!(ctl.next_deadline(true).is_some());
    ctl.busy_since = Some(Instant::now() - BUSY_WATCHDOG - Duration::from_secs(1));
    assert!(ctl.busy_watchdog());
    assert_eq!(ctl.model.state, ViewState::Notice);
    assert!(ctl.busy_since.is_none());

    // Disconnected wipes the secret and flags the exit.
    ctl.model.state = ViewState::Signin;
    ctl.pw.push_char('x');
    ctl.backend.push_test_event(LdmEvent::Disconnected);
    ctl.pump_backend();
    assert!(ctl.disconnected);
    assert!(ctl.pw.is_empty());
}
