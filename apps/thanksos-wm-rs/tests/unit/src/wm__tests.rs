// Tests moved from src/wm.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::client::{Motif, Protocols};
use crate::geom::SizeHints;

#[test]
fn drag_home_needs_the_pointer_well_past_the_seam() {
    let mons = [MonRect::new(0, 0, 3840, 2160), MonRect::new(3840, 0, 1920, 1080)];
    let m = 24;
    // Wobbling one pixel either side of the seam never changes the home.
    for x in [3838, 3839, 3840, 3841, 3842, 3860] {
        assert_eq!(drag_home(&mons, Some(0), (x, 500), m), Some(0), "x={x}");
    }
    assert_eq!(drag_home(&mons, Some(0), (3864, 500), m), Some(1), "24 px in: taken");
    // Back the other way the same margin applies from the new home.
    assert_eq!(drag_home(&mons, Some(1), (3830, 500), m), Some(1));
    assert_eq!(drag_home(&mons, Some(1), (3815, 500), m), Some(0));
    // No home yet, or a stale one: the pointer decides at once.
    assert_eq!(drag_home(&mons, None, (3841, 500), m), Some(1));
    assert_eq!(drag_home(&mons, Some(9), (3841, 500), m), Some(1));
    // A whole flapping sequence: at most one change.
    let mut home = Some(0);
    let mut changes = 0;
    for i in 0..200 {
        let next = drag_home(&mons, home, (3839 + (i % 2) * 2, 500), m);
        changes += usize::from(next != home);
        home = next;
    }
    assert_eq!(changes, 0);
}

#[test]
fn identical_monitors_keep_their_own_scale_keys() {
    let twin = |name: &str, out: Option<&str>| LiveMonitor {
        name: name.into(),
        output: out.map(Into::into),
        edid_key: Some("edid:ACR-0101-h0000000000000001".into()),
        ..LiveMonitor::default()
    };
    let mut mons = vec![twin("DP-1", Some("DP-1")), twin("DP-2", Some("DP-2")), twin("VIRT", None)];
    mons[2].edid_key = Some("edid:DEL-0001-00000005".into());
    crate::ewmh::qualify_twins(&mut mons);
    assert_eq!(mons[0].edid_key.as_deref(), Some("edid:ACR-0101-h0000000000000001@DP-1"));
    assert_eq!(mons[1].edid_key.as_deref(), Some("edid:ACR-0101-h0000000000000001@DP-2"));
    assert_eq!(mons[2].edid_key.as_deref(), Some("edid:DEL-0001-00000005"));
    let file = ScalesFile::from_map(
        serde_json::json!({"monitors": {
            "edid:ACR-0101-h0000000000000001@DP-1": 1.0,
            "edid:ACR-0101-h0000000000000001@DP-2": 1.5,
        }})
        .as_object()
        .unwrap(),
    );
    assert_eq!((file.pct_for(&mons[0]), file.pct_for(&mons[1])), (Some(100), Some(150)));
}

#[test]
fn adoption_prefers_the_pushed_scale_and_reads_strictly() {
    // The scale a surviving window is drawn at: the WM's last push, else what the client says.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    let body = src.split("fn initial_dpi(&self, win: Window) -> Dpi {").nth(1).unwrap();
    let body = &body[..body.find("\n    }\n").unwrap()];
    assert!(body.contains("_THANKSOS_WINDOW_SCALE") && body.contains("pushed.map_or(created"), "{body}");
    assert!(body.contains("read_cardinals") && !body.contains("get32"), "strict wire shape: {body}");
}

fn mock_client(win: Window, kind: WinType, desktop: Option<u32>, state: State) -> Client {
    Client {
        win,
        frame: 0,
        pid: 0,
        title: 0,
        grip: 0,
        grip_at: None,
        kind,
        state,
        motif: Motif::default(),
        hints: SizeHints::default(),
        protocols: Protocols::default(),
        input: true,
        secure: false,
        name: String::new(),
        instance: String::new(),
        class: String::new(),
        role: String::new(),
        transient_for: None,
        desktop,
        strut: None,
        float: Rect::default(),
        snap: None,
        tile: None,
        outer: Rect::default(),
        extents: Extents::NONE,
        orig_border: 0,
        shown: true,
        client_mapped: true,
        ignore_unmaps: 0,
        grabbed: false,
        shaped: false,
        listed: false,
        counters: Vec::new(),
        bypass: false,
        window_shape: None,
        no_wm_shadow: false,
        client_csd_radius: None,
        echoed_csd_radius: None,
        last_written_csd_radius: None,
        redirect: None,
        icon: None,
        life: Life::Fine,
        painted: None,
        rounding: Rounding::default(),
        shadows: Shadows::default(),
        unpainted: x11rb::NONE,
        dpi: Dpi::default(),
    }
}

#[test]
fn frameless_resizable_windows_get_the_resize_ring() {
    // A client-side decorated window: no WM borders at all.
    let mut c = mock_client(1, WinType::Normal, Some(0), State::default());
    assert_eq!(c.extents, Extents::NONE);
    assert!(wants_grip(&c), "floating frameless window");
    c.snap = Some(crate::snap::Zone::Left);
    assert!(wants_grip(&c), "snapped windows stay resizable");
    c.snap = None;
    c.state.max_h = true;
    assert!(wants_grip(&c), "half maximized still has free edges");
    c.state.max_v = true;
    assert!(!wants_grip(&c), "maximized");
    c.state = State { fullscreen: true, ..State::default() };
    assert!(!wants_grip(&c), "fullscreen");
    c.state = State::default();
    c.shaped = true;
    assert!(!wants_grip(&c), "shaped");
    c.shaped = false;
    c.shown = false;
    assert!(!wants_grip(&c), "hidden");
    for kind in [WinType::Desktop, WinType::Dock, WinType::Splash, WinType::Popup] {
        assert!(!wants_grip(&mock_client(2, kind, None, State::default())), "{kind:?}");
    }
    let mut fixed = mock_client(3, WinType::Normal, Some(0), State::default());
    fixed.motif.resize = false;
    assert!(!wants_grip(&fixed), "not resizable");
}

#[test]
fn alt_f4_closes_a_window_but_asks_how_to_leave_on_the_desktop() {
    let mut clients = HashMap::new();
    clients.insert(1, mock_client(1, WinType::Desktop, None, State::default()));
    clients.insert(2, mock_client(2, WinType::Dock, None, State::default()));
    clients.insert(3, mock_client(3, WinType::Normal, Some(0), State::default()));
    clients.insert(4, mock_client(4, WinType::Dialog, Some(0), State::default()));
    // A normal window or a dialog (the Shut Down box itself too) is closed.
    assert_eq!(key_target(Some(3), &clients), Some(3));
    assert_eq!(key_target(Some(4), &clients), Some(4));
    // Desktop, taskbar, nothing or a window that is gone: the Shut Down box opens.
    for focus in [Some(1), Some(2), None, Some(99)] {
        assert_eq!(key_target(focus, &clients), None, "{focus:?}");
    }
}

#[test]
fn shutdown_dialog_command_is_found_and_never_this_program() {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::fs::PermissionsExt as _;
    let words = |v: Option<Vec<OsString>>| v.map(|a| a.iter().map(|w| w.to_string_lossy().into_owned()).collect::<Vec<_>>());
    // Test override, split on blanks.
    assert_eq!(
        words(shutdown_dialog_argv(Some("/bin/echo  --shutdown-dialog"), None, None)),
        Some(vec!["/bin/echo".to_string(), "--shutdown-dialog".to_string()])
    );
    assert_eq!(shutdown_dialog_argv(Some("   "), None, None), None);

    let dir = std::env::temp_dir().join(format!("thanksos-wm-sdlg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (bin, other) = (dir.join("bin"), dir.join("path"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let exe = bin.join("thanksos-wm");
    let put = |p: &std::path::Path| {
        std::fs::write(p, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    put(&exe);
    // Nothing installed: no command at all, never the window manager itself.
    assert_eq!(shutdown_dialog_argv(None, Some(&exe), Some(OsStr::new(""))), None);
    // On PATH.
    put(&other.join("thanksos-taskbar"));
    let got = words(shutdown_dialog_argv(None, Some(&exe), Some(other.as_os_str()))).unwrap();
    assert_eq!(got, [other.join("thanksos-taskbar").to_string_lossy().into_owned(), "--shutdown-dialog".into()]);
    // A file that cannot run does not count; the one next to this program wins over PATH.
    std::fs::write(bin.join("thanksos-taskbar"), "").unwrap();
    let got = words(shutdown_dialog_argv(None, Some(&exe), Some(other.as_os_str()))).unwrap();
    assert_eq!(got[0], other.join("thanksos-taskbar").to_string_lossy());
    put(&bin.join("thanksos-taskbar"));
    let got = words(shutdown_dialog_argv(None, Some(&exe), Some(other.as_os_str()))).unwrap();
    assert_eq!(got[0], bin.join("thanksos-taskbar").to_string_lossy());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn fullscreen_active_tracks_non_shell_visible_clients_on_current_desktop() {
    let monitors = [Rect::new(0, 0, 1920, 1200)];
    let mut clients = HashMap::new();
    assert!(!has_active_fullscreen(&clients, 0, &monitors));

    // Shell windows (desktop / dock) never set fullscreen active.
    clients.insert(
        1,
        mock_client(1, WinType::Desktop, None, State { fullscreen: true, ..State::default() }),
    );
    clients.insert(
        2,
        mock_client(2, WinType::Dock, None, State { fullscreen: true, ..State::default() }),
    );
    assert!(!has_active_fullscreen(&clients, 0, &monitors));

    // Hidden (minimized) fullscreen client does not count.
    clients.insert(
        3,
        mock_client(
            3,
            WinType::Normal,
            Some(0),
            State { fullscreen: true, hidden: true, ..State::default() },
        ),
    );
    assert!(!has_active_fullscreen(&clients, 0, &monitors));

    // Fullscreen client on another desktop does not count on desktop 0, but counts on desktop 1.
    clients.insert(
        4,
        mock_client(4, WinType::Normal, Some(1), State { fullscreen: true, ..State::default() }),
    );
    assert!(!has_active_fullscreen(&clients, 0, &monitors));
    assert!(has_active_fullscreen(&clients, 1, &monitors));

    // Sticky fullscreen client counts on every desktop.
    clients.insert(
        5,
        mock_client(
            5,
            WinType::Normal,
            Some(2),
            State { fullscreen: true, sticky: true, ..State::default() },
        ),
    );
    assert!(has_active_fullscreen(&clients, 0, &monitors));
    assert!(has_active_fullscreen(&clients, 3, &monitors));
}

#[test]
fn borderless_monitor_sized_game_layers_above_dock_and_sets_fullscreen_active() {
    let monitors = [Rect::new(0, 0, 1920, 1200)];
    let mut game = mock_client(10, WinType::Normal, Some(0), State::default());
    game.motif.decorated = false;
    game.outer = monitors[0];

    assert!(!game.decorated());
    assert_eq!(game.layer(true, true), crate::stack::Layer::Fullscreen);
    assert_eq!(game.layer(true, false), crate::stack::Layer::Normal);

    let mut clients = HashMap::new();
    clients.insert(10, game);
    assert!(has_active_fullscreen(&clients, 0, &monitors));
    // Decorated window of same outer size is NOT treated as borderless fullscreen.
    clients.get_mut(&10).unwrap().motif.decorated = true;
    assert!(!has_active_fullscreen(&clients, 0, &monitors));
}

#[test]
fn active_fullscreen_pid_prefers_focused_client_and_writes_atomic_hint() {
    let monitors = [Rect::new(0, 0, 3840, 2160)];
    let mut clients = HashMap::new();
    assert_eq!(active_fullscreen_pid(&clients, None, 0, &monitors), None);

    let mut g1 = mock_client(10, WinType::Normal, Some(0), State { fullscreen: true, ..State::default() });
    g1.pid = 4242;
    let mut g2 = mock_client(20, WinType::Normal, Some(0), State { fullscreen: true, ..State::default() });
    g2.pid = 7777;
    clients.insert(10, g1);
    clients.insert(20, g2);

    // Prefers focused fullscreen client.
    assert_eq!(active_fullscreen_pid(&clients, Some(20), 0, &monitors), Some(7777));
    assert_eq!(active_fullscreen_pid(&clients, Some(10), 0, &monitors), Some(4242));
    // Without focus, falls back deterministically to active fullscreen client with non-zero PID.
    assert_eq!(active_fullscreen_pid(&clients, None, 0, &monitors), Some(4242));

    // Atomic hint file write & overwrite.
    let dir = std::env::temp_dir().join(format!("thanksos-wm-fs-hint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let hint = dir.join("thanksos/wm-fullscreen.json");
    write_fullscreen_hint(&hint, true, 4242, 1).unwrap();
    let text = std::fs::read_to_string(&hint).unwrap();
    assert_eq!(text, "{\"active\":true,\"pid\":4242,\"seq\":1}\n");
    assert!(text.len() <= 128);
    write_fullscreen_hint(&hint, false, 0, 2).unwrap();
    assert_eq!(
        std::fs::read_to_string(&hint).unwrap(),
        "{\"active\":false,\"pid\":0,\"seq\":2}\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Windowed borderless game: no title bar (motif decorations = 0), placed by
/// itself (PPosition / USPosition), smaller than the monitor.
fn windowed_borderless_game(win: Window, outer: Rect) -> Client {
    let mut game = mock_client(win, WinType::Normal, Some(0), State::default());
    game.motif.decorated = false;
    game.hints.positioned = true;
    game.hints.user_position = true;
    game.outer = outer;
    game.float = outer;
    game
}

#[test]
fn windowed_borderless_game_is_never_locked_in_the_fullscreen_layer() {
    let monitors = [Rect::new(0, 0, 3840, 2160), Rect::new(3840, 0, 1920, 1080)];
    for outer in [
        Rect::new(200, 150, 1920, 1080),
        Rect::new(0, 0, 3840, 2100), // one dimension short of the monitor
        Rect::new(10, 0, 3840, 2160), // monitor-sized but shifted
        Rect::new(3840, 0, 1600, 900),
    ] {
        let game = windowed_borderless_game(10, outer);
        assert!(!game.decorated());
        assert!(!covers_monitor_on(&game, &monitors), "{outer:?}");
        assert!(!is_borderless_fullscreen_on(&game, &monitors), "{outer:?}");
        for on_top in [true, false] {
            assert_eq!(
                game.layer(is_borderless_fullscreen_on(&game, &monitors), on_top),
                crate::stack::Layer::Normal,
                "{outer:?}"
            );
        }
        assert!(may_move(&game, &monitors), "{outer:?} must stay draggable");
        let clients = HashMap::from([(10, game)]);
        assert!(!has_active_fullscreen(&clients, 0, &monitors), "{outer:?}");
    }
    // Exactly as large as the second monitor: borderless fullscreen there (not Alt-draggable).
    let full = windowed_borderless_game(11, monitors[1]);
    assert!(is_borderless_fullscreen_on(&full, &monitors));
    assert!(!may_move(&full, &monitors), "borderless fullscreen must not be hijacked by Alt+LMB");
    // A minimized borderless-fullscreen game is no longer one.
    let mut hidden = windowed_borderless_game(11, monitors[1]);
    hidden.state.hidden = true;
    assert!(!is_borderless_fullscreen_on(&hidden, &monitors));
    // Real fullscreen windows, borderless fullscreen, and shell windows are not dragged; everything else is.
    let mut fs = windowed_borderless_game(12, monitors[0]);
    fs.state.fullscreen = true;
    assert!(!may_move(&fs, &monitors));
    assert!(!may_move(&mock_client(13, WinType::Dock, None, State::default()), &monitors));
    assert!(!may_move(&mock_client(14, WinType::Desktop, None, State::default()), &monitors));
    assert!(may_move(&mock_client(15, WinType::Dialog, Some(0), State::default()), &monitors));
    assert!(may_move(&mock_client(16, WinType::Utility, Some(0), State::default()), &monitors));
    let mut maxed = mock_client(17, WinType::Normal, Some(0), State::default());
    (maxed.state.max_h, maxed.state.max_v) = (true, true);
    assert!(may_move(&maxed, &monitors), "a maximized window is dragged out of maximize");
}

#[test]
fn alt_left_drag_press_is_recognised_with_lock_keys_only() {
    let m = |mm: ModMask| u16::from(mm);
    let (alt, lock, num) = (m(ModMask::M1), m(ModMask::LOCK), m(ModMask::M2));
    assert!(is_alt_drag_press(alt, 1));
    assert!(is_alt_drag_press(alt | lock, 1));
    assert!(is_alt_drag_press(alt | num | lock, 1));
    // Button 1 already down in the state mask does not matter.
    assert!(is_alt_drag_press(alt | 0x100, 1));
    assert!(!is_alt_drag_press(0, 1));
    assert!(!is_alt_drag_press(alt, 3));
    assert!(!is_alt_drag_press(alt | m(ModMask::CONTROL), 1), "Ctrl+Alt is left to others");
    assert!(!is_alt_drag_press(alt | m(ModMask::SHIFT), 1));
    assert!(!is_alt_drag_press(alt | m(ModMask::M4), 1));
    // Every passively grabbed combination is accepted by the press filter.
    for mm in alt_drag_modifiers() {
        assert!(is_alt_drag_press(m(mm), 1), "{mm:?}");
    }
    assert!(crate::config::WmConfig::default().alt_drag, "on by default");
}

#[test]
fn a_focused_window_without_a_user_time_sets_no_baseline() {
    // The focused window's 0 is "no time": later maps may take the focus, also once the
    // server clock is past 2^31 ms (24.8 days of uptime).
    for t in [5, 0x7fff_ffff, 0x8000_0000, 0xdead_beef, u32::MAX] {
        assert!(may_take_focus_on_map(true, Some(t), false, Some(0), false), "{t:#x}");
    }
    // The incoming window's own explicit 0 still vetoes.
    assert!(!may_take_focus_on_map(true, Some(0), false, Some(0), false));
    assert!(!may_take_focus_on_map(true, Some(0), true, Some(0), false));
    // A real baseline keeps the wrapping comparison.
    assert!(!may_take_focus_on_map(true, Some(0x8000_0001), false, Some(1), false));
    assert!(may_take_focus_on_map(true, Some(0x8000_0001), false, Some(0x8000_0000), false));
}

#[test]
fn fullscreen_guards_follow_the_monitor_of_the_game() {
    let monitors = [Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 1920, 1080)];
    let at = |c: &mut Client, x: i32, w: i32, h: i32| c.outer = Rect::new(x, 0, w, h);
    let mut clients = HashMap::new();
    let mut game = mock_client(1, WinType::Normal, Some(0), State { fullscreen: true, ..State::default() });
    at(&mut game, 0, 1920, 1080);
    let mut game_dialog = mock_client(2, WinType::Dialog, Some(0), State::default());
    game_dialog.transient_for = Some(1);
    // The game's dialog sits mostly on the second monitor: the game's monitor still counts.
    game_dialog.outer = Rect::new(1700, 100, 600, 400);
    let mut here = mock_client(3, WinType::Dialog, Some(0), State::default());
    at(&mut here, 600, 600, 400);
    let mut there = mock_client(4, WinType::Dialog, Some(0), State::default());
    at(&mut there, 2400, 600, 400);
    let mut elsewhere = mock_client(5, WinType::Normal, Some(1), State::default());
    at(&mut elsewhere, 2400, 600, 400);
    for c in [game, game_dialog, here, there, elsewhere] {
        clients.insert(c.win, c);
    }
    let view = |focus| FocusView { clients: &clients, focus: Some(focus), desktop: 0, monitors: &monitors };
    for focus in [1, 2] {
        let v = view(focus);
        assert_eq!(v.game_in_use().map(|g| g.win), Some(1), "focus {focus}");
        assert!(v.blocks_focus(3), "same monitor as the game");
        assert!(!v.blocks_focus(4), "another monitor");
        assert!(!v.blocks_focus(1) && !v.blocks_focus(2), "part of the game");
        assert!(v.blocks_activation(3));
        assert!(!v.blocks_activation(4), "a dialog on another monitor comes up");
        assert!(v.blocks_activation(5), "no desktop switch away from a game");
    }
    // Somebody else in use: no game in use, but activation over the shown game still waits.
    let v = view(4);
    assert!(v.game_in_use().is_none() && !v.blocks_focus(3));
    assert!(v.blocks_activation(3) && !v.blocks_activation(4));
}

#[test]
fn a_password_prompt_is_never_held_back_by_a_fullscreen_window_and_keeps_the_keyboard() {
    use crate::stack::Layer;
    let monitors = [Rect::new(0, 0, 1920, 1080)];
    let mut viewer = mock_client(1, WinType::Normal, Some(0), State { fullscreen: true, ..State::default() });
    viewer.outer = monitors[0];
    let mut prompt = mock_client(2, WinType::Dialog, Some(0), State { above: true, ..State::default() });
    prompt.outer = Rect::new(660, 390, 600, 300);
    let mut lookalike = mock_client(3, WinType::Dialog, Some(0), State { above: true, ..State::default() });
    lookalike.outer = prompt.outer;
    let dock = mock_client(4, WinType::Dock, None, State::default());
    // Without the flag (unverified owner) the prompt is an ordinary "above" dialog.
    assert_eq!(prompt.layer(false, true), Layer::Above);
    prompt.secure = true;
    for on_top in [true, false] {
        assert_eq!(prompt.layer(false, on_top), Layer::Secure);
        assert!(prompt.layer(false, on_top) > viewer.layer(false, true));
        assert!(prompt.layer(false, on_top) > dock.layer(false, true));
    }
    // Minimized, below or fullscreen requests change nothing about where it is stacked.
    let mut odd = mock_client(5, WinType::Dialog, Some(0), State { below: true, fullscreen: true, ..State::default() });
    odd.secure = true;
    assert_eq!(odd.layer(true, true), Layer::Secure);

    let clients: HashMap<Window, Client> = [viewer, prompt, lookalike, dock].into_iter().map(|c| (c.win, c)).collect();
    let view = |focus| FocusView { clients: &clients, focus: Some(focus), desktop: 0, monitors: &monitors };
    let v = view(1);
    assert_eq!(v.game_in_use().map(|g| g.win), Some(1));
    assert!(!v.blocks_focus(2) && !v.blocks_activation(2), "the prompt comes up over the fullscreen window");
    assert!(v.blocks_focus(3) && v.blocks_activation(3), "a lookalike without the verified flag waits");

    // With the prompt focused, a window that focuses itself gives the keyboard straight back.
    assert!(secure_keeps_focus(&clients, Some(2), 1));
    assert!(secure_keeps_focus(&clients, Some(2), 3));
    assert!(!secure_keeps_focus(&clients, Some(2), 2), "the prompt itself");
    assert!(!secure_keeps_focus(&clients, Some(1), 3), "no prompt in use");
    assert!(!secure_keeps_focus(&clients, None, 1));
    let mut hidden = clients;
    hidden.get_mut(&2).unwrap().shown = false;
    assert!(!secure_keeps_focus(&hidden, Some(2), 1), "a prompt that is not shown holds nothing");
}

#[test]
fn new_windows_never_take_the_keyboard_from_a_fullscreen_game_or_against_their_user_time() {
    // F1: a fullscreen game in use blocks every window that is not part of it.
    assert!(!may_take_focus_on_map(true, None, false, None, true));
    assert!(!may_take_focus_on_map(true, Some(500), true, Some(10), true));
    // F2: an explicit 0 always vetoes, also for a dialog of the active window.
    assert!(!may_take_focus_on_map(true, Some(0), true, None, false));
    assert!(!may_take_focus_on_map(true, Some(0), false, None, false));
    // No user time (file choosers): focus as before.
    assert!(may_take_focus_on_map(true, None, false, Some(900), false));
    assert!(may_take_focus_on_map(true, None, true, None, false));
    // EWMH focus stealing prevention: older than what the user did in the focused window.
    assert!(!may_take_focus_on_map(true, Some(100), false, Some(200), false));
    assert!(may_take_focus_on_map(true, Some(200), false, Some(200), false), "same action");
    assert!(may_take_focus_on_map(true, Some(300), false, Some(200), false));
    assert!(may_take_focus_on_map(true, Some(100), true, Some(200), false), "the parent is in use");
    // Server time wraps: 5 ms after the wrap is newer than 10 ms before it.
    assert!(may_take_focus_on_map(true, Some(5), false, Some(u32::MAX - 10), false));
    assert!(!may_take_focus_on_map(false, Some(300), false, None, false), "not eligible");
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    let manage = src.split("// The dialog of the window in use takes the focus even without a user time").nth(1).unwrap();
    assert!(manage[..1600].contains("may_take_focus_on_map(eligible, user_time, parent_active, focused_time, fullscreen_blocks)"));
}

#[test]
fn foreign_popups_give_way_to_a_fullscreen_game() {
    use crate::stack::{popup_layer, Layer};
    assert_eq!(popup_layer(Layer::Popup, true), Layer::Above);
    assert!(Layer::Above < Layer::Fullscreen);
    assert_eq!(popup_layer(Layer::Popup, false), Layer::Popup, "the game's own or no game: on top");
    assert_eq!(popup_layer(Layer::Normal, true), Layer::Normal, "only popups move");
}

#[test]
fn window_memory_skips_helpers_toasts_and_fixed_size_bare_windows() {
    let normal = |state: State| mock_client(1, WinType::Normal, Some(0), state);
    let mut main = normal(State::default());
    assert!(main.memorable(), "a decorated main window");
    main.motif.decorated = false;
    assert!(main.memorable(), "a resizable CSD main window");
    main.hints.min = (480, 176);
    main.hints.max = (480, 176);
    assert!(!main.memorable(), "an undecorated window of fixed size (updater box, Wine popup)");
    assert!(!normal(State { skip_taskbar: true, ..State::default() }).memorable(), "tool window / toast");
    assert!(!normal(State { skip_pager: true, ..State::default() }).memorable(), "splash");
    let mut dlg = normal(State::default());
    dlg.transient_for = Some(9);
    assert!(!dlg.memorable());
    // Size floor: 200 logical px each way.
    assert!(memory::big_enough(Rect::new(0, 0, 400, 400), 400));
    assert!(!memory::big_enough(Rect::new(0, 0, 1, 1), 200));
    assert!(!memory::big_enough(Rect::new(0, 0, 480, 176), 200), "too short");
}

#[test]
fn client_placed_bare_windows_are_never_cascaded() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    assert!(src.contains("if !adopt && !covering && c.memorable() && c.decorated() {"));
}

#[test]
fn gtk_gets_one_workarea_per_monitor() {
    let areas = [Rect::new(0, 0, 1920, 1140), Rect::new(1920, 0, 3840, 2100)];
    assert_eq!(crate::ewmh::gtk_workareas(&areas), vec![0, 0, 1920, 1140, 1920, 0, 3840, 2100]);
    assert!(crate::ewmh::gtk_workareas(&[]).is_empty());
}

#[test]
fn a_menu_that_focuses_itself_does_not_become_the_active_window() {
    use crate::events::focus_owner;
    let managed = |w: Window| w == 10;
    assert_eq!(focus_owner(WinType::Normal, None, managed, 5), Some(5));
    assert_eq!(focus_owner(WinType::Dialog, Some(10), managed, 5), Some(5));
    assert_eq!(focus_owner(WinType::Popup, Some(10), managed, 5), Some(10), "its parent is in use");
    assert_eq!(focus_owner(WinType::Splash, None, managed, 5), None, "the active window stays");
    assert_eq!(focus_owner(WinType::Popup, Some(11), managed, 5), None, "unknown parent");
}

#[test]
fn a_shaped_client_moved_without_resize_sends_no_shape_requests() {
    assert!(!shape_needed(true, false, false, false), "move of a shaped (CSD) window: nothing");
    assert!(shape_needed(true, true, false, false), "resize");
    assert!(shape_needed(true, false, true, false), "decorations changed");
    assert!(shape_needed(true, false, false, true), "forced");
    assert!(shape_needed(false, false, false, false), "rounding check (sends nothing when right)");
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    let body = src.split("pub fn apply_geometry(&mut self, win: Window, force: bool) {").nth(1).unwrap();
    let body = &body[..body.find("\n    }\n").unwrap()];
    assert!(body.contains("if shape_needed(shaped, resized, redecorated, force) {"));
}

#[test]
fn children_of_a_window_being_resized_are_looked_at_once_the_drag_ends() {
    let edges = ResizeEdges::new(false, true, false, true);
    let resize = Drag { began: true, ..Drag::new(7, DragOp::Resize(edges), (0, 0), Rect::default()) };
    let glued = [GluedPartner {
        win: 9,
        origin_outer: Rect::default(),
        min_outer: (1, 1),
        edges: ResizeEdges::new(true, false, false, false),
        was_snapped: true,
    }];
    assert!(user_resizing(Some(&resize), &[], 7));
    assert!(user_resizing(Some(&resize), &glued, 9), "a glued partner resizes too");
    assert!(!user_resizing(Some(&resize), &glued, 8));
    let unstarted = Drag::new(7, DragOp::Resize(edges), (0, 0), Rect::default());
    assert!(!user_resizing(Some(&unstarted), &[], 7), "not past the threshold yet");
    let moving = Drag { began: true, ..Drag::new(7, DragOp::Move, (0, 0), Rect::default()) };
    assert!(!user_resizing(Some(&moving), &[], 7));
    assert!(!user_resizing(None, &[], 7));
    // end_drag looks at the resized window (and its partners) once.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    let end = src.split("pub fn end_drag(&mut self) {").nth(1).unwrap();
    assert!(end[..end.find("\n    }\n").unwrap()].contains("self.recheck.insert(d.win);"));
}

#[test]
fn close_and_focus_clicks_never_wait_on_the_server() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    let close = src.split("pub fn close(&mut self, win: Window) {").nth(1).unwrap();
    let close = &close[..close.find("\n    }\n").unwrap()];
    assert!(close.contains("self.cached_server_time()") && !close.contains("self.server_time()"));
    let mark = src.split("pub fn mark_active(&mut self, win: Option<Window>) {").nth(1).unwrap();
    let mark = &mark[..mark.find("\n    }\n").unwrap()];
    assert!(!mark.contains("update_title") && mark.contains("pending_paints"), "titles repaint after the replay");
    let events = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/events.rs"));
    assert!(
        events.contains("self.paint_pending();\n        self.flush_alpha_shapes(Instant::now());\n        self.sync_shm_idle"),
        "drained before the flush"
    );
}

#[test]
fn client_position_requests_do_not_fight_the_users_drag() {
    let drag = |win, op, began| Drag { began, ..Drag::new(win, op, (0, 0), Rect::default()) };
    assert!(user_moving(Some(&drag(7, DragOp::Move, true)), 7));
    assert!(!user_moving(Some(&drag(7, DragOp::Move, false)), 7), "not yet past the threshold");
    assert!(!user_moving(Some(&drag(7, DragOp::Move, true)), 8));
    assert!(!user_moving(Some(&drag(7, DragOp::Resize(ResizeEdges::new(false, true, false, true)), true)), 7));
    assert!(!user_moving(None, 7));
}

#[test]
fn resize_pacing_coalesces_bursts() {
    let ms = Duration::from_millis;
    let t0 = Instant::now();
    let edges = ResizeEdges::new(false, true, false, true);
    let mut d = Drag::new(1, DragOp::Resize(edges), (0, 0), Rect::default());
    // The first resize goes out at once.
    assert!(d.may_apply(t0));
    d.note_geometry(t0, true);
    assert_eq!(d.wait(t0), None);
    // A burst within 12 ms is held back as one pending resize.
    for step in [1, 4, 8, 11] {
        let now = t0 + ms(step);
        assert!(!d.may_apply(now), "{step} ms");
        d.note_geometry(now, false);
        assert!(d.pending);
    }
    assert_eq!(d.last_apply_at, Some(t0), "nothing sent during the burst");
    assert_eq!(d.wait(t0 + ms(11)), Some(ms(1)));
    assert_eq!(d.wait(t0 + ms(4)), Some(ms(8)));
    // After 12 ms the held-back size is due (what flush_pending_drag sends).
    let t12 = t0 + ms(RESIZE_PACE_MS);
    assert_eq!(d.wait(t12), Some(Duration::ZERO));
    assert!(d.pending && d.may_apply(t12));
    d.note_geometry(t12, true);
    assert!(!d.pending);
    assert_eq!((d.last_apply_at, d.wait(t12)), (Some(t12), None));
}

#[test]
fn move_pace_is_one_per_scanout_4_ms_at_144_hz_and_resize_pace_stays_12_ms() {
    assert_eq!(MOVE_PACE_MAX, Duration::from_millis(4));
    assert_eq!(move_pace_for(Duration::from_micros(6_944)), Duration::from_millis(4), "144 Hz: 4 ms");
    assert_eq!(move_pace_for(Duration::from_nanos(6_944_444)), Duration::from_millis(4));
    assert_eq!(move_pace_for(Duration::from_nanos(6_250_000)), Duration::from_millis(4), "160 Hz: 4 ms");
    assert_eq!(move_pace_for(Duration::from_nanos(16_666_667)), Duration::from_millis(4), "60 Hz: 4 ms");
    assert_eq!(move_pace_for(Duration::from_nanos(976_563)), Duration::from_nanos(976_563), "1024 Hz");
    assert_eq!(move_pace_for(Duration::from_nanos(250_000)), Duration::from_nanos(250_000), "4000 Hz");
    assert_eq!(move_pace_for(Duration::from_nanos(50_000)), MOVE_PACE_MIN);
    assert_eq!(MOVE_PACE_MIN, Duration::from_micros(125));
    assert_eq!(RESIZE_PACE, Duration::from_millis(12));
    let edges = ResizeEdges::new(false, true, false, true);
    assert_eq!(Drag::new(1, DragOp::Move, (0, 0), Rect::default()).pace(), MOVE_PACE_MAX);
    assert_eq!(Drag::new(1, DragOp::Resize(edges), (0, 0), Rect::default()).pace(), RESIZE_PACE);
}

#[test]
fn first_move_past_the_threshold_goes_out_at_once() {
    let t0 = Instant::now();
    let m = Drag::new(1, DragOp::Move, (0, 0), Rect::default());
    assert_eq!(m.last_apply_at, None);
    assert!(m.may_apply(t0), "0 ms: no wait on the first pixel");
    assert_eq!(m.wait(t0), None, "nothing held back, the loop does not wake early");
}

#[test]
fn an_8000_hz_burst_of_moves_is_paced_at_4_ms() {
    let t0 = Instant::now();
    let mut m = Drag::new(1, DragOp::Move, (0, 0), Rect::default());
    // One second of an 8000 Hz mouse: a motion every 125 µs.
    let mut sent = 0;
    for i in 0..8000u64 {
        let now = t0 + Duration::from_micros(i * 125);
        let apply = m.may_apply(now);
        sent += usize::from(apply);
        m.note_geometry(now, apply);
    }
    // 250 Hz instead of 8000: 32x fewer configures (4000 Hz: 16x).
    assert_eq!(sent, 250);
    // The last motion (at 999.875 ms) is held back and wakes the loop within the pace.
    assert!(m.pending);
    let last = t0 + Duration::from_micros(7999 * 125);
    let wait = m.wait(last).expect("held back");
    assert!(wait <= MOVE_PACE_MAX, "{wait:?}");
    // At the due time the held-back position goes out (flush_pending_drag).
    let due = m.last_apply_at.unwrap() + MOVE_PACE_MAX;
    assert_eq!(m.wait(due), Some(Duration::ZERO));
    assert!(m.may_apply(due));
    m.note_geometry(due, true);
    assert_eq!((m.pending, m.wait(due)), (false, None));
}

#[test]
fn an_8000_hz_burst_of_moves_is_paced_per_scanout_at_1024_hz() {
    let t0 = Instant::now();
    let mut m = Drag::new(1, DragOp::Move, (0, 0), Rect::default());
    m.move_pace = move_pace_for(Duration::from_nanos(976_563));
    let mut sent = 0;
    for i in 0..8000u64 {
        let now = t0 + Duration::from_micros(i * 125);
        let apply = m.may_apply(now);
        sent += usize::from(apply);
        m.note_geometry(now, apply);
    }
    // One move per scanout although the samples (125 us) never line up with it (976.6 us).
    assert!((1023..=1025).contains(&sent), "{sent}");
    // After a pause the grid restarts: the next move goes out at once, the one after a pace later.
    let later = t0 + Duration::from_secs(3);
    assert!(m.may_apply(later));
    m.note_geometry(later, true);
    assert_eq!(m.last_apply_at, Some(later));
    assert!(!m.may_apply(later + Duration::from_micros(500)), "never two moves back to back");
}

#[test]
fn a_4000_hz_burst_inside_the_pace_holds_back_only_the_newest_move() {
    let t0 = Instant::now();
    let mut m = Drag::new(1, DragOp::Move, (0, 0), Rect::default());
    m.note_geometry(t0, true);
    for us in [250, 500, 750, 1000, 2000, 3750] {
        let now = t0 + Duration::from_micros(us);
        assert!(!m.may_apply(now), "{us} µs");
        m.note_geometry(now, false);
    }
    assert_eq!(m.last_apply_at, Some(t0));
    assert_eq!(m.wait(t0 + Duration::from_micros(250)), Some(Duration::from_micros(3750)));
    assert_eq!(m.wait(t0 + Duration::from_micros(3750)), Some(Duration::from_micros(250)), "exact, never early");
    assert!(m.may_apply(t0 + MOVE_PACE_MAX));
}

#[test]
fn main_loop_sleeps_no_longer_than_the_held_back_drag() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    assert!(src.contains("wm.next_drag_wait()"), "poll timeout follows the drag pace");
    assert!(src.contains("wm.flush_pending_drag()"), "held-back geometry goes out after the events");
    let body = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    let body = body.split("pub fn flush_pending_drag(&mut self) {").nth(1).unwrap();
    let body = &body[..body.find("\n    }\n").unwrap()];
    assert!(body.contains("d.pending && d.may_apply(now)") && body.contains("self.apply_geometry(d.win, false)"));
}

#[test]
fn flush_pending_drag_flushes_the_held_back_geometry_at_once() {
    // The paced move fires from the poll timeout after drain_events has already flushed, so
    // without its own flush the ConfigureWindow waits in the write buffer for the next event.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    for f in ["pub fn flush_pending_drag(&mut self) {", "pub fn commit_pending_drag(&mut self) {"] {
        let body = src.split(f).nth(1).unwrap();
        let body = &body[..body.find("\n    }\n").unwrap()];
        let apply = body.find("self.apply_geometry(d.win, false)").expect(f);
        let flush = body.find("self.x.conn.flush()").unwrap_or_else(|| panic!("{f} never flushes"));
        assert!(apply < flush, "{f} flushes after applying the geometry");
    }
}

#[test]
fn end_drag_always_commits_a_held_back_move_or_resize() {
    // end_drag sends `float` whenever a geometry is pending, whatever the pace says.
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    let body = src.split("pub fn end_drag(&mut self) {").nth(1).unwrap();
    let body = &body[..body.find("\n    }\n").unwrap()];
    let flush = body.find("d.pending").expect("end_drag checks the pending geometry");
    let apply = body.find("self.apply_geometry(d.win, false)").expect("end_drag applies it");
    let take = body.find("self.drag.take()").unwrap();
    assert!(flush < apply && apply < take, "the geometry goes out before the drag ends");
    // The release itself goes through drag_motion (paced) and then end_drag (unpaced).
    let events = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/events.rs"));
    let release = events.split("fn on_release(").nth(1).unwrap();
    let release = &release[..release.find("return;").unwrap()];
    assert!(release.find("self.drag_motion(").unwrap() < release.find("self.finish_drag(").unwrap());
    let t0 = Instant::now();
    for op in [DragOp::Move, DragOp::Resize(ResizeEdges::new(true, false, true, false))] {
        let mut d = Drag::new(1, op, (0, 0), Rect::default());
        d.note_geometry(t0, true);
        d.note_geometry(t0 + Duration::from_millis(2), false);
        assert!(d.pending && !d.may_apply(t0 + Duration::from_millis(2)), "{op:?} held back by the pace");
    }
}

#[test]
fn a_dragged_move_skips_the_per_tick_round_trips() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    let body = src.split("pub fn apply_geometry(&mut self, win: Window, force: bool) {").nth(1).unwrap();
    let body = &body[..body.find("\n    }\n").unwrap()];
    // No redirect re-check (query_tree + 2 replies per child) on each move tick.
    assert!(body.contains("(resized || !user_moving(self.drag.as_ref(), win))"));
    assert!(body.contains("c.redirect.as_mut().filter(|_| resized)"));
    for sync in [".reply()", "query_pointer", "get_geometry", "get_property", "current_theme"] {
        assert!(!body.contains(sync), "{sync} in apply_geometry");
    }
    let motion = src.split("pub fn drag_motion(&mut self, x: i32, y: i32, mods: u16) {").nth(1).unwrap();
    let motion = &motion[..motion.find("\n    }\n").unwrap()];
    for slow in ["collect()", ".reply()", "current_theme", "Vec::new"] {
        assert!(!motion.contains(slow), "{slow} in drag_motion");
    }
}

fn dialog_for(win: Window, parent: Window) -> Client {
    let mut d = mock_client(win, WinType::Dialog, Some(0), State::default());
    d.transient_for = Some(parent);
    d
}

fn stack_of(clients: &HashMap<Window, Client>, raised: &[Window], monitors: &[Rect]) -> Vec<Window> {
    let items: Vec<crate::stack::Item> = raised
        .iter()
        .map(|w| &clients[w])
        .map(|c| crate::stack::Item {
            win: c.win,
            layer: c.layer(is_borderless_fullscreen_on(c, monitors), true),
            parent: c.transient_for,
        })
        .collect();
    crate::stack::order(&items)
}

#[test]
fn file_dialog_stacks_directly_above_its_maximized_active_browser() {
    let monitors = [Rect::new(0, 0, 3840, 2160)];
    let mut browser = mock_client(1, WinType::Normal, Some(0), State::default());
    (browser.state.max_h, browser.state.max_v) = (true, true);
    let other = mock_client(2, WinType::Normal, Some(0), State::default());
    let clients = HashMap::from([(1, browser), (2, other), (3, dialog_for(3, 1))]);
    // Dialog mapped first, then the browser raised by a click: the dialog still rides on top.
    assert_eq!(stack_of(&clients, &[3, 2, 1], &monitors), [2, 1, 3]);
    assert_eq!(stack_of(&clients, &[1, 3, 2], &monitors), [1, 3, 2]);
    assert_eq!(transient_ancestors(&clients, 3), [1]);
    assert!(hidden_ancestors(&clients, 3).is_empty());
}

#[test]
fn dialog_over_fullscreen_parent_is_lifted_with_it() {
    let monitors = [Rect::new(0, 0, 3840, 2160)];
    let mut game = mock_client(1, WinType::Normal, Some(0), State::default());
    game.state.fullscreen = true;
    let dock = mock_client(2, WinType::Dock, None, State::default());
    let clients = HashMap::from([(1, game), (2, dock), (3, dialog_for(3, 1))]);
    assert_eq!(stack_of(&clients, &[3, 1, 2], &monitors), [2, 1, 3]);
}

#[test]
fn dialog_with_missing_or_unmanaged_parent_maps_on_top_of_the_current_desktop() {
    let monitors = [Rect::new(0, 0, 3840, 2160)];
    let browser = mock_client(1, WinType::Normal, Some(0), State::default());
    // WM_TRANSIENT_FOR names a window the WM does not know (gone, unmapped leader, other screen).
    let orphan = dialog_for(9, 0x0bad_f00d);
    let clients = HashMap::from([(1, browser), (9, orphan)]);
    assert!(transient_ancestors(&clients, 9).is_empty());
    assert!(hidden_ancestors(&clients, 9).is_empty());
    // Raised last by manage(): top of the normal layer, not lost below the browser.
    assert_eq!(stack_of(&clients, &[1, 9], &monitors), [1, 9]);
    assert!(clients[&9].on_desktop(0));
    // Cycles are cut, never followed forever.
    let mut a = dialog_for(20, 21);
    a.state.hidden = true;
    let cyc = HashMap::from([(20, a), (21, dialog_for(21, 20))]);
    assert_eq!(transient_ancestors(&cyc, 21), [20]);
    assert_eq!(hidden_ancestors(&cyc, 21), [20]);
}

#[test]
fn dialog_of_a_minimized_window_brings_its_parent_chain_back() {
    let mut browser = mock_client(1, WinType::Normal, Some(0), State::default());
    browser.state.hidden = true;
    let mut settings = dialog_for(2, 1);
    settings.state.hidden = true;
    let clients = HashMap::from([(1, browser), (2, settings), (3, dialog_for(3, 2))]);
    assert_eq!(transient_ancestors(&clients, 3), [2, 1]);
    assert_eq!(hidden_ancestors(&clients, 3), [2, 1]);
}

#[test]
fn only_a_shown_never_drawn_window_moving_on_screen_is_blanked() {
    let mut c = mock_client(1, WinType::Normal, Some(0), State::default());
    (c.shown, c.client_mapped, c.unpainted) = (true, true, 7);
    let (titled, bare) = ((2, 62), (0, 0));
    assert!(stale_pixels_would_move(&c, titled, bare), "losing the title bar moves it up 62 px");
    assert!(!stale_pixels_would_move(&c, bare, bare), "a resize in place copies nothing wrong");
    let drawn = Client { unpainted: x11rb::NONE, ..mock_client(1, WinType::Normal, Some(0), State::default()) };
    assert!(!stale_pixels_would_move(&Client { shown: true, client_mapped: true, ..drawn }, titled, bare));
    c.shown = false;
    assert!(!stale_pixels_would_move(&c, titled, bare), "nothing on screen while the frame is unmapped");
}

#[test]
fn resize_sync_wait_gates_bursts_until_ack_or_40ms_timeout_fallback() {
    let ms = Duration::from_millis;
    let t0 = Instant::now();
    let edges = ResizeEdges::new(false, true, false, true);
    let mut d = Drag::new(7, DragOp::Resize(edges), (0, 0), Rect::default());

    // Step 1 applies immediately and arms an extended SyncWait.
    assert!(d.may_apply(t0));
    d.sync_wait = Some(SyncWait { win: 7, target: 240, extended: true, sent_at: t0 });
    d.note_geometry(t0, true);

    // At 16 ms (> RESIZE_PACE_MS = 12 ms), configure must STILL wait while SyncWait is unacked!
    let t16 = t0 + ms(16);
    assert!(!d.may_apply(t16), "held back for pending _NET_WM_SYNC_REQUEST ack");
    d.note_geometry(t16, false);
    assert!(d.pending);
    assert_eq!(d.wait(t16), Some(ms(24)), "main loop sleeps until the 40 ms sync timeout, not 12 ms");

    // Odd/in-flight or wrong-window counter notifications never prematurely release the gate.
    let sw = d.sync_wait.unwrap();
    assert!(!sw.satisfied_by(99, 240));
    assert!(!sw.satisfied_by(7, 239));
    assert!(!sw.satisfied_by(7, 241), "odd extended counter means still painting");
    assert!(sw.satisfied_by(7, 240), "even target completes extended frame");

    // Case A: client ack arrives at 18 ms -> immediately unblocked since >= 12 ms pace.
    let t18 = t0 + ms(18);
    d.sync_wait = None;
    assert!(d.may_apply(t18));
    d.note_geometry(t18, true);
    assert!(!d.pending);

    // Case B: fast client ack at 4 ms -> sync clears, pace still holds until 12 ms.
    let t20 = t0 + ms(20);
    d.sync_wait = Some(SyncWait { win: 7, target: 480, extended: true, sent_at: t20 });
    d.note_geometry(t20, true);
    d.sync_wait = None;
    assert!(!d.may_apply(t20 + ms(4)), "pace still caps fast client above 83 Hz");
    d.note_geometry(t20 + ms(4), false);
    assert_eq!(d.wait(t20 + ms(4)), Some(ms(8)));
    assert!(d.may_apply(t20 + ms(RESIZE_PACE_MS)));
    d.note_geometry(t20 + ms(RESIZE_PACE_MS), true);

    // Case C: stalled client never acks -> 40 ms timeout fallback guarantees resize never hangs.
    let t40_start = t0 + ms(40);
    d.sync_wait = Some(SyncWait { win: 7, target: 720, extended: true, sent_at: t40_start });
    d.note_geometry(t40_start, true);
    assert!(!d.may_apply(t40_start + ms(39)));
    d.note_geometry(t40_start + ms(39), false);
    assert_eq!(d.wait(t40_start + ms(39)), Some(ms(1)));
    assert_eq!(RESIZE_SYNC_TIMEOUT_MS, 40);
    assert!(d.may_apply(t40_start + ms(RESIZE_SYNC_TIMEOUT_MS)), "timeout releases stalled resize");
}

#[test]
fn frame_creation_uses_north_west_gravity_and_none_background() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/wm.rs"));
    let body = src.split("fn frame_client(").nth(1).unwrap();
    let body = &body[..body.find("\n    }\n").unwrap()];
    assert!(body.contains(".background_pixmap(BackPixmap::NONE)"), "frame never clears to black");
    assert!(body.contains(".bit_gravity(Gravity::NORTH_WEST)"), "frame keeps pixels pinned on resize");

    let apply_body = src.split("pub fn apply_geometry(&mut self, win: Window, force: bool) {").nth(1).unwrap();
    let apply_body = &apply_body[..apply_body.find("\n    }\n").unwrap()];
    assert!(apply_body.contains("!user_resizing"), "no per-tick child query_tree round trips during resize");
}

#[test]
fn resize_pace_tracks_160_hz_refresh_and_borderless_fullscreen_has_no_grip() {
    let edges = ResizeEdges::new(false, true, false, true);
    let t0 = Instant::now();
    let mut d = Drag::new(1, DragOp::Resize(edges), (0, 0), Rect::default());
    d.resize_pace = resize_pace_for(Duration::from_micros(6_250));
    assert_eq!(d.pace(), Duration::from_micros(6_250));
    assert_eq!(resize_pace_for(Duration::from_micros(10)), MOVE_PACE_MIN, "floored");
    assert_eq!(resize_pace_for(Duration::ZERO), MOVE_PACE_MIN);
    assert_eq!(resize_pace_for(Duration::from_millis(16)), Duration::from_millis(16), "no ceiling");
    d.note_geometry(t0, true);
    assert!(!d.may_apply(t0 + Duration::from_micros(6_000)));
    d.note_geometry(t0 + Duration::from_micros(6_000), false);
    assert_eq!(d.wait(t0 + Duration::from_micros(6_000)), Some(Duration::from_micros(250)));
    assert!(d.may_apply(t0 + Duration::from_micros(6_250)));

    let monitors = [Rect::new(0, 0, 3840, 2160), Rect::new(3840, 0, 1920, 1080)];
    let borderless = windowed_borderless_game(10, monitors[0]);
    assert!(wants_grip(&borderless));
    assert!(!wants_grip_on(&borderless, &monitors), "borderless-fullscreen must never bleed grip onto neighbor monitor");
    let smaller = windowed_borderless_game(11, Rect::new(100, 100, 1600, 900));
    assert!(wants_grip_on(&smaller, &monitors));

    assert_eq!(effective_physics_mode(PhysicsMode::Elastic, true), PhysicsMode::Off);
    assert_eq!(effective_physics_mode(PhysicsMode::Springs, true), PhysicsMode::Off);
    assert_eq!(effective_physics_mode(PhysicsMode::Elastic, false), PhysicsMode::Elastic);

    let area = Rect::new(0, 0, 1920, 1080);
    assert_eq!(motion_bounds_for(PhysicsMode::Springs, false, Rect::new(100, 100, 800, 600), area), None);
    assert_eq!(motion_bounds_for(PhysicsMode::Springs, true, Rect::new(100, 100, 800, 600), area), Some(area));
    assert_eq!(motion_bounds_for(PhysicsMode::Elastic, false, Rect::new(100, 100, 800, 600), area), Some(area));
    assert_eq!(motion_bounds_for(PhysicsMode::Elastic, false, Rect::new(2200, 100, 800, 600), area), None);
    assert_eq!(motion_bounds_for(PhysicsMode::Elastic, true, Rect::new(2200, 100, 800, 600), area), None);

    assert!(should_block_activate(2, true, false), "never switch focus mid-drag");
    assert!(should_block_activate(1, false, true), "background app blocked over fullscreen");
    assert!(!should_block_activate(2, false, true), "pager/switcher allowed over fullscreen");
    assert!(!should_block_activate(1, false, false), "descendant / fullscreen self / idle allowed");
}

#[test]
fn shell_popup_binary_allowlist_requires_thanksos_prefix_in_production() {
    assert!(is_trusted_shell_binary_name("thanksos-startmenu", false));
    assert!(is_trusted_shell_binary_name("thanksos-shell-bin", false));
    assert!(is_trusted_shell_binary_name("thanksos-taskbar (deleted)", false));
    assert!(!is_trusted_shell_binary_name("chromium", false));
    assert!(!is_trusted_shell_binary_name("integration_wm-abc123", false));
    assert!(is_trusted_shell_binary_name("integration_wm-abc123", true));
}

#[test]
fn sync_a11y_config_updates_color_vision_filter_live() {
    use thanksos_common_rs::a11y::{
        active_color_filter, set_color_filter, A11yConfig, ColorVisionMode,
    };
    let prev = active_color_filter();
    let mut cfg = A11yConfig {
        reduce_motion: true,
        color_vision_mode: ColorVisionMode::Deuteranopia,
        color_vision_strength: 80,
        ..A11yConfig::default()
    };
    assert!(sync_a11y_config(&cfg));
    assert_eq!(active_color_filter(), Some((ColorVisionMode::Deuteranopia, 80)));

    cfg.reduce_motion = false;
    cfg.color_vision_mode = ColorVisionMode::Off;
    assert!(!sync_a11y_config(&cfg));
    assert_eq!(active_color_filter(), None);

    match prev {
        Some((mode, strength)) => set_color_filter(mode, strength),
        None => set_color_filter(ColorVisionMode::Off, 0),
    }
}

#[test]
fn minimize_all_filters_shell_popups_other_desktops_and_non_minimizable_and_restores_stack() {
    let mut non_min = mock_client(5, WinType::Normal, Some(0), State::default());
    non_min.motif.minimize = false;
    let mut already_min = mock_client(6, WinType::Normal, Some(0), State::default());
    already_min.state.hidden = true;
    already_min.shown = false;

    let mut clients = HashMap::from([
        (1, mock_client(1, WinType::Desktop, None, State::default())),
        (2, mock_client(2, WinType::Dock, None, State::default())),
        (3, mock_client(3, WinType::Normal, Some(0), State::default())),
        (4, mock_client(4, WinType::Normal, Some(0), State::default())),
        (5, non_min),
        (6, already_min),
        (7, mock_client(7, WinType::Popup, Some(0), State::default())),
        (8, mock_client(8, WinType::Normal, Some(1), State::default())),
    ]);
    let order = vec![1, 2, 3, 4, 5, 6, 7, 8];

    // Super+M picks only visible, minimizable normal windows on desktop 0, bottom-to-top.
    let targets = minimize_all_targets(&clients, &order, 0);
    assert_eq!(targets, vec![3, 4]);

    // Simulate minimizing those targets.
    for &w in &targets {
        let c = clients.get_mut(&w).unwrap();
        c.state.hidden = true;
        c.shown = false;
    }
    // Pressing Super+M again when nothing is visible returns empty (caller keeps recorded stack).
    assert!(minimize_all_targets(&clients, &order, 0).is_empty());

    // Super+Shift+M restores the exact recorded stack in bottom-to-top order (not window 6
    // which was already minimized before Super+M!).
    let to_restore = restore_minimized_all_targets(&clients, &order, 0, &targets);
    assert_eq!(to_restore, vec![3, 4]);

    let mut raised = vec![1, 2, 6, 3, 5, 4];
    raise_windows_in_order(&mut raised, &to_restore);
    assert_eq!(raised, vec![1, 2, 6, 5, 3, 4], "stacking order [3, 4] preserved on top");

    // When stack is empty or stale (e.g. windows 3 and 4 already closed/restored), fallback
    // restores remaining iconified normal windows on desktop 0 (window 6).
    for &w in &to_restore {
        let c = clients.get_mut(&w).unwrap();
        c.state.hidden = false;
        c.shown = true;
    }
    assert_eq!(restore_minimized_all_targets(&clients, &order, 0, &targets), vec![6]);
    assert_eq!(restore_minimized_all_targets(&clients, &order, 0, &[]), vec![6]);
}

#[test]
fn minimize_others_toggle_minimizes_and_restores_behind_active_preserving_dialogs() {
    let mut clients = HashMap::from([
        (1, mock_client(1, WinType::Dock, None, State::default())),
        (10, mock_client(10, WinType::Normal, Some(0), State::default())),
        (20, mock_client(20, WinType::Normal, Some(0), State::default())),
        (30, mock_client(30, WinType::Normal, Some(0), State::default())),
        (31, dialog_for(31, 30)),
        (40, mock_client(40, WinType::Normal, Some(1), State::default())),
    ]);
    let order = vec![1, 10, 20, 30, 31, 40];

    // Active = 30: minimizes 10 and 20, keeping dock (1), active (30), its dialog (31), and desktop 1 (40).
    let first = plan_minimize_others_toggle(&clients, &order, 0, 30, None);
    assert_eq!(first, MinimizeOthersDecision::Minimize(vec![10, 20]));
    let remembered = (30, vec![10, 20]);
    for &w in &[10, 20] {
        let c = clients.get_mut(&w).unwrap();
        c.state.hidden = true;
        c.shown = false;
    }

    // Pressing Super+Home again with active = 30 restores [10, 20] behind 30.
    let second = plan_minimize_others_toggle(&clients, &order, 0, 30, Some(&remembered));
    assert_eq!(second, MinimizeOthersDecision::Restore(vec![10, 20]));

    // Splicing [10, 20] below 30 keeps 30 (and its dialog 31) on top.
    let mut raised = vec![1, 10, 20, 30, 31];
    splice_windows_below(&mut raised, 30, &[10, 20]);
    assert_eq!(raised, vec![1, 10, 20, 30, 31]);

    let mut reordered = vec![1, 30, 31, 20, 10];
    splice_windows_below(&mut reordered, 30, &[10, 20]);
    assert_eq!(reordered, vec![1, 10, 20, 30, 31], "restored windows sit behind active in original order");

    // If a different window is active, remembered list for 30 is not restored.
    let mut alt = mock_client(50, WinType::Normal, Some(0), State::default());
    alt.shown = true;
    clients.insert(50, alt);
    // Now 30 is still visible, so Super+Home on 50 minimizes 30 (and 31) instead of restoring 30's list.
    let order2 = vec![1, 10, 20, 30, 31, 50];
    assert_eq!(
        plan_minimize_others_toggle(&clients, &order2, 0, 50, Some(&remembered)),
        MinimizeOthersDecision::Minimize(vec![30, 31])
    );
}

#[test]
fn super_pause_and_super_print_resolve_companion_commands() {
    use std::ffi::OsString;
    let about = system_about_argv(Some("thanksos-settings --page about"), None, None).unwrap();
    assert_eq!(
        about,
        vec![OsString::from("thanksos-settings"), OsString::from("--page"), OsString::from("about")]
    );
    let shot = quick_screenshot_argv(Some("thanksos-snip --quick-save"), None, None).unwrap();
    assert_eq!(shot, vec![OsString::from("thanksos-snip"), OsString::from("--quick-save")]);
}

#[test]
fn modern_corner_phase_gates_classic_drag_settled_and_fullscreen_suspend() {
    // Classic 0 px -> None (strict 90° square, zero overhead).
    assert_eq!(desired_corner_phase_for(UiStyle::Classic, 0, false, false), CornerPhase::None);
    // Classic explicit corner_radius -> ClassicShape.
    assert_eq!(desired_corner_phase_for(UiStyle::Classic, 16, false, false), CornerPhase::ClassicShape);
    // Modern floating settled -> silky 8-bit AA.
    assert_eq!(desired_corner_phase_for(UiStyle::Modern, 20, false, false), CornerPhase::ModernSettledAa);
    // Modern active drag / resize / glide -> fast 144 Hz zero-trail XShape.
    assert_eq!(desired_corner_phase_for(UiStyle::Modern, 20, false, true), CornerPhase::ModernDragShape);
    // Drag ends -> settles back to ModernSettledAa.
    assert_eq!(desired_corner_phase_for(UiStyle::Modern, 20, false, false), CornerPhase::ModernSettledAa);
    // Maximized / fullscreen / undecorated (r == 0) -> None.
    assert_eq!(desired_corner_phase_for(UiStyle::Modern, 0, false, false), CornerPhase::None);
    // Fullscreen game active (fullscreen_suspend == true) -> cleared immediately (0.00 ns tax).
    assert_eq!(desired_corner_phase_for(UiStyle::Modern, 20, true, false), CornerPhase::None);
    assert_eq!(desired_corner_phase_for(UiStyle::Modern, 20, true, true), CornerPhase::None);
}

#[test]
fn corner_radius_scales_cleanly_across_hidpi_and_clamps_on_small_windows() {
    let conf_default = WmConfig::default();
    let look_unset = FrameLook::default();

    // Unset look + default conf: Modern = 10.0 lpx, Classic = 0.0 lpx.
    assert_eq!(Wm::resolve_corner_radius_lpx(UiStyle::Modern, &look_unset, &conf_default), 10.0);
    assert_eq!(Wm::resolve_corner_radius_lpx(UiStyle::Classic, &look_unset, &conf_default), 0.0);

    // Explicit 0.0 in wm/config.json gives razor-sharp 0.0 even in Modern mode.
    let conf_sharp = WmConfig {
        corner_radius_lpx: 0.0,
        ..Default::default()
    };
    assert_eq!(Wm::resolve_corner_radius_lpx(UiStyle::Modern, &look_unset, &conf_sharp), 0.0);

    // Explicit 12.0 & 24.0 scale proportionally across 100%, 150%, 200% HiDPI.
    for &(lpx, scale) in &[(0.0f32, 2.0f32), (12.0, 1.0), (12.0, 1.5), (12.0, 2.0), (24.0, 2.0)] {
        let conf = WmConfig {
            corner_radius_lpx: lpx,
            ..Default::default()
        };
        let eff = Wm::resolve_corner_radius_lpx(UiStyle::Modern, &look_unset, &conf);
        let m = Metrics::new(scale, 31).with_look_f(crate::frame::ButtonSide::Right, eff);
        let e = m.extents(true, false);
        let r_csd = m.corner_radius_for_f((1600, 1200), Extents::NONE, true);
        assert!((r_csd - lpx * scale).abs() < 0.01, "lpx={lpx} scale={scale}: got {r_csd}");
        // Floating SSD clamps safely to titlebar height for G² patch safety.
        let mut r_ssd = m.corner_radius_for_f((1600, 1200), e, true);
        if r_ssd > 0.0 {
            let max_patch = (1200 / 2).min(e.top);
            r_ssd = frame::clamp_g2_radius_for_patch_f(r_ssd, max_patch);
            assert!(frame::g2_corner_patch_side_f(r_ssd) <= max_patch);
        } else {
            assert_eq!(lpx, 0.0);
        }
        // Maximized / snapped windows always stay square (0.0).
        assert_eq!(m.corner_radius_for_f((1600, 1200), e, false), 0.0);
        assert_eq!(m.corner_radius_for_f((1600, 1200), m.extents(true, true), true), 0.0);
    }
}
