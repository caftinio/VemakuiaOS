// Tests moved from src/table_cols.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn wide_pane_gives_trailing_preferred_and_primary_absorbs_remainder() {
    let cols = allocate_table_cols(600, 150, &[(60, 100), (50, 90), (40, 80)]);
    assert_eq!(cols, vec![330, 100, 90, 80]);
    assert!(cols.iter().all(|&w| col_visible(w)));
    assert!(cols.iter().sum::<i32>() <= 600);
}

#[test]
fn tight_pane_drops_trailing_columns_in_reverse_priority_order() {
    let trailing = [(60, 100), (50, 90), (40, 80)];
    // All three mins fit: 150 + 60 + 50 + 40 = 300; slack=20 goes to first trailing col.
    let fit_all = allocate_table_cols(320, 150, &trailing);
    assert_eq!(fit_all, vec![150, 80, 50, 40]);
    assert_eq!(fit_all.iter().sum::<i32>(), 320);

    // 299 < 300 -> last trailing col drops strictly to 0; slack=39 expands col 1 up to 99.
    let drop_one = allocate_table_cols(299, 150, &trailing);
    assert_eq!(drop_one, vec![150, 99, 50, 0]);
    assert!(!col_visible(drop_one[3]));
    assert!(col_visible(drop_one[2]));
    assert_eq!(drop_one.iter().sum::<i32>(), 299);

    // 250 < 150+60+50 -> second trailing col also drops to 0; col 1 caps at pref 100, primary gets 150.
    let drop_two = allocate_table_cols(250, 150, &trailing);
    assert_eq!(drop_two, vec![150, 100, 0, 0]);
    assert!(!col_visible(drop_two[2]));
    assert!(!col_visible(drop_two[3]));
    assert_eq!(drop_two.iter().sum::<i32>(), 250);

    // 200 < 150+60 -> all trailing cols drop to 0; primary gets all 200.
    let drop_all = allocate_table_cols(200, 150, &trailing);
    assert_eq!(drop_all, vec![200, 0, 0, 0]);
    assert_eq!(drop_all.iter().sum::<i32>(), 200);
}

#[test]
fn ultra_narrow_and_zero_width_panes_never_exceed_avail() {
    let trailing = [(60, 100), (50, 90)];
    // avail_w < primary_min_w
    let narrow = allocate_table_cols(45, 150, &trailing);
    assert_eq!(narrow, vec![45, 0, 0]);
    assert!(narrow.iter().sum::<i32>() <= 45);

    // 0-width and negative-width panes
    let zero = allocate_table_cols(0, 150, &trailing);
    assert_eq!(zero, vec![0, 0, 0]);
    assert!(!col_visible(zero[0]));

    let neg = allocate_table_cols(-20, 150, &trailing);
    assert_eq!(neg, vec![0, 0, 0]);
}
