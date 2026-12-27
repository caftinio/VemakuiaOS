// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static CLI_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_sp(tag: &str) -> (std::path::PathBuf, StatePaths) {
    let dir = env::temp_dir().join(format!(
        "thanksos-rust-lab-wm-cli-{}-{}-{}",
        tag,
        std::process::id(),
        CLI_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let sp = StatePaths::from_state_home(dir.join("state"));
    (dir, sp)
}

fn sv(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn test_cli_validation_save_list_forget() {
    let (dir, sp) = temp_sp("crud");
    assert_eq!(run_cli(&sv(&[]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--help"]), &sp), 0);
    assert_eq!(run_cli(&sv(&["mpv-geometry", "../evil"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["track", "../evil", "--pid", "1"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save", "demo", "100", "200", "800", "600", "2", "60"]), &sp), 0);

    let spots = state::list_spots(&sp);
    assert_eq!(spots.len(), 1);
    assert_eq!(spots[0].0, "demo");
    assert_eq!(spots[0].1, Spot { x: 100, y: 200, w: 800, h: 600 });
    assert_eq!(spots[0].2, Some(Frame { left: 2, top: 60 }));

    assert_eq!(run_cli(&sv(&["--list"]), &sp), 0);
    assert_eq!(run_cli(&sv(&["--list", "--json"]), &sp), 0);
    assert_eq!(run_cli(&sv(&["--forget", "demo"]), &sp), 0);
    assert!(state::list_spots(&sp).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_usage_contains_compat_alias() {
    assert!(USAGE.contains("thanksos-window-memory track NAME"));
    assert!(USAGE.contains("`window-memory`"));
}

#[test]
fn test_parse_window_id_dec_and_hex() {
    assert_eq!(parse_window_id("12345"), Some(12345));
    assert_eq!(parse_window_id("0x1a00003"), Some(0x1a00003));
    assert_eq!(parse_window_id("0XFF"), Some(255));
    assert_eq!(parse_window_id("bad"), None);
}

#[test]
fn test_cli_rejects_out_of_range_and_malformed_input() {
    let (dir, sp) = temp_sp("chaos");
    // Out-of-range coordinates / frames are refused instead of written.
    assert_eq!(run_cli(&sv(&["--save", "big", "2147483647", "0", "800", "600"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save", "big", "0", "0", "99999999", "600"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save", "big", "0", "0", "800", "600", "-1", "60"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save", "big", "0", "0", "800", "600", "2", "99999"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save", "big", "0", "0", "99", "600"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save", "big", "0", "0", "x", "600"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save", "big", "1", "2", "3"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save", "big", "1", "2", "300", "400", "5"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save"]), &sp), 2);
    assert!(state::list_spots(&sp).is_empty());
    // Negative positions on a left/top monitor are fine.
    assert_eq!(run_cli(&sv(&["--save", "left", "-1920", "-40", "800", "600", "2", "60"]), &sp), 0);

    // Bad names everywhere.
    for name in ["", ".", "..", "a/b", "/etc/passwd"] {
        assert_eq!(run_cli(&sv(&["--save", name, "0", "0", "800", "600"]), &sp), 2);
        assert_eq!(run_cli(&sv(&["--forget", name]), &sp), 2);
        assert_eq!(run_cli(&sv(&["browser-args", name]), &sp), 2);
        assert_eq!(run_cli(&sv(&["--restore", name, "--win", "1"]), &sp), 2);
    }
    // Malformed selectors / track options are usage errors, never panics or X connections.
    assert_eq!(run_cli(&sv(&["--restore", "left", "--win", "zz"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--restore", "left", "--bogus", "1"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["--save", "left", "--pid", "-1"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["track", "left", "--pid"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["track", "left", "--pid", "abc"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["track", "left", "--class"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["track", "left", "--timeout", "nan", "--pid", "1"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["track", "left", "--timeout", "inf", "--pid", "1"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["track", "left", "--restore"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["track", "left", "--class", "(", "--restore"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["unknown-cmd"]), &sp), 2);
    assert_eq!(run_cli(&sv(&["mpv-geometry"]), &sp), 2);
    // Missing spot prints nothing and succeeds (launcher contract).
    assert_eq!(run_cli(&sv(&["mpv-geometry", "missing"]), &sp), 0);
    assert_eq!(parse_window_id("0x"), None);
    assert_eq!(parse_window_id("0x1ffffffff"), None);
    assert_eq!(parse_window_id("-1"), None);
    let _ = fs::remove_dir_all(&dir);
}
