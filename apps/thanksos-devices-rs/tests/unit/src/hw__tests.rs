// Tests moved from src/hw.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_decode_enc_and_short_vendor() {
    assert_eq!(decode_enc("Stick\\x20Co"), "Stick Co");
    assert_eq!(short_vendor("Goldstar Company Ltd"), "Goldstar");
    assert_eq!(short_vendor("Dell Inc."), "Dell");
    assert_eq!(short_vendor("Advanced Micro Devices, Inc. [AMD]"), "AMD");
    assert_eq!(join_name("Goldstar", "TESTMON"), "Goldstar TESTMON");
    assert_eq!(dedupe_words("Acme Corp Acme Corp Receiver"), "Acme Corp Receiver");
}

#[test]
fn test_edid_parsing() {
    let mut b = [0u8; 128];
    b[0..8].copy_from_slice(b"\x00\xff\xff\xff\xff\xff\xff\x00");
    let m: u16 = (((b'G' - 64) as u16) << 10)
        | (((b'S' - 64) as u16) << 5)
        | ((b'M' - 64) as u16);
    b[8] = (m >> 8) as u8;
    b[9] = (m & 255) as u8;
    b[16] = 12;
    b[17] = 32; // 2022
    b[21] = 70;
    b[22] = 39;
    b[72..77].copy_from_slice(&[0, 0, 0, 0xFC, 0]);
    b[77..85].copy_from_slice(b"TESTMON\n");

    let mut src = Source {
        root: PathBuf::from("/nonexistent"),
        pnp_ids: HashMap::new(),
        usb_vendors: HashMap::new(),
        usb_models: HashMap::new(),
    };
    src.pnp_ids.insert("GSM".into(), "Goldstar Company Ltd".into());
    let e = parse_edid(&b, &src).unwrap();
    assert_eq!(e.code, "GSM");
    assert_eq!(e.name, "TESTMON");
    assert_eq!(e.year, 2022);
    assert_eq!(short_vendor(&e.maker), "Goldstar");
}
