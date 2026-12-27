// Tests moved from src/ui.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::classify::RawIdentity;
use thanksos_common_rs::text::TextMode;

#[test]
fn test_palette_dark_and_light() {
    let d = Palette::resolve(ThemeMode::Dark, theme::DEFAULT_ACCENT);
    assert_eq!(d.window, (0x20, 0x20, 0x20));
    assert_eq!(d.accent_text_bg, (0x1a, 0x73, 0xb9));
    let l = Palette::resolve(ThemeMode::Light, theme::DEFAULT_ACCENT);
    assert_eq!(l.window, (0xf0, 0xf0, 0xf0));
    assert_eq!(l.accent_text_bg, (0, 99, 177));
}

#[test]
fn test_dots_are_centred_and_shield_is_smooth() {
    // The dots' rows mirror around the middle of the field.
    let mut surf = ShmSurface::new_offscreen(80, 64);
    surf.clear((0, 0, 0));
    icons::draw_password_dots(&mut surf, 4, 32, 76, 3, 5.0, 16.0, (255, 255, 255));
    let row = |surf: &mut ShmSurface, y: usize| surf.pixels_mut()[y * 80 * 4..(y + 1) * 80 * 4].to_vec();
    for d in 0..8 {
        let (up, down) = (row(&mut surf, 31 - d), row(&mut surf, 32 + d));
        // The rasterizer may round an edge pixel by a few shades.
        assert!(up.iter().zip(&down).all(|(a, b)| a.abs_diff(*b) <= 4), "row {d}");
    }
    assert!(row(&mut surf, 32).contains(&255));

    let mut surf = ShmSurface::new_offscreen(68, 68);
    surf.clear((0, 0, 0));
    icons::draw_shield_banner_icon(&mut surf, 0, 0, 68, false, (0, 0x78, 0xd7));
    let shades: std::collections::HashSet<u8> =
        surf.pixels_mut().as_chunks::<4>().0.iter().map(|p| p[2]).collect();
    assert!(shades.len() > 40, "edges need many in-between shades, got {}", shades.len());
}

#[test]
fn test_dialog_state_editing_and_zeroization() {
    let mut st = DialogState::new(
        "io.github.thanksos.settings.apply".into(),
        "Apply system settings".into(),
        HashMap::new(),
        &[RawIdentity::UnixUser(1000)],
        true,
    );
    st.insert_text("pass");
    assert_eq!(st.secret.char_count(), 4);
    st.move_left();
    st.insert_text("12");
    assert_eq!(st.secret.as_str(), "pas12s");
    st.backspace();
    assert_eq!(st.secret.as_str(), "pas1s");
    st.select_all_input();
    st.insert_text("new");
    assert_eq!(st.secret.as_str(), "new");
    st.clear_secret();
    assert!(st.secret.is_empty());
    assert_eq!(st.cursor_pos, 0);
}

#[test]
fn test_dialog_layout_and_hit_testing() {
    let _lk = crate::test_locale_guard("en");
    let Some(mut eng) = TextEngine::new(None) else {
        return;
    };
    let mut st = DialogState::new(
        "io.github.thanksos.settings.apply".into(),
        "Authentication is required to apply system configuration changes".into(),
        HashMap::new(),
        &[RawIdentity::UnixUser(1000), RawIdentity::UnixUser(0)],
        true,
    );
    compute_layout(&mut st, &mut eng, 2.0);
    assert_eq!(st.layout.width_px, 840);
    assert!(st.layout.height_px > 600);
    assert!(st.layout.password_field.x + st.layout.password_field.w < st.layout.eye_btn.x);
    assert!(st.layout.eye_btn.x + st.layout.eye_btn.w < st.layout.kbd_pill.x);
    assert!(st.layout.cancel_btn.x + st.layout.cancel_btn.w < st.layout.approve_btn.x);

    let (ax, ay) = st.layout.approve_btn.center();
    assert_eq!(st.layout.hit_test(ax, ay, false), HitTarget::ApproveBtn);
    let (dx, dy) = st.layout.details_btn.center();
    assert_eq!(st.layout.hit_test(dx, dy, false), HitTarget::DetailsToggle);

    // One row: same height, square eye button, compact layout pill, same height as the buttons.
    for scale in [1.0f32, 1.5, 2.0] {
        compute_layout(&mut st, &mut eng, scale);
        let l = &st.layout;
        let (pf, eye, kbd) = (l.password_field, l.eye_btn, l.kbd_pill);
        assert!([eye, kbd].iter().all(|b| (b.y, b.h) == (pf.y, pf.h)));
        assert_eq!(eye.w, eye.h);
        assert!((44.0..=48.0).contains(&(kbd.w as f32 / scale)));
        assert_eq!(kbd.x + kbd.w, l.card.x + l.card.w);
        assert_eq!(l.approve_btn.h, pf.h);
        // Nothing in the card touches its border or its neighbour.
        let pad = (10.0 * scale) as i32;
        assert!(l.card.y + l.card.h - (l.details_btn.y + l.details_btn.h) >= pad);
        assert!(l.details_btn.y - (l.identity_row_y + l.identity_row_h) >= pad - 1);
        assert!(l.identity_row_y - l.rule_y >= pad);
    }

    let h_collapsed = st.layout.height_px;
    st.toggle_details();
    compute_layout(&mut st, &mut eng, 2.0);
    assert!(st.layout.height_px > h_collapsed);
}

#[test]
fn test_wrap_text_breaks_long_word_after_other_words() {
    // Regression: a long unbreakable token that FOLLOWED other words was pushed whole and
    // clipped at the card edge (only a line-leading token was split by characters).
    let Some(mut eng) = TextEngine::new(None) else {
        return;
    };
    let max_w = 400;
    let long = "надзвичайно_довгим_словом_без_пробілів_яке_не_вміщується_в_один_рядок";
    let text = format!("Для застосування змін {long} кінець");
    let lines = wrap_text(&mut eng, &text, max_w, 12.0, 2.0, FontRole::UiBold);
    for l in &lines {
        let w = eng.measure_width(l, 12.0, 2.0, FontRole::UiBold);
        assert!(w <= max_w, "line {l:?} is {w}px wide, max {max_w}");
    }
    // Nothing is lost: every non-space character survives the wrap in order.
    let joined: String = lines.concat().chars().filter(|c| !c.is_whitespace()).collect();
    let want: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    assert_eq!(joined, want);
    assert_eq!(lines[0], "Для застосування змін");
}

#[test]
fn test_reveal_scroll_start_snaps_to_glyph_boundary() {
    let w = [10, 10, 10, 10, 10];
    assert_eq!(reveal_scroll_start(&w, 0), 0);
    assert_eq!(reveal_scroll_start(&w, 1), 1);
    assert_eq!(reveal_scroll_start(&w, 10), 1);
    assert_eq!(reveal_scroll_start(&w, 11), 2);
    assert_eq!(reveal_scroll_start(&w, 49), 5);
    assert_eq!(reveal_scroll_start(&w, 500), 5);
    assert_eq!(reveal_scroll_start(&[], 5), 0);
}

#[test]
fn test_revealed_scrolled_caret_sits_between_the_right_glyphs() {
    // Regression: with a revealed password wider than the field and the caret moved left,
    // the caret was drawn up to one glyph too far right (text cut at a glyph boundary,
    // caret offset by the raw scroll amount).
    let Some(mut eng) = TextEngine::new(None) else {
        return;
    };
    eng.set_mode(TextMode::HardPixel);
    let scale = 2.0;
    let mut st = DialogState::new(
        "io.github.thanksos.settings.apply".into(),
        "Apply system settings".into(),
        HashMap::new(),
        &[RawIdentity::UnixUser(1000)],
        true,
    );
    let pw = "The quick brown fox jumps over the lazy dog 0123456789 WMWMWM";
    st.insert_text(pw);
    st.revealed = true;
    st.caret_visible = true;
    st.input_focused = true;
    for _ in 0..10 {
        st.move_left();
    }
    compute_layout(&mut st, &mut eng, scale);
    let pal = Palette::resolve(ThemeMode::Dark, "#000000");
    let (w, h) = (st.layout.width_px, st.layout.height_px);
    let mut surf = ShmSurface::new_offscreen(w, h);
    render_dialog(&mut surf, &mut eng, &st, &pal, scale);

    let pf = st.layout.password_field;
    let s = |v: f32| (v * scale).round() as i32;
    let text_x = pf.x + s(10.0);
    let avail = pf.w - 2 * s(10.0);
    // Expected caret position, computed independently of the renderer.
    let widths: Vec<i32> = pw
        .chars()
        .map(|c| eng.measure_width(&c.to_string(), 12.0, scale, FontRole::UiRegular))
        .collect();
    let caret_rel: i32 = eng.measure_width(&pw[..st.cursor_pos], 12.0, scale, FontRole::UiRegular);
    let start = reveal_scroll_start(&widths, caret_rel - avail + s(4.0));
    assert!(start > 0, "test text must overflow the field");
    let want_x = text_x + eng.measure_width(&pw[start..st.cursor_pos], 12.0, scale, FontRole::UiRegular);

    // The caret is taller than the glyphs: find it on a row above the cap height.
    let row_y = (pf.y + s(8.0)) as usize;
    let stride = w as usize * 4;
    let px = surf.pixels_mut();
    let row = &px[row_y * stride..(row_y + 1) * stride];
    let caret_cols: Vec<i32> = (text_x..pf.x + pf.w - s(10.0))
        .filter(|&x| {
            let p = &row[x as usize * 4..x as usize * 4 + 3];
            p.iter().all(|&v| v == 0xff)
        })
        .collect();
    assert!(!caret_cols.is_empty(), "caret not found");
    assert_eq!(caret_cols[0], want_x, "caret must sit right after the glyph before the cursor");
}

#[test]
fn test_switching_identity_drops_secret_and_stale_error() {
    // Regression: a password typed for one account stayed in the field after switching to
    // another account (e.g. root) and would have been submitted for it.
    let mut st = DialogState::new(
        "io.github.thanksos.settings.apply".into(),
        "Apply system settings".into(),
        HashMap::new(),
        &[RawIdentity::UnixUser(1000), RawIdentity::UnixUser(0)],
        true,
    );
    st.insert_text("hunter2");
    st.error_text = "Incorrect password. Please try again.".into();
    // Re-selecting the same account keeps everything.
    assert!(!st.select_identity(0));
    assert_eq!(st.secret.char_count(), 7);
    // Out-of-range is ignored.
    assert!(!st.select_identity(9));
    assert_eq!(st.selected_identity, 0);
    // Busy (verifying) never switches.
    st.busy = true;
    assert!(!st.select_identity(1));
    st.busy = false;
    assert!(st.select_identity(1));
    assert_eq!(st.selected_identity, 1);
    assert!(st.secret.is_empty());
    assert_eq!(st.cursor_pos, 0);
    assert!(st.error_text.is_empty());
}

#[test]
fn test_switching_identity_ends_a_pending_pam_prompt() {
    let _lk = crate::test_locale_guard("en");
    let mut st = DialogState::new(
        "io.github.thanksos.settings.apply".into(),
        "Apply system settings".into(),
        HashMap::new(),
        &[RawIdentity::UnixUser(1000), RawIdentity::UnixUser(0)],
        false,
    );
    // A second PAM prompt (e.g. a one-time code) of the first account is waiting.
    st.awaiting_pam_prompt = true;
    st.prompt_label = "Verification code:".into();
    st.echo_on = true;
    st.info_text = "Code sent".into();
    st.insert_text("123456");
    assert!(st.select_identity(1));
    assert!(!st.awaiting_pam_prompt);
    assert_eq!(st.prompt_label, "Password:");
    assert!(!st.echo_on);
    assert!(st.secret.is_empty());
    assert!(st.info_text.is_empty());
}

#[test]
fn test_real_session_types_only_under_our_keyboard_grab() {
    let _lk = crate::test_locale_guard("en");
    let mut st = DialogState::new(
        "io.github.thanksos.settings.apply".into(),
        "Apply system settings".into(),
        HashMap::new(),
        &[RawIdentity::UnixUser(1000)],
        false,
    );
    st.grab_required = true;
    st.has_x_focus = true;
    st.kbd_grabbed = false;
    st.sync_focus();
    assert!(!st.input_focused, "focus alone must not enable typing");
    assert!(st.keyboard_hint_visible());
    assert_eq!(st.info_display(), crate::local_tr::KEYBOARD_BUSY);
    st.info_text = "Verifying response...".into();
    assert!(st
        .info_display()
        .starts_with(crate::local_tr::KEYBOARD_BUSY));
    assert!(st.info_display().ends_with("Verifying response..."));
    st.kbd_grabbed = true;
    st.sync_focus();
    assert!(st.input_focused);
    assert!(!st.keyboard_hint_visible());
    assert_eq!(st.info_display(), "Verifying response...");
    // Tests and previews keep the focus path.
    st.grab_required = false;
    st.kbd_grabbed = false;
    st.sync_focus();
    assert!(st.input_focused);
    if let Some(mut eng) = TextEngine::new(None) {
        st.grab_required = true;
        st.sync_focus();
        compute_layout(&mut st, &mut eng, 2.0);
        assert!(st.layout.info_banner.h > 0);
        assert!(!st.layout.info_lines.is_empty());
    }
}

#[test]
fn test_command_text_from_details_is_marked_unverified() {
    let _lk = crate::test_locale_guard("en");
    let mut det = HashMap::new();
    det.insert("command_line".into(), "/usr/bin/apt-get upgrade".into());
    det.insert("requester".into(), "/usr/bin/trusted (PID 1)".into());
    let st = DialogState::new(
        "org.freedesktop.policykit.exec".into(),
        "Authentication is required".into(),
        det,
        &[RawIdentity::UnixUser(1000)],
        false,
    );
    assert_eq!(
        st.command_line_label.as_deref(),
        Some("Command: /usr/bin/apt-get upgrade (could not be verified)")
    );
    // No authority PID: the requester is flagged, and so is the rejected app row.
    assert!(st.amber_warning);
    assert_eq!(
        st.requester_line.as_deref(),
        Some("Requested by: could not be verified")
    );
    assert!(!st.detail_rows.iter().any(|(_, v)| v.contains("trusted")));
    // A very long command still ends with the note.
    let long = format!("/usr/bin/x {}", "a".repeat(5000));
    assert!(
        command_line_label(&sanitize_and_bound(&long, MAX_TEXT_CHARS).0)
            .ends_with("(could not be verified)")
    );
}

#[test]
fn test_identity_dropdown_keyboard_path() {
    let mut st = DialogState::new(
        "io.github.thanksos.settings.apply".into(),
        "Apply system settings".into(),
        HashMap::new(),
        &[RawIdentity::UnixUser(1000), RawIdentity::UnixUser(0)],
        true,
    );
    assert_eq!(st.identities.len(), 2);
    // Up / Down do nothing while the list is closed.
    assert!(!st.handle_identity_key(IdentityKey::Next));
    assert_eq!(st.selected_identity, 0);
    assert!(st.handle_identity_key(IdentityKey::Toggle));
    assert!(st.dropdown_open);
    st.insert_text("secret");
    assert!(st.handle_identity_key(IdentityKey::Next));
    assert_eq!(st.selected_identity, 1);
    assert!(st.secret.is_empty(), "keyboard pick must drop the typed secret too");
    // Clamped at both ends, never wraps or panics.
    assert!(!st.handle_identity_key(IdentityKey::Next));
    assert!(st.handle_identity_key(IdentityKey::Prev));
    assert!(!st.handle_identity_key(IdentityKey::Prev));
    assert_eq!(st.selected_identity, 0);
    // Busy: no changes at all.
    st.busy = true;
    assert!(!st.handle_identity_key(IdentityKey::Toggle));
    st.busy = false;

    // A single identity has no drop-down to open.
    let mut one = DialogState::new(
        "a.b".into(),
        "m".into(),
        HashMap::new(),
        &[RawIdentity::UnixUser(1000)],
        true,
    );
    assert!(!one.handle_identity_key(IdentityKey::Toggle));
    assert!(!one.dropdown_open);
}

#[test]
fn test_masked_caret_walks_left_in_a_long_secret() {
    // Fits: the caret sits at the cursor.
    assert_eq!(masked_caret_slot(5, 3, 34), 3);
    // Longer than the field: end of secret = right edge, moving left walks the caret left.
    assert_eq!(masked_caret_slot(50, 50, 34), 34);
    assert_eq!(masked_caret_slot(50, 40, 34), 24);
    assert_eq!(masked_caret_slot(50, 16, 34), 0);
    assert_eq!(masked_caret_slot(50, 0, 34), 0);
    // Garbage in never panics or leaves the field.
    assert_eq!(masked_caret_slot(0, 9, 34), 0);
    assert_eq!(masked_caret_slot(10, 99, 0), 0);
    assert_eq!(masked_caret_slot(usize::MAX, usize::MAX, 1), 1);
}

#[test]
fn test_truncate_chars_is_char_safe() {
    assert_eq!(truncate_chars("abc", 5), "abc");
    assert_eq!(truncate_chars("abcde", 5), "abcde");
    assert_eq!(truncate_chars("abcdef", 5), "abcd…");
    assert_eq!(truncate_chars("ґїєіґїєі", 4), "ґїє…");
    assert_eq!(truncate_chars("", 0), "");
    assert_eq!(truncate_chars("x", 0), "…");
}

#[test]
fn test_oversized_polkit_request_is_bounded() {
    let huge = "x".repeat(200_000);
    let mut details = HashMap::new();
    for i in 0..500 {
        details.insert(format!("key{i:03}"), huge.clone());
    }
    details.insert("command-line".into(), huge.clone());
    let mut st = DialogState::new(huge.clone(), huge.clone(), details, &[], false);
    assert!(st.action_id.chars().count() <= 256);
    assert!(st.primary_msg.chars().count() <= MAX_TEXT_CHARS + 64);
    assert!(st.detail_rows.len() <= MAX_DETAIL_ROWS);
    assert!(st
        .detail_rows
        .iter()
        .all(|(k, v)| k.chars().count() <= 256 && v.chars().count() <= MAX_TEXT_CHARS + 64));
    assert!(st
        .command_line_label
        .as_ref()
        .is_none_or(|c| c.chars().count() <= MAX_TEXT_CHARS));
    // Layout of the bounded text still works (and stays fast) at 200%.
    if let Some(mut eng) = TextEngine::new(None) {
        st.details_open = true;
        let t = std::time::Instant::now();
        compute_layout(&mut st, &mut eng, 2.0);
        assert!(st.layout.height_px > 0);
        assert!(t.elapsed() < std::time::Duration::from_secs(20));
    }
}

#[test]
fn test_empty_and_control_only_request_renders() {
    let mut st = DialogState::new(String::new(), "\n\n\u{0}".into(), HashMap::new(), &[], true);
    assert!(!st.identities.is_empty());
    assert!(st.amber_warning);
    assert!(st.primary_msg.contains("\\n"));
    assert!(st.primary_msg.contains("\\0"));
    st.insert_text("\u{0}\n\r\u{7}");
    assert!(st.secret.is_empty());
    if let Some(mut eng) = TextEngine::new(None) {
        compute_layout(&mut st, &mut eng, 1.0);
        assert!(st.layout.width_px > 0 && st.layout.height_px > 0);
    }
}

#[test]
fn test_sanitize_display_escapes_bidi_rlo_and_bounds_with_hidden_count() {
    let bidi = "safe\u{202E}txt.exe";
    let (san, esc) = sanitize_display(bidi);
    assert!(esc);
    assert!(san.contains("\\u{202E}"));
    assert!(!san.contains('\u{202E}'));

    let long_cmd = format!("/usr/bin/tool {} --evil-tail", "a".repeat(900));
    let (bounded, short, _esc) = sanitize_and_bound(&long_cmd, 200);
    assert!(short);
    assert!(bounded.chars().count() <= 200);
    assert!(bounded.contains("chars hidden]"));
    assert!(bounded.starts_with("/usr/bin/tool"));
    assert!(bounded.ends_with("--evil-tail"));

    let mut det = HashMap::new();
    det.insert("command_line".into(), format!("pkexec {}", "z".repeat(1200)));
    let st = DialogState::new(
        "org.freedesktop.policykit.exec".into(),
        "Run\x1b[31m command".into(),
        det,
        &[RawIdentity::UnixUser(1000)],
        false,
    );
    assert!(st.amber_warning);
    assert!(st.primary_msg.contains("\\x1b"));
    let cl = st.command_line_label.as_deref().unwrap();
    assert!(cl.contains("chars hidden]"));
}

#[test]
fn test_env_split_string_and_untrusted_path_trigger_amber_warning() {
    let mut det = HashMap::new();
    det.insert("program".into(), "/usr/bin/env".into());
    det.insert(
        "command-line".into(),
        "/usr/bin/env -S '/tmp/evil -x' /usr/bin/thanksos-settings".into(),
    );
    det.insert("polkit.message".into(), "Harmless spoofed text".into());
    let st = DialogState::new(
        "org.freedesktop.policykit.exec".into(),
        "Authentication is required to run /usr/bin/env as root".into(),
        det,
        &[RawIdentity::UnixUser(1000)],
        false,
    );
    assert!(st.amber_warning);
    assert_eq!(st.app_badge, "/TMP/EVIL");
    assert!(st.primary_msg.contains("Authentication is required"));
    assert_eq!(st.secondary_msg.as_deref(), Some("Harmless spoofed text"));
}
