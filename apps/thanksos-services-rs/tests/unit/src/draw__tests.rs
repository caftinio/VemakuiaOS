// Tests moved from src/draw.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn long_word_is_split_to_fit_and_prefers_slash_breaks() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let path = "/tmp/some/very/long/home/folder/.config/systemd/user/example-agent.service.d/90-thanksos-services.conf";
    let note = format!("Apply writes these settings to {path} (a drop-in).");
    let max_w = 260;
    let lines = wrap_text(&mut text, &note, max_w, 11.0, 1.0, FontRole::UiRegular);
    assert!(lines.len() > 2);
    for l in &lines {
        assert!(
            text.measure_width(l, 11.0, 1.0, FontRole::UiRegular) <= max_w,
            "line wider than the box: {l:?}"
        );
    }
    // Nothing is lost: joining the path pieces gives the path back.
    let joined: String = lines.concat();
    assert!(joined.replace(' ', "").contains(&path.replace(' ', "")));
    // Path pieces break right after a '/' where possible.
    assert!(lines.iter().filter(|l| l.contains('/')).any(|l| l.ends_with('/')));
    // Folding the overflow keeps the full text on the last line (for "…").
    let two = clamp_lines(lines.clone(), 2);
    assert_eq!(two.len(), 2);
    assert!(two[1].len() > lines[1].len());
    assert!(two[1].ends_with("(a drop-in)."));
    assert_eq!(clamp_lines(vec!["a".into()], 2), ["a"]);
    assert!(clamp_lines(vec!["a".into()], 0).is_empty());
    // Short text is unchanged.
    assert_eq!(
        wrap_text(&mut text, "two words", 400, 11.0, 1.0, FontRole::UiRegular),
        ["two words"]
    );
}

#[test]
fn band_save_restore_round_trips_and_clamps() {
    let mut surf = ShmSurface::new_offscreen(40, 30);
    surf.fill_rect(0, 0, 40, 30, (10, 20, 30));
    let band = save_band(&surf, 5, -4, 20, 10).expect("band inside surface");
    surf.fill_rect(0, 0, 40, 30, (200, 0, 0));
    restore_band(&mut surf, &band);
    let px = surf.pixels();
    let at = |x: usize, y: usize| &px[(y * 40 + x) * 4..(y * 40 + x) * 4 + 3];
    assert_eq!(at(5, 0), [30, 20, 10]); // BGR(A)
    assert_eq!(at(24, 5), [30, 20, 10]);
    assert_eq!(at(25, 5), [0, 0, 200]); // outside the band: untouched
    assert_eq!(at(5, 6), [0, 0, 200]);
    assert!(save_band(&surf, 50, 0, 10, 10).is_none());
}
