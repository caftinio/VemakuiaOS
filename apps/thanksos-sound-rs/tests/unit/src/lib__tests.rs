// Tests moved from src/lib.rs (module `tests`). Compiled only in test builds.
use super::*;

static LOCALE_LOCK: Mutex<()> = Mutex::new(());

struct LocaleReset(String);
impl Drop for LocaleReset {
    fn drop(&mut self) {
        let _ = i18n::set_active_locale(&self.0);
    }
}

#[test]
fn test_format_text_classic_wording() {
    assert_eq!(
        pa::format_text("s32le 2ch 48000Hz"),
        "2 channel, 32 bit, 48000 Hz (Studio Quality)"
    );
    assert_eq!(
        pa::format_text("s16le 2ch 48000Hz"),
        "2 channel, 16 bit, 48000 Hz (DVD Quality)"
    );
    assert_eq!(
        pa::format_text("s16le 2ch 44100Hz"),
        "2 channel, 16 bit, 44100 Hz (CD Quality)"
    );
    assert_eq!(
        pa::format_text("float32le 2ch 48000Hz"),
        "2 channel, 32 bit, 48000 Hz (Studio Quality)"
    );
}

#[test]
fn test_peak_s16le_and_concerns() {
    let samples: Vec<u8> = [0i16, 16384, -32767, 100]
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    assert!((pa::peak_s16le(&samples) - 1.0).abs() < 1e-4);
    assert!(pa::concerns("Event 'change' on sink #57"));
    assert!(pa::concerns("Event 'change' on server #0"));
    assert!(!pa::concerns("Event 'new' on client #12"));
}

#[test]
fn test_canonical_events_and_schemes() {
    assert_eq!(sounds::canonical_event("Device Connect"), "device-added");
    assert_eq!(sounds::canonical_event("empty_trash"), "trash-empty");
    assert_eq!(sounds::canonical_event("Default Beep"), "bell");
    assert_eq!(sounds::parse_scheme("THANKSOS Default").unwrap(), "thanksos-default");
    assert_eq!(sounds::parse_scheme("No Sounds").unwrap(), "none");
    assert_eq!(sounds::parse_scheme("custom").unwrap(), "custom");
}

#[test]
fn test_module_loopback_tag_guard() {
    let ours = pa::ModuleInfo {
        index: 10,
        name: "module-loopback".to_string(),
        argument: "source=mic1 sink_input_properties=thanksos-sound.listen=mic1".to_string(),
    };
    let foreign = pa::ModuleInfo {
        index: 11,
        name: "module-loopback".to_string(),
        argument: "source=mic1 sink=other".to_string(),
    };
    assert!(pa::is_ours(&ours));
    assert!(!pa::is_ours(&foreign));
    assert_eq!(pa::arg_value(&ours.argument, "source").as_deref(), Some("mic1"));
}

#[test]
fn test_slider_value_mapping() {
    let r = HitRect::new(100, 50, 200, 48);
    assert_eq!(slider_value_from_x(r, 100, 2.0), 0);
    assert_eq!(slider_value_from_x(r, 300, 2.0), 100);
    let mid = slider_value_from_x(r, 200, 2.0);
    assert!((mid - 50).abs() <= 1);
}

#[test]
fn test_main_tab_aliases_and_sink_input() {
    assert_eq!(MainTab::from_str_opt("playback"), Some(MainTab::Playback));
    assert_eq!(MainTab::from_str_opt("output"), Some(MainTab::Playback));
    assert_eq!(MainTab::from_str_opt("recording"), Some(MainTab::Recording));
    assert_eq!(MainTab::from_str_opt("input"), Some(MainTab::Recording));
    assert_eq!(MainTab::from_str_opt("mixer"), Some(MainTab::Mixer));
    assert_eq!(MainTab::from_str_opt("profiles"), Some(MainTab::Profiles));
    assert_eq!(MainTab::from_str_opt("sounds"), Some(MainTab::Sounds));
    assert_eq!(MainTab::from_str_opt("communications"), Some(MainTab::Communications));
    assert!(pa::concerns("Event 'change' on sink-input #42"));
    let si = pa::SinkInput {
        index: 7,
        sink_index: Some(58),
        app_name: "Media Player".to_string(),
        media_name: "Track 1".to_string(),
        binary: "player".to_string(),
        route_key: "player".to_string(),
        mute: false,
        corked: false,
        channels: vec![("front-left".to_string(), 75), ("front-right".to_string(), 80)],
    };
    assert_eq!(si.volume(), 80);
    assert_eq!(si.display_title(), "Media Player");
}

/// Two sound cards: an HDMI monitor whose card is switched Off, and a USB speaker set.
fn qa_snapshot() -> Snapshot {
    let cards = json!([
        {
            "index": 48, "name": "alsa_card.hdmi",
            "properties": {"device.description": "GPU HDMI Controller"},
            "active_profile": "off",
            "profiles": {
                "off": {"description": "Off", "sinks": 0, "sources": 0, "priority": 0, "available": true},
                "output:hdmi-stereo": {"description": "Digital Stereo (HDMI) Output", "sinks": 1, "sources": 0, "priority": 5900, "available": true}
            },
            "ports": {
                "hdmi-output-1": {"description": "HDMI / DisplayPort 2", "type": "HDMI", "availability": "not available", "properties": {}},
                "hdmi-output-0": {"description": "HDMI / DisplayPort", "type": "HDMI", "availability": "available",
                                  "properties": {"device.product.name": "QA-MONITOR"}}
            }
        },
        {
            "index": 49, "name": "alsa_card.usb",
            "properties": {"device.description": "USB Audio Device"},
            "active_profile": "output:analog-stereo",
            "profiles": {
                "off": {"description": "Off", "sinks": 0, "sources": 0, "priority": 0, "available": true},
                "output:analog-stereo": {"description": "Analog Stereo Output", "sinks": 1, "sources": 0, "priority": 6500, "available": true},
                "input:mono": {"description": "Mono Input", "sinks": 0, "sources": 1, "priority": 1, "available": true}
            },
            "ports": {
                "analog-output-speaker": {"description": "Speakers", "type": "Speaker", "availability": "availability unknown", "properties": {}},
                "analog-input-mic": {"description": "Microphone", "type": "Mic", "availability": "availability unknown", "properties": {}}
            }
        }
    ]);
    let sinks = json!([{
        "index": 58, "state": "SUSPENDED", "name": "alsa_output.usb.speakers",
        "description": "USB Audio Device Analog Stereo", "sample_specification": "s16le 2ch 48000Hz",
        "mute": false,
        "volume": {"front-left": {"value": 19661, "value_percent": "30%"}, "front-right": {"value": 19661, "value_percent": "30%"}},
        "properties": {"device.id": "49", "device.name": "alsa_card.usb", "node.nick": "USB Audio Device"},
        "ports": [{"name": "analog-output-speaker", "description": "Speakers", "type": "Speaker", "availability": "availability unknown"}],
        "active_port": "analog-output-speaker", "monitor_source": "alsa_output.usb.speakers.monitor"
    }]);
    let info = json!({"server_name": "QA Server", "default_sink_name": "alsa_output.usb.speakers",
                      "default_source_name": "", "default_sample_specification": "float32le 2ch 48000Hz"});
    pa::snapshot_from(Ok(info), Ok(cards), Ok(sinks), Ok(json!([])), Ok(String::new()), Ok(json!([])))
        .expect("snapshot")
}

#[test]
fn test_disabled_card_row_is_named_after_its_own_jack() {
    let sn = qa_snapshot();
    let dis: Vec<&pa::Device> = sn.playback.iter().filter(|d| d.disabled).collect();
    assert_eq!(dis.len(), 1, "the Off HDMI card gets one disabled playback row");
    let d = dis[0];
    // Not the generic "Speakers" (which the live USB row is also called).
    assert_eq!(d.title(&sn.cards), "QA-MONITOR");
    assert_eq!(d.icon(), "hdmi");
    assert_eq!(d.ports.len(), 1);
    assert_eq!(d.ports[0].name, "hdmi-output-0", "an available jack is preferred");
    // The disabled row never exposes a port to switch to or report as active.
    assert!(d.active_port.is_empty());
    assert!(d.port(None).is_none());
    // The USB card can record too: its disabled input row is named after its mic jack.
    let rec: Vec<&pa::Device> = sn.recording.iter().filter(|d| d.disabled).collect();
    assert_eq!(rec.len(), 1);
    assert_eq!(rec[0].title(&sn.cards), "Microphone");
    assert_eq!(rec[0].icon(), "mic");
    // A card without any recognisable jack keeps the generic name.
    let mut bare = sn.cards["alsa_card.hdmi"].clone();
    bare.ports.clear();
    assert!(pa::card_port_for(&bare, Direction::Playback).is_none());
}

#[test]
fn test_disabled_row_has_exactly_one_enable_button() {
    let _lg = LOCALE_LOCK.lock().unwrap();
    let _lr = LocaleReset(i18n::active_locale());
    let _ = i18n::set_active_locale("en");
    let sn = qa_snapshot();
    let Some(mut text) = TextEngine::new(None) else {
        return; // no font stack on this machine
    };
    let mut icons = SoundIconCache::new();
    let pal = Palette::for_mode(false, "#000000");
    let mut surf = ShmSurface::new_offscreen(1520, 1120);
    let state = MainViewState::default();
    let settings = SoundSettings::default();
    let model = SchemeModel { scheme: "none".into(), enabled: true, events: Vec::new(), test_signal: None };
    let layout = render_main_dialog(&mut surf, &mut text, &mut icons, &state, Some(&sn), &settings, &model, false, &pal, 2.0);
    let shown = shown_devices(&sn, Direction::Playback, &settings);
    let row = shown.iter().position(|d| d.disabled).expect("disabled row shown");
    let enables = layout
        .hits
        .iter()
        .filter(|(_, h)| *h == MainHit::CardToggleEnable(Direction::Playback, row))
        .count();
    assert_eq!(enables, 1, "one Enable button (two used to hover and press as one)");
    assert!(
        !layout.hits.iter().any(|(_, h)| *h == MainHit::CardSetDefault(Direction::Playback, row)),
        "a disabled device cannot be made the default"
    );
}

#[test]
fn test_properties_enter_is_ok_and_esc_is_cancel() {
    assert_eq!(props_dialog_key(XK_RETURN, false), PropsKey::Ok);
    assert_eq!(props_dialog_key(XK_KP_ENTER, false), PropsKey::Ok);
    assert_eq!(props_dialog_key(XK_ESCAPE, false), PropsKey::Cancel);
    assert_eq!(props_dialog_key(XK_ESCAPE, true), PropsKey::Cancel);
    // While the level box is edited, Enter only commits the typed level.
    assert_eq!(props_dialog_key(XK_RETURN, true), PropsKey::Other);
    assert_eq!(props_dialog_key(XK_SPACE, false), PropsKey::Other);
}

#[test]
fn test_event_set_to_none_stays_listed() {
    let dir = env::temp_dir().join(format!("thanksos-sound-qa-theme-{}", std::process::id()));
    let theme = dir.join("qa-only-theme");
    fs::create_dir_all(theme.join("stereo")).unwrap();
    fs::write(theme.join("index.theme"), "[Sound Theme]\nName=QA Only\nDirectories=stereo\n").unwrap();
    fs::write(theme.join("stereo/alarm-clock-elapsed.oga"), b"x").unwrap();
    fs::write(theme.join("stereo/bell.oga"), b"x").unwrap();
    env::set_var("THANKSOS_SOUND_DATA_DIR", &dir);

    let mut st = SoundSettings { sound_scheme: "qa-only-theme".into(), ..SoundSettings::default() };
    let before = sounds::read_scheme(&st);
    let alarm = |m: &SchemeModel| m.events.iter().find(|e| e.id == "alarm-clock-elapsed").cloned();
    assert!(alarm(&before).and_then(|e| e.path).is_some(), "theme-only event listed with its file");

    // What "(None)" does: switch to custom on top of the theme, override with "".
    st.sound_base = "qa-only-theme".into();
    st.sound_scheme = "custom".into();
    st.sound_overrides.insert("alarm-clock-elapsed".into(), String::new());
    let after = sounds::read_scheme(&st);
    env::remove_var("THANKSOS_SOUND_DATA_DIR");
    let _ = fs::remove_dir_all(&dir);

    let a = alarm(&after).expect("a cleared event must stay in the list");
    assert!(a.path.is_none(), "it reads (None)");
    assert_eq!(before.events.len(), after.events.len(), "rows keep their positions");
}

// ---- Wave 2 Diamond: idle CPU, chaos / malformed input ----

#[test]
fn test_idle_loop_blocks_forever_without_timers() {
    // No players, no timers: poll(-1), zero idle wakeups.
    assert_eq!(idle_poll_timeout(true), -1);
    // Running players need a periodic reap check.
    assert_eq!(idle_poll_timeout(false), 250);
    // A timer deadline turns "forever" into that deadline, and the shorter one wins.
    assert_eq!(merge_timeout(-1, 40), 40);
    assert_eq!(merge_timeout(250, 40), 40);
    assert_eq!(merge_timeout(30, 40), 30);
}

#[test]
fn test_peak_s16le_odd_and_empty_inputs() {
    assert_eq!(pa::peak_s16le(&[]), 0.0);
    // A trailing half sample is ignored, never read out of bounds.
    assert_eq!(pa::peak_s16le(&[0xff]), 0.0);
    let v = pa::peak_s16le(&[0x00, 0x80, 0x01]); // i16::MIN + stray byte
    assert!((v - 1.0).abs() < 1e-4, "i16::MIN clamps to full scale, got {v}");
}

#[test]
fn test_snapshot_from_garbage_never_panics() {
    let garbage = [
        json!(null),
        json!("text"),
        json!(42),
        json!([null, 1, "x", [], {}]),
        json!([{"name": 5, "index": "x", "volume": "loud", "ports": "none", "properties": []}]),
        json!({"unexpected": true}),
    ];
    for g in &garbage {
        let r = pa::snapshot_from(
            Ok(json!({"server_name": "qa", "default_sink_name": 7})),
            Ok(g.clone()),
            Ok(g.clone()),
            Ok(g.clone()),
            Ok("garbage\tline\n\t\t\nnot-a-number\tmodule-x\n".to_string()),
            Ok(g.clone()),
        );
        if let Ok(sn) = r {
            // Whatever survived parsing must still be usable by the UI helpers.
            for d in sn.playback.iter().chain(sn.recording.iter()) {
                let _ = d.title(&sn.cards);
                let _ = d.icon();
                let _ = d.volume();
            }
        }
    }
    // A dead server is an error, not a panic.
    assert!(pa::snapshot_from(
        Err("connection refused".into()),
        Ok(json!([])),
        Ok(json!([])),
        Ok(json!([])),
        Ok(String::new()),
        Ok(json!([])),
    )
    .is_err());
    assert!(pa::snapshot_from(
        Ok(json!("not an object")),
        Ok(json!([])),
        Ok(json!([])),
        Ok(json!([])),
        Ok(String::new()),
        Ok(json!([])),
    )
    .is_err());
}

#[test]
fn test_pactl_text_parsers_on_malformed_input() {
    assert!(pa::modules_short("").is_empty());
    assert!(pa::modules_short("\t\t\n\n").is_empty());
    let m = pa::modules_short("12\tmodule-loopback\n-x\tbad\n7\tmodule-null-sink\targ=\"ü ü\"");
    assert_eq!(m.len(), 2);
    assert_eq!(m[1].argument, "arg=\"ü ü\"");
    // Unterminated quotes / trailing escapes keep what was read.
    assert_eq!(pa::split_shell_words("a 'b c"), vec!["a", "b c"]);
    assert_eq!(pa::split_shell_words("x\\"), vec!["x"]);
    assert!(pa::split_shell_words("   ").is_empty());
    assert_eq!(pa::arg_value("source='a b' sink=c", "source").as_deref(), Some("a b"));
    assert_eq!(pa::arg_value("", "sink"), None);
    // Odd sample specs fall back to the raw text, never panic.
    assert_eq!(pa::format_text(""), "unknown");
    assert_eq!(pa::format_text("s Hz ch"), "s Hz ch");
    assert_eq!(pa::format_text("s99999999999le 2ch 0Hz"), "s99999999999le 2ch 0Hz");
    // Out-of-range raw volumes saturate instead of overflowing.
    let _ = pa::percent(i64::MAX);
    let _ = pa::percent(i64::MIN);
    let vols = pa::channel_volumes(Some(&json!({"front-left": {"value": "x"}, "front-right": 7})));
    assert_eq!(vols.len(), 2);
    assert!(vols.iter().all(|(_, v)| *v == 0));
}

#[test]
fn test_settings_from_hostile_config_values() {
    let raw = json!({
        "theme": "neon",
        "show_disabled": "yes",
        "enable_event_sounds": null,
        "sound_scheme": "",
        "sound_overrides": {"bell": 5, "alarm": "/tmp/a.oga"}
    });
    let st = sounds::settings_from_map(raw.as_object().unwrap());
    let d = SoundSettings::default();
    assert_eq!(st.theme, d.theme, "unknown theme falls back");
    assert_eq!(st.show_disabled, d.show_disabled);
    assert_eq!(st.enable_event_sounds, d.enable_event_sounds);
    assert_eq!(st.sound_scheme, d.sound_scheme);
    assert_eq!(st.sound_overrides.len(), 1, "non-string overrides are dropped");
}

#[test]
fn test_scheme_names_cannot_escape_the_data_dir() {
    for bad in ["..", ".", "../x", "a/b", "a\\b", "x\0y", "", "  "] {
        assert!(sounds::parse_scheme(bad).is_err(), "{bad:?} must be refused");
    }
    assert!(sounds::find_theme("..").is_none());
    assert!(sounds::find_theme(".").is_none());
}

#[test]
fn test_sound_cards_corner_style_and_footer_actions() {
    let _lg = LOCALE_LOCK.lock().unwrap();
    let _lr = LocaleReset(i18n::active_locale());
    let _ = i18n::set_active_locale("en");
    let sn = qa_snapshot();
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = SoundIconCache::new();
    let settings = SoundSettings::default();
    let model = SchemeModel {
        scheme: "none".into(),
        enabled: true,
        events: Vec::new(),
        test_signal: None,
    };
    let state = MainViewState {
        selected_playback: sn.playback.iter().find(|d| d.default).map(pa::Device::key),
        ..Default::default()
    };

    for light in [false, true] {
        for style in [UiStyle::Classic, UiStyle::Modern] {
            let pal = Palette::for_mode_style(light, "#000000", style);
            let mut surf = ShmSurface::new_offscreen(1520, 1120);
            let layout = render_main_dialog(
                &mut surf,
                &mut text,
                &mut icons,
                &state,
                Some(&sn),
                &settings,
                &model,
                false,
                &pal,
                2.0,
            );
            // Top-left pixel of first device card (x=32, y=208 at 200% scale):
            // Classic has sharp 0px corner (card color / border), Modern cuts corner cleanly to canvas.
            let px = |x: i32, y: i32| {
                let i = ((y as usize) * 1520 + (x as usize)) * 4;
                let p = surf.pixels();
                (p[i + 2], p[i + 1], p[i])
            };
            let card_rect = layout
                .hits
                .iter()
                .find_map(|(r, h)| matches!(h, MainHit::DeviceCard(Direction::Playback, 0)).then_some(*r))
                .expect("card 0 hit rect");
            let tl = px(card_rect.x, card_rect.y);
            if style == UiStyle::Classic {
                assert_ne!(tl, pal.canvas, "Classic 0px corner must be sharp border/card, not canvas");
            } else {
                assert_eq!(tl, pal.canvas, "Modern corner (0,0) must blend cleanly to canvas");
            }
            assert!(
                layout.hits.iter().any(|(_, h)| *h == MainHit::FooterProperties),
                "FooterProperties hit missing"
            );
            assert!(
                layout.hits.iter().any(|(_, h)| *h == MainHit::FooterConfigure),
                "FooterConfigure hit missing"
            );
            assert!(
                layout.hits.iter().any(|(_, h)| *h == MainHit::CloseBtn),
                "CloseBtn hit missing"
            );
            assert_eq!(
                layout.hits.iter().filter(|(_, h)| matches!(h, MainHit::Tab(_))).count(),
                5
            );
        }
    }
}

/// String literals passed to `call(` in `src`, unescaped (`\n`, `\"`, `\\`, `\u{..}`).
/// With `pairs`, the first two literals of each call.
fn literal_args(src: &str, call: &str, pairs: bool) -> Vec<(String, Option<String>)> {
    fn lit(rest: &str) -> Option<(String, &str)> {
        let rest = rest.trim_start().strip_prefix('"')?;
        let mut out = String::new();
        let mut it = rest.char_indices();
        while let Some((i, c)) = it.next() {
            match c {
                '"' => return Some((out, &rest[i + 1..])),
                '\\' => match it.next()?.1 {
                    'n' => out.push('\n'),
                    'u' => {
                        let tail = &rest[i + 2..];
                        let end = tail.find('}')?;
                        out.push(char::from_u32(u32::from_str_radix(&tail[1..end], 16).ok()?)?);
                        for _ in 0..=end {
                            it.next();
                        }
                    }
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        None
    }
    let mut found = Vec::new();
    for (pos, _) in src.match_indices(call) {
        let before = src[..pos].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some((a, rest)) = lit(&src[pos + call.len()..]) else { continue };
        let b = if pairs { rest.trim_start().strip_prefix(',').and_then(lit).map(|(b, _)| b) } else { None };
        found.push((a, b));
    }
    found
}

const RUSSIAN_ONLY: [char; 8] = ['\u{44b}', '\u{44d}', '\u{451}', '\u{44a}', '\u{42b}', '\u{42d}', '\u{401}', '\u{42a}'];
const SOURCES: [(&str, &str); 6] = [
    ("lib.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))),
    ("ui.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui.rs"))),
    ("micfx.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/micfx.rs"))),
    ("routing.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/routing.rs"))),
    ("pa.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pa.rs"))),
    ("sounds.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/sounds.rs"))),
];

#[ignore = "locale pack cut"]
#[test]
fn test_every_ui_literal_has_ukrainian() {
    let _lg = LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _lr = LocaleReset(i18n::active_locale());
    i18n::set_active_locale("uk").unwrap();
    // Key names, the same in every language.
    let same = ["1 \u{2013} 5 / Ctrl+Tab", "F1 / Esc"];
    let mut checked = 0;
    for (file, src) in SOURCES {
        // Only the program's own text, not the tests.
        let src = src.split("\n#[cfg(test)]\n#[path = ").next().unwrap_or(src);
        for (en, _) in literal_args(src, "tr_sound(", false) {
            checked += 1;
            if !same.contains(&en.as_str()) {
                assert_ne!(tr_sound(&en), en.as_str(), "{file}: tr_sound({en:?}) has no Ukrainian");
            }
        }
        for (en, _) in literal_args(src, "i18n::tr(", false) {
            checked += 1;
            assert_ne!(i18n::tr_dyn_locale("uk", &en), en.as_str(), "{file}: tr({en:?}) has no Ukrainian");
        }
        for (en, uk) in literal_args(src, "tr_tpl(", true) {
            checked += 1;
            let uk = uk.unwrap_or_else(|| panic!("{file}: tr_tpl({en:?}) without a Ukrainian text"));
            assert!(uk.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c)), "{file}: {en:?} -> {uk:?}");
            // Placeholders stay identical.
            for ph in ["{0}", "{1}", "{2}"] {
                assert_eq!(en.contains(ph), uk.contains(ph), "{file}: {en:?} -> {uk:?}");
            }
        }
    }
    assert!(checked > 100, "the scan found only {checked} literals");
    for m in [crate::micfx::Mode::Gate, crate::micfx::Mode::Suppression] {
        assert_eq!(tr_sound(m.device_description()), m.device_label("uk"));
    }
    assert_eq!(crate::ui::tr_err_detail("pactl is not installed"), "pactl не встановлено");
    assert_eq!(
        crate::ui::tr_err_detail("the sound server does not answer (Connection refused)"),
        "звуковий сервер не відповідає (Connection refused)"
    );
    assert_eq!(
        tr_action_err("change volume", "no such stream"),
        "Не вдалося змінити гучність: такого потоку немає"
    );
}

#[test]
fn test_no_russian_letters_anywhere_in_the_sources() {
    for (file, src) in SOURCES {
        for (n, line) in src.lines().enumerate() {
            assert!(!line.chars().any(|c| RUSSIAN_ONLY.contains(&c)), "{file}:{}: {line}", n + 1);
        }
    }
}

#[ignore = "locale pack cut"]
#[test]
fn test_i18n_ukrainian_render_all_tabs_and_props() {
    let _lg = LOCALE_LOCK.lock().unwrap();
    let _lr = LocaleReset(i18n::active_locale());
    i18n::set_active_locale("uk").unwrap();

    assert_eq!(tr_sound("Sound — Audio Center"), "Звук — Аудіоцентр");
    assert_eq!(tr_props_title("Speakers"), "Динаміки — Властивості");

    let sn = qa_snapshot();
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = SoundIconCache::new();
    let settings = SoundSettings::default();
    let model = sounds::read_scheme(&settings);
    let pal = Palette::for_mode_style(false, "#000000", UiStyle::Modern);
    let mut surf = ShmSurface::new_offscreen(1520, 1120);

    for tab in [
        MainTab::Playback,
        MainTab::Recording,
        MainTab::Mixer,
        MainTab::Profiles,
        MainTab::Sounds,
        MainTab::Communications,
    ] {
        let state = MainViewState {
            tab,
            ..Default::default()
        };
        let layout = render_main_dialog(
            &mut surf,
            &mut text,
            &mut icons,
            &state,
            Some(&sn),
            &settings,
            &model,
            true,
            &pal,
            2.0,
        );
        assert_eq!(
            layout.hits.iter().filter(|(_, h)| matches!(h, MainHit::Tab(_))).count(),
            5
        );
        assert!(layout.hits.iter().any(|(_, h)| *h == MainHit::CloseBtn));
        assert!(layout.hits.iter().any(|(_, h)| *h == MainHit::RefreshBtn));
    }

    let about_state = MainViewState {
        show_about: true,
        ..Default::default()
    };
    let al = render_main_dialog(
        &mut surf,
        &mut text,
        &mut icons,
        &about_state,
        Some(&sn),
        &settings,
        &model,
        true,
        &pal,
        2.0,
    );
    assert!(al.hits.iter().any(|(_, h)| *h == MainHit::AboutOk));

    let dev = sn.playback.first().expect("playback dev");
    let mut psurf = ShmSurface::new_offscreen(1000, 1000);
    for ptab in [PropsTab::General, PropsTab::Levels, PropsTab::Advanced, PropsTab::Listen] {
        let mut ps = PropsState::from_device(dev, &sn);
        ps.tab = ptab;
        ps.balance_open = ptab == PropsTab::Levels;
        let pl = render_props_dialog(
            &mut psurf,
            &mut text,
            &mut icons,
            &ps,
            Some(dev),
            Some(&sn),
            true,
            &pal,
            2.0,
        );
        assert!(pl.hits.iter().any(|(_, h)| *h == PropsHit::OkBtn));
        assert!(pl.hits.iter().any(|(_, h)| *h == PropsHit::CancelBtn));
        assert!(pl.hits.iter().any(|(_, h)| *h == PropsHit::ApplyBtn));
    }
}

#[test]
fn test_unix_socket_enforces_0600_refuses_symlink_and_checks_peercred() {
    let dir = env::temp_dir().join(format!("thanksos-sound-sock-sec-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let sock = dir.join("sound.sock");
    let l = bind_private_unix_listener(&sock).expect("bind");
    let mode = fs::symlink_metadata(&sock).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let client = UnixStream::connect(&sock).unwrap();
    let (server_stream, _) = l.accept().unwrap();
    assert!(ipc_peer_uid_ok(&server_stream));
    drop(client);
    drop(server_stream);
    drop(l);
    let _ = fs::remove_file(&sock);

    let decoy = dir.join("decoy");
    fs::write(&decoy, "x").unwrap();
    std::os::unix::fs::symlink(&decoy, &sock).unwrap();
    assert!(bind_private_unix_listener(&sock).is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scale_change_renders_crisp_and_preserves_tab_state() {
    use thanksos_common_rs::monitor_scale::{WindowScale, WindowScaleValue};
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = SoundIconCache::new();
    let pal = Palette::for_mode_style(true, "#000000", UiStyle::Modern);
    let settings = SoundSettings::default();
    let scheme = sounds::read_scheme(&settings);
    let mut state = MainViewState {
        tab: MainTab::Recording,
        ..Default::default()
    };
    let mut ws = WindowScale::detached(1, 2.0);
    for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
        let ch = ws
            .apply(WindowScaleValue { pct, gen: 1, monitor: 1 })
            .expect("scale change");
        assert!((ch.new - want).abs() < 1e-4);
        icons.clear();
        let w = ((MAIN_DEFAULT_W as f32) * ch.new).round() as u32;
        let h = ((MAIN_DEFAULT_H as f32) * ch.new).round() as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        let lay = render_main_dialog(
            &mut surf,
            &mut text,
            &mut icons,
            &state,
            None,
            &settings,
            &scheme,
            true,
            &pal,
            ch.new,
        );
        assert!(surf.pixels().iter().any(|&b| b != 0));
        assert!(!lay.hits.is_empty());
        assert_eq!(state.tab, MainTab::Recording);
    }
    state.tab = MainTab::Playback;
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(code.contains("WindowScale::attach(&conn, root, main_win, scale)"));
    assert!(code.contains("self.main_win_scale.on_event(&self.conn, &ev)"));
}
