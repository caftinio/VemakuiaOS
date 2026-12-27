// Tests moved from src/calendar.rs (module `tests`). Compiled only in test builds.
    use super::*;

    #[test]
    fn test_curl_config_quotes_the_url() {
        assert_eq!(
            curl_config_for_url("https://h.example/a?b=1&c=\"x\"\\y"),
            "url = \"https://h.example/a?b=1&c=\\\"x\\\"\\\\y\"\n"
        );
        assert_eq!(curl_config_for_url("http://a\nurl = \"b\""), "url = \"http://aurl = \\\"b\\\"\"\n");
    }

    #[test]
    fn test_fetch_keeps_the_secret_url_out_of_argv_and_still_downloads() {
        use std::net::TcpListener;
        if Command::new("curl").arg("--version").stdout(Stdio::null()).status().is_err() {
            return; // curl not installed: nothing to check
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req = [0u8; 2048];
            let n = sock.read(&mut req).unwrap_or(0);
            let body = "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n";
            let _ = write!(
                sock,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            String::from_utf8_lossy(&req[..n]).into_owned()
        });
        let url = format!("http://127.0.0.1:{port}/private/s3cr3t-token/basic.ics");
        let got = fetch_one_ics(&url).expect("loopback fetch");
        assert!(String::from_utf8_lossy(&got).starts_with("BEGIN:VCALENDAR"));
        let req = server.join().unwrap();
        assert!(req.starts_with("GET /private/s3cr3t-token/basic.ics "), "{req}");
    }

    #[test]
    fn test_clean_url_never_panics_on_multibyte_prefix() {
        // Byte 9 falls inside a multibyte char: used to panic on `url[..9]`.
        assert_eq!(clean_url("webcal:/\u{e9}x.example/a.ics"), None);
        assert_eq!(clean_url("\u{0436}\u{0436}\u{0436}\u{0436}\u{0436}"), None);
        assert_eq!(
            clean_url("WEBCAL://cal.example.org/basic.ics").as_deref(),
            Some("https://cal.example.org/basic.ics")
        );
        for raw in ["", "webcal://", "webcal:/", "\u{1f600}\u{1f600}\u{1f600}", "://", ":"] {
            let _ = clean_url(raw);
        }
    }

    #[test]
    fn test_name_field_types_ukrainian_with_the_shared_xkb_decoder() {
        // keycode 41 ('f'), us,ua: G1L1 G1L2 G2L1 G2L2 = f F U+0430 U+0410 (legacy Cyrillic keysyms).
        let km = CoreKeymap::from_parts(41, 4, vec![0x66, 0x46, 0x06c1, 0x06e1]);
        let l3 = xkb::DEFAULT_LEVEL3_MASK;
        assert_eq!(name_field_char(&km, l3, 41, 0, 0), Some('f'));
        assert_eq!(name_field_char(&km, l3, 41, 1, 0), Some('F'));
        assert_eq!(name_field_char(&km, l3, 41, 0, 1), Some('\u{0430}'));
        assert_eq!(name_field_char(&km, l3, 41, 1, 1), Some('\u{0410}'));
        // Stale group bits in the event state are replaced by the live group.
        assert_eq!(name_field_char(&km, l3, 41, 1 << 13, 0), Some('f'));
        // Unknown keycodes and empty maps never panic.
        assert_eq!(name_field_char(&km, l3, 8, 0, 0), None);
        assert_eq!(name_field_char(&km, l3, 255, 0, 3), None);
        assert_eq!(name_field_char(&CoreKeymap::default(), l3, 41, 0, 0), None);
    }

    #[test]
    fn test_sha256_matches_standard_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_parse_ics_allday_timed_utc_folded_and_cancelled() {
        let sample = "\
BEGIN:VCALENDAR\r\n\
X-WR-CALNAME:My Team\\, Core\r\n\
BEGIN:VEVENT\r\n\
UID:allday-1\r\n\
DTSTART;VALUE=DATE:20261202\r\n\
DTEND;VALUE=DATE:20261203\r\n\
SUMMARY:Release Day\\; V1\r\n\
LOCATION:HQ\\, Room 4\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:timed-1\r\n\
DTSTART:20261202T143000\r\n\
DURATION:PT1H30M\r\n\
SUMMARY:Design Review \r\n\x20with Engineering\r\n\
BEGIN:VALARM\r\n\
SUMMARY:Alarm should be ignored\r\n\
DURATION:PT15M\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:utc-1\r\n\
DTSTART:20261202T120000Z\r\n\
DTEND:20261202T130000Z\r\n\
SUMMARY:UTC Sync\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:cancelled-1\r\n\
DTSTART:20261202T090000\r\n\
DTEND:20261202T100000\r\n\
SUMMARY:Cancelled Meeting\r\n\
STATUS:CANCELLED\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let events = parse_ics(sample);
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].cal, "My Team, Core");
        assert!(events[0].all_day);
        assert_eq!(events[0].summary, "Release Day; V1");
        assert_eq!(events[0].location, "HQ, Room 4");

        // Folded summary line unfolded cleanly & VALARM did not clobber SUMMARY/DURATION
        assert_eq!(events[1].summary, "Design Review with Engineering");
        assert_eq!(events[1].end, NaiveDateTime::new(2026, 12, 2, 16, 0, 0));

        // UTC event parsed as UTC and converted to local time on expansion
        assert!(events[2].is_utc);
        let expected_utc_local = utc_to_local(NaiveDateTime::new(2026, 12, 2, 12, 0, 0));

        let month = expand_month(&events, 2026, 12);
        let dec2 = month.get(&(2026, 12, 2)).expect("expected Dec 2 occurrences");
        // Cancelled event must be excluded; all-day + timed + utc = 3 events
        assert!(!dec2.iter().any(|o| o.title == "Cancelled Meeting"));
        assert!(dec2[0].all_day);
        assert_eq!(dec2[0].title, "Release Day; V1");
        assert!(dec2.iter().any(|o| o.title == "Design Review with Engineering"));
        let utc_occ = month
            .get(&expected_utc_local.ymd())
            .and_then(|v| v.iter().find(|o| o.title == "UTC Sync"))
            .expect("UTC event must appear on its local date");
        assert_eq!(utc_occ.start, expected_utc_local);
        // All-day event ending 2026-12-03 midnight must NOT spill onto Dec 3
        assert!(
            month
                .get(&(2026, 12, 3))
                .is_none_or(|v| !v.iter().any(|o| o.title == "Release Day; V1"))
        );
    }

    #[test]
    fn test_parse_ics_rrule_weekly_and_exdate() {
        let sample = "\
BEGIN:VCALENDAR\n\
BEGIN:VEVENT\n\
UID:weekly-standup\n\
DTSTART:20261201T100000\n\
DTEND:20261201T103000\n\
SUMMARY:Standup\n\
RRULE:FREQ=WEEKLY;BYDAY=TU,TH;COUNT=6\n\
EXDATE:20261208T100000\n\
END:VEVENT\n\
END:VCALENDAR\n";

        let events = parse_ics(sample);
        assert_eq!(events.len(), 1);
        let month = expand_month(&events, 2026, 12);
        // Dec 1 2026 is Tuesday: TU/TH occurrences with COUNT=6 are Dec 1, 3, 8, 10, 15, 17.
        // Dec 8 is excluded by EXDATE -> 5 occurrences remain.
        for day in [1, 3, 10, 15, 17] {
            assert!(
                month
                    .get(&(2026, 12, day))
                    .is_some_and(|v| v.iter().any(|o| o.title == "Standup")),
                "expected Standup on 2026-12-{day:02}"
            );
        }
        assert!(
            !month
                .get(&(2026, 12, 8))
                .is_some_and(|v| v.iter().any(|o| o.title == "Standup")),
            "EXDATE 2026-12-08 must be excluded"
        );
        assert!(!month.contains_key(&(2026, 12, 22)));
    }

    #[test]
    fn test_calendars_json_roundtrip_and_0600_permissions() {
        let dir = env::temp_dir().join(format!("thanksos-cal-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("calendars.json");

        let feeds = vec![
            CalendarFeed {
                name: "Work".to_string(),
                url: "https://example.invalid/ical/secret1/basic.ics".to_string(),
                color: "#e8a33d".to_string(),
            },
            CalendarFeed {
                name: "Personal".to_string(),
                url: "webcal://example.invalid/ical/secret2/basic.ics".to_string(),
                color: "#6cc24a".to_string(),
            },
        ];

        write_feeds_to(&path, &feeds).expect("write calendars.json");
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "calendars.json must be chmod 0600");

        // Verify Python cal.py compatibility: top-level "feeds" is an array of URL strings
        let raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let arr = raw.get("feeds").and_then(|v| v.as_array()).unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(
            arr[0].as_str(),
            Some("https://example.invalid/ical/secret1/basic.ics")
        );
        assert_eq!(
            arr[1].as_str(),
            Some("https://example.invalid/ical/secret2/basic.ics")
        );

        let loaded = read_feeds_from(&path);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, "Work");
        assert_eq!(loaded[0].color, "#e8a33d");
        assert_eq!(loaded[1].name, "Personal");
        assert_eq!(loaded[1].color, "#6cc24a");
        assert_eq!(
            loaded[1].url,
            "https://example.invalid/ical/secret2/basic.ics"
        );

        // Also verify rich object schema {"feeds": [{"name", "url", "color"}]} loads cleanly
        fs::write(
            &path,
            r##"{"feeds":[{"name":"Team","url":"https://example.invalid/team.ics","color":"#4ac2b8"}]}"##,
        )
        .unwrap();
        let rich = read_feeds_from(&path);
        assert_eq!(rich.len(), 1);
        assert_eq!(rich[0].name, "Team");
        assert_eq!(rich[0].color, "#4ac2b8");

        let _ = fs::remove_dir_all(&dir);
    }
