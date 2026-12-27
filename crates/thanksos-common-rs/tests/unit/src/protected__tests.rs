// Tests moved from src/protected.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_protected_pid1_and_critical_names() {
    assert_eq!(classify_by_names(1, "systemd", &[]), Protection::Critical);
    assert_eq!(classify_by_names(42, "Xorg", &[]), Protection::Critical);
    assert_eq!(classify_by_names(43, "lightdm", &[]), Protection::Critical);
    assert_eq!(
        classify_by_names(50, "thanksos-dm", &[]),
        Protection::Critical
    );
    assert_eq!(
        classify_by_names(44, "thanksos-power", &[]),
        Protection::Critical
    );
    assert_eq!(
        classify_by_names(48, "thanksos-wm", &[]),
        Protection::Critical
    );
    assert_eq!(
        classify_by_names(49, "thanksos-sessiond", &[]),
        Protection::Critical
    );
    assert_eq!(
        classify_by_names(45, "python3", &["python3".into(), "/opt/thanksos-cad/run.py".into()]),
        Protection::Critical
    );
    assert_eq!(
        classify_by_names(46, "wireplumber", &[]),
        Protection::Session
    );
    // Legacy desktop names from before the native session are no longer special.
    for legacy in ["xfwm4", "xfce4-session", "xfsettingsd", "lightdm-gtk-gre"] {
        assert_eq!(classify_by_names(51, legacy, &[]), Protection::None, "{legacy}");
    }
    assert_eq!(classify_by_names(47, "notepad", &[]), Protection::None);
}
