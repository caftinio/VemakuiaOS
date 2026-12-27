// Tests moved from src/native_icons.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_native_lookup_is_case_insensitive_and_suffix_tolerant() {
    assert!(native_svg("thanksos-personalize").is_some());
    assert!(native_svg("THANKSOS-Personalize.desktop").is_some());
    assert!(native_svg("thanksos-personalize-rs").is_some());
    assert!(native_svg("preferences-desktop-theme").is_none());
    assert!(native_svg("").is_none());
}

#[test]
fn test_native_svgs_have_only_sharp_corners() {
    for (name, svg) in NATIVE {
        assert!(!svg.contains("rx=") && !svg.contains("ry="), "{name}: rounded rect");
        assert!(!svg.contains("<circle") && !svg.contains("<ellipse"), "{name}: curved shape");
        assert!(!svg.contains("<path"), "{name}: free paths may carry curves");
        assert!(!svg.contains("<image") && !svg.contains("href"), "{name}: external reference");
    }
}
