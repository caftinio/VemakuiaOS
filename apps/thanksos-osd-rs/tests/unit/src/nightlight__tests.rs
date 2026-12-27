// Tests moved from src/nightlight.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_kelvin_and_whitepoint_math() {
    assert_eq!(temperature(0), 6500);
    assert_eq!(temperature(100), 2000);
    assert_eq!(temperature(50), 4250);

    let neutral = whitepoint(6500);
    assert!((neutral.0 - 1.0).abs() < 1e-6);
    assert!((neutral.1 - 1.0).abs() < 1e-6);
    assert!((neutral.2 - 1.0).abs() < 1e-6);

    let warm = whitepoint(2500);
    assert!((warm.0 - 1.0).abs() < 1e-6);
    assert!(warm.1 < 0.8);
    assert!(warm.2 < 0.45);
}

#[test]
fn test_idle_timeout_is_bounded() {
    assert_eq!(idle_timeout_ms(1_000_100, 1_000_000), 101_000);
    assert_eq!(idle_timeout_ms(1_000_000, 1_000_000), (CHECK_S as i32) * 1000);
    assert_eq!(idle_timeout_ms(0, 1_000_000), (CHECK_S as i32) * 1000);
    assert_eq!(idle_timeout_ms(i64::MAX, i64::MIN), 3_600_000);
    assert_eq!(idle_timeout_ms(i64::MIN, i64::MAX), (CHECK_S as i32) * 1000);
}

#[test]
fn test_parse_hm_rejects_bad_times() {
    assert_eq!(parse_hm("21:00", 0), 1260);
    assert_eq!(parse_hm(" 7 : 05 ", 0), 425);
    for bad in ["", "24:00", "12:60", "-1:00", "ab:cd", "12", "1:2:3", "９:00"] {
        assert_eq!(parse_hm(bad, 99), 99, "{bad}");
    }
}

fn settings_for_sunset(lat: Option<&str>, lon: Option<&str>) -> OsdSettings {
    let mut map = Map::new();
    map.insert("nightlight_schedule".into(), json!("sunset"));
    map.insert("nightlight_from".into(), json!("21:00"));
    map.insert("nightlight_to".into(), json!("07:00"));
    if let Some(la) = lat {
        map.insert("nightlight_lat".into(), json!(la));
    }
    if let Some(lo) = lon {
        map.insert("nightlight_lon".into(), json!(lo));
    }
    let eff = wire::key_table().effective(&map);
    OsdSettings::from_effective(&eff)
}

#[test]
fn test_solar_mid_latitude_summer_and_winter() {
    // Kyiv (50.45 N, 30.52 E)
    // Summer solstice (day 172, UTC+3 = +180 min): sunrise ~04:46 (286), sunset ~21:13 (1273)
    let summer = solar_sunrise_sunset(50.45, 30.52, 172, 180);
    let SolarWindow::Times {
        sunrise_min: s_rise,
        sunset_min: s_set,
    } = summer
    else {
        panic!("expected normal summer solar times, got {summer:?}");
    };
    assert!((275..=298).contains(&s_rise), "summer sunrise {s_rise}");
    assert!((1260..=1285).contains(&s_set), "summer sunset {s_set}");

    // Winter solstice (day 355, UTC+2 = +120 min): sunrise ~07:56 (476), sunset ~15:56 (956)
    let winter = solar_sunrise_sunset(50.45, 30.52, 355, 120);
    let SolarWindow::Times {
        sunrise_min: w_rise,
        sunset_min: w_set,
    } = winter
    else {
        panic!("expected normal winter solar times, got {winter:?}");
    };
    assert!((465..=490).contains(&w_rise), "winter sunrise {w_rise}");
    assert!((945..=970).contains(&w_set), "winter sunset {w_set}");
    assert!(w_set < s_set - 250, "winter sunset must be hours earlier than summer");

    // Verify scheduled_at uses winter sunset (~15:56) rather than fixed 21:00!
    let s = settings_for_sunset(Some("50.45"), Some("30.52"));
    assert_eq!(s.nightlight_lat, Some(50.45));
    assert_eq!(s.nightlight_lon, Some(30.52));
    let day_start = 1_700_000_000_i64;
    // At 17:00 local in winter (1020 min): after sunset (~15:56), before fixed 21:00!
    let (on_17, next_17) = scheduled_at(&s, day_start + 1020 * 60, 1020, 355, 120);
    assert!(on_17, "night light must be ON at 17:00 in mid-latitude winter");
    assert!(next_17.is_some());
    // At 12:00 local in winter (720 min): daytime -> OFF
    let (on_12, next_12) = scheduled_at(&s, day_start + 720 * 60, 720, 355, 120);
    assert!(!on_12, "night light must be OFF at noon in mid-latitude winter");
    assert_eq!(next_12, Some(day_start + i64::from(w_set) * 60));
}

#[test]
fn test_solar_polar_day_and_polar_night() {
    let day_start = 1_700_000_000_i64;
    // Svalbard (78.22 N, 15.65 E, UTC+2/+1)
    assert_eq!(solar_sunrise_sunset(78.22, 15.65, 172, 120), SolarWindow::PolarDay);
    assert_eq!(solar_sunrise_sunset(78.22, 15.65, 355, 60), SolarWindow::PolarNight);
    // Exact poles (+90 / -90) must never produce NaN or panic
    assert_eq!(solar_sunrise_sunset(90.0, 0.0, 172, 0), SolarWindow::PolarDay);
    assert_eq!(solar_sunrise_sunset(90.0, 0.0, 355, 0), SolarWindow::PolarNight);
    assert_eq!(solar_sunrise_sunset(-90.0, 0.0, 172, 0), SolarWindow::PolarNight);
    assert_eq!(solar_sunrise_sunset(-90.0, 0.0, 355, 0), SolarWindow::PolarDay);

    let s = settings_for_sunset(Some("78.22"), Some("15.65"));
    let (on_summer, nxt_summer) = scheduled_at(&s, day_start + 720 * 60, 720, 172, 120);
    assert!(!on_summer, "polar day keeps night light OFF");
    assert_eq!(nxt_summer, Some(day_start + 86_400));

    let (on_winter, nxt_winter) = scheduled_at(&s, day_start + 720 * 60, 720, 355, 60);
    assert!(on_winter, "polar night keeps night light ON");
    assert_eq!(nxt_winter, Some(day_start + 86_400));
}

#[test]
fn test_sunset_invalid_or_zero_coords_fall_back_to_fixed_hours() {
    let day_start = 1_700_000_000_i64;
    for (la, lo) in [
        (None, None),
        (Some("0.0"), Some("0.0")),
        (Some("95.0"), Some("30.0")),
        (Some("50.0"), Some("200.0")),
    ] {
        let s = settings_for_sunset(la, lo);
        // Fixed hours 21:00 -> 07:00: at 17:00 (1020 min) must be OFF, next at 21:00 (1260 min)
        let (on, nxt) = scheduled_at(&s, day_start + 1020 * 60, 1020, 355, 120);
        assert!(!on, "unset/invalid coords ({la:?}, {lo:?}) must fall back to 21:00..07:00");
        assert_eq!(nxt, Some(day_start + 1260 * 60));
    }
}
