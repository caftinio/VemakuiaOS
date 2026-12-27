// Tests moved from src/test_fence.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn xdg_and_config_paths_resolve_inside_the_fence() {
    let base = base_dir();
    assert!(base.is_dir(), "the fence folder exists for the whole test run");
    let md = fs::symlink_metadata(&base).unwrap();
    assert_eq!((md.uid(), md.mode() & 0o777), (euid(), 0o700));
    // Other tests may point XDG_CONFIG_HOME at their own temp folders for a moment; the paths
    // this test checks are the ones the fence set, or a private temp folder, never the home.
    let home = thanksos_common_rs::paths::home_dir();
    for (k, _) in FENCED_XDG {
        let v = std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
        assert!(v.starts_with("/tmp") || v.starts_with(std::env::temp_dir()), "{k}={}", v.display());
        assert!(!v.starts_with(&home) || home.starts_with("/tmp"), "{k} must never be the home folder");
    }
    let cfg = crate::power::config_file();
    assert!(!cfg.starts_with(home.join(".config")), "config.json must never be the real one: {}", cfg.display());
    assert!(std::env::var_os("DBUS_SYSTEM_BUS_ADDRESS").is_none_or(|a| !a.to_string_lossy().contains("/run/dbus")));
}

#[test]
fn the_real_system_bus_and_gpu_helper_are_refused() {
    // Without a private address the real bus is refused; another test may set a private stand-in
    // address for a moment, which then simply has no bus behind it.
    assert!(crate::power::safe_system_bus().is_err(), "unit tests never reach the real system bus");
    assert!(crate::gpu_tune::Gate::current().refusal().is_some());
}
