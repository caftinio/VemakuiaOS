// Tests moved from src/edid.rs (module `tests`). Compiled only in test builds.
use super::*;

/// A base block with the given ids, a name, the digital input byte and `ext` extension count;
/// the checksum is right.
pub(crate) fn base_block(pnp: &str, product: u16, serial: u32, name: &str, input: u8, ext: u8) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[..8].copy_from_slice(&HEADER);
    let c: Vec<u16> = pnp.bytes().map(|c| u16::from(c - b'A' + 1)).collect();
    b[8..10].copy_from_slice(&((c[0] << 10) | (c[1] << 5) | c[2]).to_be_bytes());
    b[10..12].copy_from_slice(&product.to_le_bytes());
    b[12..16].copy_from_slice(&serial.to_le_bytes());
    b[18] = 1;
    b[19] = 4;
    b[20] = input;
    let d = &mut b[54..72];
    d[3] = 0xFC;
    let n = name.as_bytes();
    d[5..5 + n.len()].copy_from_slice(n);
    if n.len() < 13 {
        d[5 + n.len()] = b'\n';
    }
    b[126] = ext;
    fix_sum(&mut b);
    b
}

pub(crate) fn fix_sum(b: &mut [u8]) {
    let s: u8 = b[..127].iter().fold(0u8, |a, &x| a.wrapping_add(x));
    b[127] = 0u8.wrapping_sub(s);
}

/// A CTA-861 extension holding `blocks` (each already with its header byte).
pub(crate) fn cta(blocks: &[&[u8]]) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[0] = 0x02;
    b[1] = 0x03;
    let mut pos = 4;
    for blk in blocks {
        b[pos..pos + blk.len()].copy_from_slice(blk);
        pos += blk.len();
    }
    b[2] = pos as u8;
    fix_sum(&mut b);
    b
}

/// The live 4K monitor's EDID (the same bytes the display settings tests use).
const U32G4U: &str = "\
    00ffffffffffff0005e383b4b5690f00\
    04230103804627782ec9f5ad5146a124\
    0c5054bfef00d1c081803168317c4568\
    457c0101010150d000a0f0703e803058\
    8a00ba892100001a000000ff00313332\
    32313331323331323333000000fc0055\
    33324734550a202020202020000000fd\
    0830a01e6996000a2020202020200188\
    02034af1e278024f9004031f1301125d\
    5e5f60613f757623090707830100006d\
    030c00200038442000600102036dd85d\
    c401788063020000c3641de305e301e3\
    0f006ce606070163631f70c200a0a0a0\
    555030203500ba892100001e4d6c80a0\
    70703e8030203a00ba892100001a0000\
    00000000000000000000000000000090";

fn hex(s: &str) -> Vec<u8> {
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    clean.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap()).collect()
}

#[test]
fn real_monitor_ids_name_and_hdr10() {
    let e = hex(U32G4U);
    assert_eq!(e.len(), 256);
    assert_eq!(pnp_id(&e).as_deref(), Some("AOC"));
    assert_eq!(monitor_name(&e).as_deref(), Some("U32G4U"));
    assert_eq!(edid_key(&e).as_deref(), Some("edid:AOC-b483-000f69b5"));
    let c = hdr_caps(&e).unwrap();
    assert!(c.static_metadata_block && c.eotf_pq && c.metadata_type1 && c.hdr10());
    assert!(c.eotf_sdr && c.eotf_hdr_gamma && !c.eotf_hlg);
    assert!(c.bt2020_rgb && c.bt2020_ycc);
    assert_eq!(c.input_bpc, None, "EDID 1.3 has no bit depth field");
    assert_eq!(c.hdmi_deep_color_bpc, Some(12));
    // 0x63 = 99 → 50 · 2^(99/32) ≈ 427 nits.
    assert_eq!(c.max_luminance.map(|v| v.round() as u32), Some(427));
    assert_eq!(c.summary().as_deref(), Some("HDR10 / PQ · 12-bit · 427 nits"));
}

#[test]
fn luminance_codes_follow_cta_861() {
    assert_eq!(luminance_from_code(0), 50.0);
    assert_eq!(luminance_from_code(32), 100.0);
    assert_eq!(luminance_from_code(160).round(), 1600.0);
    let max = luminance_from_code(128); // 800
    assert!((min_luminance_from_code(max, 255) - 8.0).abs() < 1e-3);
    assert_eq!(min_luminance_from_code(max, 0), 0.0);
}

#[test]
fn sdr_monitor_without_cta_has_no_hdr() {
    let e = base_block("DEL", 0xa0f3, 0x4c4d_3032, "P2419H", 0xa5, 0);
    let c = hdr_caps(&e).unwrap();
    assert!(!c.any_hdr() && c.summary().is_none());
    assert_eq!(c.input_bpc, Some(8));
    assert_eq!(edid_key(&e).as_deref(), Some("edid:DEL-a0f3-4c4d3032"));
}

#[test]
fn hlg_only_and_pq_without_type1_are_not_hdr10() {
    let hlg = [0xE3, 0x06, 0x09, 0x00]; // SDR + HLG, no metadata type
    let mut e = base_block("SAM", 1, 7, "TV", 0x80, 1);
    e.extend(cta(&[&hlg]));
    let c = hdr_caps(&e).unwrap();
    assert!(c.eotf_hlg && !c.eotf_pq && !c.hdr10() && c.any_hdr());
    assert_eq!(c.summary().as_deref(), Some("HLG"));

    let pq_no_meta = [0xE3, 0x06, 0x04, 0x00];
    let mut e = base_block("SAM", 1, 7, "TV", 0x80, 1);
    e.extend(cta(&[&pq_no_meta]));
    let c = hdr_caps(&e).unwrap();
    assert!(c.eotf_pq && !c.hdr10());
    assert_eq!(c.summary().as_deref(), Some("PQ"));
}

#[test]
fn hdr_block_with_luminance_and_deep_colour() {
    // PQ + HLG, type 1, max 160 (1600 nits), avg 128 (800), min 50.
    let hdr = [0xE6, 0x06, 0x0D, 0x01, 160, 128, 50];
    let vsdb = [0x66, 0x03, 0x0c, 0x00, 0x10, 0x00, 0x10]; // DC_30bit
    let colorimetry = [0xE3, 0x05, 0x80, 0x00];
    let mut e = base_block("LGD", 2, 9, "OLED", 0x80, 1);
    e.extend(cta(&[&vsdb, &colorimetry, &hdr]));
    let c = hdr_caps(&e).unwrap();
    assert!(c.hdr10() && c.eotf_hlg && c.bt2020_rgb && !c.bt2020_ycc);
    assert_eq!(c.hdmi_deep_color_bpc, Some(10));
    assert_eq!(c.max_luminance.map(f32::round), Some(1600.0));
    assert_eq!(c.max_frame_avg.map(f32::round), Some(800.0));
    let min = c.min_luminance.unwrap();
    assert!((min - 1600.0 * (50.0f32 / 255.0).powi(2) / 100.0).abs() < 1e-3);
    assert_eq!(c.summary().as_deref(), Some("HDR10 / PQ · HLG · 10-bit · 1600 nits"));
}

#[test]
fn hf_vsdb_deep_colour_and_truncated_blocks() {
    let hf = [0x67, 0xd8, 0x5d, 0xc4, 0x01, 0x78, 0x00, 0x02];
    let mut e = base_block("ABC", 3, 1, "X", 0x00, 1);
    e.extend(cta(&[&hf]));
    let c = hdr_caps(&e).unwrap();
    assert_eq!(c.hdmi_deep_color_bpc, Some(12));
    assert_eq!(c.input_bpc, None, "analog input byte");

    // An HDR block that claims more bytes than the collection holds is ignored.
    let mut ext = cta(&[&[0xE6, 0x06, 0x05, 0x01]]);
    ext[2] = 6; // collection ends inside the block
    fix_sum(&mut ext);
    let mut e = base_block("ABC", 3, 1, "X", 0x80, 1);
    e.extend(ext);
    assert!(!hdr_caps(&e).unwrap().static_metadata_block);
}

#[test]
fn identity_without_numeric_serial_is_still_stable() {
    let a = base_block("ACR", 0x0101, 0, "A", 0x80, 0);
    let k = edid_key(&a).unwrap();
    assert!(k.starts_with("edid:ACR-0101-h") && k.len() == "edid:ACR-0101-h".len() + 16, "{k}");
    assert_eq!(edid_key(&a), edid_key(&a.clone()));
    // With a 0xFF serial string the hash follows the string, not the rest of the block.
    let mut b = a.clone();
    let d = &mut b[72..90];
    d[3] = 0xFF;
    d[5..10].copy_from_slice(b"SN123");
    d[10] = b'\n';
    fix_sum(&mut b);
    let mut c = b.clone();
    c[20] = 0xa5; // other input byte, same serial string
    fix_sum(&mut c);
    assert_eq!(edid_key(&b), edid_key(&c));
    assert_ne!(edid_key(&a), edid_key(&b));
}

#[test]
fn corrupt_blocks_never_claim_hdr() {
    let pq = [0xE3, 0x06, 0x05, 0x01];
    let good = {
        let mut e = base_block("AOC", 1, 1, "A", 0x80, 1);
        e.extend(cta(&[&pq]));
        e
    };
    assert!(hdr_caps(&good).unwrap().hdr10());
    assert!(checksum_ok(&good[..128]) && checksum_ok(&good[128..]));

    // One flipped bit in the extension: its checksum fails, the HDR block is not believed.
    let mut bad_ext = good.clone();
    bad_ext[128 + 6] ^= 0x01;
    let c = hdr_caps(&bad_ext).unwrap();
    assert!(!c.static_metadata_block && !c.hdr10());

    // A collection end of 255 with a right checksum is still no collection (it used to be
    // clamped to 127 and read anyway).
    for d in [255u8, 128, 1, 2, 3] {
        let mut ext = cta(&[&pq]);
        ext[2] = d;
        fix_sum(&mut ext);
        let mut e = base_block("AOC", 1, 1, "A", 0x80, 1);
        e.extend(ext);
        assert!(!hdr_caps(&e).unwrap().static_metadata_block, "d={d}");
    }

    // A corrupt base block is no EDID at all: no identity, no capabilities.
    let mut bad_base = good.clone();
    bad_base[20] ^= 0x10;
    assert!(edid_key(&bad_base).is_none() && hdr_caps(&bad_base).is_none() && monitor_name(&bad_base).is_none());
}

#[test]
fn hdr_stated_only_in_a_displayid_extension_is_found() {
    let pq = [0xE6u8, 0x06, 0x05, 0x01, 0x63, 0x63, 0x1f];
    let mut ext = vec![0u8; 128];
    ext[0] = 0x70;
    ext[1] = 0x20; // DisplayID 2.0
    // One "CTA-861 DisplayID data block" holding the HDR static metadata block.
    let blk: Vec<u8> = [&[0x81, 0x00, pq.len() as u8][..], &pq[..]].concat();
    ext[2] = blk.len() as u8;
    ext[5..5 + blk.len()].copy_from_slice(&blk);
    fix_sum(&mut ext);
    let mut e = base_block("SAM", 4, 2, "OLED", 0x80, 1);
    e.extend(&ext);
    let c = hdr_caps(&e).unwrap();
    assert!(c.hdr10(), "{c:?}");
    assert_eq!(c.max_luminance.map(|v| v.round() as u32), Some(427));
    // The same block with a bad checksum, or a section length past the block, is ignored.
    let mut bad = e.clone();
    bad[128 + 9] ^= 1;
    assert!(!hdr_caps(&bad).unwrap().static_metadata_block);
    let mut long = ext.clone();
    long[2] = 200;
    fix_sum(&mut long);
    let mut e2 = base_block("SAM", 4, 2, "OLED", 0x80, 1);
    e2.extend(&long);
    assert!(!hdr_caps(&e2).unwrap().static_metadata_block);
}

#[test]
fn identical_panels_get_keys_qualified_by_their_place() {
    let twin = base_block("ACR", 0x0101, 0, "A", 0x80, 0);
    let other = base_block("DEL", 0x0202, 5, "B", 0x80, 0);
    let mut keys = vec![edid_key(&twin), edid_key(&twin), edid_key(&other), None];
    let k = keys[0].clone().unwrap();
    qualify_duplicate_keys(&mut keys, &["card0-DP-1", "card1-DP-1", "card1-HDMI-A-1", "card1-DP-2"]);
    assert_eq!(keys[0].as_deref(), Some(format!("{k}@card0-DP-1").as_str()));
    assert_eq!(keys[1].as_deref(), Some(format!("{k}@card1-DP-1").as_str()));
    assert_eq!(keys[2], edid_key(&other), "a unique key still follows the monitor");
    assert_eq!(keys[3], None);
}

#[test]
fn garbage_is_no_edid() {
    assert!(edid_key(&[]).is_none());
    assert!(hdr_caps(&[0u8; 128]).is_none());
    let mut e = base_block("AOC", 1, 1, "A", 0x80, 3); // claims 3 extensions, has none
    assert!(hdr_caps(&e).is_some());
    e.truncate(100);
    assert!(hdr_caps(&e).is_none());
}

#[test]
fn sysfs_scan_reads_only_connected_connectors() {
    let dir = std::env::temp_dir().join(format!("thanksos-edid-scan-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mk = |name: &str, status: &str, edid: &[u8]| {
        let d = dir.join(name);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("status"), format!("{status}\n")).unwrap();
        fs::write(d.join("edid"), edid).unwrap();
    };
    mk("card1-HDMI-A-1", "connected", &hex(U32G4U));
    mk("card1-DP-1", "disconnected", &[]);
    mk("card1-DP-2", "connected", &[1, 2, 3]);
    mk("renderD128", "connected", &hex(U32G4U));
    fs::create_dir_all(dir.join("card1")).unwrap();
    let found = scan_connectors(&dir);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].connector, "HDMI-A-1");
    assert_eq!(found[0].name().as_deref(), Some("U32G4U"));
    assert!(found[0].hdr().unwrap().hdr10());
}
