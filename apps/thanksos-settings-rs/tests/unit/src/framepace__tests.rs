// Tests moved from src/framepace.rs (module `tests`). Compiled only in test builds.
use super::*;

const SAMPLE: &str = "# my notes\nfps_limit=0\nmode=late\nvsync = off  # tearing\ncushion_us=500\n\
                      exclude=browser,player\n#fps_limit=99\nspin_us=500";

fn state(hz: i64, text: &str) -> State {
    State { hz: Some(hz), config: parse(text) }
}

#[test]
fn cap_is_three_below_refresh_and_clamped() {
    for (hz, cap) in [(144, 141), (160, 157), (240, 237), (60, 57), (33, 30), (30, 30), (24, 30)] {
        assert_eq!(cap_for(hz), cap);
    }
}

#[test]
fn on_keeps_comments_and_other_keys() {
    let t = updated(SAMPLE, Some(141));
    assert_eq!(
        t,
        "# my notes\nfps_limit=141\nmode=early\nvsync = mailbox  # tearing\ncushion_us=500\n\
         exclude=browser,player\n#fps_limit=99\nspin_us=500"
    );
    assert!(state(144, &t).on());
    assert_eq!(updated(&t, Some(141)), t);
}

#[test]
fn off_only_removes_the_cap() {
    let on = updated(SAMPLE, Some(141));
    assert_eq!(updated(&on, None), on.replace("fps_limit=141", "fps_limit=0"));
    assert_eq!(updated("mode=late", None), "mode=late\nfps_limit=0\n");
}

#[test]
fn last_line_and_alias_win() {
    let c = parse("fps_limit=60\nfps_limit=90\nvsync=mailbox\npresent_mode=off\n");
    assert_eq!((c.fps_limit, c.vsync.as_str()), (90.0, "off"));
    let t = updated("fps_limit=60\nfps_limit=90\nvsync=off\npresent_mode=off\n", Some(57));
    assert!(state(60, &t).on(), "{t}");
    assert_eq!(parse("fps_limit=x"), Config { mode: "early".into(), ..Default::default() });
}

#[test]
fn status_line_says_what_is_active() {
    assert_eq!(
        state(144, &updated("", Some(141))).status_line(),
        "Active: 144 Hz display → 141 FPS cap + Smooth VSync (live hot-reload)"
    );
    assert_eq!(state(144, "").status_line(), "Off — Uncapped FPS (fps_limit=0)");
    let own = state(160, &updated("", Some(141)));
    assert!(!own.on());
    assert!(own.status_line().contains("141 FPS") && own.status_line().contains("157 FPS"));
    assert!(!State { hz: None, config: parse("fps_limit=60") }.on());
}

#[test]
fn file_is_created_and_updated_in_place() {
    let dir = std::env::temp_dir().join(format!("thanksos-framepace-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let f = dir.join("framepace/config");
    write_at(&f, Some(157)).unwrap();
    assert!(state(160, &fs::read_to_string(&f).unwrap()).on());
    // A linked file stays a link.
    let link = dir.join("link");
    std::os::unix::fs::symlink(&f, &link).unwrap();
    write_at(&link, None).unwrap();
    assert!(link.is_symlink());
    assert_eq!(parse(&fs::read_to_string(&f).unwrap()).fps_limit, 0.0);
    assert_eq!(fs::read_dir(f.parent().unwrap()).unwrap().count(), 1, "no temporary file left");
    fs::remove_dir_all(&dir).unwrap();
}
