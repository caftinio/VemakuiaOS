// Tests moved from src/render_live.rs (module `tests`). Compiled only in test builds.
use super::format_region_preview;

#[test]
fn test_region_preview_uses_the_given_date_not_a_fixed_sample() {
    // Regression: the "Live date preview" always showed 02.12.2026 19:05.
    let day = (2027, 3, 9);
    assert_eq!(format_region_preview("DD.MM.YYYY", "24", day, (8, 4)), ("09.03.2027".into(), "08:04".into()));
    assert_eq!(format_region_preview("YYYY-MM-DD", "24", day, (23, 59)).0, "2027-03-09");
    assert_eq!(format_region_preview("MM/DD/YYYY", "24", day, (0, 0)).0, "03/09/2027");
    assert_eq!(format_region_preview("DD/MM/YYYY", "24", day, (0, 0)).0, "09/03/2027");
    assert_eq!(format_region_preview("", "12", day, (0, 5)).1, "12:05 AM");
    assert_eq!(format_region_preview("", "12", day, (12, 30)).1, "12:30 PM");
    assert_eq!(format_region_preview("", "12", day, (19, 5)).1, "7:05 PM");
}
