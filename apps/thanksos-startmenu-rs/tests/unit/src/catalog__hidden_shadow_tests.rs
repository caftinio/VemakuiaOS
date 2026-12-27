// Tests moved from src/catalog.rs (module `hidden_shadow_tests`). Compiled only in test builds.
use super::*;

#[test]
fn user_hidden_override_shadows_system_desktop_entry() {
    let base = env::temp_dir().join(format!("thanksos-sm-shadow-{}", std::process::id()));
    let user_dir = base.join("user");
    let sys_dir = base.join("sys");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&sys_dir).unwrap();

    fs::write(
        user_dir.join("debian-xterm.desktop"),
        "[Desktop Entry]\nType=Application\nName=debian-xterm.desktop\nHidden=true\n",
    )
    .unwrap();
    fs::write(
        sys_dir.join("debian-xterm.desktop"),
        "[Desktop Entry]\nType=Application\nName=XTerm\nExec=/bin/true\n",
    )
    .unwrap();
    fs::write(
        sys_dir.join("visible-app.desktop"),
        "[Desktop Entry]\nType=Application\nName=Visible App\nExec=/bin/true\n",
    )
    .unwrap();

    let mut seen: HashMap<String, Option<DesktopApp>> = HashMap::new();
    walk_desktop_dir(&user_dir, &user_dir, 2, &mut seen);
    walk_desktop_dir(&sys_dir, &sys_dir, 2, &mut seen);
    let apps: Vec<DesktopApp> = seen.into_values().flatten().collect();

    assert!(
        apps.iter().all(|a| a.id != "debian-xterm.desktop"),
        "Hidden=true in higher-precedence dir must shadow system entry"
    );
    assert!(apps.iter().any(|a| a.id == "visible-app.desktop"));
    let _ = fs::remove_dir_all(&base);
}
