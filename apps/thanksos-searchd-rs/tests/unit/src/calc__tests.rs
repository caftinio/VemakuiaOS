// Tests moved from src/calc.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_arithmetic_and_functions() {
    assert_eq!(evaluate("(12 + 8) * 3").map(|r| r.value), Some("60".into()));
    assert_eq!(evaluate("25 * 4 + 17").map(|r| r.value), Some("117".into()));
    assert_eq!(evaluate("15% of 200").map(|r| r.value), Some("30".into()));
    assert_eq!(evaluate("15% від 200").map(|r| r.value), Some("30".into()));
    assert_eq!(evaluate("sqrt(144) + 2^3").map(|r| r.value), Some("20".into()));
    assert_eq!(evaluate("min(9, 4, 7)").map(|r| r.value), Some("4".into()));
    // Dates & plain numbers must not evaluate as calc
    assert!(evaluate("2026-12-02").is_none());
    assert!(evaluate("42").is_none());
    // Adversarial exponent DoS rejected cleanly
    assert!(evaluate("9**9**9").is_none());
    assert!(evaluate("2^5000").is_none());
}

#[test]
fn test_bases_units_and_currency() {
    let h = evaluate("0xff").expect("hex literal");
    assert_eq!(h.value, "255");
    assert!(h.sub.contains("bin 0b11111111"));

    assert_eq!(evaluate("255 to hex").map(|r| r.value), Some("0xff".into()));
    assert_eq!(evaluate("bin(10)").map(|r| r.value), Some("0b1010".into()));

    let t = evaluate("100 C to F").expect("temp");
    assert_eq!(t.value, "212 °F");

    let d = evaluate("1024 MiB in GiB").expect("data");
    assert_eq!(d.value, "1 GiB");

    let c = evaluate("$100 to UAH").expect("currency");
    assert_eq!(c.unit, "UAH");
    assert!(c.sub.contains("USD → UAH"));
}

#[test]
fn test_i128_min_edge_cases_never_panic() {
    // i128::MIN is reachable as `-MAX - 1`; these used to panic (div_euclid / abs overflow).
    let m = "(-0x7fffffffffffffffffffffffffffffff-1)";
    for e in [
        format!("hex{m}"),
        format!("{m} to hex"),
        format!("{m}//-1"),
        format!("{m}%-1"),
        format!("round(1,{m})"),
        format!("abs{m}"),
        format!("-{m}"),
    ] {
        let r = std::panic::catch_unwind(|| evaluate(&e));
        assert!(r.is_ok(), "panicked on {e}");
    }
    assert_eq!(evaluate("7//-2").map(|r| r.value), Some("-4".into()));
    assert_eq!(evaluate("-7//-2").map(|r| r.value), Some("3".into()));
    assert_eq!(evaluate("-7//2").map(|r| r.value), Some("-4".into()));
    assert!(evaluate("round(1, 13)").is_none());
}

#[test]
fn test_utf8_percent_currency_and_kelvin_never_panic() {
    for q in ["20% ₴", "5%€", "10%…", "100K to C", "50 K in F"] {
        let r = std::panic::catch_unwind(|| evaluate(q));
        assert!(r.is_ok(), "calc::evaluate panicked on {q:?}");
    }
}
