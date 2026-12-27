// Tests moved from src/manifest.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn parse_valid_thanksoscap_manifest() {
    let json = r#"{
        "version": 1,
        "name": "test-sandbox",
        "tier": "opt-in",
        "landlock": {
            "enabled": true,
            "read_only": ["/usr", "/etc/ssl"],
            "read_write": ["/tmp"],
            "tcp_deny_all": true,
            "scope_ipc": true
        },
        "seccomp": {
            "enabled": true,
            "block_dangerous": true,
            "block_userns": true,
            "extra_blocked_syscalls": ["ptrace"]
        },
        "caps": {
            "retain_only": ["CAP_NET_BIND_SERVICE"],
            "no_dumpable": true
        }
    }"#;
    let m = Manifest::from_json_str(json).expect("valid manifest");
    assert_eq!(m.name, "test-sandbox");
    assert_eq!(m.tier, CapTier::OptIn);
    assert!(m.build_landlock().is_some());
    assert!(m.build_seccomp().expect("seccomp").is_some());
    let caps = m.resolve_caps().expect("caps").expect("some");
    assert_eq!(caps, vec![Cap::NetBindService]);
}

#[test]
fn rejects_invalid_version_or_syscall() {
    let bad_ver = r#"{"version": 99, "name": "x"}"#;
    assert!(Manifest::from_json_str(bad_ver).is_err());

    let bad_sc = r#"{"version": 1, "name": "x", "seccomp": {"enabled": true, "extra_blocked_syscalls": ["not_a_syscall"]}}"#;
    assert!(Manifest::from_json_str(bad_sc).is_err());

    let bad_cap = r#"{"version": 1, "name": "x", "caps": {"retain_only": ["CAP_DOES_NOT_EXIST"]}}"#;
    assert!(Manifest::from_json_str(bad_cap).is_err());
}

#[test]
fn builtin_profiles_validate() {
    for name in [
        "unconfined",
        "parser-strict",
        "network-agent",
        "optin-default",
    ] {
        let m = builtin_profile(name).expect("builtin profile");
        m.validate().expect("valid builtin");
    }
}
