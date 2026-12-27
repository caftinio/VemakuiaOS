// Tests moved from src/pe.rs (module `tests`). Compiled only in test builds.
use super::*;

/// A small but structurally real PE32+ EFI application: `.text`, `.data`, `.reloc`.
pub fn fake_stub(with_cert: bool) -> Vec<u8> {
    let fa = 0x200usize;
    let sa = 0x1000u32;
    let headers = 0x400usize;
    let mut d = vec![0u8; headers];
    d[..2].copy_from_slice(b"MZ");
    d[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    d[0x80..0x84].copy_from_slice(b"PE\0\0");
    let coff = 0x84;
    wr16(&mut d, coff, 0x8664);
    wr16(&mut d, coff + 2, 3);
    wr16(&mut d, coff + 16, 240);
    wr16(&mut d, coff + 18, 0x22e);
    let opt = coff + 20;
    wr16(&mut d, opt, 0x20b);
    wr32(&mut d, opt + 4, 0x200); // SizeOfCode
    wr32(&mut d, opt + 8, 0x400); // SizeOfInitializedData
    wr32(&mut d, opt + 16, 0x1000); // entry
    wr32(&mut d, opt + 32, sa);
    wr32(&mut d, opt + 36, fa as u32);
    wr32(&mut d, opt + 56, 0x4000);
    wr32(&mut d, opt + 60, headers as u32);
    wr16(&mut d, opt + 68, SUBSYSTEM_EFI_APPLICATION);
    wr32(&mut d, opt + 108, 16);
    let sect = opt + 240;
    let secs: [(&[u8], u32, u32, u32); 3] = [(b".text", 0x1000, 0x180, 0x6000_0020), (b".data", 0x2000, 0x40, 0xc000_0040), (b".reloc", 0x3000, 0x0c, 0x4200_0040)];
    let mut raw = headers;
    for (i, (n, va, vs, ch)) in secs.iter().enumerate() {
        let o = sect + i * 40;
        d[o..o + n.len()].copy_from_slice(n);
        wr32(&mut d, o + 8, *vs);
        wr32(&mut d, o + 12, *va);
        wr32(&mut d, o + 16, fa as u32);
        wr32(&mut d, o + 20, raw as u32);
        wr32(&mut d, o + 36, *ch);
        raw += fa;
    }
    d.resize(raw, 0);
    for (i, b) in d[headers..].iter_mut().enumerate() {
        *b = (i % 251) as u8;
    }
    if with_cert {
        let cert_off = d.len();
        d.extend_from_slice(&[0xCC; 0x48]);
        let dd = opt + 112 + DIR_SECURITY * 8;
        wr32(&mut d, dd, cert_off as u32);
        wr32(&mut d, dd + 4, 0x48);
    }
    d
}

/// Independent checksum (the 32-bit dword variant): must agree with [`checksum`].
fn checksum_dword(d: &[u8], off: usize) -> u32 {
    let mut buf = d.to_vec();
    buf[off..off + 4].fill(0);
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
    let mut sum: u64 = 0;
    for c in buf.as_chunks::<4>().0 {
        sum += u64::from(u32::from_le_bytes(*c));
        sum = (sum & 0xffff_ffff) + (sum >> 32);
    }
    sum = (sum & 0xffff) + (sum >> 16);
    sum += sum >> 16;
    sum &= 0xffff;
    (sum + d.len() as u64) as u32
}

#[test]
fn checksum_matches_the_dword_algorithm() {
    for n in [0usize, 1, 2, 3, 77, 1000, 4097] {
        let d: Vec<u8> = (0..n + 0x100).map(|i| (i * 131 % 256) as u8).collect();
        assert_eq!(checksum(&d, 0x40), checksum_dword(&d, 0x40), "len {}", d.len());
    }
    let ff = vec![0xffu8; 4096];
    assert_eq!(checksum(&ff, 0x40), checksum_dword(&ff, 0x40));
}

#[test]
fn parses_the_fake_stub() {
    let s = fake_stub(false);
    let i = parse(&s).unwrap();
    assert!(i.pe32_plus);
    assert_eq!(i.subsystem, SUBSYSTEM_EFI_APPLICATION);
    assert_eq!(i.sections.len(), 3);
    assert_eq!(i.section(".reloc").unwrap().virtual_address, 0x3000);
    assert_eq!(i.raw_end(), 0x400 + 3 * 0x200);
    verify(&s).unwrap();
}

#[test]
fn appends_aligned_sections_and_round_trips() {
    let stub = fake_stub(true);
    let linux: Vec<u8> = (0..5000u32).map(|i| (i % 7) as u8).collect();
    let out = append_sections(
        &stub,
        &[
            NewSection::data(".osrel", b"ID=thanksos\n"),
            NewSection::data(".cmdline", b"quiet"),
            NewSection::data(".linux", &linux),
        ],
    )
    .unwrap();
    let i = verify(&out).unwrap();
    assert_eq!(i.sections.len(), 6);
    let names: Vec<&str> = i.sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, [".text", ".data", ".reloc", ".osrel", ".cmdline", ".linux"]);
    let os = i.section(".osrel").unwrap();
    assert_eq!(os.virtual_address, 0x4000);
    assert_eq!(os.pointer_to_raw_data, 0xa00);
    assert_eq!(os.characteristics, SCN_DATA_READ);
    assert_eq!(os.data(&out), b"ID=thanksos\n");
    assert_eq!(i.section(".cmdline").unwrap().virtual_address, 0x5000);
    let lx = i.section(".linux").unwrap();
    assert_eq!(lx.virtual_address, 0x6000);
    assert_eq!(lx.virtual_size, 5000);
    assert_eq!(lx.size_of_raw_data, 0x1400);
    assert_eq!(lx.data(&out), &linux[..]);
    assert_eq!(i.size_of_image, 0x6000 + 0x2000);
    // aggregates recomputed from the section flags and file-aligned sizes
    assert_eq!(i.size_of_code, 0x200, ".text");
    assert_eq!(i.size_of_initialized_data, 0x200 + 0x200 + 0x200 + 0x200 + 0x1400, ".data .reloc .osrel .cmdline .linux");
    assert_eq!(i.security_dir, (0, 0), "stub signature dropped");
    assert_eq!(out.len(), 0xa00 + 0x200 + 0x200 + 0x1400, "no overlay left");
    assert_ne!(i.checksum, 0);
    assert_eq!(i.checksum, checksum_dword(&out, i.checksum_off));
    // the stub's own bytes are untouched
    assert_eq!(&out[0x400..0xa00], &stub[0x400..0xa00]);
}

#[test]
fn refuses_bad_input() {
    let stub = fake_stub(false);
    assert!(append_sections(&stub, &[NewSection::data(".text", b"x")]).is_err());
    assert!(append_sections(&stub, &[NewSection::data(".toolongname", b"x")]).is_err());
    assert!(append_sections(&stub, &[NewSection::data(".a", b"")]).is_err());
    assert!(append_sections(&stub, &[NewSection::data(".a", b"1"), NewSection::data(".a", b"2")]).is_err());
    assert!(parse(b"MZ").is_err());
    assert!(parse(&[0u8; 512]).is_err());
    // no header room: 0x400 bytes of headers hold the 3 stub headers + at most 12 more
    let names: Vec<String> = (0..13).map(|i| format!(".s{i}")).collect();
    let many: Vec<NewSection> = names.iter().map(|n| NewSection::data(n, b"z")).collect();
    assert!(append_sections(&stub, &many[..12]).is_ok());
    let e = append_sections(&stub, &many).unwrap_err();
    assert!(e.0.contains("no room"), "{e}");
    // corrupted checksum is detected
    let mut out = append_sections(&stub, &[NewSection::data(".a", b"1")]).unwrap();
    let i = parse(&out).unwrap();
    out[i.checksum_off] ^= 1;
    assert!(verify(&out).is_err());
}

#[test]
fn layout_never_wraps_size_of_image() {
    let stub = fake_stub(false);
    let info = parse(&stub).unwrap();
    // a section whose aligned end is exactly 4 GiB used to wrap SizeOfImage to 0; it is
    // refused before anything is allocated (only lengths are passed)
    let room = (1u64 << 32) - 0x4000;
    for len in [room, room - 1, room - 0xfff, u64::from(u32::MAX), 1 << 40, u64::MAX] {
        let e = plan_layout(&stub, &info, &[(".linux", len)]).unwrap_err();
        assert!(e.0.contains("does not fit"), "{len:#x}: {e}");
    }
    // the 2 GiB PE32+ image limit, exactly
    let max_len = MAX_IMAGE - 0x4000;
    let l = plan_layout(&stub, &info, &[(".linux", max_len)]).unwrap();
    assert_eq!(u64::from(l.size_of_image), MAX_IMAGE);
    assert!(plan_layout(&stub, &info, &[(".linux", max_len + 1)]).is_err());
    assert!(plan_layout(&stub, &info, &[(".a", max_len), (".b", 1)]).is_err(), "the sum counts too");
    // a stub that already claims a huge image
    let mut big = stub.clone();
    big[0x84 + 20 + 56..0x84 + 20 + 60].copy_from_slice(&0xffff_f000u32.to_le_bytes());
    let bi = parse(&big).unwrap();
    assert!(plan_layout(&big, &bi, &[(".a", 1)]).is_err());
    // checked alignment never overflows
    assert_eq!(checked_align_up(u64::MAX, 0x1000), None);
    assert_eq!(checked_align_up(0x1001, 0x1000), Some(0x2000));
}

#[test]
fn alignment_rules() {
    assert!(check_alignment(0x1000, 0x200).is_ok());
    assert!(check_alignment(0x200, 0x200).is_ok(), "below page size: equal");
    assert!(check_alignment(0x400, 0x200).is_err(), "below page size and different");
    assert!(check_alignment(0x1000, 0x100).is_err(), "FileAlignment under 512");
    assert!(check_alignment(0x1000, 0x2000).is_err(), "FileAlignment above SectionAlignment");
    assert!(check_alignment(0x1000, 0x300).is_err(), "not a power of two");
    assert!(check_alignment(0x20000, 0x20000).is_err(), "FileAlignment above 64 KiB");
}

#[test]
fn header_slack_is_used_and_symbol_table_cleared() {
    // SizeOfHeaders 0x200 holds the 3 stub headers + 0 more; the zeroed slack up to the
    // first section (0x400) takes the new ones, and SizeOfHeaders grows to cover them
    let mut stub = fake_stub(true);
    let opt = 0x84 + 20;
    stub[opt + 60..opt + 64].copy_from_slice(&0x200u32.to_le_bytes());
    // a COFF symbol table pointing into the certificate overlay
    let cert = u32::from_le_bytes(stub[opt + 112 + 32..opt + 112 + 36].try_into().unwrap());
    stub[0x84 + 8..0x84 + 12].copy_from_slice(&cert.to_le_bytes());
    stub[0x84 + 12..0x84 + 16].copy_from_slice(&2u32.to_le_bytes());
    let out = append_sections(&stub, &[NewSection::data(".osrel", b"ID=x\n"), NewSection::data(".linux", b"MZ")]).unwrap();
    let i = verify(&out).unwrap();
    assert_eq!(i.size_of_headers, 0x400);
    assert_eq!(i.symbol_table, (0, 0), "pointer into the dropped overlay cleared");
    // non-zero bytes in the slack are somebody's data: refused
    let mut dirty = stub.clone();
    dirty[0x84 + 20 + 240 + 3 * 40 + 5] = 0x42;
    assert!(append_sections(&dirty, &[NewSection::data(".osrel", b"x")]).unwrap_err().0.contains("no room"));
    // verify catches a section table that runs past SizeOfHeaders
    let mut short = out.clone();
    short[opt + 60..opt + 64].copy_from_slice(&0x200u32.to_le_bytes());
    let o = parse(&short).unwrap().checksum_off;
    short[o..o + 4].fill(0);
    assert!(verify(&short).is_err());
}
