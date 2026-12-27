// Tests moved from src/ui_cpl.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::theme::Palette;
use crate::ui_draw::MemSurface;
use std::sync::Mutex;

static LOCALE_LOCK: Mutex<()> = Mutex::new(());

struct LocaleRestore(&'static str);
impl Drop for LocaleRestore {
    fn drop(&mut self) {
        let _ = i18n::set_active_locale(self.0);
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_strip_legacy_applet_tags_en_and_uk() {
    let _lock = LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _restore = LocaleRestore(i18n::current_locale());

    let _ = i18n::set_active_locale("en");
    let en_about = strip_legacy_applet_tags(i18n::tr(
        "Control Panel overview (firewall.cpl) + Advanced Security console (wf.msc).",
    ));
    assert!(!en_about.contains("firewall.cpl"));
    assert!(!en_about.contains("wf.msc"));
    let en_adv = strip_legacy_applet_tags(i18n::tr("Advanced Security (wf.msc)"));
    assert_eq!(en_adv, "Advanced Security");

    let _ = i18n::set_active_locale("uk");
    let uk_about = strip_legacy_applet_tags(i18n::tr(
        "Control Panel overview (firewall.cpl) + Advanced Security console (wf.msc).",
    ));
    assert!(!uk_about.contains("firewall.cpl"));
    assert!(!uk_about.contains("wf.msc"));
    let uk_adv = strip_legacy_applet_tags(i18n::tr("Advanced Security (wf.msc)"));
    assert!(!uk_adv.contains("wf.msc"));
    assert_eq!(uk_adv, "Розширена безпека");
}

#[ignore = "locale pack cut"]
#[test]
fn test_uk_policy_card_stacks_and_kpi_cards_wrap_cleanly() {
    let _lock = LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _restore = LocaleRestore(i18n::current_locale());
    let _ = i18n::set_active_locale("uk");

    let scale = 2.0f32;
    let mut surf = MemSurface::new(1600, 1200);
    let mut text = TextEngine::new(None).expect("TextEngine init");
    let mut icons = FirewallIcons::new();
    let state = FirewallState::default();
    let pal = Palette::from_mode(false, "#38bdf8");
    let mut view = CplView::new(CplPage::Status);
    let clip = UiRect::new(0, 0, 1600, 1200);
    let card_w = px(620, scale);

    let y0 = px(20, scale);
    let y_after_stats = view.draw_stats_row(
        &mut surf, &mut text, &mut icons, &state, px(20, scale), y0, card_w, clip, scale, &pal,
    );
    // UK "Правила для вхідних підключень" wraps to 2 lines -> card expands beyond 74 lpx.
    let stats_card_h = y_after_stats - y0 - px(14, scale);
    assert!(
        stats_card_h > px(74, scale),
        "expected UK KPI cards to expand for 2-line wrap, got {stats_card_h}px"
    );

    let y_after_pol = view.draw_policy_summary_card(
        &mut surf,
        &mut text,
        &mut icons,
        &state,
        px(20, scale),
        y_after_stats,
        card_w,
        clip,
        scale,
        &pal,
    );
    // UK "Типово для вхідних" / "Типово для вихідних" stack cleanly above [Block | Allow] -> 82 lpx card.
    let pol_card_h = y_after_pol - y_after_stats - px(16, scale);
    assert_eq!(
        pol_card_h,
        px(82, scale),
        "expected UK policy summary card to use stacked 82 lpx layout, got {pol_card_h}px"
    );
}
