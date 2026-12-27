// Tests moved from src/catalog.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_parse_exec_argv_strips_field_codes() {
    assert_eq!(
        parse_exec_argv("/usr/bin/my-editor --new-window %U", "Ed", "icon", "/a.desktop"),
        vec!["/usr/bin/my-editor", "--new-window"]
    );
    assert_eq!(
        parse_exec_argv("\"my app\" --flag %i %c %f", "MyApp", "ed-icon", "/a.desktop"),
        vec!["my app", "--flag", "--icon", "ed-icon", "MyApp"]
    );
}

#[test]
fn test_unescape_and_xbel_timestamp() {
    assert_eq!(unescape_desktop_val(r"Hello\sWorld\\Test"), "Hello World\\Test");
    assert!(parse_iso_timestamp("2026-12-01T12:00:00Z") > 1_700_000_000.0);
    // Hostile / malformed stamps are rejected without overflow panics.
    for bad in [
        "9223372036854775807-01-01T00:00:00Z",
        "2026-01-01T9223372036854775807:00:00Z",
        "2026-01-01T00:99:00Z",
        "2026-13-01T00:00:00",
        "",
        "T",
    ] {
        assert_eq!(parse_iso_timestamp(bad), 0.0, "{bad}");
    }
    assert_eq!(percent_decode("/tmp/hello%20world.txt"), "/tmp/hello world.txt");
}

#[test]
fn test_executable_exists_finds_local_bin_and_current_exe_sibling() {
    let tmp = env::temp_dir().join(format!(
        "thanksos-searchd-exec-exists-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    let local_bin = tmp.join(".local/bin");
    let exe_dir = tmp.join("exe_dir");
    fs::create_dir_all(&local_bin).unwrap();
    fs::create_dir_all(&exe_dir).unwrap();
    fs::write(local_bin.join("thanksos-calc"), "#!/bin/sh\n").unwrap();
    fs::write(exe_dir.join("thanksos-sibling-tool"), "#!/bin/sh\n").unwrap();

    // Even when PATH omits ~/.local/bin (e.g. systemd user service), ~/.local/bin apps are found!
    assert!(executable_exists_in("thanksos-calc", &tmp, None, "/usr/bin:/bin"));
    assert!(executable_exists_in(
        "thanksos-sibling-tool",
        &tmp,
        Some(&exe_dir),
        "/usr/bin:/bin"
    ));
    assert!(!executable_exists_in(
        "definitely-nonexistent-thanksos-bin-xyz",
        &tmp,
        Some(&exe_dir),
        "/usr/bin:/bin"
    ));

    let _ = fs::remove_dir_all(&tmp);
}
