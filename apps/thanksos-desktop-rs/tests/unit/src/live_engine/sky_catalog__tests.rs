// Tests moved from src/live_engine/sky_catalog.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::collections::HashSet;

#[test]
fn real_sky_catalog_contains_all_12_zodiac_plus_hero_landmarks() {
    let names: HashSet<&str> = SKY_CONSTELLATIONS.iter().map(|c| c.name).collect();
    let required = [
        "Aries",
        "Taurus",
        "Gemini",
        "Cancer",
        "Leo",
        "Virgo",
        "Libra",
        "Scorpius",
        "Sagittarius",
        "Capricornus",
        "Aquarius",
        "Pisces",
        "Orion",
        "Ursa Major",
        "Ursa Minor",
        "Cassiopeia",
        "Cygnus",
    ];
    for r in required {
        assert!(names.contains(r), "missing constellation {r}");
    }
    assert_eq!(
        SKY_CONSTELLATIONS.iter().filter(|c| c.is_zodiac).count(),
        12,
        "must contain all 12 zodiac constellations"
    );
    // Polaris must exist in Ursa Minor and M42 + Belt stars in Orion
    let orion = SKY_CONSTELLATIONS.iter().find(|c| c.name == "Orion").unwrap();
    assert!(orion.is_hero);
    for star_name in ["Betelgeuse", "Rigel", "Bellatrix", "Saiph", "Mintaka", "Alnilam", "Alnitak"] {
        assert!(orion.stars.iter().any(|s| s.name == star_name), "missing {star_name} in Orion");
    }
    let umi = SKY_CONSTELLATIONS.iter().find(|c| c.name == "Ursa Minor").unwrap();
    assert!(umi.stars.iter().any(|s| s.name == "Polaris"));
    let taurus = SKY_CONSTELLATIONS.iter().find(|c| c.name == "Taurus").unwrap();
    assert!(taurus.stars.iter().any(|s| s.name.contains("M45")));
}

#[test]
fn real_sky_catalog_has_valid_coordinates_edges_and_spectral_variety() {
    let mut spectral_seen = [false; 4];
    for c in SKY_CONSTELLATIONS {
        assert!(!c.stars.is_empty(), "{} has no stars", c.name);
        assert!(!c.edges.is_empty(), "{} has no edges", c.name);
        assert!(c.primary_edges <= c.edges.len(), "{} primary_edges out of range", c.name);
        let pts = c.project_normalized_16_9();
        for (idx, &(nx, ny)) in pts.iter().enumerate() {
            assert!(
                (0.01..=0.99).contains(&nx) && (0.01..=0.99).contains(&ny),
                "{} star #{} ({}) projected out of 16:9 bounds: ({nx:.3}, {ny:.3})",
                c.name,
                idx,
                c.stars[idx].name
            );
        }
        for &(a, b) in c.edges {
            assert!(a < c.stars.len() && b < c.stars.len() && a != b, "{} invalid edge ({a}, {b})", c.name);
        }
        for s in c.stars {
            match s.spectral {
                SpectralClass::BlueWhite => spectral_seen[0] = true,
                SpectralClass::White => spectral_seen[1] = true,
                SpectralClass::Gold => spectral_seen[2] = true,
                SpectralClass::RedGiant => spectral_seen[3] = true,
            }
        }
    }
    assert!(spectral_seen.iter().all(|&v| v), "all 4 spectral star classes must be represented");
}
