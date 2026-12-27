// Tests moved from src/solar_presets.rs (module `tests`). Compiled only in test builds.
use super::*;

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05
}

#[test]
fn major_timezones_map_to_city_coordinates() {
    let cases = [
        ("Europe/Kyiv", (50.45, 30.52)),
        ("Europe/Warsaw", (52.23, 21.01)),
        ("Europe/Berlin", (52.52, 13.40)),
        ("Europe/London", (51.51, -0.13)),
        ("America/New_York", (40.71, -74.01)),
        ("America/Chicago", (41.88, -87.63)),
        ("America/Los_Angeles", (34.05, -118.24)),
        ("Asia/Tokyo", (35.68, 139.69)),
        ("Australia/Sydney", (-33.87, 151.21)),
    ];
    for (tz, want) in cases {
        let got = timezone_coords(tz).unwrap_or_else(|| panic!("{tz} must map"));
        assert!(close(got, want), "{tz}: {got:?} != {want:?}");
    }
}

#[test]
fn legacy_aliases_resolve() {
    assert_eq!(timezone_coords("Europe/Kiev"), timezone_coords("Europe/Kyiv"));
    assert_eq!(timezone_coords("US/Pacific"), timezone_coords("America/Los_Angeles"));
    assert_eq!(timezone_coords(" Asia/Calcutta "), Some((28.61, 77.21)));
}

#[test]
fn unknown_or_utc_zone_has_no_builtin_coords() {
    assert_eq!(timezone_coords("Etc/UTC"), None);
    assert_eq!(timezone_coords("UTC"), None);
    assert_eq!(timezone_coords(""), None);
    assert_eq!(timezone_coords("Mars/Olympus_Mons"), None);
}

#[test]
fn zone_tab_fallback_parses_iso6709() {
    let tab = "# comment\n\
               PT\t+3843-00908\tEurope/Lisbon\tPortugal (mainland)\n\
               IS\t+6409-02151\tAtlantic/Reykjavik\n\
               AR\t-2649-06513\tAmerica/Argentina/Tucuman\tTucuman (TM)\n\
               US\t+404251-0740023\tAmerica/New_York\tEastern (most areas)\n";
    let r = zone_tab_coords(tab, "Atlantic/Reykjavik").unwrap();
    assert!(close(r, (64.15, -21.85)), "{r:?}");
    let t = zone_tab_coords(tab, "America/Argentina/Tucuman").unwrap();
    assert!(close(t, (-26.82, -65.22)), "{t:?}");
    let ny = zone_tab_coords(tab, "US/Eastern").unwrap();
    assert!(close(ny, (40.71, -74.01)), "{ny:?}");
    assert_eq!(zone_tab_coords(tab, "Asia/Tokyo"), None);
}

#[test]
fn timezone_sources_in_priority_order() {
    assert_eq!(pick_timezone(Some(":Europe/Warsaw"), Some("Asia/Tokyo\n"), None).as_deref(), Some("Europe/Warsaw"));
    assert_eq!(
        pick_timezone(Some("/usr/share/zoneinfo/Europe/Berlin"), None, None).as_deref(),
        Some("Europe/Berlin")
    );
    // POSIX rule strings like "UTC0" are not zone names: fall through.
    assert_eq!(pick_timezone(Some("UTC0"), Some("Asia/Tokyo\n"), None).as_deref(), Some("Asia/Tokyo"));
    assert_eq!(
        pick_timezone(None, Some("  \n"), Some("/usr/share/zoneinfo/America/Chicago")).as_deref(),
        Some("America/Chicago")
    );
    assert_eq!(pick_timezone(None, None, Some("../usr/share/zoneinfo/posix/Asia/Tokyo")).as_deref(), Some("Asia/Tokyo"));
    assert_eq!(pick_timezone(None, None, Some("/etc/elsewhere")), None);
    assert_eq!(pick_timezone(None, None, None), None);
}

#[test]
fn preset_values_resolve() {
    assert_eq!(preset_coords_with(AUTO, Some("Europe/Kyiv")), Some((50.45, 30.52)));
    assert_eq!(preset_coords_with(AUTO, None), None);
    assert_eq!(preset_coords_with(MANUAL, Some("Europe/Kyiv")), None);
    assert_eq!(preset_coords_with("tokyo", None), Some((35.68, 139.69)));
    assert_eq!(preset_coords_with("lviv", None), Some((49.84, 24.03)));
    assert_eq!(preset_coords_with("nowhere", None), None);
}

#[test]
fn options_start_with_auto_and_manual_and_ids_are_unique() {
    let o = preset_options();
    assert_eq!(o[0].0, AUTO);
    assert_eq!(o[0].1, "Auto (from system timezone)");
    assert_eq!(o[1].0, MANUAL);
    assert_eq!(o.len(), CITIES.len() + 2);
    let mut ids: Vec<&str> = o.iter().map(|(v, _)| v.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), o.len(), "duplicate preset id");
    // Long enough to get the dropdown's search box.
    assert!(o.len() > crate::dropdown::MAX_ROWS);
    for c in CITIES {
        assert!(c.3.abs() <= 90.0 && c.4.abs() <= 180.0, "{}", c.0);
    }
}

#[test]
fn coordinate_formatting_and_validation() {
    assert_eq!(fmt_coord(50.4501), "50.45");
    assert_eq!(fmt_coord(-0.001), "0.00");
    assert_eq!(fmt_coord(-118.24), "-118.24");
    assert_eq!(normalize_coord(" 50,45 ", true), Ok("50.45".into()));
    assert_eq!(normalize_coord("", true), Ok(String::new()));
    assert_eq!(normalize_coord("-122.4", false), Ok("-122.4".into()));
    assert!(normalize_coord("95", true).is_err());
    assert!(normalize_coord("181", false).is_err());
    assert!(normalize_coord("north", true).is_err());
    assert!(normalize_coord("NaN", false).is_err());
}
