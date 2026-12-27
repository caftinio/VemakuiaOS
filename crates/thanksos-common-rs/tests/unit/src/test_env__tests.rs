// Tests moved from src/test_env.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[test]
fn scale_test_guard_isolates_overrides_and_restores_on_drop_and_panic() {
    let orig_gpui = env::var_os("GPUI_X11_SCALE_FACTOR");
    let orig_thanksos = env::var_os("THANKSOS_SCALE_FACTOR");
    let orig_qt = env::var_os("QT_ENABLE_HIGHDPI_SCALING");

    // Simulate a host desktop session exporting GPUI_X11_SCALE_FACTOR=2.
    env::set_var("GPUI_X11_SCALE_FACTOR", "2");
    env::set_var("THANKSOS_SCALE_FACTOR", "1.5");
    env::set_var("QT_ENABLE_HIGHDPI_SCALING", "1");

    {
        let mut guard = ScaleTestGuard::new();
        for &key in SCALE_ENV_VARS {
            assert_eq!(env::var_os(key), None, "{key} should be cleared");
        }
        guard.set("THANKSOS_SCALE_FACTOR", "1.25");
        guard.set("THANKSOS_SCALE_TEST_EXTRA", "custom");
        assert_eq!(env::var("THANKSOS_SCALE_FACTOR").as_deref(), Ok("1.25"));
        assert_eq!(env::var("THANKSOS_SCALE_TEST_EXTRA").as_deref(), Ok("custom"));
        // Leaked GPUI_X11_SCALE_FACTOR=2 is masked, so detect_scale_strict honours 1.25.
        assert_eq!(crate::shm_surface::detect_scale_strict(None, 0), 1.25);
    }

    // Exact prior values restored, and custom key removed.
    assert_eq!(env::var("GPUI_X11_SCALE_FACTOR").as_deref(), Ok("2"));
    assert_eq!(env::var("THANKSOS_SCALE_FACTOR").as_deref(), Ok("1.5"));
    assert_eq!(env::var("QT_ENABLE_HIGHDPI_SCALING").as_deref(), Ok("1"));
    assert_eq!(env::var_os("THANKSOS_SCALE_TEST_EXTRA"), None);

    // Even across a panic, Drop restores GPUI_X11_SCALE_FACTOR=2 and the next guard
    // recovers cleanly from the poisoned mutex.
    let panicked = catch_unwind(AssertUnwindSafe(|| {
        let _guard = ScaleTestGuard::new().with("THANKSOS_SCALE_FACTOR", "1.75");
        assert_eq!(env::var_os("GPUI_X11_SCALE_FACTOR"), None);
        panic!("simulated test failure");
    }));
    assert!(panicked.is_err());
    assert_eq!(env::var("GPUI_X11_SCALE_FACTOR").as_deref(), Ok("2"));
    assert_eq!(env::var("THANKSOS_SCALE_FACTOR").as_deref(), Ok("1.5"));

    {
        let _recovered = ScaleTestGuard::new();
        assert_eq!(env::var_os("GPUI_X11_SCALE_FACTOR"), None);
    }
    assert_eq!(env::var("GPUI_X11_SCALE_FACTOR").as_deref(), Ok("2"));

    // Restore process env to its pre-test state.
    for (key, orig) in [
        ("GPUI_X11_SCALE_FACTOR", orig_gpui),
        ("THANKSOS_SCALE_FACTOR", orig_thanksos),
        ("QT_ENABLE_HIGHDPI_SCALING", orig_qt),
    ] {
        match orig {
            Some(v) => env::set_var(key, v),
            None => env::remove_var(key),
        }
    }
}

#[test]
fn clear_scale_env_and_command_with_scale_isolate_subprocess_env() {
    let mut cmd = Command::new("true");
    cmd.env("GPUI_X11_SCALE_FACTOR", "2")
        .env("THANKSOS_SCALE", "1.5")
        .env("QT_SCALE_FACTOR", "2")
        .env("XFT_DPI", "192");
    clear_scale_env(&mut cmd);

    for &key in SUBPROCESS_SCALE_ENV_VARS {
        let entry = cmd.get_envs().find(|(k, _)| *k == OsStr::new(key));
        assert_eq!(entry, Some((OsStr::new(key), None)), "{key} must be env_remove'd");
    }

    command_with_scale(&mut cmd, "1.25");
    let gpui = cmd.get_envs().find(|(k, _)| *k == OsStr::new("GPUI_X11_SCALE_FACTOR"));
    let thanksos = cmd.get_envs().find(|(k, _)| *k == OsStr::new("THANKSOS_SCALE_FACTOR"));
    assert_eq!(gpui, Some((OsStr::new("GPUI_X11_SCALE_FACTOR"), None)));
    assert_eq!(thanksos, Some((OsStr::new("THANKSOS_SCALE_FACTOR"), Some(OsStr::new("1.25")))));
}

fn collect_test_rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_test_rs(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn workspace_tests_isolate_gpui_when_setting_thanksos_scale_factor() {
    let ws_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");

    let mut test_files = Vec::new();
    for top in ["apps", "crates"] {
        let Ok(crates) = std::fs::read_dir(ws_root.join(top)) else {
            continue;
        };
        for crate_dir in crates.flatten() {
            let tests_dir = crate_dir.path().join("tests");
            if tests_dir.is_dir() {
                collect_test_rs(&tests_dir, &mut test_files);
            }
        }
    }

    let mut violations = Vec::new();
    for path in test_files {
        let Ok(src) = std::fs::read_to_string(&path) else {
            continue;
        };
        let lines: Vec<&str> = src.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            if line.contains(".env(\"THANKSOS_SCALE_FACTOR\"") {
                let start = idx.saturating_sub(20);
                let window = &lines[start..=idx];
                let has_guard = window.iter().any(|l| {
                    l.contains("command_with_scale")
                        || l.contains("clear_scale_env")
                        || l.contains("env_remove(\"GPUI_X11_SCALE_FACTOR\")")
                });
                if !has_guard {
                    let rel = path.strip_prefix(ws_root).unwrap_or(&path);
                    violations.push(format!("{}:{}", rel.display(), idx + 1));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Found .env(\"THANKSOS_SCALE_FACTOR\" without command_with_scale / clear_scale_env / env_remove(\"GPUI_X11_SCALE_FACTOR\"):\n{}",
        violations.join("\n")
    );
}
