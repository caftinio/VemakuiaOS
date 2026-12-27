// Tests moved from src/ui.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::Mutex;

static LOCALE_LOCK: Mutex<()> = Mutex::new(());

struct LocaleReset(String);
impl Drop for LocaleReset {
    fn drop(&mut self) {
        let _ = i18n::set_active_locale(&self.0);
    }
}

fn fake_supply(root: &Path, name: &str, files: &[(&str, &str)]) {
    let d = root.join(name);
    std::fs::create_dir_all(&d).unwrap();
    for (k, v) in files {
        std::fs::write(d.join(k), format!("{v}\n")).unwrap();
    }
}

#[test]
fn test_detect_form_factor_fake_sysfs() {
    let root = std::env::temp_dir().join(format!("thanksos-power-ff-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let no_dmi = root.join("missing-chassis");
    let dmi = root.join("chassis_type");

    // Desktop with a wireless mouse + keyboard battery (scope = Device) and a mains entry.
    let desk = root.join("desk");
    fake_supply(&desk, "hidpp_battery_0", &[("type", "Battery"), ("scope", "Device")]);
    fake_supply(&desk, "hid-kbd-battery", &[("type", "Battery"), ("scope", "Device")]);
    fake_supply(&desk, "AC", &[("type", "Mains"), ("online", "1")]);
    assert_eq!(detect_form_factor_in(&desk, &no_dmi), FormFactor::Desktop);
    std::fs::write(&dmi, "3\n").unwrap();
    assert_eq!(detect_form_factor_in(&desk, &dmi), FormFactor::Desktop, "chassis 3 = desktop");

    // Laptop with BAT0 (no scope file, or scope = System).
    let lap = root.join("lap");
    fake_supply(&lap, "BAT0", &[("type", "Battery")]);
    assert_eq!(detect_form_factor_in(&lap, &no_dmi), FormFactor::Laptop);
    let lap2 = root.join("lap2");
    fake_supply(&lap2, "BAT1", &[("type", "Battery"), ("scope", "System")]);
    assert_eq!(detect_form_factor_in(&lap2, &no_dmi), FormFactor::Laptop);

    // DMI chassis fallback: no system battery visible, laptop-class chassis.
    for c in LAPTOP_CHASSIS {
        std::fs::write(&dmi, format!("{c}\n")).unwrap();
        assert_eq!(detect_form_factor_in(&desk, &dmi), FormFactor::Laptop, "chassis {c}");
    }
    for c in ["1", "3", "4", "6", "7", "13", "35", "junk"] {
        std::fs::write(&dmi, format!("{c}\n")).unwrap();
        assert_eq!(detect_form_factor_in(&desk, &dmi), FormFactor::Desktop, "chassis {c}");
    }
    // No power_supply folder at all.
    assert_eq!(detect_form_factor_in(&root.join("none"), &no_dmi), FormFactor::Desktop);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_profile_badge_texts() {
    assert_eq!(profile_badge_text(FormFactor::Desktop, false), "Desktop Profile (AC) \u{2014} Auto-detected");
    assert_eq!(profile_badge_text(FormFactor::Desktop, true), "Desktop Profile (AC) \u{2014} Auto-detected");
    assert_eq!(
        profile_badge_text(FormFactor::Laptop, false),
        "Laptop Profile \u{b7} Plugged In (AC) \u{2014} Auto-detected"
    );
    assert_eq!(
        profile_badge_text(FormFactor::Laptop, true),
        "Laptop Profile \u{b7} On Battery \u{2014} Auto-detected (Eco GPU/CPU floors active)"
    );
}

#[test]
fn test_plan_titles_and_descriptions_are_clear() {
    assert_eq!(plan_row_title("balanced"), "Balanced \u{2014} THANKSOS Snappy (recommended)");
    assert_eq!(plan_row_title("power-saver"), "Power saver");
    assert_eq!(plan_row_title("performance"), "High performance");
    assert_eq!(plan_row_title("max-performance"), "Maximum performance (Zero Downclock)");

    for (ff, bat) in [
        (FormFactor::Desktop, false),
        (FormFactor::Laptop, false),
        (FormFactor::Laptop, true),
    ] {
        let d = plan_descriptions(ff, bat);
        let names: Vec<_> = d.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["balanced", "power-saver", "performance", "max-performance"]);
        for (name, desc) in d {
            assert!(desc.contains("CPU"), "{name}: CPU explained");
            assert!(desc.contains("GPU"), "{name}: GPU explained");
            assert!(desc.len() > 80, "{name}: a real sentence");
        }
        let get = |n: &str| d.iter().find(|(k, _)| *k == n).unwrap().1;
        assert!(get("power-saver").contains("405 MHz") && get("power-saver").contains("battery"));
        assert!(get("performance").contains("Adaptive") && get("performance").contains("EPP performance"));
        assert!(get("max-performance").contains("Prefer Maximum Performance"));
        assert!(get("max-performance").contains("Turbo ON"));
        let bal = get("balanced");
        assert!(bal.contains("battery"), "balanced mentions battery");
        if ff == FormFactor::Laptop && bat {
            assert!(bal.starts_with("Battery-friendly smoothness"));
            assert!(bal.contains("balance_power") && bal.contains("plugged in"));
        } else {
            assert!(bal.starts_with("Instant zero-lag desktop"));
            assert!(bal.contains("P3") && bal.contains("45% CPU floor") && bal.contains("fans"));
        }
    }
}

fn drafts(plan: &str) -> (ButtonsDraft, EditDraft) {
    (
        ButtonsDraft {
            button: "ask".into(),
            sleep_button: "nothing".into(),
            button_battery: "ask".into(),
            sleep_button_battery: "nothing".into(),
            lid: "sleep".into(),
            lid_battery: "sleep".into(),
            wakeup_password: true,
        },
        EditDraft {
            plan: plan.into(),
            display_off: 10,
            sleep_after: 30,
            display_off_battery: 5,
            sleep_after_battery: 15,
            display_method: "dpms".into(),
            saver_threshold: 20,
            ac_battery_auto_profile: false,
            hdd_spindown: 20,
            lock_on_idle: true,
        },
    )
}

#[test]
fn advanced_apply_on_inactive_plan_keeps_global_disk_and_lock() {
    // Regression: Power saver active (spindown 10), Advanced settings showing Balanced,
    // Apply wrote Balanced's spindown 20 over the active plan's value.
    assert!(!plan_is_active(Some("power-saver"), "balanced"));
    assert!(plan_is_active(None, "balanced"));
    let (b, e) = drafts("balanced");
    let vals = advanced_global_values(&b, &e, false, false);
    assert!(vals.get("hdd_spindown").is_none());
    assert!(vals.get("lock_on_idle").is_none());
    assert_eq!(vals["button"], json!("ask"));
    assert!(vals.get("lid").is_none());

    let vals = advanced_global_values(&b, &e, true, true);
    assert_eq!(vals["hdd_spindown"], json!(20));
    assert_eq!(vals["lock_on_idle"], json!(true));
    assert_eq!(vals["lid_battery"], json!("sleep"));
}

#[test]
fn advanced_apply_keeps_every_edit_from_one_snapshot() {
    // Regression: Apply / OK saved the timeouts first, which refreshed and reloaded the
    // drafts from disk, so a new hard disk time (and button / password / lid edits) was lost.
    let mut st = AppState::offline(&UiOpts::default());
    st.plans.active = Some("power-saver".into());
    st.edit_draft.plan = "power-saver".into();
    st.edit_draft.hdd_spindown = 45;
    st.edit_draft.display_off = 7;
    st.edit_draft.lock_on_idle = false;
    st.buttons_draft.button = "shutdown".into();
    st.buttons_draft.wakeup_password = false;
    let (timeouts, _other, globals) = st.advanced_payload();
    assert_eq!(timeouts["display_off"], json!(7));
    assert_eq!(globals["hdd_spindown"], json!(45));
    assert_eq!(globals["lock_on_idle"], json!(false));
    assert_eq!(globals["button"], json!("shutdown"));
    assert_eq!(globals["wakeup_password"], json!(false));

    // Same edits on a plan that is not active: its timeouts are saved, the global disk /
    // lock values of the active plan are left alone.
    st.edit_draft.plan = "balanced".into();
    let (timeouts, _other, globals) = st.advanced_payload();
    assert_eq!(timeouts["display_off"], json!(7));
    assert!(globals.get("hdd_spindown").is_none());
    assert_eq!(globals["button"], json!("shutdown"));
}

#[test]
fn read_only_session_refuses_every_save() {
    let mut st = AppState::offline(&UiOpts::default());
    st.read_only = true;
    assert!(st.refuse_write());
    assert_eq!(st.result_error.as_deref(), Some(READ_ONLY_TEXT));
    st.read_only = false;
    st.result_error = None;
    assert!(!st.refuse_write());
    assert!(st.result_error.is_none());
}

fn zone(x: i32, id: HitId, enabled: bool) -> HitZone {
    HitZone {
        rect: Rect { x, y: 0, w: 10, h: 10 },
        id,
        cursor: CursorKind::Pointer,
        enabled,
    }
}

#[test]
fn popup_release_never_clicks_the_window_below() {
    // Regression: picking "Balanced" in the Advanced plan combo also collapsed the
    // "Hard disk" group under the picked item, because the popup consumed the press and
    // the release reached the main window.
    let mut c = ClickTracker::default();
    assert!(!c.release(), "release after a popup pick (press went to the popup)");
    c.press();
    assert!(c.release());
    assert!(!c.release(), "one press gives one click");
}

#[test]
fn hover_at_picks_topmost_enabled_zone() {
    let hits = vec![
        zone(0, HitId::Menu(0), true),
        zone(20, HitId::Menu(2), false),
        zone(0, HitId::Menu(1), true), // drawn later = on top
    ];
    assert_eq!(hover_at(&hits, 5, 5), (Some(HitId::Menu(1)), CursorKind::Pointer));
    assert_eq!(hover_at(&hits, 25, 5), (None, CursorKind::Pointer));
    assert_eq!(hover_at(&hits, 50, 5), (None, CursorKind::Arrow));
}

#[ignore = "locale pack cut"]
#[test]
fn search_box_takes_ukrainian_letters() {
    // Regression: the search box only accepted ASCII keysyms of the first layout, so
    // Ukrainian typing produced nothing (single `ua` layout) or Latin letters (`us,ua`).
    let km = SearchKeys {
        map: xkb::CoreKeymap::from_parts(
            10,
            4,
            vec![
                0x0071, 0x0051, 0x06ca, 0x06ea, // q Q й Й
                0x0073, 0x0053, 0x06a6, 0x06b6, // s S і І
            ],
        ),
        level3: 0x80,
    };
    let g2 = 1u16 << 13;
    assert_eq!(search_char(&km, 10, 0), Some('q'));
    assert_eq!(search_char(&km, 10, g2), Some('й'));
    assert_eq!(search_char(&km, 10, g2 | 1), Some('Й'));
    assert_eq!(search_char(&km, 11, g2), Some('і'));
    // Ctrl / Alt chords are shortcuts, never text.
    assert_eq!(search_char(&km, 10, g2 | 0x4), None);
    assert_eq!(search_char(&km, 10, 0x8), None);

    let mut text = String::new();
    for _ in 0..100 {
        push_search_char(&mut text, 'ї');
    }
    assert_eq!(text.chars().count(), SEARCH_MAX_CHARS);
    assert!(!push_search_char(&mut text, 'a'));
}

#[ignore = "locale pack cut"]
#[test]
fn search_box_altgr_and_single_ua_layout() {
    // AltGr (Mod5) reaches the Ukrainian `ґ` on the `г` key; Caps Lock flips letters only.
    let km = SearchKeys {
        map: xkb::CoreKeymap::from_parts(10, 6, vec![0x75, 0x55, 0x06c7, 0x06e7, 0x06ad, 0x06bd]),
        level3: 0x80,
    };
    let g2 = 1u16 << 13;
    assert_eq!(search_char(&km, 10, g2 | 0x80), Some('ґ'));
    assert_eq!(search_char(&km, 10, g2 | 0x80 | 1), Some('Ґ'));
    assert_eq!(search_char(&km, 10, g2 | 2), Some('Г'));
    assert_eq!(search_char(&km, 10, 0), Some('u'));
    // Out-of-range keycodes and an empty keymap type nothing (no panic).
    assert_eq!(search_char(&km, 3, 0), None);
    assert_eq!(search_char(&km, 250, 0), None);
    let empty = SearchKeys { map: xkb::CoreKeymap::default(), level3: 0x80 };
    assert_eq!(search_char(&empty, 10, 0), None);
}

#[test]
fn idle_window_sleeps_without_timeout() {
    // Pillar 3: with the inotify theme watcher the idle window never wakes on a timer.
    assert_eq!(ui_poll_timeout(false, true), -1);
    assert_eq!(ui_poll_timeout(true, true), 0);
    assert_eq!(ui_poll_timeout(false, false), 250);
}

#[test]
fn ui_render_respects_classic_and_modern_corners_and_all_pages() {
    let _guard = LOCALE_LOCK.lock().unwrap();
    let _reset = LocaleReset(i18n::active_locale());
    let _ = i18n::set_active_locale("en");
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconLoader::new();

    for light in [false, true] {
        for style in [UiStyle::Classic, UiStyle::Modern] {
            let opts = UiOpts {
                theme_override: Some(light),
                style_override: Some(style),
                ..Default::default()
            };
            let mut st = AppState::offline(&opts);
            let mut surf = ShmSurface::new_offscreen(1880, 1360);
            render_app(&mut st, &mut surf, &mut text, &mut icons, 2.0);

            // Topmost Plan card should have a sharp 0px corner in Classic and clipped rounded corner in Modern.
            let card0 = st
                .hits
                .iter()
                .find_map(|h| matches!(h.id, HitId::PlanRadio(ref n) if n == "balanced").then_some(h.rect))
                .expect("balanced hero card hit zone");
            let px_at = |x: i32, y: i32| {
                let i = ((y as usize) * 1880 + (x as usize)) * 4;
                let p = surf.pixels();
                (p[i + 2], p[i + 1], p[i])
            };
            let tl = px_at(card0.x, card0.y);
            if style == UiStyle::Classic {
                assert_ne!(tl, st.pal.cp_bg, "Classic 0px corner must be border/card, not background");
            } else {
                assert_eq!(tl, st.pal.cp_bg, "Modern squircle corner must blend cleanly to background");
            }

            // 4 header nav tabs + 4 plan cards + 5 PlanEdit pills (4 cards + 1 quick timings) + Desktop quick combos
            assert_eq!(
                st.hits.iter().filter(|h| matches!(h.id, HitId::NavTab(_))).count(),
                4
            );
            assert_eq!(
                st.hits.iter().filter(|h| matches!(h.id, HitId::PlanRadio(_))).count(),
                4
            );
            assert_eq!(
                st.hits.iter().filter(|h| matches!(h.id, HitId::PlanEdit(_))).count(),
                5
            );
            for name in PLANS {
                assert!(
                    st.hits.iter().any(|h| matches!(&h.id, HitId::PlanEdit(n) if n == name)),
                    "missing PlanEdit for {name}"
                );
            }
            assert!(st.hits.iter().any(|h| h.id == HitId::QuickDisplayCombo));
            assert!(st.hits.iter().any(|h| h.id == HitId::QuickSleepCombo));
            assert!(st.hits.iter().any(|h| h.id == HitId::QuickPowerCombo));
        }
    }

    // Verify Laptop Quick Settings & Edit/Buttons/Advanced pages render cleanly with expected hits
    let opts = UiOpts {
        style_override: Some(UiStyle::Modern),
        ..Default::default()
    };
    let mut st = AppState::offline(&opts);
    st.laptop = true;
    st.form_factor = FormFactor::Laptop;
    st.plans.offered = vec!["performance".into(), "balanced".into(), "power-saver".into()];
    let mut surf = ShmSurface::new_offscreen(1880, 1360);

    st.page = Page::Plans;
    render_app(&mut st, &mut surf, &mut text, &mut icons, 2.0);
    assert!(st.hits.iter().any(|h| h.id == HitId::QuickDisplayBatteryCombo));
    assert!(st.hits.iter().any(|h| h.id == HitId::QuickLidCombo));
    assert!(st.hits.iter().any(|h| h.id == HitId::QuickLidBatteryCombo));

    st.page = Page::Edit;
    render_app(&mut st, &mut surf, &mut text, &mut icons, 2.0);
    assert!(st.hits.iter().any(|h| h.id == HitId::EditDisplayBatteryCombo));
    assert!(st.hits.iter().any(|h| h.id == HitId::EditAutoProfileCheck));
    assert!(st.hits.iter().any(|h| h.id == HitId::SaveBtn));

    st.page = Page::Buttons;
    render_app(&mut st, &mut surf, &mut text, &mut icons, 2.0);
    assert!(st.hits.iter().any(|h| h.id == HitId::BtnLidBatteryCombo));
    assert!(st.hits.iter().any(|h| h.id == HitId::PwRadio(true)));
    assert!(st.hits.iter().any(|h| h.id == HitId::PwRadio(false)));

    st.page = Page::Advanced;
    render_app(&mut st, &mut surf, &mut text, &mut icons, 2.0);
    assert!(st.hits.iter().any(|h| h.id == HitId::AdvPlanCombo));
    assert!(st.hits.iter().any(|h| h.id == HitId::AdvOkBtn));
}

#[ignore = "locale pack cut"]
#[test]
fn i18n_ukrainian_render_all_pages() {
    let _guard = LOCALE_LOCK.lock().unwrap();
    let _reset = LocaleReset(i18n::active_locale());
    i18n::set_active_locale("uk").unwrap();

    assert_eq!(tr_power("Power Options"), "Електроживлення");
    assert_eq!(tr_time_text(0), "Ніколи");
    assert_eq!(tr_time_text(1), "1 хвилина");
    assert_eq!(tr_time_text(2), "2 хвилини");
    assert_eq!(tr_time_text(5), "5 хвилин");
    assert_eq!(tr_time_text(61), "1 година 1 хвилина");

    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconLoader::new();
    let opts = UiOpts {
        style_override: Some(UiStyle::Modern),
        ..Default::default()
    };
    let mut st = AppState::offline(&opts);
    st.laptop = true;
    st.form_factor = FormFactor::Laptop;
    st.has_method = true;
    let mut surf = ShmSurface::new_offscreen(1880, 1360);

    for pg in [Page::Plans, Page::Edit, Page::Buttons, Page::Advanced] {
        st.page = pg;
        render_app(&mut st, &mut surf, &mut text, &mut icons, 2.0);
        assert_eq!(
            st.hits.iter().filter(|h| matches!(h.id, HitId::NavTab(_))).count(),
            4
        );
    }
    assert!(st.hits.iter().any(|h| h.id == HitId::AdvOkBtn));
    assert!(st.hits.iter().any(|h| h.id == HitId::AdvApplyBtn));
    st.page = Page::Edit;
    render_app(&mut st, &mut surf, &mut text, &mut icons, 2.0);
    assert!(st.hits.iter().any(|h| h.id == HitId::EditOpenAdvanced));
    assert!(st.hits.iter().any(|h| h.id == HitId::SaveBtn));
}
