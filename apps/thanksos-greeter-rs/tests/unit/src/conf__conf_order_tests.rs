// Tests moved from src/conf.rs (module `conf_order_tests`). Compiled only in test builds.
use super::*;

#[test]
fn system_binaries_ignore_a_leftover_local_conf() {
    let pkg = vec![PathBuf::from(PACKAGE_CONF)];
    assert_eq!(settings_conf_order(Path::new("/usr/bin")), pkg);
    assert_eq!(settings_conf_order(Path::new(PACKAGE_DIR)), pkg);
    assert_eq!(settings_conf_order(Path::new("/usr/libexec/thanksos")), pkg);
    let local = PathBuf::from(INSTALL_DIR).join("thanksos-greeter.conf");
    assert_eq!(
        settings_conf_order(Path::new(INSTALL_DIR)),
        vec![local.clone(), PathBuf::from(PACKAGE_CONF)]
    );
    assert_eq!(settings_conf_order(Path::new("/usr/local/bin"))[0], local);
    assert_eq!(settings_conf_order(Path::new("/home/u/src/target/debug"))[0], local);
}
