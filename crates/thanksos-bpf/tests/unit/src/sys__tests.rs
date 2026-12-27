// Tests moved from src/sys.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn prog_info_parses_known_offsets() {
    let mut b = vec![0u8; 232];
    b[0..4].copy_from_slice(&18u32.to_ne_bytes());
    b[4..8].copy_from_slice(&77u32.to_ne_bytes());
    b[8..16].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    b[64..64 + 14].copy_from_slice(b"fw_sock_create");
    b[192..200].copy_from_slice(&900u64.to_ne_bytes());
    b[200..208].copy_from_slice(&3u64.to_ne_bytes());
    let p = ProgInfo::parse(&b).unwrap();
    assert_eq!(p.prog_type, 18);
    assert_eq!(p.id, 77);
    assert_eq!(p.name, "fw_sock_create");
    assert_eq!(p.tag, [1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!((p.run_cnt, p.run_time_ns), (3, 900));
    assert!(ProgInfo::parse(&b[..40]).is_none());
}

#[test]
fn attr_writes_fields_at_their_offsets() {
    let mut a = Attr::new();
    a.u32(0, 7).u64(8, 0x1122_3344_5566_7788).u32(24, 9);
    assert_eq!(&a.0[0..4], &7u32.to_ne_bytes());
    assert_eq!(&a.0[8..16], &0x1122_3344_5566_7788u64.to_ne_bytes());
    assert_eq!(&a.0[24..28], &9u32.to_ne_bytes());
    assert!(a.0[28..].iter().all(|b| *b == 0));
}

#[test]
fn possible_cpu_lists() {
    assert_eq!(possible_cpus_text("0-15\n"), 16);
    assert_eq!(possible_cpus_text("0"), 1);
    assert_eq!(possible_cpus_text("0-3,8-11"), 8);
    assert_eq!(possible_cpus_text(""), 1);
    assert!(possible_cpus() >= 1);
}

fn info(map_type: u32, key_size: u32, value_size: u32) -> MapInfo {
    MapInfo { map_type, id: 1, key_size, value_size, max_entries: 4, map_flags: 0, name: "m".into() }
}

#[test]
fn map_info_parses_known_offsets() {
    let mut b = vec![0u8; 96];
    for (o, v) in [(0, 9u32), (4, 31), (8, 4), (12, 16), (20, 1024)] {
        b[o..o + 4].copy_from_slice(&v.to_ne_bytes());
    }
    b[16..20].copy_from_slice(&2u32.to_ne_bytes());
    b[24..30].copy_from_slice(b"fw_hit");
    let i = MapInfo::parse(&b).unwrap();
    assert_eq!((i.map_type, i.id, i.key_size, i.value_size, i.max_entries, i.map_flags), (9, 31, 4, 16, 2, 1024));
    assert_eq!(i.name, "fw_hit");
    assert!(MapInfo::parse(&b[..30]).is_none());
}

#[test]
fn value_length_follows_the_kernel_abi() {
    // A plain hash: exactly value_size.
    assert_eq!(info(1, 4, 12).value_len(16), 12);
    // Per-CPU kinds: rounded up to 8, once per possible CPU.
    for t in PERCPU_TYPES {
        assert_eq!(info(t, 4, 12).value_len(16), 16 * 16, "type {t}");
        assert_eq!(info(t, 4, 16).value_len(3), 48, "type {t}");
    }
    assert_eq!(info(6, 4, 8).value_len(0), 8);
}

#[test]
fn element_calls_refuse_the_wrong_slice_width() {
    // A map handle with fake sizes over /dev/null: the size check fails before any syscall
    // (a real call on this fd would return EINVAL, not the InvalidInput below).
    let fd: OwnedFd = std::fs::File::open("/dev/null").unwrap().into();
    let m = Map { fd, info: info(6, 4, 8), value_len: info(6, 4, 8).value_len(4) };
    assert_eq!(m.value_len(), 32);
    // Ours: InvalidInput without an errno. The kernel's errors always carry one.
    let ours = |e: io::Error| e.kind() == io::ErrorKind::InvalidInput && e.raw_os_error().is_none();
    let short = |r: io::Result<bool>| ours(r.unwrap_err());
    let mut v8 = [0u8; 8];
    let mut v32 = [0u8; 32];
    assert!(short(m.lookup(&[0; 4], &mut v8)), "one CPU's worth of a per-CPU value");
    assert!(short(m.lookup(&[0; 2], &mut v32)), "short key");
    assert!(ours(m.update(&[0; 4], &v8, BPF_ANY).unwrap_err()));
    assert!(short(m.delete(&[0; 8])));
    let mut k3 = [0u8; 3];
    assert!(short(m.next_key(None, &mut k3)));
    assert!(short(m.next_key(Some(&[0; 5]), &mut [0u8; 4])));
    // The right widths reach the kernel (which refuses /dev/null with its own error).
    let e = m.lookup(&[0; 4], &mut v32).unwrap_err();
    assert!(e.raw_os_error().is_some(), "{e}");
    assert!(m.mmap_u64s().is_err());
}

#[test]
fn only_cgroup_hooks_need_a_cgroup() {
    assert!(AttachType::CgroupInetSockCreate.needs_cgroup());
    assert!(AttachType::CgroupUdp6Sendmsg.needs_cgroup());
    assert!(!AttachType::LsmMac.needs_cgroup());
    assert!(!AttachType::TraceRawTp.needs_cgroup());
}

#[test]
fn calls_without_privilege_fail_cleanly() {
    // Any fd that is not a BPF object is refused by the kernel, never undefined behaviour.
    let f = std::fs::File::open("/dev/null").unwrap();
    let fd = f.as_fd_for_test();
    assert!(map_info(fd).is_err());
    assert!(Map::new(f.try_clone().unwrap().into()).is_err());
    assert!(obj_get(Path::new("/nonexistent/thanksos-test-pin")).is_err());
    assert!(!is_bpffs(Path::new("/nonexistent")));
}

trait AsFdForTest {
    fn as_fd_for_test(&self) -> BorrowedFd<'_>;
}
impl AsFdForTest for std::fs::File {
    fn as_fd_for_test(&self) -> BorrowedFd<'_> {
        use std::os::fd::AsFd;
        self.as_fd()
    }
}
