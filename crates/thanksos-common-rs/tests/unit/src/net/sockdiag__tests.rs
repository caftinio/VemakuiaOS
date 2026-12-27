// Tests moved from src/net/sockdiag.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_parse_tcp_table_v4_and_v6() {
    let v4 = b"  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1F90 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000        0 54321 1 0 0\n";
    let rows = parse_table(v4, "TCP", false);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].local, "127.0.0.1");
    assert_eq!(rows[0].lport, 8080);
    assert_eq!(rows[0].remote, "127.0.0.1");
    assert_eq!(rows[0].rport, 50000);
    assert_eq!(rows[0].state, ESTABLISHED);
    assert_eq!(rows[0].inode, 54321);

    let v6 = b"  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0000000000000000FFFF00000100007F:01BB 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 99999 1 0 0\n";
    let rows6 = parse_table(v6, "TCP", true);
    assert_eq!(rows6.len(), 1);
    assert_eq!(rows6[0].local, "127.0.0.1");
    assert_eq!(rows6[0].lport, 443);
    assert_eq!(rows6[0].state, LISTEN);
}

fn diag_msg(cookie: u64, storage: Option<(u32, &[u8])>, cgroup: u64) -> Vec<u8> {
    let mut b = vec![0u8; 72];
    b[0] = AF_INET;
    b[1] = ESTABLISHED;
    b[4..6].copy_from_slice(&40000u16.to_be_bytes());
    b[6..8].copy_from_slice(&443u16.to_be_bytes());
    b[8..12].copy_from_slice(&[10, 0, 0, 2]);
    b[24..28].copy_from_slice(&[93, 184, 216, 34]);
    b[44..52].copy_from_slice(&cookie.to_ne_bytes());
    b[64..68].copy_from_slice(&1000u32.to_ne_bytes());
    b[68..72].copy_from_slice(&777u32.to_ne_bytes());
    put_attr(&mut b, INET_DIAG_CGROUP_ID, &cgroup.to_ne_bytes());
    if let Some((id, v)) = storage {
        let mut inner = Vec::new();
        put_attr(&mut inner, SK_DIAG_BPF_STORAGE_MAP_ID, &id.to_ne_bytes());
        put_attr(&mut inner, SK_DIAG_BPF_STORAGE_MAP_VALUE, v);
        let mut one = Vec::new();
        put_attr(&mut one, SK_DIAG_BPF_STORAGE | NLA_F_NESTED, &inner);
        put_attr(&mut b, INET_DIAG_SK_BPF_STORAGES | NLA_F_NESTED, &one);
    }
    b
}

fn frame(ty: u16, seq: u32, body: &[u8]) -> Vec<u8> {
    let mut m = vec![0u8; 16];
    m.extend_from_slice(body);
    while !m.len().is_multiple_of(4) {
        m.push(0);
    }
    header(&mut m, ty, 0, seq);
    m
}

#[test]
fn dump_request_carries_the_storage_map() {
    let r = build_dump_req(7, AF_INET6, libc::IPPROTO_UDP as u8, &[42]);
    assert_eq!(read_u32_le(&r, 0), Some(r.len() as u32));
    assert_eq!(read_u16_le(&r, 6), Some(NLM_F_REQUEST | NLM_F_DUMP));
    assert_eq!((r[16], r[17]), (AF_INET6, libc::IPPROTO_UDP as u8));
    let a: Vec<_> = attrs(&r[72..]).collect();
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].0, INET_DIAG_REQ_SK_BPF_STORAGES);
    let inner: Vec<_> = attrs(a[0].1).collect();
    assert_eq!(inner, vec![(SK_DIAG_BPF_STORAGE_REQ_MAP_FD, &42u32.to_ne_bytes()[..])]);
    assert_eq!(build_dump_req(1, AF_INET, 6, &[]).len(), 72);
}

#[test]
fn dump_reply_with_owner_storage_and_cgroup() {
    let owner = [9u8; 48];
    let mut data = frame(SOCK_DIAG_BY_FAMILY, 5, &diag_msg(0xabcdef, Some((31, &owner)), 4242));
    data.extend(frame(SOCK_DIAG_BY_FAMILY, 5, &diag_msg(2, None, 1)));
    data.extend(frame(SOCK_DIAG_BY_FAMILY, 6, &diag_msg(3, None, 1)));
    let mut out = Vec::new();
    assert_eq!(parse_reply(&data, 5, 6, &mut out), Part::More);
    assert_eq!(out.len(), 2);
    let r = &out[0];
    assert_eq!((r.sport, r.dport, r.cookie, r.uid, r.inode), (40000, 443, 0xabcdef, 1000, 777));
    assert_eq!(r.remote_ip().to_string(), "93.184.216.34");
    assert_eq!(r.local_ip().to_string(), "10.0.0.2");
    assert_eq!(r.cgroup_id, Some(4242));
    assert_eq!(r.storage(31), Some(&owner[..]));
    assert_eq!(out[1].storage(31), None);
    let done = frame(NLMSG_DONE, 5, &[0; 4]);
    assert_eq!(parse_reply(&done, 5, 6, &mut out), Part::Done);
    let err = frame(NLMSG_ERROR, 5, &(-(libc::EPERM)).to_ne_bytes());
    assert_eq!(parse_reply(&err, 5, 6, &mut out), Part::Error(-libc::EPERM));
}

#[test]
fn destroy_request_is_exact() {
    let row = DiagRow {
        family: AF_INET,
        protocol: 6,
        sport: 40000,
        dport: 443,
        cookie: 0x1122_3344_5566_7788,
        src: [10, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ..DiagRow::default()
    };
    let m = build_destroy_req(9, &row);
    assert_eq!(read_u16_le(&m, 4), Some(SOCK_DESTROY));
    assert_eq!(read_u16_le(&m, 6), Some(NLM_F_REQUEST | NLM_F_ACK));
    assert_eq!(&m[24..26], &40000u16.to_be_bytes());
    assert_eq!(read_u64_le(&m, 64), Some(0x1122_3344_5566_7788));
    assert_eq!(&m[28..32], &[10, 0, 0, 2]);
}

#[test]
fn mapped_v6_addresses_show_as_v4() {
    let mut r = DiagRow { family: AF_INET6, ..DiagRow::default() };
    r.dst[10] = 0xff;
    r.dst[11] = 0xff;
    r.dst[12..16].copy_from_slice(&[1, 2, 3, 4]);
    assert_eq!(r.remote_ip().to_string(), "1.2.3.4");
}
