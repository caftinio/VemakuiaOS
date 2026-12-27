// Tests moved from src/caps.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn parse_cap_names() {
    assert_eq!(Cap::from_name("CAP_NET_ADMIN"), Some(Cap::NetAdmin));
    assert_eq!(Cap::from_name("bpf"), Some(Cap::Bpf));
    assert_eq!(Cap::from_name("CAP_PERFMON"), Some(Cap::Perfmon));
    assert_eq!(Cap::from_name("UNKNOWN"), None);
}

#[test]
fn current_caps_and_drop_all_work_unprivileged() {
    let caps = current_caps().expect("capget");
    // Unprivileged test process usually has 0 caps, and dropping to [] must succeed.
    assert_eq!(caps.effective & !caps.permitted, 0);
    drop_all().expect("drop_all");
}
