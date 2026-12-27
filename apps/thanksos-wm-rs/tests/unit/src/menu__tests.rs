// Tests moved from src/menu.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn items_follow_the_window() {
    let can = Can { restore: false, minimize: true, maximize: true, above: true };
    let menu = items(can);
    let enabled: Vec<(String, bool)> = menu
        .iter()
        .filter_map(|i| match i {
            MenuItem::Action { label, enabled, .. } => Some((label.clone(), *enabled)),
            _ => None,
        })
        .collect();
    let want = [
        (i18n::tr("Restore"), false),
        (i18n::tr("Minimize"), true),
        (i18n::tr("Maximize"), true),
        (i18n::tr("Always on Top"), true),
        (i18n::tr("Close"), true),
    ];
    assert_eq!(enabled, want.map(|(l, e)| (l.to_string(), e)));
    assert!(menu.iter().any(|i| matches!(i, MenuItem::Action { mark: MenuMark::Check, .. })));
}
