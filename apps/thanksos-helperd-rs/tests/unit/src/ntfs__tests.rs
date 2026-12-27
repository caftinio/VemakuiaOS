// Tests moved from src/ntfs.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::{temp_root, TempRoot};

fn put(b: &mut [u8], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}

/// Write the update sequence the way the file system does.
fn seal(b: &mut [u8], at: usize) {
    let n = b.len() / 512 + 1;
    put(b, 4, &(at as u16).to_le_bytes());
    put(b, 6, &(n as u16).to_le_bytes());
    put(b, at, &[7, 7]);
    for i in 1..n {
        let end = i * 512;
        (b[at + 2 * i], b[at + 2 * i + 1]) = (b[end - 2], b[end - 1]);
        put(b, end - 2, &[7, 7]);
    }
}

fn resident(kind: u32, name: &str, value: &[u8]) -> Vec<u8> {
    let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let from = (24 + units.len()).next_multiple_of(8);
    let mut a = vec![0; (from + value.len()).next_multiple_of(8)];
    let len = a.len() as u32;
    put(&mut a, 0, &kind.to_le_bytes());
    put(&mut a, 4, &len.to_le_bytes());
    a[9] = (units.len() / 2) as u8;
    a[10] = 24;
    put(&mut a, 16, &(value.len() as u32).to_le_bytes());
    a[20] = from as u8;
    put(&mut a, 24, &units);
    put(&mut a, from, value);
    a
}

fn outside_vcn(kind: u32, lowest_vcn: u64, highest_vcn: u64, size: u64, runs: &[u8]) -> Vec<u8> {
    let mut a = vec![0; (64 + runs.len() + 1).next_multiple_of(8)];
    let len = a.len() as u32;
    put(&mut a, 0, &kind.to_le_bytes());
    put(&mut a, 4, &len.to_le_bytes());
    a[8] = 1;
    put(&mut a, 0x10, &lowest_vcn.to_le_bytes());
    put(&mut a, 0x18, &highest_vcn.to_le_bytes());
    a[0x20] = 64;
    put(&mut a, 0x30, &size.to_le_bytes());
    put(&mut a, 64, runs);
    a
}

fn outside(kind: u32, size: u64, runs: &[u8]) -> Vec<u8> {
    let clusters = size.div_ceil(4096);
    let highest = clusters.saturating_sub(1);
    outside_vcn(kind, 0, highest, size, runs)
}

fn record(attrs: &[Vec<u8>]) -> Vec<u8> {
    let mut r = vec![0; 1024];
    put(&mut r, 0, b"FILE");
    r[0x14] = 56;
    let mut at = 56;
    for a in attrs {
        put(&mut r, at, a);
        at += a.len();
    }
    put(&mut r, at, &[0xFF; 4]);
    seal(&mut r, 40);
    r
}

/// A volume of 64 clusters (4 KiB): file table at cluster 4, journal at 8.
pub fn image(flags: u16, in_use: u16, hiber: Option<&[u8]>) -> Vec<u8> {
    let mut v = vec![0; 64 * 4096];
    put(&mut v, 3, b"NTFS    ");
    put(&mut v, 0x0B, &512u16.to_le_bytes());
    v[0x0D] = 8;
    v[0x30] = 4;
    v[0x40] = (-10i8) as u8;
    v[0x44] = 1;
    let mut info = vec![0; 12];
    info[8] = 3;
    info[9] = 1;
    put(&mut info, 10, &flags.to_le_bytes());
    // The index of the top folder: header, one entry, the end entry.
    let mut root = vec![0; 32];
    put(&mut root, 8, &4096u32.to_le_bytes());
    put(&mut root, 16, &16u32.to_le_bytes());
    if hiber.is_some() {
        let name: Vec<u8> = "HiberFil.sys".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut e = vec![0; (16 + 0x42 + name.len()).next_multiple_of(8)];
        let len = e.len() as u16;
        e[0] = 6;
        put(&mut e, 8, &len.to_le_bytes());
        put(&mut e, 10, &(0x42 + name.len() as u16).to_le_bytes());
        e[16 + 0x40] = 12;
        put(&mut e, 16 + 0x42, &name);
        root.extend(e);
    }
    let mut last = vec![0; 16];
    last[8] = 16;
    last[12] = 2;
    root.extend(last);
    let len = (root.len() - 16) as u32;
    put(&mut root, 20, &len.to_le_bytes());
    let table = [
        record(&[outside(0x80, 8192, &[0x11, 2, 4])]),
        record(&[]),
        record(&[outside(0x80, 8192, &[0x11, 2, 8])]),
        record(&[resident(0x70, "", &info)]),
        record(&[]),
        record(&[resident(0x90, "$I30", &root)]),
        record(&[resident(0x80, "", hiber.unwrap_or(b""))]),
    ];
    for (i, r) in table.iter().enumerate() {
        put(&mut v, 4 * 4096 + i * 1024, r);
    }
    for (i, lsn) in [(0, 5u64), (1, 9)] {
        let mut p = vec![0; 4096];
        put(&mut p, 0, b"RSTR");
        put(&mut p, 16, &4096u32.to_le_bytes());
        p[24] = 64;
        p[26] = 1;
        p[28] = 1;
        put(&mut p, 64, &lsn.to_le_bytes());
        put(&mut p, 76, &(if i == 1 { in_use } else { 0xFFFF }).to_le_bytes());
        seal(&mut p, 30);
        put(&mut v, (8 + i) * 4096, &p);
    }
    v
}

fn look(r: &TempRoot, data: &[u8]) -> Value {
    std::fs::write(r.path("/img"), data).unwrap();
    probe(&File::open(r.path("/img")).unwrap())
}

#[test]
fn every_state_is_told_apart() {
    let r = temp_root("ntfs");
    let state = |d: Vec<u8>| {
        let v = look(&r, &d);
        assert_eq!(v["error"], "", "{v}");
        v["state"].as_str().unwrap().to_string()
    };
    assert_eq!(state(image(0, 0xFFFF, None)), "clean");
    assert_eq!(state(image(1, 0xFFFF, None)), "dirty");
    assert_eq!(state(image(0, 0, None)), "unclean");
    assert_eq!(state(image(0, 0xFFFF, Some(b"hibr"))), "hibernated");
    assert_eq!(state(image(0, 0xFFFF, Some(b""))), "clean");
    let v = look(&r, &image(0, 0xFFFF, Some(b"hibr")));
    assert_eq!((&v["ntfs_version"], &v["log_version"], &v["hiber_magic"]), (&json!("3.1"), &json!("1.1"), &json!("hibr")));
}

#[test]
fn damaged_volumes_are_unknown_and_never_panic() {
    let r = temp_root("ntfs-bad");
    assert_eq!(look(&r, b"short")["state"], "unknown");
    assert_eq!(look(&r, &[0; 4096])["state"], "unknown");
    let good = image(0, 0xFFFF, Some(b"hibr"));
    // Every byte of the structures, with the values that break length and offset fields.
    for at in (0..512).chain(4 * 4096..4 * 4096 + 7 * 1024).step_by(3).chain(8 * 4096..8 * 4096 + 100) {
        for v in [0x00, 0x7F, 0x80, 0xFF] {
            let mut d = good.clone();
            d[at] = v;
            let s = look(&r, &d);
            assert!(s["state"].is_string(), "{at}");
        }
    }
}

#[test]
fn sparse_runs_count_toward_the_limit() {
    let r = temp_root("ntfs-sparse");
    std::fs::write(r.path("/img"), image(0, 0xFFFF, None)).unwrap();
    let f = File::open(r.path("/img")).unwrap();
    let v = Volume::open(&f).unwrap();
    let huge = [(0, None, u64::MAX)];
    assert!(v.stream(&huge, 0, READ_CAP as usize + 1).unwrap_err().contains("limit"));
    assert!(decode_runs(&[0x11, 1, 0xFF], 0).is_err(), "a place before the start of the volume");
    assert_eq!(
        decode_runs(&[0x11, 2, 4, 0x01, 3, 0x11, 1, 0xFE, 0], 0).unwrap(),
        [(0, Some(4), 2), (2, None, 3), (5, Some(2), 1)]
    );
    assert_eq!(
        decode_runs(&[0x11, 2, 12, 0], 5).unwrap(),
        [(5, Some(12), 2)]
    );
    // Overlapping runs across extents must be rejected.
    let mut overlap = vec![(0, Some(4), 2), (1, Some(8), 2)];
    assert!(normalize_runs(&mut overlap).is_err());
}

#[test]
fn fragmented_attribute_extents_use_lowest_vcn_and_reject_overlap() {
    let r = temp_root("ntfs-frag");
    let mut img = image(0, 0xFFFF, None);
    // Split `$LogFile` (MFT record 2, size 8192 = 2 clusters) across two extents:
    //   extent 1 in record 2: VCN 0 -> LCN 8 (clean page, lsn=5)
    //   extent 2 in extension record 7: VCN 1 -> LCN 12 (unclean page, lsn=9, in_use=0)
    // Copy page 1 from cluster 9 to cluster 12 with in_use=0 (unclean) so we prove VCN 1 reads LCN 12!
    let mut page1 = img[9 * 4096..10 * 4096].to_vec();
    // Rebuild page 1 with in_use=0 so the second restart page marks the journal unclean.
    put(&mut page1, 0, b"RSTR");
    put(&mut page1, 16, &4096u32.to_le_bytes());
    page1[24] = 64;
    page1[26] = 1;
    page1[28] = 1;
    put(&mut page1, 64, &9u64.to_le_bytes());
    put(&mut page1, 76, &0u16.to_le_bytes());
    seal(&mut page1, 30);
    put(&mut img, 12 * 4096, &page1);
    // Wipe cluster 9 so reading VCN 1 at the wrong LCN would fail.
    put(&mut img, 9 * 4096, &[0u8; 4096]);

    // Build $ATTRIBUTE_LIST (0x20) pointing to extent 1 (VCN 0, rec 2) and extent 2 (VCN 1, rec 7).
    let attr_list_entry = |kind: u32, lowest_vcn: u64, rec: u64| -> Vec<u8> {
        let mut e = vec![0u8; 32];
        put(&mut e, 0, &kind.to_le_bytes());
        put(&mut e, 4, &32u16.to_le_bytes());
        put(&mut e, 8, &lowest_vcn.to_le_bytes());
        put(&mut e, 16, &rec.to_le_bytes());
        e
    };
    let mut alist = attr_list_entry(0x80, 0, 2);
    alist.extend(attr_list_entry(0x80, 1, 7));

    let rec2 = record(&[
        resident(0x20, "", &alist),
        outside_vcn(0x80, 0, 0, 8192, &[0x11, 1, 8]),
    ]);
    let rec7 = record(&[
        outside_vcn(0x80, 1, 1, 0, &[0x11, 1, 12]),
    ]);
    put(&mut img, 4 * 4096 + 2 * 1024, &rec2);
    put(&mut img, 4 * 4096 + 7 * 1024, &rec7);

    let v = look(&r, &img);
    assert_eq!(v["error"], "", "{v}");
    assert_eq!(v["state"], "unclean");
    assert_eq!(v["log_clean"], false);

    // Now corrupt extension record 7 to have overlapping lowest_vcn = 0 -> must fail cleanly as unknown.
    let bad_rec7 = record(&[outside_vcn(0x80, 0, 0, 0, &[0x11, 1, 12])]);
    put(&mut img, 4 * 4096 + 7 * 1024, &bad_rec7);
    let v_bad = look(&r, &img);
    assert_eq!(v_bad["state"], "unknown");
    assert!(v_bad["error"].as_str().unwrap_or("").contains("overlapping"), "{v_bad}");
}
