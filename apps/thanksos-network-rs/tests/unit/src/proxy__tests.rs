// Tests moved from src/proxy.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_gv_str_never_breaks_out_of_quotes() {
    assert_eq!(gv_str("manual"), "'manual'");
    assert_eq!(gv_str(""), "''");
    assert_eq!(gv_str("http://x/a'b"), r"'http://x/a\'b'");
    assert_eq!(gv_str(r"c:\p"), r"'c:\\p'");
    // A crafted script URL stays one string literal.
    let v = gv_str("http://x/'] + ['y");
    assert!(v.starts_with('\'') && v.ends_with('\''));
    assert_eq!(v.matches("\\'").count(), 2);
}

#[test]
fn test_proxy_check_rejects_malformed_input() {
    let manual = |host: &str| ProxyConfig {
        mode: "manual".into(),
        host: host.into(),
        port: 8080,
        ..Default::default()
    };
    assert!(!check(&manual("bad host"), Some("8080")).is_empty());
    assert!(!check(&manual("x'y"), Some("8080")).is_empty());
    assert!(!check(&manual(&"a".repeat(300)), Some("8080")).is_empty());
    assert!(!check(&manual("proxy.example"), Some("0")).is_empty());
    assert!(!check(&manual("proxy.example"), Some("99999")).is_empty());
    assert!(!check(&manual("proxy.example"), Some("")).is_empty());
    let bogus = ProxyConfig {
        mode: "../../etc".into(),
        ..Default::default()
    };
    assert_eq!(check(&bogus, None).len(), 1);
    let auto = ProxyConfig {
        mode: "auto".into(),
        script: "javascript:alert(1)".into(),
        ..Default::default()
    };
    assert!(!check(&auto, None).is_empty());
    let mut bp = manual("proxy.example");
    bp.bypass = vec!["ok.example".into(), "x;rm -rf".into()];
    assert_eq!(check(&bp, Some("8080")).len(), 1);
}

#[test]
fn test_proxy_check_and_env_text() {
    let mut cfg = ProxyConfig {
        mode: "manual".into(),
        host: "proxy.example".into(),
        port: 3128,
        bypass: vec!["*.intra.example".into(), "192.0.2.0/24".into()],
        bypass_local: true,
        ..Default::default()
    };
    assert!(check(&cfg, Some("3128")).is_empty());
    let txt = env_text(&cfg).unwrap();
    assert!(txt.contains("http_proxy=http://proxy.example:3128/"));
    assert!(txt.contains("NO_PROXY="));
    assert!(txt.contains(".intra.example"));

    cfg.mode = "auto".into();
    cfg.script = "not-a-url".into();
    assert!(!check(&cfg, None).is_empty());
    cfg.script = "http://proxy.example/proxy.pac".into();
    assert!(check(&cfg, None).is_empty());
}
