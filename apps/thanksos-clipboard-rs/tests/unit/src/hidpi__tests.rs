// Tests moved from src/hidpi.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_scale_order_env_monitor_json_xft_fallback() {
    let none = |_: &str| None;
    let gpui = |k: &str| (k == "GPUI_X11_SCALE_FACTOR").then(|| "1.75".to_string());
    let thanksos = |k: &str| (k == "THANKSOS_SCALE").then(|| "1,5".to_string());
    assert_eq!(resolve(gpui, Some(1.25), Some(2.0), Some(1.0), || 9.0), 1.75);
    assert_eq!(resolve(thanksos, Some(1.25), Some(2.0), Some(1.0), || 9.0), 1.5);
    assert_eq!(resolve(none, Some(1.25), Some(2.0), Some(1.0), || 9.0), 1.25);
    // A stale `Xft.dpi: 96` never beats scale.json.
    assert_eq!(resolve(none, None, Some(2.0), Some(1.0), || 9.0), 2.0);
    assert_eq!(resolve(none, None, None, Some(1.5), || 9.0), 1.5);
    assert_eq!(resolve(none, None, None, None, || 1.25), 1.25);
    // Garbage is skipped, not trusted.
    let bad = |k: &str| (k == "GPUI_X11_SCALE_FACTOR").then(|| "nan".to_string());
    assert_eq!(resolve(bad, None, Some(1.75), None, || 9.0), 1.75);

    assert_eq!(xft_dpi_scale("Xft.antialias: 0\nXft.dpi:\t192\n"), Some(2.0));
    assert_eq!(xft_dpi_scale("Xft.dpi: 144"), Some(1.5));
    assert_eq!(xft_dpi_scale("Xcursor.size: 48"), None);
    let m: serde_json::Map<String, Value> =
        serde_json::from_str(r#"{"scale": 1.25}"#).unwrap();
    assert_eq!(scale_json(&m), Some(1.25));
    let m: serde_json::Map<String, Value> =
        serde_json::from_str(r#"{"scale": "2.0"}"#).unwrap();
    assert_eq!(scale_json(&m), Some(2.0));
    let m: serde_json::Map<String, Value> = serde_json::from_str(r#"{"scale": 40}"#).unwrap();
    assert_eq!(scale_json(&m), None);
}
