// Tests moved from src/pulse/wire.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn golden_auth_request_bytes() {
    // AUTH, tag 0, version 35 without shm/memfd, 4-byte stand-in cookie.
    let mut w = TagWriter::command(cmd::AUTH, 0);
    w.u32(PROTOCOL_VERSION).arbitrary(&[1, 2, 3, 4]);
    let f = w.into_frame();
    let want: Vec<u8> = [
        &[0, 0, 0, 24][..],
        &[0xFF; 4],
        &[0; 12],
        &[b'L', 0, 0, 0, 8],
        &[b'L', 0, 0, 0, 0],
        &[b'L', 0, 0, 0, 35],
        &[b'x', 0, 0, 0, 4, 1, 2, 3, 4],
    ]
    .concat();
    assert_eq!(f, want);
}

#[test]
fn golden_set_sink_mute_bytes() {
    let mut w = TagWriter::command(cmd::SET_SINK_MUTE, 7);
    w.u32(NO_INDEX).string(Some("spk")).bool(true);
    assert_eq!(
        w.payload(),
        [
            &[b'L', 0, 0, 0, 39][..],
            &[b'L', 0, 0, 0, 7],
            &[b'L', 0xFF, 0xFF, 0xFF, 0xFF],
            b"tspk\0",
            b"1",
        ]
        .concat()
        .as_slice()
    );
}

#[test]
fn every_type_round_trips() {
    let props = Proplist::from_pairs(&[("application.name", "Плеєр"), ("a", "")]);
    let fmt = FormatInfo { encoding: 1, props: Proplist::from_pairs(&[("format.rate", "48000")]) };
    let mut w = TagWriter::new();
    w.u32(0xDEAD_BEEF)
        .u8(9)
        .u64(1 << 40)
        .usec(12345)
        .volume(VOLUME_NORM)
        .bool(true)
        .bool(false)
        .string(Some("їжак"))
        .string(None)
        .arbitrary(b"\x00\x01")
        .sample_spec(SampleSpec { format: 5, channels: 2, rate: 48000 })
        .channel_map(&[1, 2])
        .cvolume(&[0x8000, 0x10000])
        .proplist(&props)
        .format_info(&fmt);
    let mut r = TagReader::new(w.payload());
    assert_eq!(r.u32(), Ok(0xDEAD_BEEF));
    assert_eq!(r.u8(), Ok(9));
    assert_eq!(r.u64(), Ok(1 << 40));
    assert_eq!(r.usec(), Ok(12345));
    assert_eq!(r.volume(), Ok(VOLUME_NORM));
    assert_eq!(r.bool(), Ok(true));
    assert_eq!(r.bool(), Ok(false));
    assert_eq!(r.string(), Ok(Some("їжак".into())));
    assert_eq!(r.string(), Ok(None));
    assert_eq!(r.arbitrary(), Ok(&b"\x00\x01"[..]));
    assert_eq!(r.sample_spec(), Ok(SampleSpec { format: 5, channels: 2, rate: 48000 }));
    assert_eq!(r.channel_map(), Ok(vec![1, 2]));
    assert_eq!(r.cvolume(), Ok(vec![0x8000, 0x10000]));
    let p = r.proplist().unwrap();
    assert_eq!(p.get("application.name"), Some("Плеєр"));
    assert_eq!(p.get("a"), Some(""));
    assert_eq!(p.get("missing"), None);
    assert_eq!(r.format_info(), Ok(fmt));
    assert!(r.eof());
}

#[test]
fn hostile_payloads_error_instead_of_panicking() {
    assert_eq!(TagReader::new(b"").u32(), Err(WireError::Truncated));
    assert_eq!(TagReader::new(b"L\0\0").u32(), Err(WireError::Truncated));
    assert_eq!(TagReader::new(b"tabc").string(), Err(WireError::Truncated));
    assert_eq!(TagReader::new(b"B\x05").u32(), Err(WireError::Tag(b'L', b'B')));
    assert!(TagReader::new(b"v\x40").cvolume().is_err());
    assert!(TagReader::new(b"x\xff\xff\xff\xff").arbitrary().is_err());
    // Declared property length differs from the arbitrary block.
    assert!(TagReader::new(b"Ptk\0L\0\0\0\x05x\0\0\0\x01aN").proplist().is_err());
    // Every prefix of a valid payload fails cleanly.
    let mut w = TagWriter::new();
    w.proplist(&Proplist::from_pairs(&[("k", "v")])).cvolume(&[1, 2]).string(Some("s"));
    let full = w.payload().to_vec();
    for n in 0..full.len() {
        let mut r = TagReader::new(&full[..n]);
        let ok = r.proplist().and_then(|_| r.cvolume()).and_then(|_| r.string());
        assert!(ok.is_err(), "prefix {n}");
    }
}

#[test]
fn frames_split_across_reads_and_glued_together() {
    let a = TagWriter::command(cmd::REPLY, 1).into_frame();
    let b = TagWriter::command(cmd::REPLY, 2).into_frame();
    let all = [a.clone(), b.clone()].concat();
    let mut fb = FrameBuf::new();
    for chunk in all.chunks(3) {
        fb.extend(chunk).unwrap();
    }
    let (ch, p1) = fb.next_packet().unwrap().unwrap();
    assert_eq!(ch, CONTROL_CHANNEL);
    assert_eq!(&p1, &a[HEADER_LEN..]);
    let (_, p2) = fb.next_packet().unwrap().unwrap();
    assert_eq!(&p2, &b[HEADER_LEN..]);
    assert_eq!(fb.next_packet(), Ok(None));
    let mut huge = FrameBuf::new();
    huge.extend(&[0x7F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    assert!(huge.next_packet().is_err());
}

#[test]
fn many_small_packets_are_linear_and_the_buffer_is_capped() {
    let one = TagWriter::command(cmd::REPLY, 1).into_frame();
    let n = 200_000;
    let burst = one.repeat(n);
    let mut fb = FrameBuf::new();
    let t = std::time::Instant::now();
    for chunk in burst.chunks(64 * 1024) {
        fb.extend(chunk).unwrap();
        while fb.next_packet().unwrap().is_some() {}
    }
    assert_eq!(fb.pending(), 0);
    // A shift per packet would move gigabytes here.
    assert!(t.elapsed() < std::time::Duration::from_secs(2), "{:?}", t.elapsed());

    // Never more than one largest frame is held.
    let mut fb = FrameBuf::new();
    let mut hdr = vec![0u8; HEADER_LEN];
    hdr[..4].copy_from_slice(&(MAX_PAYLOAD as u32).to_be_bytes());
    fb.extend(&hdr).unwrap();
    assert_eq!(fb.room(), MAX_PAYLOAD);
    fb.extend(&vec![0u8; MAX_PAYLOAD]).unwrap();
    assert!(fb.extend(&[0]).is_err(), "nothing past one frame");
    assert_eq!(fb.next_packet().unwrap().map(|(_, p)| p.len()), Some(MAX_PAYLOAD));
    assert_eq!(fb.room(), MAX_BUFFERED);
}

#[test]
fn event_facility_and_kind() {
    assert_eq!(Facility::from_event(0x10), Facility::Sink);
    assert_eq!(EventKind::from_event(0x10), EventKind::Change);
    assert_eq!(Facility::from_event(0x02), Facility::SinkInput);
    assert_eq!(EventKind::from_event(0x02), EventKind::New);
    assert_eq!(Facility::from_event(0x23), Facility::SourceOutput);
    assert_eq!(EventKind::from_event(0x23), EventKind::Remove);
    assert_eq!(Facility::from_event(0x17), Facility::Server);
    assert_eq!(Facility::from_event(0x09), Facility::Card);
}
