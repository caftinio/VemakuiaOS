// Tests moved from src/flyout.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::render_classic::HitCursor;
use std::path::PathBuf;

fn sample_classic_hitboxes() -> Vec<HitBox> {
    vec![
        HitBox::new(10, 10, 500, 64, HitAction::LaunchApp("app.desktop".into()), HitCursor::Arrow),
        HitBox::new(10, 74, 500, 64, HitAction::LaunchApp("plain.desktop".into()), HitCursor::Arrow),
        HitBox::new(10, 790, 500, 64, HitAction::ToggleAllPrograms, HitCursor::Arrow),
        HitBox::new(520, 12, 290, 64, HitAction::RightItem("user".into()), HitCursor::Arrow),
        HitBox::new(520, 364, 290, 64, HitAction::RightItem("My PC".into()), HitCursor::Arrow),
        HitBox::new(520, 436, 290, 64, HitAction::ControlPanelMenu, HitCursor::Arrow),
        HitBox::new(520, 500, 290, 64, HitAction::RightItem("Settings".into()), HitCursor::Arrow),
        HitBox::new(522, 812, 170, 58, HitAction::PowerMain, HitCursor::Arrow),
        HitBox::new(692, 812, 42, 58, HitAction::PowerMenu, HitCursor::Arrow),
    ]
}

fn classic_trigger(hb: &HitBox) -> Option<HoverTrigger> {
    match &hb.action {
        HitAction::ToggleAllPrograms => Some(HoverTrigger::ToggleAllPrograms),
        HitAction::ControlPanelMenu => Some(HoverTrigger::Flyout(FlyoutKind::ControlPanel)),
        HitAction::PowerMenu => {
            Some(HoverTrigger::Flyout(FlyoutKind::Power { exclude_main: true }))
        }
        HitAction::LaunchApp(id) if id == "app.desktop" => {
            Some(HoverTrigger::Flyout(FlyoutKind::AppJumpList(id.clone())))
        }
        HitAction::ToggleCategory(c) => {
            Some(HoverTrigger::Flyout(FlyoutKind::AllProgramsFolder(c.clone())))
        }
        _ => None,
    }
}

#[test]
fn test_hover_timer_all_programs_and_arming() {
    let mut hc = HoverController::new();
    let hbs = sample_classic_hitboxes();
    let win_rect = [0, 1000, 814, 980];
    let mut hover_idx = None;
    let mut flyout = None;
    let t0 = Instant::now();

    // Hover over `All Programs` row (local x=100, y=820 -> root x=100, y=1820)
    hc.on_pointer_motion(
        100,
        1820,
        t0,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    assert_eq!(hover_idx, Some(2));
    assert!(hc.poll_timeout_ms(t0).unwrap() <= 16);
    assert_eq!(hc.take_due_op(t0 + Duration::from_millis(30)), None);
    assert_eq!(
        hc.take_due_op(t0 + Duration::from_millis(55)),
        Some(PendingHoverOp::ToggleAllPrograms)
    );

    // Once switched, disarm prevents immediate bounce-back while pointer stays on the row
    hc.disarm_all_programs();
    let t1 = t0 + Duration::from_millis(60);
    hc.on_pointer_motion(
        105,
        1820,
        t1,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    assert_eq!(hc.take_due_op(t1 + Duration::from_millis(100)), None);

    // Leaving row re-arms it so hovering Back later works!
    let t2 = t1 + Duration::from_millis(120);
    hc.on_pointer_motion(
        100,
        1090,
        t2,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    assert!(hc.all_programs_armed);
    let t3 = t2 + Duration::from_millis(10);
    hc.on_pointer_motion(
        100,
        1820,
        t3,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    assert_eq!(
        hc.take_due_op(t3 + Duration::from_millis(55)),
        Some(PendingHoverOp::ToggleAllPrograms)
    );
}

#[test]
fn test_hover_timer_places_control_panel_and_power_flyouts() {
    let mut hc = HoverController::new();
    let hbs = sample_classic_hitboxes();
    let win_rect = [0, 1000, 814, 980];
    let mut hover_idx = None;
    let mut flyout = None;
    let t0 = Instant::now();

    // 1. Control Panel ▸ hover
    hc.on_pointer_motion(
        600,
        1450,
        t0,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    let op = hc.take_due_op(t0 + Duration::from_millis(55));
    assert!(matches!(
        op,
        Some(PendingHoverOp::OpenFlyout {
            kind: FlyoutKind::ControlPanel,
            ..
        })
    ));

    // 2. Power ▸ split arrow hover
    let t1 = t0 + Duration::from_millis(80);
    let t2 = t1 + Duration::from_millis(80);
    hc.on_pointer_motion(
        710,
        1840,
        t2,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    let op3 = hc.take_due_op(t2 + Duration::from_millis(55));
    assert!(matches!(
        op3,
        Some(PendingHoverOp::OpenFlyout {
            kind: FlyoutKind::Power { exclude_main: true },
            ..
        })
    ));
}

#[test]
fn test_diagonal_move_into_flyout_keeps_flyout_alive_and_tracks_row_hover() {
    let mut hc = HoverController::new();
    let hbs = sample_classic_hitboxes();
    let win_rect = [0, 1000, 814, 980];
    let mut hover_idx = Some(5);
    let items = build_control_panel_flyout(&sample_control_panel_entries());
    let mut no_eng = None;
    let open = layout_flyout(
        FlyoutKind::ControlPanel,
        items,
        [520, 1436, 290, 64],
        win_rect,
        3840,
        2160,
        2.0,
        12,
        24,
        &mut no_eng,
    );
    // Must be flush to right edge of Start Menu (x = 814) and clamped inside 3840x2160!
    assert_eq!(open.rect[0], 814);
    assert!(open.rect[1] + open.rect[3] <= 2160);
    let fly_rx = open.rect[0] + 40;
    let fly_ry = open.rect[1] + open.item_rects[2][1] + 10;
    let mut flyout = Some(open);

    let t0 = Instant::now();
    // Diagonal sweep briefly crosses "Settings" row on main menu (15 ms < 50 ms hover_ms)
    hc.on_pointer_motion(
        780,
        1520,
        t0,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    assert!(matches!(
        hc.pending.as_ref().map(|p| &p.op),
        Some(PendingHoverOp::CloseFlyout)
    ));

    // 15 ms later pointer arrives inside the flyout -> CloseFlyout cancelled, row 2 hovered!
    let t1 = t0 + Duration::from_millis(15);
    let eff = hc.on_pointer_motion(
        fly_rx,
        fly_ry,
        t1,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    assert!(hc.pending.is_none(), "entering flyout must cancel CloseFlyout");
    assert!(eff.repaint_flyout);
    assert_eq!(flyout.as_ref().unwrap().hovered_idx, Some(2));
    assert_eq!(hc.take_due_op(t1 + Duration::from_millis(200)), None);
}

#[test]
fn test_moving_to_non_flyout_row_dismisses_flyout_after_hover_ms() {
    let mut hc = HoverController::new();
    let hbs = sample_classic_hitboxes();
    let win_rect = [0, 1000, 814, 980];
    let mut hover_idx = None;
    let mut no_eng = None;
    let open = layout_flyout(
        FlyoutKind::ControlPanel,
        build_control_panel_flyout(&crate::catalog::load_control_panel()),
        [520, 1436, 290, 64],
        win_rect,
        3840,
        2160,
        2.0,
        12,
        24,
        &mut no_eng,
    );
    let mut flyout = Some(open);
    let t0 = Instant::now();

    // Move onto "Settings" (non-flyout row) and rest for > 50 ms
    hc.on_pointer_motion(
        600,
        1520,
        t0,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    assert_eq!(hc.take_due_op(t0 + Duration::from_millis(20)), None);
    assert_eq!(
        hc.take_due_op(t0 + Duration::from_millis(55)),
        Some(PendingHoverOp::CloseFlyout)
    );
}

#[test]
fn test_flyout_keyboard_navigation_skips_separators() {
    let items = build_power_flyout(Some("shutdown"));
    let mut no_eng = None;
    let mut fly = layout_flyout(
        FlyoutKind::Power { exclude_main: true },
        items,
        [692, 1812, 42, 58],
        [0, 1000, 814, 980],
        3840,
        2160,
        2.0,
        12,
        24,
        &mut no_eng,
    );
    fly.select_first();
    assert_eq!(fly.selected_idx, Some(0)); // Switch user
    assert!(fly.step_selection(true));
    assert_eq!(fly.selected_idx, Some(1)); // Lock
    assert!(fly.step_selection(true));
    assert_eq!(fly.selected_idx, Some(2)); // Sign out
    assert!(fly.step_selection(true));
    // Index 3 is Separator -> must skip directly to index 4 (Restart)!
    assert_eq!(fly.selected_idx, Some(4));
    assert!(fly.step_selection(false));
    assert_eq!(fly.selected_idx, Some(2));
}

#[test]
fn test_app_jump_list_and_all_programs_folder_flyouts() {
    use crate::catalog::{app_has_sub, DesktopAction};
    let apps = vec![
        DesktopApp {
            id: "steam.desktop".into(),
            name: "Steam".into(),
            generic: "Games".into(),
            exec: "/usr/bin/steam %U".into(),
            icon: "steam".into(),
            category: "Games".into(),
            categories: vec!["Game".into()],
            comment: String::new(),
            keywords: String::new(),
            name_en: String::new(),
            search_alt: String::new(),
            path: PathBuf::from("/tmp/steam.desktop"),
            workdir: String::new(),
            terminal: false,
            actions: vec![DesktopAction {
                name: "Friends".into(),
                exec: "steam steam://open/friends".into(),
                icon: String::new(),
            }],
        },
        DesktopApp {
            id: "game1.desktop".into(),
            name: "Space Arena".into(),
            generic: "Game".into(),
            exec: "steam steam://rungameid/12345".into(),
            icon: "applications-games".into(),
            category: "Games".into(),
            categories: vec!["Game".into()],
            comment: String::new(),
            keywords: String::new(),
            name_en: String::new(),
            search_alt: String::new(),
            path: PathBuf::from("/tmp/game1.desktop"),
            workdir: String::new(),
            terminal: false,
            actions: Vec::new(),
        },
    ];
    assert!(app_has_sub(&apps[0], &apps));
    assert!(!app_has_sub(&apps[1], &apps));

    let jl = build_app_jump_list_flyout(&apps[0], &apps);
    // [Space Arena, Separator, Friends]
    assert_eq!(jl.len(), 3);
    assert_eq!(jl[0].label, "Space Arena");
    assert!(jl[1].is_separator);
    assert_eq!(jl[2].label, "Friends");

    let no_order = HashMap::new();
    let games_folder = build_folder_flyout("Games", &apps, &no_order);
    assert_eq!(games_folder.len(), 2);

    let links_folder = build_folder_flyout("ThanksOS Links", &apps, &no_order);
    assert_eq!(links_folder.len(), THANKSOS_OS_LINKS.len());
}

#[test]
fn test_switching_between_flyouts_after_hover_ms() {
    let mut hc = HoverController::new();
    let hbs = sample_classic_hitboxes();
    let win_rect = [0, 1000, 814, 980];
    let mut hover_idx = None;
    let mut no_eng = None;
    let cp_open = layout_flyout(
        FlyoutKind::ControlPanel,
        build_control_panel_flyout(&crate::catalog::load_control_panel()),
        [520, 1436, 290, 64],
        win_rect,
        3840,
        2160,
        2.0,
        12,
        24,
        &mut no_eng,
    );
    let mut flyout = Some(cp_open);
    let t0 = Instant::now();

    // Hover over the Power ▸ split arrow while the Control Panel flyout is open
    hc.on_pointer_motion(
        710,
        1840,
        t0,
        MenuLayout::Classic,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        classic_trigger,
    );
    assert_eq!(hc.take_due_op(t0 + Duration::from_millis(25)), None);
    assert!(matches!(
        hc.take_due_op(t0 + Duration::from_millis(55)),
        Some(PendingHoverOp::OpenFlyout {
            kind: FlyoutKind::Power { exclude_main: true },
            ..
        })
    ));
}

#[test]
fn test_modern_tooltip_hover_timer_and_clear() {
    let mut hc = HoverController::new();
    let hbs = vec![
        HitBox::new(100, 600, 72, 72, HitAction::PowerMenu, HitCursor::Pointer)
            .with_tooltip("Power"),
        HitBox::new(20, 20, 100, 40, HitAction::FocusSearch, HitCursor::Text),
    ];
    let win_rect = [100, 200, 700, 720];
    let mut hover_idx = None;
    let mut flyout = None;
    let t0 = Instant::now();

    hc.on_pointer_motion(
        220,
        820,
        t0,
        MenuLayout::Modern,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        |_| None,
    );
    assert_eq!(hover_idx, Some(0));
    assert!(hc.poll_timeout_ms(t0).unwrap() <= 16);
    assert!(!hc.check_tooltip_due(t0 + Duration::from_millis(100), &hbs));
    assert!(hc.check_tooltip_due(t0 + Duration::from_millis(260), &hbs));
    assert_eq!(
        hc.active_tooltip.as_ref().map(|(i, s)| (*i, s.as_str())),
        Some((0, "Power"))
    );

    // Moving to non-tooltip search box clears active tooltip immediately
    let eff = hc.on_pointer_motion(
        140,
        230,
        t0 + Duration::from_millis(300),
        MenuLayout::Modern,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        |_| None,
    );
    assert!(eff.repaint_main);
    assert!(hc.active_tooltip.is_none());
}

#[test]
fn test_pinned_modern_power_flyout_never_auto_closes_on_motion() {
    let mut hc = HoverController::new();
    let hbs = vec![
        HitBox::new(500, 620, 44, 44, HitAction::PowerMenu, HitCursor::Arrow),
    ];
    let win_rect = [100, 100, 600, 700];
    let mut hover_idx = None;
    let mut no_eng = None;
    let mut open = layout_flyout_styled(
        FlyoutKind::Power { exclude_main: false },
        build_power_flyout(None),
        [600, 700, 44, 64],
        win_rect,
        3840,
        2160,
        2.0,
        12,
        24,
        &mut no_eng,
        true,
    );
    open.pinned = true;
    let mut flyout = Some(open);
    let t0 = Instant::now();

    // Moving pointer across the gap between Power button and Power popup in Modern mode
    // must NEVER schedule CloseFlyout (previously vanished after 50 ms!).
    hc.on_pointer_motion(
        620,
        715,
        t0,
        MenuLayout::Modern,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        |_| None,
    );
    assert_eq!(hc.take_due_op(t0 + Duration::from_millis(500)), None);
    assert!(flyout.is_some());

    // Moving pointer into the popup itself highlights the hovered item cleanly
    let fly_rect = flyout.as_ref().unwrap().rect;
    let eff = hc.on_pointer_motion(
        fly_rect[0] + fly_rect[2] / 2,
        fly_rect[1] + 24,
        t0 + Duration::from_millis(80),
        MenuLayout::Modern,
        50,
        win_rect,
        &hbs,
        &mut hover_idx,
        &mut flyout,
        |_| None,
    );
    assert!(eff.repaint_flyout);
    assert!(flyout.as_ref().unwrap().hovered_idx.is_some());
}

#[test]
fn test_point_in_triangle_is_exact_on_edges_and_degenerate_cases() {
    let (a, b, c) = ((0, 0), (100, -50), (100, 150));
    assert!(point_in_triangle((50, 10), a, b, c));
    assert!(point_in_triangle((99, 140), a, b, c));
    assert!(point_in_triangle(a, a, b, c), "vertex");
    assert!(point_in_triangle((100, 0), a, b, c), "on the near edge");
    assert!(point_in_triangle((50, -25), a, b, c), "on the upper edge");
    assert!(!point_in_triangle((0, 10), a, b, c), "straight below the apex");
    assert!(!point_in_triangle((-1, 0), a, b, c), "behind the apex");
    assert!(!point_in_triangle((101, 0), a, b, c), "past the near edge");
    // Winding order does not matter.
    assert!(point_in_triangle((50, 10), a, c, b));
    // Degenerate: only the segment itself.
    assert!(point_in_triangle((5, 5), (0, 0), (10, 10), (20, 20)));
    assert!(!point_in_triangle((5, 6), (0, 0), (10, 10), (20, 20)));
    // Large root coordinates stay exact (i64 cross products).
    assert!(point_in_triangle((30_000, 1), (0, 0), (32_000, -32_000), (32_000, 32_000)));
    // Safe triangle uses the near edge on either side, padded by 6 px.
    let t = safe_triangle((600, 1460), [814, 1436, 400, 300]);
    assert_eq!(t, [(600, 1460), (814, 1430), (814, 1741)]);
    let t = safe_triangle((900, 500), [400, 450, 300, 200]);
    assert_eq!(t[1].0, 699, "flyout opening to the left: its right edge is near");
}

fn sample_control_panel_entries() -> Vec<crate::catalog::ControlPanelEntry> {
    (0..8)
        .map(|i| crate::catalog::ControlPanelEntry {
            id: format!("cp-{i}.desktop"),
            name: format!("Control Panel Item {i}"),
            icon: "preferences-system".into(),
            cmd: vec!["thanksos-settings".into()],
            keywords: String::new(),
        })
        .collect()
}

fn open_control_panel(win_rect: [i32; 4]) -> OpenFlyout {
    let mut no_eng = None;
    layout_flyout(
        FlyoutKind::ControlPanel,
        build_control_panel_flyout(&sample_control_panel_entries()),
        [520, 1436, 290, 64],
        win_rect,
        3840,
        2160,
        2.0,
        12,
        24,
        &mut no_eng,
    )
}

#[test]
fn test_safe_triangle_keeps_submenu_alive_on_slow_diagonal_glide() {
    let mut hc = HoverController::new();
    let hbs = sample_classic_hitboxes();
    let win_rect = [0, 1000, 814, 980];
    let mut hover_idx = None;
    let open = open_control_panel(win_rect);
    assert_eq!(open.rect[0], 814);
    let target = (open.rect[0] + 40, open.rect[1] + open.item_rects[3][1] + 10);
    let mut flyout = Some(open);
    let t0 = Instant::now();
    let motion = |hc: &mut HoverController, flyout: &mut Option<OpenFlyout>, hover_idx: &mut Option<usize>, x: i32, y: i32, t: Instant| {
        hc.on_pointer_motion(x, y, t, MenuLayout::Classic, 50, win_rect, &hbs, hover_idx, flyout, classic_trigger)
    };
    // Resting on the owning "Control Panel" row anchors the triangle.
    motion(&mut hc, &mut flyout, &mut hover_idx, 600, 1460, t0);
    assert!(hc.pending.is_none());
    assert_eq!(hc.last_root_pos, Some((600, 1460)));
    // Slow glide (40 ms per step, almost one hover_ms each) down-right across the
    // non-flyout "Settings" row towards the flyout: never a close, never a switch.
    let path = [(640, 1490), (680, 1515), (720, 1538), (760, 1552), (800, 1560)];
    let mut t = t0;
    for (i, &(x, y)) in path.iter().enumerate() {
        t += Duration::from_millis(40);
        motion(&mut hc, &mut flyout, &mut hover_idx, x, y, t);
        assert!(hc.pending.is_none(), "step {i} ({x},{y}): glide keeps the flyout alive");
        assert_eq!(hc.take_due_op(t + Duration::from_millis(500)), None);
        assert!(flyout.is_some());
    }
    assert_eq!(hover_idx, Some(6), "the row under the pointer still highlights");
    // Arriving in the flyout hovers its row; nothing is ever due.
    t += Duration::from_millis(40);
    motion(&mut hc, &mut flyout, &mut hover_idx, target.0, target.1, t);
    assert!(hc.pending.is_none());
    assert!(flyout.as_ref().unwrap().hovered_idx.is_some());
    assert_eq!(hc.take_due_op(t + Duration::from_secs(2)), None);
    assert!(hc.safe_anchor.is_none(), "inside the flyout the triangle is done");
}

#[test]
fn test_vertical_move_outside_safe_triangle_switches_or_dismisses_after_hover_ms() {
    let hbs = sample_classic_hitboxes();
    let win_rect = [0, 1000, 814, 980];
    let t0 = Instant::now();

    // Straight down from the owning row onto "Settings": outside the triangle -> close.
    let mut hc = HoverController::new();
    let mut hover_idx = None;
    let mut flyout = Some(open_control_panel(win_rect));
    hc.on_pointer_motion(600, 1460, t0, MenuLayout::Classic, 50, win_rect, &hbs, &mut hover_idx, &mut flyout, classic_trigger);
    let t1 = t0 + Duration::from_millis(30);
    hc.on_pointer_motion(600, 1530, t1, MenuLayout::Classic, 50, win_rect, &hbs, &mut hover_idx, &mut flyout, classic_trigger);
    assert!(!hc.in_safe_triangle((600, 1530), flyout.as_ref().unwrap()));
    assert_eq!(hc.take_due_op(t1 + Duration::from_millis(20)), None, "still within hover_ms");
    assert_eq!(hc.take_due_op(t1 + Duration::from_millis(55)), Some(PendingHoverOp::CloseFlyout));

    // A diagonal glide that turns away (back left, away from the flyout) leaves the triangle.
    let mut hc = HoverController::new();
    let mut hover_idx = None;
    let mut flyout = Some(open_control_panel(win_rect));
    hc.on_pointer_motion(600, 1460, t0, MenuLayout::Classic, 50, win_rect, &hbs, &mut hover_idx, &mut flyout, classic_trigger);
    hc.on_pointer_motion(650, 1510, t1, MenuLayout::Classic, 50, win_rect, &hbs, &mut hover_idx, &mut flyout, classic_trigger);
    assert!(hc.pending.is_none(), "first glide step is inside");
    let t2 = t1 + Duration::from_millis(30);
    hc.on_pointer_motion(560, 1530, t2, MenuLayout::Classic, 50, win_rect, &hbs, &mut hover_idx, &mut flyout, classic_trigger);
    assert_eq!(hc.take_due_op(t2 + Duration::from_millis(55)), Some(PendingHoverOp::CloseFlyout));
}

#[test]
fn test_safe_triangle_never_applies_to_pinned_flyouts() {
    let hbs = sample_classic_hitboxes();
    let win_rect = [0, 1000, 814, 980];
    let mut hc = HoverController::new();
    let mut hover_idx = None;
    let mut open = open_control_panel(win_rect);
    open.pinned = true;
    let mut flyout = Some(open);
    let t0 = Instant::now();
    hc.on_pointer_motion(600, 1460, t0, MenuLayout::Classic, 50, win_rect, &hbs, &mut hover_idx, &mut flyout, classic_trigger);
    assert!(!hc.in_safe_triangle((650, 1505), flyout.as_ref().unwrap()));
    for (i, &(x, y)) in [(650, 1505), (600, 1530), (600, 1600)].iter().enumerate() {
        let t = t0 + Duration::from_millis(30 * (i as u64 + 1));
        hc.on_pointer_motion(x, y, t, MenuLayout::Classic, 50, win_rect, &hbs, &mut hover_idx, &mut flyout, classic_trigger);
        assert_ne!(hc.take_due_op(t + Duration::from_secs(1)), Some(PendingHoverOp::CloseFlyout));
    }
    assert!(flyout.is_some());
    hc.reset();
    assert!(hc.safe_anchor.is_none() && hc.last_root_pos.is_none());
}

#[test]
fn control_panel_flyout_widens_up_to_400_lpx_for_long_ukrainian_labels() {
    let long_items = vec![FlyoutItem::action(
        "Центр мережевих підключень і спільного доступу",
        FlyoutAction::RunControlPanel("net.desktop".into()),
    )
    .with_icon("control-center")];
    let win_rect = [0, 500, 814, 980];
    let mut no_eng = None;
    let fly = layout_flyout(
        FlyoutKind::ControlPanel,
        long_items,
        [400, 700, 320, 64],
        win_rect,
        3840,
        2160,
        1.0,
        13,
        24,
        &mut no_eng,
    );
    assert!(
        fly.col_w > 320 && fly.col_w <= 400,
        "Control Panel flyout col_w should widen past 320 up to 400 lpx: {}",
        fly.col_w
    );
}
