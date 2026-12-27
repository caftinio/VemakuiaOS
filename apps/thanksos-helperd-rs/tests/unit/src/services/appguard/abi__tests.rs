// Tests moved from src/services/appguard/abi.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn constants_come_from_the_header() {
    assert_eq!(FWA_BLOCK_ALL, 0x01);
    assert_eq!(FWA_INHERIT, 0x40);
    assert_eq!(FW_MAX_RULES, 64);
    assert_eq!(FW_ITER_MAGIC, 0x4e46_5541_4944_4e54);
    assert_eq!(FWH_SENDMSG, 3);
    assert_eq!(FWM_DENY, 1);
}

#[test]
fn object_is_a_bpf_elf() {
    assert_eq!(&OBJECT[..4], b"\x7fELF");
    // EM_BPF = 247
    assert_eq!(u16::from_le_bytes([OBJECT[18], OBJECT[19]]), 247);
    for sec in [
        "cgroup/sock_create", "cgroup/connect4", "cgroup/connect6", "cgroup/sendmsg4", "cgroup/sendmsg6",
        "lsm/bprm_check_security", "lsm/bprm_committed_creds", "tp_btf/sched_process_fork", "iter/task_file",
    ] {
        assert!(OBJECT.windows(sec.len()).any(|w| w == sec.as_bytes()), "missing section {sec}");
    }
    for map in [
        "fw_live", "fw_cfg", "fw_sync", "fw_sync_inner", "fw_apps_a", "fw_apps_b", "fw_rules_a", "fw_rules_b", "fw_sk",
        "fw_stamp", "fw_events",
    ] {
        assert!(OBJECT.windows(map.len()).any(|w| w == map.as_bytes()), "missing map {map}");
    }
}

#[test]
fn round_trip_bytes() {
    let e = FwEvent { ts: 9, tgid: 4, dport: 443, comm: *b"firefox\0\0\0\0\0\0\0\0\0", ..Default::default() };
    let b = bytes(&e).to_vec();
    assert_eq!(b.len(), FW_SIZEOF_EVENT);
    assert_eq!(read::<FwEvent>(&b), Some(e));
    assert_eq!(read::<FwEvent>(&b[..10]), None);
    let rs = FwRules::from_slice(&[FwRule { action: 2, ..Default::default() }]).unwrap();
    assert_eq!(rs.n, 1);
    assert!(FwRules::from_slice(&vec![FwRule::default(); 65]).is_none());
}

#[test]
fn live_word_round_trip() {
    assert_eq!(live_word(0, 0), 0);
    assert_eq!(live_word(7, 1), 15);
    assert_eq!(split_word(live_word(7, 1)), (7, 1));
    assert_eq!(split_word(live_word(1 << 62, 0)), (1 << 62, 0));
    // Every generation is told apart in full: no wrap at 16 bits.
    assert_ne!(live_word(1, 0), live_word(1 + 65_536, 0));
}

#[test]
fn kernel_dev_encoding() {
    assert_eq!(kdev(259, 2), (259 << 20) | 2);
    assert_eq!(kdev(0, 42), 42);
}
