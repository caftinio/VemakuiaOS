// Tests moved from src/regdomain.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_parse_iw_output() {
    let sample = "global\ncountry 00: DFS-UNSET\n\t(2402 - 2472 @ 40), (N/A, 20), (N/A)\nphy#0 (self-managed)\ncountry UA: DFS-ETSI\n";
    let (c, dfs, phys) = parse(sample);
    assert_eq!(c.as_deref(), Some("00"));
    assert_eq!(dfs, "DFS-UNSET");
    assert_eq!(phys.len(), 1);
    assert_eq!(phys[0].phy, "phy#0");
    assert!(phys[0].self_managed);
    assert_eq!(phys[0].country.as_deref(), Some("UA"));
}
