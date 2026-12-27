// Tests moved from src/render.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::path::PathBuf;

fn entry(name: &str, is_dir: bool) -> DirEntryItem {
    DirEntryItem {
        name: name.to_string(),
        name_lower: name.to_ascii_lowercase(),
        path: PathBuf::from(format!("/tmp/{name}")),
        is_dir,
        ..Default::default()
    }
}

#[test]
fn display_entry_name_strips_bidi_and_keeps_exec_extensions() {
    // BiDi RLO spoofing (`report_\u{202E}fdp.sh` visually spoofing `report_hs.pdf`)
    let spoof = entry("report_\u{202E}fdp.sh", false);
    assert_eq!(display_entry_name(&spoof, false), "report_fdp.sh");
    assert_eq!(display_entry_name(&spoof, true), "report_fdp.sh");

    // All BiDi override and isolate ranges stripped
    assert_eq!(
        sanitize_display_filename("a\u{202A}b\u{202B}c\u{202C}d\u{202D}e\u{202E}f\u{2066}g\u{2067}h\u{2068}i\u{2069}j"),
        "abcdefghij"
    );

    // Dangerous executable extensions are NEVER stripped even when show_ext == false
    for name in [
        "Invoice.pdf.desktop",
        "Tool.AppImage",
        "install.sh",
        "setup.run",
        "payload.py",
    ] {
        assert_eq!(
            display_entry_name(&entry(name, false), false),
            name,
            "must never hide extension for {name}"
        );
    }

    // Benign document extensions still respect show_ext == false
    assert_eq!(display_entry_name(&entry("notes.txt", false), false), "notes");
    assert_eq!(display_entry_name(&entry("notes.txt", false), true), "notes.txt");
}
