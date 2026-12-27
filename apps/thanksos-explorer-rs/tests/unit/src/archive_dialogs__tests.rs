// Tests moved from src/archive_dialogs.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::text::TextMode;
use std::collections::HashSet;

const SCALES: [f32; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];

fn px(surf: &ShmSurface, x: i32, y: i32) -> Rgb {
    let i = ((y as u32 * surf.width() + x as u32) * 4) as usize;
    let p = surf.pixels();
    (p[i + 2], p[i + 1], p[i])
}

#[test]
fn archive_dialogs_name_follows_the_format() {
    assert_eq!(full_name("Photos", ArchiveFormat::Zip), "Photos.zip");
    assert_eq!(full_name("Photos.zip", ArchiveFormat::Zip), "Photos.zip");
    assert_eq!(full_name("Photos.ZIP", ArchiveFormat::Zip), "Photos.zip");
    assert_eq!(full_name("Звіт 2026", ArchiveFormat::TarZst), "Звіт 2026.tar.zst");
    assert_eq!(full_name(".zip", ArchiveFormat::Zip), ".zip.zip", "a lone extension is the name");
    let mut st = CompressState::new("Photos", 4, false);
    st.stem.push_str(".zip");
    st.set_format(1);
    assert_eq!(st.fmt(), ArchiveFormat::TarZst);
    assert_eq!(st.stem, "Photos", "the typed .zip goes away when the format changes");
    assert_eq!(st.choice().unwrap().name, "Photos.tar.zst");
}

#[test]
fn archive_dialogs_validation() {
    assert_eq!(validate_compress("a", ArchiveFormat::Zip, "x", "x"), Ok(()));
    assert_eq!(validate_compress("  ", ArchiveFormat::Zip, "", ""), Err(CompressProblem::EmptyName));
    assert_eq!(validate_compress("a/b", ArchiveFormat::Zip, "", ""), Err(CompressProblem::BadName));
    assert_eq!(validate_compress("..", ArchiveFormat::Tar, "", ""), Err(CompressProblem::BadName));
    assert_eq!(validate_compress("a", ArchiveFormat::SevenZ, "x", "y"), Err(CompressProblem::Mismatch));
    assert_eq!(validate_compress("a", ArchiveFormat::TarGz, "x", "y"), Ok(()), "no password field for tar");
}

#[ignore = "locale pack cut"]
#[test]
fn archive_dialogs_state_cycles_and_passwords() {
    let mut st = CompressState::new("a", 6, true);
    assert_eq!(thread_label_in("en", 0, 6, false), "Auto (6)");
    assert_eq!(thread_label_in("uk", 0, 6, false), "Авто (6)");
    assert!(thread_label_in("en", 0, 6, true).contains("background cores only"));
    assert!(thread_label_in("uk", 0, 6, true).contains("лише фонові ядра"));
    assert_eq!(thread_label_in("uk", 3, 6, true), "3");
    st.cycle(Focus::Threads, -1);
    assert_eq!(st.threads, 6, "left from Auto wraps to the highest count");
    st.cycle(Focus::Threads, 1);
    assert_eq!(st.threads, 0);
    st.cycle(Focus::Level, 1);
    assert_eq!(LEVELS[st.level_i], Level::Maximum);
    st.cycle(Focus::Format, -1);
    assert_eq!(st.fmt(), ArchiveFormat::Tar);
    assert!(!st.focus_order().contains(&Focus::Password), "tar takes no password");

    st.set_format(5);
    assert_eq!(st.fmt(), ArchiveFormat::SevenZ);
    st.focus = Focus::Password;
    for ch in "пароль1".chars() {
        assert!(st.type_char(ch));
    }
    st.focus = Focus::Repeat;
    st.type_char('п');
    assert_eq!(st.shown_problem(), Some(CompressProblem::Mismatch));
    assert!(st.choice().is_none(), "a mismatch blocks OK");
    st.backspace(true);
    for ch in "пароль1".chars() {
        st.type_char(ch);
    }
    assert!(st.toggle(Focus::EncryptNames));
    let c = st.choice().unwrap();
    assert_eq!(c.password.as_deref().map(|p| p.as_slice()), Some("пароль1".as_bytes()));
    assert!(c.encrypt_names && c.store_symlinks && c.one_file_system);
    assert_eq!(c.name, "a.7z");

    // Switching to a format without encryption wipes both fields.
    st.set_format(0);
    st.set_format(3);
    assert!(st.pw.is_empty() && st.repeat.is_empty());
    assert!(!st.encrypt_names);
    assert!(st.choice().unwrap().password.is_none());

    // The buffer never reallocates: it stops at its capacity.
    st.set_format(0);
    st.focus = Focus::Password;
    let cap = st.pw.capacity();
    while st.type_char('ї') {}
    assert_eq!(st.pw.capacity(), cap);
    assert!(st.pw.len() <= PW_CAP);
    st.wipe();
    assert!(st.pw.is_empty());
}

#[test]
fn archive_dialogs_focus_order_wraps() {
    let mut st = CompressState::new("a", 2, false);
    st.focus = Focus::OneFs;
    st.step_focus(false);
    assert_eq!(st.focus, Focus::Name);
    st.step_focus(true);
    assert_eq!(st.focus, Focus::OneFs);
    st.focus = Focus::Threads;
    st.step_focus(false);
    assert_eq!(st.focus, Focus::Password, "zip has the password fields");
}

#[test]
fn archive_dialogs_layout_is_snapped_and_seamless() {
    for s in SCALES {
        let lay = compress_layout(s, 100.0, 88.0, 88.0);
        // Label strip and box share an edge (8 px gap is logical, then the box starts at the label column end).
        assert_eq!(lay.boxes[0].0, snap(PAD + 100.0, s));
        // Every box ends at the same right edge.
        let right = snap(C_W - PAD, s);
        for b in lay.boxes {
            assert_eq!(b.0 + b.2, right, "scale {s}");
        }
        assert_eq!(lay.name.0 + lay.name.2, right);
        assert_eq!(lay.cancel.0 + lay.cancel.2, right);
        assert_eq!(lay.cancel.1 + lay.cancel.3, snap(C_H - PAD, s));
        assert!(lay.ok.0 + lay.ok.2 < lay.cancel.0);
        // Rows never overlap.
        for i in 1..5 {
            assert!(lay.boxes[i].1 >= lay.boxes[i - 1].1 + lay.boxes[i - 1].3);
        }
        assert!(lay.checks[2].1 + lay.checks[2].3 <= lay.ok.1);

        let bl = budget_layout(s, 3, 110.0, 88.0);
        assert_eq!(bl.band, (0, 0, snap(B_W, s), snap(BAND_H, s)));
        assert!(bl.check.1 + bl.check.3 <= bl.extract.1);
        assert_eq!(bl.cancel.1 + bl.cancel.3, snap(bl.h_log - PAD, s));
    }
    // More lines make a taller dialog, capped at the maximum.
    assert!(budget_layout(1.0, 5, 100.0, 88.0).h_log > budget_layout(1.0, 1, 100.0, 88.0).h_log);
    assert_eq!(budget_layout(1.0, 50, 100.0, 88.0), budget_layout(1.0, MAX_LINES, 100.0, 88.0));
}

/// Every label of the Compress dialog, the zip-bomb warning and the password prompt fits
/// its box in English and Ukrainian at every scale, and nothing overlaps.
#[ignore = "locale pack cut"]
#[test]
fn archive_dialogs_labels_fit_in_en_and_uk() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    text.set_mode(TextMode::HardPixel);
    let ui = FontRole::UiRegular;
    for loc in ["en", "uk"] {
        for s in SCALES {
            let labels = compress_labels_in(loc);
            let ok_w = button_w_log(&mut text, labels.ok, 88.0, s);
            let cancel_w = button_w_log(&mut text, labels.cancel, 88.0, s);
            let lay = compress_layout(s, label_w_log(&mut text, &labels, s), ok_w, cancel_w);
            let ctx = format!("{loc} at {s}");
            let mut w = |t: &str, px: f32, role: FontRole| text.measure_width(t, px, s, role);
            assert!(w(labels.name, 12.0, ui) <= lay.name_label.2, "name label, {ctx}");
            for (i, l) in labels.rows.iter().enumerate() {
                assert!(w(l, 12.0, ui) <= lay.labels[i].2, "{l}, {ctx}");
                assert!(lay.labels[i].0 + lay.labels[i].2 <= lay.boxes[i].0, "label and box overlap, {ctx}");
            }
            // Chooser values sit between the two arrows.
            let (inset, half) = (snap(8.0, s), snap(4.0, s));
            let room = lay.boxes[0].2 - 2 * (inset * 2 + half);
            let mut values: Vec<String> = COMPRESS_FORMATS.iter().map(|f| f.extension().to_string()).collect();
            values.extend(LEVELS.iter().map(|l| level_label(*l, loc).to_string()));
            values.push(thread_label_in(loc, 0, 128, false));
            values.push(thread_label_in(loc, 0, 128, true));
            for v in &values {
                assert!(w(v, 12.0, ui) <= room, "{v}, {ctx}");
            }
            assert!(w(labels.no_password, 12.0, ui) <= lay.boxes[3].2 - 2 * inset, "{ctx}");
            for p in [CompressProblem::EmptyName, CompressProblem::BadName, CompressProblem::Mismatch] {
                assert!(w(p.message(loc), 11.0, ui) <= lay.error.2, "{}, {ctx}", p.message(loc));
            }
            let box_sz = snap(13.0, s);
            for (i, l) in labels.checks.iter().enumerate() {
                let r = lay.checks[i];
                assert!(w(l, 12.0, ui) <= r.2 - box_sz - snap(8.0, s), "{l}, {ctx}");
            }
            assert!(lay.ok.0 >= snap(PAD, s), "{ctx}");
            assert!(lay.ok.0 + lay.ok.2 < lay.cancel.0, "{ctx}");
            assert!(w(labels.ok, 12.0, ui) + snap(16.0, s) <= lay.ok.2, "{ctx}");
            assert!(w(labels.cancel, 12.0, ui) + snap(16.0, s) <= lay.cancel.2, "{ctx}");

            // Zip-bomb warning.
            let words = budget_text_in(loc);
            let ex_w = button_w_log(&mut text, words.extract, 96.0, s);
            let ca_w = button_w_log(&mut text, words.cancel, 88.0, s);
            let bl = budget_layout(s, 3, ex_w, ca_w);
            let mut w = |t: &str, px: f32, role: FontRole| text.measure_width(t, px, s, role);
            assert!(w(words.title, 13.0, FontRole::UiBold) <= bl.band.2 - 2 * snap(PAD, s), "title, {ctx}");
            assert!(w(words.understand, 12.0, ui) <= bl.check.2 - box_sz - snap(8.0, s), "{ctx}");
            assert!(bl.extract.0 >= snap(PAD, s), "{ctx}");
            assert!(bl.extract.0 + bl.extract.2 < bl.cancel.0, "{ctx}");
            assert!(w(words.extract, 12.0, ui) + snap(16.0, s) <= bl.extract.2, "{ctx}");

            // Password prompt.
            for t in password_texts_in(loc) {
                assert!(w(t, 12.0, ui) <= snap(P_W - 2.0 * PAD, s), "{t}, {ctx}");
            }
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn archive_dialogs_text_is_ukrainian() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/archive_dialogs.rs"));
    let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    let mut pairs = 0;
    for chunk in code.split("tl_in(loc, \"").skip(1) {
        let mut it = chunk.splitn(3, "\", \"");
        let (Some(_en), Some(rest)) = (it.next(), it.next()) else { continue };
        let uk = rest.split('"').next().unwrap();
        assert!(uk.chars().any(|c| ('а'..='я').contains(&c) || ('А'..='Я').contains(&c) || "іїєґІЇЄҐ".contains(c)), "{uk}");
        pairs += 1;
    }
    assert!(pairs >= 20, "{pairs}");
    for chunk in code.split("i18n::tr_locale(loc, \"").skip(1) {
        let en = chunk.split('"').next().unwrap();
        assert_ne!(i18n::tr_dyn_locale("uk", en), en, "{en}");
    }
    assert!(!crate::archive_text::tests::has_russian_letters(src));
}

#[test]
fn archive_dialogs_wrap_words() {
    let mut m = |s: &str| s.chars().count() as i32;
    assert_eq!(wrap_words("one two three", 7, &mut m), vec!["one two", "three"]);
    assert_eq!(wrap_words("abcdefghij", 4, &mut m), vec!["abcd", "efgh", "ij"]);
    assert_eq!(wrap_words("", 10, &mut m), vec![""]);
    assert_eq!(wrap_words("a\nb", 10, &mut m), vec!["a", "b"]);
}

#[test]
fn archive_dialogs_render_hard_pixels_off_screen() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    text.set_mode(TextMode::HardPixel);
    let pal = ExplorerPalette::for_mode(true, thanksos_common_rs::theme::DEFAULT_ACCENT);
    for s in SCALES {
        // Compress dialog with a password mismatch on screen.
        let labels = compress_labels();
        let lay = compress_layout(s, label_w_log(&mut text, &labels, s), 88.0, 88.0);
        let mut st = CompressState::new("Звіт", 8, false);
        st.focus = Focus::Password;
        st.type_char('a');
        st.focus = Focus::Repeat;
        st.type_char('b');
        let mut surf = ShmSurface::new_offscreen(snap(C_W, s) as u32, snap(C_H, s) as u32);
        paint_compress(&mut surf, &mut text, &pal, s, &st, &lay, &labels, 0);
        let shots = std::env::var_os("THANKSOS_ARCHIVE_DIALOG_SHOTS").map(std::path::PathBuf::from);
        if let Some(d) = &shots {
            let _ = surf.save_png(&d.join(format!("compress-{}.png", (s * 100.0) as u32)));
        }
        let er = lay.error;
        let mut red = false;
        for y in er.1..er.1 + er.3 {
            for x in er.0..er.0 + er.2 {
                red |= px(&surf, x, y) == WARN_RED;
            }
        }
        assert!(red, "inline error is red at scale {s}");
        // Hard pixels: the name field only holds field, border, text, caret and the grey extension.
        let nr = lay.name;
        let mut colours = HashSet::new();
        for y in nr.1..nr.1 + nr.3 {
            for x in nr.0..nr.0 + nr.2 {
                colours.insert(px(&surf, x, y));
            }
        }
        assert!(colours.len() <= 4, "no antialiasing in the name field at {s}: {colours:?}");
        // Uniform field border: the same width on all four sides.
        let b = snap_border(1.0, s);
        let fr = lay.boxes[0];
        for k in 0..b {
            assert_eq!(px(&surf, fr.0 + k, fr.1 + fr.3 / 2), pal.button_border);
            assert_eq!(px(&surf, fr.0 + fr.2 - 1 - k, fr.1 + fr.3 / 2), pal.button_border);
            assert_eq!(px(&surf, fr.0 + fr.2 / 2, fr.1 + k), pal.button_border);
            assert_eq!(px(&surf, fr.0 + fr.2 / 2, fr.1 + fr.3 - 1 - k), pal.button_border);
        }
        assert_ne!(px(&surf, fr.0 + b, fr.1 + fr.3 / 2), pal.button_border);

        // Budget warning: a solid red band with square corners across the full width.
        let words = budget_text();
        let lines = summary_lines(&mut text, "This archive expands to 40 GB from 4 MB (10000:1). Over the limit of 20 GB.", s);
        let bl = budget_layout(s, lines.len(), 110.0, 88.0);
        let mut surf = ShmSurface::new_offscreen(snap(bl.w_log, s) as u32, snap(bl.h_log, s) as u32);
        paint_budget(&mut surf, &mut text, &pal, s, &bl, &words, "bomb.zip", &lines, false, 0);
        if let Some(d) = &shots {
            let _ = surf.save_png(&d.join(format!("budget-{}.png", (s * 100.0) as u32)));
        }
        let w = surf.width() as i32;
        assert_eq!(px(&surf, 0, 0), WARN_RED);
        assert_eq!(px(&surf, w - 1, 0), WARN_RED);
        assert_eq!(px(&surf, 0, bl.band.3 - 1), WARN_RED);
        assert_eq!(px(&surf, w - 1, bl.band.3 - 1), WARN_RED);
        assert_eq!(px(&surf, 0, bl.band.3), pal.dialog);
        let mut band = HashSet::new();
        for y in 0..bl.band.3 {
            for x in 0..w {
                band.insert(px(&surf, x, y));
            }
        }
        assert!(band.len() <= 2, "band has red and white only at {s}: {band:?}");
    }
}
