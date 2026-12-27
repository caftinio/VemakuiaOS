// Tests moved from src/hdr.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::edid::tests::{base_block, cta};

fn conn(name: &str, hdr: bool) -> DrmConnector {
    let mut e = base_block("AOC", 1, 1, "M", 0x80, 1);
    let blk: &[u8] = if hdr { &[0xE3, 0x06, 0x05, 0x01] } else { &[0xE2, 0x05, 0x00] };
    e.extend(cta(&[blk]));
    DrmConnector { sysfs_name: format!("card1-{name}"), connector: name.into(), connected: true, edid: e }
}

#[test]
fn off_by_default_and_dormant_on_the_desktop() {
    let cfg = HdrConfig::from_map(&Map::new());
    assert!(!cfg.enabled);
    assert!(game_env(&cfg, true).is_empty(), "off: nothing even in the session");
    let on = HdrConfig { enabled: true, ..cfg };
    assert!(game_env(&on, false).is_empty(), "the X11 desktop never gets HDR variables");
    assert_eq!(game_env(&on, true), [("ENABLE_GAMESCOPE_WSI", "1"), ("DXVK_HDR", "1")]);
}

#[test]
fn config_round_trips_and_rejects_junk() {
    let m = json!({"enabled": true, "output": "HDMI-A-1", "sdr_nits": 250}).as_object().cloned().unwrap();
    let c = HdrConfig::from_map(&m);
    assert_eq!(c, HdrConfig { enabled: true, output: Some("HDMI-A-1".into()), sdr_nits: Some(250) });
    assert_eq!(HdrConfig::from_map(&c.to_changes()), c);
    let bad = json!({"enabled": "yes", "output": "HDMI-A-1; rm -rf ~", "sdr_nits": 5000}).as_object().cloned().unwrap();
    assert_eq!(HdrConfig::from_map(&bad), HdrConfig::default());

    let dir = std::env::temp_dir().join(format!("thanksos-hdr-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("hdr.json");
    c.save_to(&path).unwrap();
    assert_eq!(HdrConfig::load_from(&path), c);
    let off = HdrConfig { enabled: false, output: None, sdr_nits: None };
    off.save_to(&path).unwrap();
    assert_eq!(HdrConfig::load_from(&path).output, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn session_command_is_gamescope_on_drm_with_hdr() {
    let cfg = HdrConfig { enabled: true, output: None, sdr_nits: Some(203) };
    let inner = ["steam".to_string(), "-gamepadui".to_string()];
    let mode = SessionMode { w: 3840, h: 2160, hz: 144 };
    let a = session_argv(&cfg, Some("HDMI-A-1"), Some(mode), &inner).unwrap().join(" ");
    assert_eq!(
        a,
        "gamescope --backend drm --hdr-enabled -f -O HDMI-A-1 -W 3840 -H 2160 -r 144 \
         --hdr-sdr-content-nits 203 -- steam -gamepadui"
    );
    assert!(session_argv(&cfg, Some("x;y"), None, &inner).unwrap().iter().all(|s| s != "-O"));
    assert!(session_argv(&cfg, None, None, &[]).is_none());
    assert_eq!(session_env()[0], ("THANKSOS_HDR_SESSION", "1"));
}

#[test]
fn output_pick_prefers_the_setting_then_the_first_hdr10_display() {
    let list = [conn("DP-1", false), conn("HDMI-A-1", true), conn("DP-2", true)];
    let pick = |cfg: &HdrConfig, l: &[DrmConnector]| pick_output(cfg, l).map(|c| c.sysfs_name.clone());
    let auto = HdrConfig { enabled: true, ..Default::default() };
    assert_eq!(pick(&auto, &list).as_deref(), Some("card1-HDMI-A-1"));
    let chosen = HdrConfig { output: Some("DP-2".into()), ..auto.clone() };
    assert_eq!(pick(&chosen, &list).as_deref(), Some("card1-DP-2"));
    let exact = HdrConfig { output: Some("card1-DP-2".into()), ..auto.clone() };
    assert_eq!(pick(&exact, &list).as_deref(), Some("card1-DP-2"));
    let gone = HdrConfig { output: Some("DP-9".into()), ..auto.clone() };
    assert_eq!(pick(&gone, &list).as_deref(), Some("card1-HDMI-A-1"));
    assert_eq!(pick(&auto, &list[..1]), None);
    // A configured display that cannot take HDR10 is never the session's, connected or not.
    let sdr = HdrConfig { output: Some("DP-1".into()), ..auto.clone() };
    assert_eq!(pick(&sdr, &list).as_deref(), Some("card1-HDMI-A-1"));
    assert_eq!(pick(&sdr, &list[..1]), None);
}

#[test]
fn two_cards_with_the_same_connector_name_are_never_confused() {
    let mut a = conn("DP-1", false);
    a.sysfs_name = "card0-DP-1".into();
    let b = conn("DP-1", true); // card1-DP-1
    let list = [a, b];
    let auto = HdrConfig { enabled: true, ..Default::default() };
    assert_eq!(pick_output(&auto, &list).map(|c| c.sysfs_name.as_str()), Some("card1-DP-1"));
    // The bare name is ambiguous: the HDR10 one is found by the automatic pick, never by name.
    let bare = HdrConfig { output: Some("DP-1".into()), ..auto.clone() };
    assert_eq!(pick_output(&bare, &list).map(|c| c.sysfs_name.as_str()), Some("card1-DP-1"));
    let sdr_card = HdrConfig { output: Some("card0-DP-1".into()), ..auto };
    assert_eq!(pick_output(&sdr_card, &list).map(|c| c.sysfs_name.as_str()), Some("card1-DP-1"));
}

#[test]
fn the_session_is_blocked_until_everything_is_there() {
    let on = HdrConfig { enabled: true, ..Default::default() };
    assert_eq!(session_blocker(&HdrConfig::default(), true, true, true), Some("HDR is off. Turn on Use HDR in Settings, Display."));
    assert_eq!(session_blocker(&on, false, true, true), Some("No connected display takes HDR10."));
    assert_eq!(session_blocker(&on, true, false, true), Some("Needs gamescope."));
    assert!(session_blocker(&on, true, true, false).unwrap().contains("WSI layer"));
    assert!(session_ready(&on, true, true, true));
}

#[test]
fn capability_lines_are_honest() {
    assert_eq!(capability_line(None), "No display information (EDID) found");
    let sdr = conn("DP-1", false).hdr().unwrap();
    assert_eq!(capability_line(Some(&sdr)), "Not supported by this display");
    let hdr = conn("HDMI-A-1", true).hdr().unwrap();
    assert_eq!(capability_line(Some(&hdr)), "Supported (HDR10 / PQ)");
    let hlg = HdrCaps { eotf_hlg: true, ..Default::default() };
    assert_eq!(capability_line(Some(&hlg)), "HLG only (HLG): no HDR10 for games");
}

/// The HDR code path never starts anything, never opens a device and never touches X: it only
/// builds text and reads its own small file.
#[test]
fn nothing_here_runs_or_opens_devices() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/hdr.rs"));
    let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    for banned in ["Command::new", "std::process", "/dev/", "x11rb", "OpenOptions", "libc::"] {
        assert!(!code.contains(banned), "{banned}");
    }
}
