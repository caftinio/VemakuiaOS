// Tests moved from src/textutil.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_fold_and_cyrillic_preservation() {
    assert_eq!(fold("Café"), "cafe");
    assert_eq!(fold("Привіт Їжак"), "привіт їжак");
    assert_ne!(fold("і"), fold("ї"));
    assert_ne!(fold("и"), fold("й"));
}

#[test]
fn test_split_words_and_name_tokens() {
    assert_eq!(
        split_words("MyHoliday_IMG2024.final.JPG"),
        vec!["my", "holiday", "img", "2024", "final", "jpg"]
    );
    let toks = name_tokens("MyHoliday.txt");
    assert!(toks.contains(&"myholiday".to_string()));
    assert!(toks.contains(&"holiday".to_string()));
}

#[test]
fn test_layout_variants_and_translit() {
    let v = layout_variants("ghbdsn");
    assert!(v.contains(&"привіт".to_string()));
    let back = layout_variants("іефке");
    assert!(back.contains(&"start".to_string()));
    // Ukrainian layout only: exactly one variant per Latin query.
    assert_eq!(layout_variants("ghbdsn").len(), 1);
    assert_eq!(translit("Привіт"), "pryvit");
}

#[test]
fn test_match_quality_and_edit_distance() {
    assert_eq!(match_quality("report", &["report".into()], "report.pdf", None), EXACT);
    assert_eq!(match_quality("rep", &["rep".into()], "report.pdf", None), STARTS);
    assert_eq!(
        match_quality("vsc", &["vsc".into()], "Visual Studio Code", None),
        ACRONYM
    );
    assert_eq!(edit_distance("report", "reprot", 1), 1);
    assert_eq!(edit_distance("report", "xxxxxx", 2), 3);
}

#[test]
fn test_match_quality_tracks_consumed_word_indices() {
    // Repeated query token ["2", "2"] (from "2+2") must NOT reuse the single "2" in "Dota 2" or "CS2"!
    let qwords = query_words("2+2");
    assert_eq!(qwords, vec!["2", "2"]);
    assert_eq!(match_quality("2+2", &qwords, "Dota 2", None), NONE);
    assert_eq!(match_quality("2+2", &qwords, "CS2", None), NONE);
    assert_eq!(match_quality("2+2", &qwords, "Counter-Strike 2", None), NONE);
    // Distinct occurrences still match cleanly
    assert_eq!(
        match_quality("2 2", &qwords, "Part 2 Chapter 2", None),
        WORDS_ORDER
    );
}
