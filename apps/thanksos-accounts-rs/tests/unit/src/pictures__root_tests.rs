// Tests moved from src/pictures.rs (module `root_tests`). Compiled only in test builds.
use super::*;

/// Only THANKSOS data roots may be searched, never a folder right below the user's home.
#[test]
fn search_roots_stay_inside_thanksos_folders() {
    if std::env::var_os("THANKSOS_APPS_DIR").is_some() {
        return;
    }
    let user = paths::xdg_base(paths::XdgKind::Data).join(paths::ROOT);
    let dirs = [default_avatar_dirs(), gallery_avatar_dirs()].concat();
    assert!(dirs.iter().any(|d| d.starts_with(&user)));
    for d in dirs {
        assert!(
            d.starts_with(&user) || d.starts_with("/usr"),
            "unexpected root {}",
            d.display()
        );
    }
}
