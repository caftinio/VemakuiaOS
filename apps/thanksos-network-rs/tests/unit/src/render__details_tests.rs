// Tests moved from src/render.rs (module `details_tests`). Compiled only in test builds.
use super::*;

#[test]
fn device_name_column_fills_the_table() {
    // 200% scale, the 1840 px wide window: the table is about 1740 px wide.
    let cw = details_column_widths(1740, 2.0);
    assert_eq!(cw.iter().sum::<i32>(), 1740);
    assert!(cw[2] > sc(210.0, 2.0));
    // Narrow table: Device name shrinks but keeps a usable minimum.
    let narrow = details_column_widths(500, 1.0);
    assert_eq!(narrow[2], 120);
    assert_eq!(narrow[0], 200);
}
