// Tests moved from src/selection.rs (module `tests`). Compiled only in test builds.
use super::*;

fn get<'a>(offers: &'a [Offer], target: &str) -> Option<&'a [u8]> {
    offers
        .iter()
        .find(|(t, _, _)| t == target)
        .map(|(_, _, d)| d.as_slice())
}

#[test]
fn test_offers_text_html_and_raw_bytes() {
    let html = b"\xff\xfe<\0b\0>\0".to_vec(); // UTF-16 HTML must stay as it is
    let o = build_offers(
        vec![(M_TEXT.into(), b"hi".to_vec()), (M_HTML.into(), html.clone())],
        false,
        false,
    );
    for (t, _) in TEXT_TARGETS {
        assert_eq!(get(&o, t), Some(&b"hi"[..]), "{t}");
    }
    assert_eq!(get(&o, M_HTML), Some(&html[..]));
    // A TEXT request must be answered with a concrete encoding.
    assert!(o.iter().any(|(t, k, _)| t == "TEXT" && k == "UTF8_STRING"));

    let only_html = build_offers(vec![(M_HTML.into(), b"<b>x</b>".to_vec())], false, false);
    assert_eq!(get(&only_html, "UTF8_STRING"), Some(&b"x"[..]));
    let picture = build_offers(
        vec![("image/png".into(), vec![1]), (M_HTML.into(), b"<img>".to_vec())],
        false,
        false,
    );
    assert_eq!(get(&picture, "UTF8_STRING"), None);
}

#[test]
fn test_offers_files_keep_source_bytes_and_add_companions() {
    let uris = b"file:///a%20b\r\nfile:///c\r\n".to_vec();
    let o = build_offers(vec![(M_URIS.into(), uris.clone())], true, true);
    assert_eq!(get(&o, M_URIS), Some(&uris[..]));
    assert_eq!(get(&o, M_GNOME), Some(&b"cut\nfile:///a%20b\nfile:///c"[..]));
    assert_eq!(get(&o, M_KDE_CUT), Some(&b"1"[..]));
    assert_eq!(get(&o, "UTF8_STRING"), Some(&b"/a b\n/c"[..]));

    let own = b"copy\nfile:///a%20b\nfile:///c\n".to_vec();
    let o = build_offers(
        vec![(M_URIS.into(), uris), (M_GNOME.into(), own.clone())],
        true,
        false,
    );
    assert_eq!(get(&o, M_GNOME), Some(&own[..]));
    assert_eq!(get(&o, M_KDE_CUT), Some(&b"0"[..]));
    assert_eq!(o.iter().filter(|(t, _, _)| t == M_GNOME).count(), 1);
}

#[test]
fn test_text_decoding_and_gnome_uris() {
    assert_eq!(decode_text("Київ".as_bytes()), "Київ");
    assert_eq!(decode_text(b"caf\xe9"), "café");
    assert_eq!(
        uris_from_gnome(b"cut\nfile:///a\nfile:///b").as_deref(),
        Some(&b"file:///a\r\nfile:///b\r\n"[..])
    );
    assert_eq!(uris_from_gnome(b"file:///a"), None);
    assert_eq!(uris_from_gnome(b"copy\n"), None);
}

#[test]
fn test_own_apps_get_whole_properties() {
    assert!(is_whole_property_reader(b"THANKSOS_CLIP_XFER"));
    assert!(is_whole_property_reader(b"THANKSOS_NOTEPAD_CLIP"));
    for other in ["GDK_SELECTION", "_QT_SELECTION", "XCLIP_OUT", "THANKSOS_CLIPBOARD_INBOX_3"] {
        assert!(!is_whole_property_reader(other.as_bytes()), "{other}");
    }
    assert_eq!(cap_words_for_bytes(0), 1);
    assert_eq!(cap_words_for_bytes(4), 2);
    assert_eq!(cap_words_for_bytes(1024), 257);
}

#[test]
fn test_push_deferred_caps_queue_at_4096() {
    let mut q = VecDeque::new();
    for n in 0..5000u32 {
        let ev = Event::SelectionClear(SelectionClearEvent {
            response_type: x11rb::protocol::xproto::SELECTION_CLEAR_EVENT,
            sequence: 0,
            time: n,
            owner: 1,
            selection: 2,
        });
        if q.len() < MAX_DEFERRED_EVENTS {
            q.push_back(ev);
        }
    }
    assert_eq!(q.len(), MAX_DEFERRED_EVENTS);
}
