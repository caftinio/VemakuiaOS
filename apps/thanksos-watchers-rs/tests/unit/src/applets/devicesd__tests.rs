// Tests moved from src/applets/devicesd.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_printer_entry_dnssd_encoding_and_usb() {
    let net = build_printer_entry(
        "Office Laser",
        "_ipps._tcp",
        "192.0.2.50",
        631,
        &[b"rp=ipp/print".to_vec(), b"uuid=ABC-123".to_vec()],
    );
    assert!(!net.usb);
    assert!(net.secure);
    assert_eq!(net.id, "abc-123");
    assert_eq!(
        net.uri,
        "dnssd://Office%20Laser._ipps._tcp.local/?uuid=abc-123"
    );

    let usb = build_printer_entry(
        "Desk Inkjet USB",
        "_ipp._tcp",
        "127.0.0.1",
        60000,
        &[b"rp=/ipp/print/".to_vec()],
    );
    assert!(usb.usb);
    assert!(!usb.secure);
    assert_eq!(usb.uri, "ipp://localhost:60000/ipp/print");
}

#[test]
fn test_merge_prefers_ipps() {
    let ipp = build_printer_entry(
        "Office",
        "_ipp._tcp",
        "192.0.2.10",
        631,
        &[b"uuid=u-1".to_vec()],
    );
    let ipps = build_printer_entry(
        "Office",
        "_ipps._tcp",
        "192.0.2.10",
        631,
        &[b"uuid=u-1".to_vec()],
    );
    let merged = merge_printers(vec![ipp, ipps]);
    assert_eq!(merged.len(), 1);
    assert!(merged[0].secure);
}

#[test]
fn test_mark_first_time_locked_dedup() {
    let dir = PathBuf::from(format!("/tmp/thanksos-rust-lab-dev-unit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let seen = dir.join("printers-seen.json");
    let p = build_printer_entry("P1", "_ipps._tcp", "192.0.2.1", 631, &[b"uuid=id1".to_vec()]);
    assert_eq!(mark_first_time_at(&seen, std::slice::from_ref(&p)).len(), 1);
    assert_eq!(mark_first_time_at(&seen, std::slice::from_ref(&p)).len(), 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_malformed_avahi_input_never_panics() {
    let txt = parse_txt_records(&[
        Vec::new(),
        b"=novalue".to_vec(),
        b"noequals".to_vec(),
        vec![0xff, 0xfe, b'=', 0x80],
        b"RP=".to_vec(),
        b"UUID=MiXeD".to_vec(),
    ]);
    assert_eq!(txt.get("uuid").map(String::as_str), Some("MiXeD"));
    assert_eq!(txt.get("rp").map(String::as_str), Some(""));
    // Empty name, empty rp, odd characters: still a valid entry with a safe URI
    let e = build_printer_entry("", "_ipp._tcp", "", 0, &[b"rp=///".to_vec()]);
    assert_eq!(e.uri, "dnssd://._ipp._tcp.local/");
    let e = build_printer_entry("a/b?c#d e", "_ipps._tcp", "::1", 631, &[]);
    assert!(e.usb);
    assert_eq!(e.uri, "ipp://localhost:631/ipp/print");
    let e = build_printer_entry("a/b?c", "_ipps._tcp", "192.0.2.9", 631, &[]);
    assert_eq!(e.uri, "dnssd://a%2Fb%3Fc._ipps._tcp.local/");
    assert!(merge_printers(Vec::new()).is_empty());
}

#[test]
fn test_mark_first_time_corrupt_seen_file() {
    let dir = PathBuf::from(format!("/tmp/thanksos-rust-lab-dev-chaos-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let seen = dir.join("printers-seen.json");
    let p = build_printer_entry("P1", "_ipps._tcp", "192.0.2.1", 631, &[b"uuid=id1".to_vec()]);
    for junk in [&b"{trunc"[..], &b"[1,2,3]"[..], &[0xff, 0x00][..], &b""[..]] {
        fs::write(&seen, junk).unwrap();
        assert_eq!(mark_first_time_at(&seen, std::slice::from_ref(&p)).len(), 1);
        // The rewritten file is valid again
        assert_eq!(mark_first_time_at(&seen, std::slice::from_ref(&p)).len(), 0);
    }
    // Missing parent folder is created
    let nested = dir.join("a/b/printers-seen.json");
    assert_eq!(mark_first_time_at(&nested, &[p]).len(), 1);
    let _ = fs::remove_dir_all(&dir);
}
