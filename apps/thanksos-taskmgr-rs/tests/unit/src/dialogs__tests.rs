// Tests moved from src/dialogs.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_modal_dialogs_receive_button_release() {
    // Confirm / notice / Run new task buttons act on release; without this
    // bit X never delivers it and the buttons are dead (End task stuck).
    let m = modal_event_mask();
    assert!(m.contains(EventMask::BUTTON_RELEASE));
    assert!(m.contains(EventMask::BUTTON_PRESS));
    assert!(m.contains(EventMask::KEY_PRESS));
}

#[test]
fn test_wrap_keeps_every_word_and_breaks_at_spaces() {
    let body = "If an open program is associated with \"qadummy\" (PID 619346), it will close and you will lose any unsaved data.";
    let measure = |t: &str| t.chars().count() as i32 * 10; // 10 px per char
    let lines = wrap_lines_with(body, 400, measure);
    assert!(lines.len() > 1);
    assert!(lines.iter().all(|l| measure(l) <= 400), "{lines:?}");
    assert_eq!(lines.join(" "), body, "no text may be lost");
    // A single overlong word is split by characters, still losing nothing.
    let long = "x".repeat(95);
    let parts = wrap_lines_with(&long, 400, measure);
    assert_eq!(parts.concat(), long);
    assert!(parts.iter().all(|l| measure(l) <= 400));
    assert_eq!(wrap_lines_with("", 400, measure), vec![String::new()]);
}
