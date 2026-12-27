// Tests moved from src/vt.rs (module `tests`). Compiled only in test builds.
use super::*;

/// Chaos: every CSI final byte with hostile parameters (huge, zero, overflowing,
/// many params, private / secondary prefixes), truncated UTF-8 and runaway OSC
/// must never panic (debug builds trap integer overflow) and must keep the cursor
/// inside the grid, also after resizing to the minimum size.
#[test]
fn test_chaos_hostile_sequences_never_panic() {
    let huge = [
        "0",
        "1",
        "65535",
        "4294967295",
        "18446744073709551615",
        "99999999999999999999999",
        "",
        "-1",
    ];
    let prefixes = ["", "?", ">", "!", "=", " "];
    for (cols, rows) in [(80usize, 24usize), (10, 4), (1, 1)] {
        let mut vt = TerminalGrid::new(cols, rows, true);
        for fin in 0x40u8..=0x7e {
            for pre in prefixes {
                for h in huge {
                    let seq = format!("\x1b[{pre}{h};{h};{h}{}", fin as char);
                    vt.feed(seq.as_bytes());
                    vt.feed(b"x\xe2\x82\xd0\x1b]0;\x01\x02t\x07");
                    assert!(vt.cur_row < vt.rows, "row {} >= {} after {seq:?}", vt.cur_row, vt.rows);
                    assert!(vt.cur_col < vt.cols, "col {} >= {} after {seq:?}", vt.cur_col, vt.cols);
                    assert!(vt.scroll_top <= vt.scroll_bottom && vt.scroll_bottom < vt.rows);
                }
            }
        }
        let many: String = (0..500).map(|i| format!("{i};")).collect();
        vt.feed(format!("\x1b[{many}m\x1b[38;5;999999m\x1b[38;2;999;-1;3m").as_bytes());
        vt.feed(b"\x1b[?1049h\x1b[999;999r\x1b[5;2r\x1b[?1049l");
        vt.feed(&vec![b'A'; 10_000]);
        let mut osc = b"\x1b]2;".to_vec();
        osc.extend(std::iter::repeat_n(b'z', 100_000));
        osc.push(0x07);
        vt.feed(&osc);
        assert!(vt.title.chars().count() <= 64);
        vt.feed("\x1b]0;a\u{9b}b\x01c\x07".as_bytes());
        assert_eq!(vt.title, "abc");
        vt.feed(b"\x1b]52;c;!!!not-base64!!!\x07\x1b]133;B\x07\x1b]8;;javascript:alert(1)\x07");
        assert!(vt.hyperlinks.iter().all(|u| !u.starts_with("javascript:")));
        vt.resize(1, 1);
        vt.feed("日本😀й\u{301}\x1b[6n".as_bytes());
        assert!(vt.cur_row < vt.rows && vt.cur_col < vt.cols);
    }
}

#[test]
fn test_vt_truecolor_cyrillic_alt_screen_and_scrollback() {
    let mut vt = TerminalGrid::new(80, 24, true);
    vt.feed("\x1b[38;2;6;182;212mПривіт Київ є і ї ґ\x1b[0m\r\n".as_bytes());
    assert_eq!(vt.cells[0].ch, 'П');
    assert_eq!(vt.cells[0].fg, (6, 182, 212));
    // Alternate screen switches and restores cleanly
    vt.feed(b"\x1b[?1049hVIM");
    assert!(vt.alt_screen);
    assert_eq!(vt.cells[0].ch, 'V');
    vt.feed(b"\x1b[?1049l");
    assert!(!vt.alt_screen);
    assert_eq!(vt.cells[0].ch, 'П');
}

#[test]
fn test_word_bounds_and_search() {
    let mut vt = TerminalGrid::new(40, 6, true);
    vt.feed("hello world_123 Привіт\r\nsecond Hello line\r\n".as_bytes());
    assert_eq!(vt.word_bounds_at(0, 7), (6, 14)); // "world_123"
    assert_eq!(vt.word_bounds_at(0, 17), (16, 21)); // "Привіт"
    let matches_ci = vt.search("hello", false);
    assert_eq!(matches_ci.len(), 2);
    let matches_cs = vt.search("Hello", true);
    assert_eq!(matches_cs.len(), 1);
    assert_eq!(matches_cs[0].abs_row, 1);
}

#[test]
fn test_scroll_region_and_theme_switch() {
    let mut vt = TerminalGrid::new(20, 6, true);
    vt.feed(b"HDR\r\nL1\r\nL2\r\nL3\r\nL4\r\nFTR");
    vt.feed(b"\x1b[2;5r\x1b[5;1H\nNEW");
    // Header row 0 and footer row 5 untouched
    assert_eq!(vt.cells[0].ch, 'H');
    assert_eq!(vt.cells[5 * 20].ch, 'F');
    // Theme switch remaps default bg/fg
    vt.set_theme(false);
    assert_eq!(vt.default_bg, LIGHT_TERM_BG);
    assert_eq!(vt.cells[0].bg, LIGHT_TERM_BG);
}

#[test]
fn test_mouse_reporting_modes_and_sgr_x10_encoding() {
    let mut vt = TerminalGrid::new(80, 24, true);
    assert_eq!(vt.mouse_mode, MouseMode::Off);
    assert!(!vt.mouse_sgr);
    assert!(!vt.focus_reporting);

    vt.feed(b"\x1b[?1000;1006;1004h");
    assert_eq!(vt.mouse_mode, MouseMode::Normal);
    assert!(vt.mouse_reporting_active());
    assert!(vt.mouse_sgr);
    assert!(vt.focus_reporting);

    // SGR press & release at col=9, row=4 (1-based: 10, 5)
    assert_eq!(
        encode_mouse_event(0, 9, 4, true, true, false, false, false, false).unwrap(),
        b"\x1b[<0;10;5M"
    );
    assert_eq!(
        encode_mouse_event(0, 9, 4, false, true, false, false, false, false).unwrap(),
        b"\x1b[<0;10;5m"
    );
    // Wheel up SGR
    assert_eq!(
        encode_mouse_event(64, 2, 3, true, true, false, false, false, false).unwrap(),
        b"\x1b[<64;3;4M"
    );
    // Classic X10 press & release
    assert_eq!(
        encode_mouse_event(0, 0, 0, true, false, false, false, false, false).unwrap(),
        vec![0x1b, b'[', b'M', 32, 33, 33]
    );
    assert_eq!(
        encode_mouse_event(0, 0, 0, false, false, false, false, false, false).unwrap(),
        vec![0x1b, b'[', b'M', 35, 33, 33]
    );

    vt.feed(b"\x1b[?1002h");
    assert_eq!(vt.mouse_mode, MouseMode::Button);
    assert!(vt.mouse_report_motion(true));
    assert!(!vt.mouse_report_motion(false));

    vt.feed(b"\x1b[?1003h");
    assert_eq!(vt.mouse_mode, MouseMode::Any);
    assert!(vt.mouse_report_motion(false));

    vt.feed(b"\x1b[?1003l\x1b[?1006l\x1b[?1004l");
    assert_eq!(vt.mouse_mode, MouseMode::Off);
    assert!(!vt.mouse_sgr);
    assert!(!vt.focus_reporting);
}

#[test]
fn test_da1_da2_dsr5n_and_sgr9_decsc_csi3j() {
    let mut vt = TerminalGrid::new(40, 6, true);
    // DA1, DA2, DSR 5n
    vt.feed(b"\x1b[c\x1b[0c\x1b[>c\x1b[5n");
    assert_eq!(
        vt.pending_replies,
        vec![
            b"\x1b[?62;22c".to_vec(),
            b"\x1b[?62;22c".to_vec(),
            b"\x1b[>0;115;0c".to_vec(),
            b"\x1b[0n".to_vec(),
        ]
    );

    // SGR 9 strikethrough + ESC 7/8 save/restore cursor & attrs
    vt.feed(b"\x1b[9;31mA\x1b7\x1b[0;32m\x1b[3;5HB\x1b8C");
    assert_eq!(vt.cells[0].ch, 'A');
    assert_ne!(vt.cells[0].attr & ATTR_STRIKE, 0);
    assert_eq!(vt.cells[1].ch, 'C');
    assert_ne!(vt.cells[1].attr & ATTR_STRIKE, 0);
    assert_eq!(vt.cells[1].fg, DARK_ANSI16[1]);

    // ESC M reverse index at top of screen scrolls down
    vt.feed(b"\x1b[1;1HTOP\x1b[1;1H\x1bMNEW");
    assert_eq!(vt.cells[0].ch, 'N');
    assert_eq!(vt.cells[40].ch, 'T');

    // Push scrollback and clear with CSI 3 J (scrollback cleared, screen kept)
    for i in 0..10 {
        vt.feed(format!("line {i}\r\n").as_bytes());
    }
    assert!(!vt.scrollback.is_empty());
    vt.feed(b"\x1b[3J");
    assert!(vt.scrollback.is_empty());
    assert_eq!(vt.scroll_offset, 0);
}

#[test]
fn test_osc52_base64_and_osc8_url_detection() {
    let mut vt = TerminalGrid::new(80, 6, true);
    // OSC 52 clipboard write ("hello THANKSOS")
    vt.feed(b"\x1b]52;c;aGVsbG8gVEhBTktTT1M=\x07");
    assert_eq!(vt.pending_clipboard.take().as_deref(), Some("hello THANKSOS"));

    // OSC 52 '?' read query MUST be ignored for security (no reply, no clipboard clobber)
    vt.pending_replies.clear();
    vt.feed(b"\x1b]52;c;?\x07");
    assert!(vt.pending_replies.is_empty());
    assert!(vt.pending_clipboard.is_none());

    // Plain URL detection with trailing punctuation stripped
    vt.feed(b"Visit (https://example.org/docs/guide), thanks.\r\n");
    let span = vt.url_at(0, 12).expect("plain https url");
    assert_eq!(span.url, "https://example.org/docs/guide");
    assert_eq!(span.start_col, 7);
    assert_eq!(span.end_col, 37);
    assert!(vt.url_at(0, 0).is_none());

    // OSC 8 explicit hyperlink (ST terminated)
    vt.feed(b"See \x1b]8;;https://thanksos.local/status\x1b\\Status Page\x1b]8;;\x1b\\ now\r\n");
    let osc8 = vt.url_at(1, 6).expect("osc8 hyperlink");
    assert_eq!(osc8.url, "https://thanksos.local/status");
    assert_eq!(osc8.start_col, 4);
    assert_eq!(osc8.end_col, 15);
    assert!(vt.url_at(1, 16).is_none());
}

fn row_text(vt: &TerminalGrid, r: usize) -> String {
    cells_text(&vt.cells[r * vt.cols..(r + 1) * vt.cols])
        .trim_end()
        .to_string()
}

#[test]
fn test_char_cells_widths() {
    assert_eq!(char_cells('a'), 1);
    assert_eq!(char_cells('ї'), 1);
    assert_eq!(char_cells('─'), 1);
    assert_eq!(char_cells('日'), 2);
    assert_eq!(char_cells('😀'), 2);
    assert_eq!(char_cells('\u{301}'), 0);
    assert_eq!(char_cells('\u{200d}'), 0);
    assert_eq!(char_cells('\u{fe0f}'), 0);
}

#[test]
fn test_wide_chars_take_two_cells_and_stay_in_step_with_shell() {
    let mut vt = TerminalGrid::new(20, 4, true);
    vt.feed("|日本|😀x".as_bytes());
    // 1 + 2 + 2 + 1 + 2 + 1 = 9 columns, exactly what readline's wcwidth assumes.
    assert_eq!(vt.cur_col, 9);
    assert_eq!(vt.cells[1].ch, '日');
    assert_eq!(vt.cells[2].ch, WIDE_SPACER);
    assert_eq!(vt.cells[3].ch, '本');
    assert_eq!(vt.cells[7].ch, WIDE_SPACER);
    assert_eq!(vt.cells[8].ch, 'x');
    // Extracted text never contains the spacer placeholder.
    assert_eq!(row_text(&vt, 0), "|日本|😀x");
    assert_eq!(vt.current_line_prefix(), "|日本|😀x");
    // Double-click on either half selects the whole CJK word.
    assert_eq!(vt.word_bounds_at(0, 2), (1, 4));
}

#[test]
fn test_wide_char_at_last_column_wraps_whole() {
    let mut vt = TerminalGrid::new(10, 4, true);
    vt.feed("123456789日".as_bytes());
    assert_eq!(row_text(&vt, 0), "123456789");
    assert_eq!(vt.cells[10].ch, '日');
    assert_eq!(vt.cells[11].ch, WIDE_SPACER);
    assert_eq!((vt.cur_row, vt.cur_col), (1, 2));
}

#[test]
fn test_overwriting_half_of_wide_char_clears_other_half() {
    let mut vt = TerminalGrid::new(10, 4, true);
    vt.feed("日本".as_bytes());
    // Overwrite the spacer of the first character.
    vt.feed(b"\x1b[1;2HX");
    assert_eq!(vt.cells[0].ch, ' ');
    assert_eq!(vt.cells[1].ch, 'X');
    assert_eq!(vt.cells[2].ch, '本');
    // Overwrite the left half of the second one.
    vt.feed(b"\x1b[1;3HY");
    assert_eq!(vt.cells[2].ch, 'Y');
    assert_eq!(vt.cells[3].ch, ' ');
    assert!(!row_text(&vt, 0).contains(WIDE_SPACER));
}

#[test]
fn test_combining_marks_do_not_advance_and_compose() {
    let mut vt = TerminalGrid::new(20, 4, true);
    // Decomposed Ukrainian letters (as stored by some file systems) and Latin e + acute.
    vt.feed("и\u{306}і\u{308}e\u{301}q\u{301}!".as_bytes());
    assert_eq!(row_text(&vt, 0), "йїéq!");
    assert_eq!(vt.cur_col, 5);
    // A mark at column 0 with nothing before it is ignored safely.
    let mut vt2 = TerminalGrid::new(10, 4, true);
    vt2.feed("\u{301}a".as_bytes());
    assert_eq!(row_text(&vt2, 0), "a");
}

#[test]
fn test_theme_switch_remaps_ansi_palette_colors() {
    let mut vt = TerminalGrid::new(40, 4, true);
    vt.feed(b"\x1b[33mY\x1b[43mB\x1b[0m\x1b[38;2;1;2;3mT\x1b[0m");
    assert_eq!(vt.cells[0].fg, DARK_ANSI16[3]);
    vt.set_theme(false);
    assert_eq!(vt.cells[0].fg, LIGHT_ANSI16[3], "yellow must be readable on white");
    assert_eq!(vt.cells[1].bg, LIGHT_ANSI16[3]);
    assert_eq!(vt.cells[2].fg, (1, 2, 3), "truecolor stays untouched");
    assert_eq!(vt.cells[5].bg, LIGHT_TERM_BG);
    vt.set_theme(true);
    assert_eq!(vt.cells[0].fg, DARK_ANSI16[3]);
    assert_eq!(vt.cells[1].bg, DARK_ANSI16[3]);
    // The pen color in use also follows the theme.
    vt.feed(b"\x1b[31m");
    vt.set_theme(false);
    assert_eq!(vt.cur_fg, LIGHT_ANSI16[1]);
}

#[test]
fn test_shrinking_height_moves_top_rows_to_scrollback() {
    let mut vt = TerminalGrid::new(20, 10, true);
    for i in 1..=9 {
        vt.feed(format!("line{i}\r\n").as_bytes());
    }
    vt.feed(b"$ ");
    assert_eq!(vt.cur_row, 9);
    vt.resize(20, 4);
    // Cursor line (the prompt) is still on screen, nothing was thrown away.
    assert_eq!(vt.cur_row, 3);
    assert_eq!(row_text(&vt, 3), "$");
    assert_eq!(row_text(&vt, 0), "line7");
    let sb: Vec<String> = vt
        .scrollback
        .iter()
        .map(|l| cells_text(l).trim_end().to_string())
        .collect();
    assert_eq!(sb, ["line1", "line2", "line3", "line4", "line5", "line6"]);
    // Growing back keeps the content in place.
    vt.resize(20, 10);
    assert_eq!(row_text(&vt, 0), "line7");
    assert_eq!(vt.cur_row, 3);
}

#[test]
fn test_shrinking_height_with_cursor_on_top_keeps_rows_in_place() {
    let mut vt = TerminalGrid::new(20, 10, true);
    vt.feed(b"top\r\nsecond");
    vt.resize(20, 4);
    assert!(vt.scrollback.is_empty());
    assert_eq!(row_text(&vt, 0), "top");
    assert_eq!((vt.cur_row, vt.cur_col), (1, 6));
}

#[test]
fn test_resize_inside_alt_screen_keeps_main_screen() {
    let mut vt = TerminalGrid::new(30, 8, true);
    vt.feed(b"MAIN-MARKER\r\n$ less file");
    vt.feed(b"\x1b[?1049h\x1b[HPAGER CONTENT");
    vt.resize(24, 6);
    vt.feed(b"\x1b[?1049l");
    assert!(!vt.alt_screen);
    assert_eq!(row_text(&vt, 0), "MAIN-MARKER");
    assert_eq!(row_text(&vt, 1), "$ less file");
    assert_eq!(vt.cells.len(), 24 * 6);
    assert_eq!(vt.cur_row, 1);
    // Same when shrinking below the saved cursor row: rows go to scrollback.
    let mut vt2 = TerminalGrid::new(30, 8, true);
    for i in 1..=7 {
        vt2.feed(format!("m{i}\r\n").as_bytes());
    }
    vt2.feed(b"$ vim");
    vt2.feed(b"\x1b[?1049hEDITOR");
    vt2.resize(30, 4);
    vt2.feed(b"\x1b[?1049l");
    assert_eq!(row_text(&vt2, 3), "$ vim");
    assert_eq!(row_text(&vt2, 0), "m5");
    assert_eq!(vt2.scrollback.len(), 4);
}

#[test]
fn test_osc52_strips_controls_and_osc7_rejects_remote_hosts() {
    let mut vt = TerminalGrid::new(80, 6, true);
    // "hi\x1b[201~\x07\nok" -> base64 "aGkbWzIwMX4HCm9r"
    vt.feed(b"\x1b]52;c;aGkbWzIwMX4HCm9r\x07");
    assert_eq!(vt.pending_clipboard.take().as_deref(), Some("hi[201~\nok"));

    // Remote host OSC 7 MUST be ignored
    vt.feed(b"\x1b]7;file://attacker.example/etc\x07");
    assert!(vt.cwd_uri.is_none());

    // Localhost / empty host OSC 7 is accepted
    vt.feed(b"\x1b]7;file://localhost/tmp\x07");
    assert_eq!(vt.cwd_uri.as_deref(), Some("file://localhost/tmp"));
    vt.feed(b"\x1b]7;file:///var/tmp\x07");
    assert_eq!(vt.cwd_uri.as_deref(), Some("file:///var/tmp"));

    // Local machine hostname is accepted
    let host = local_hostname();
    if !host.is_empty() {
        let seq = format!("\x1b]7;file://{host}/tmp\x07");
        vt.feed(seq.as_bytes());
        assert_eq!(vt.cwd_uri.as_deref(), Some(format!("file://{host}/tmp").as_str()));
    }

    // Security: OSC 8 must reject file:// URIs (preventing xdg-open execution of local files)
    assert!(is_safe_open_uri("https://example.com"));
    assert!(is_safe_open_uri("http://example.com"));
    assert!(is_safe_open_uri("mailto:user@example.com"));
    assert!(!is_safe_open_uri("file:///tmp/evil.desktop"));
    assert!(!is_safe_open_uri("file:///tmp/evil.AppImage"));
}
