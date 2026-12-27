// Tests moved from src/widgets.rs (module `qa_tests`). Compiled only in test builds.
use super::*;

#[test]
fn field_scroll_keeps_the_caret_inside_the_field() {
    // 10 px per character, 50 px wide field.
    let w = |n: usize| n as i32 * 10;
    assert_eq!(field_scroll_start(w, 0, 50), 0);
    assert_eq!(field_scroll_start(w, 5, 50), 0);
    // Caret after 12 chars needs the first 7 scrolled out (12 - 7 = 5 chars = 50 px).
    assert_eq!(field_scroll_start(w, 12, 50), 7);
    let start = field_scroll_start(w, 40, 50);
    assert!(w(40) - w(start) <= 50);
    assert_eq!(start, 35);
    // Caret back at Home: nothing scrolled.
    assert_eq!(field_scroll_start(w, 0, 50), 0);
}

#[test]
fn long_labels_are_elided_not_cut() {
    let Some(mut eng) = TextEngine::new(None) else {
        return;
    };
    let name = "A Very Long Display Name That Should Be Elided Somewhere In The UI";
    let max = px(120.0, 2.0);
    let shown = eng.elide_right(name, max, 12.5, 2.0, FontRole::UiBold);
    assert!(shown.ends_with('…'), "{shown}");
    assert!(eng.measure_width(&shown, 12.5, 2.0, FontRole::UiBold) <= max);
    // Short Ukrainian text that fits stays untouched.
    let short = "Олена Ґудзь";
    assert_eq!(
        eng.elide_right(short, px(400.0, 2.0), 12.5, 2.0, FontRole::UiBold),
        short
    );
}

#[test]
fn secret_string_and_masked_textfield_zeroize_and_redact() {
    let mut s = String::from("hunter2-secret-pw");
    zeroize_string(&mut s);
    assert!(s.is_empty());

    let mut sec = SecretString::new("top-secret-password".into());
    assert_eq!(format!("{sec:?}"), "SecretString([REDACTED])");
    assert_eq!(sec.as_str(), "top-secret-password");
    sec.clear();
    assert!(sec.is_empty());

    let mut tf = TextField::password(64);
    tf.insert_str("my-pass");
    let moved = tf.take_secret();
    assert!(tf.value.is_empty());
    assert_eq!(moved.as_str(), "my-pass");
}
