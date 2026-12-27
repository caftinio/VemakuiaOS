// Tests moved from src/services/gpu_xorg.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testing::{ok, refusals, temp_root, Bench, MockRunner, TempRoot};

const NO_GSYNC: &str = "/etc/X11/xorg.conf.d/20-nvidia-no-gsync.conf";
const NO_GSYNC_TEXT: &str = "Section \"OutputClass\"\n    Identifier \"nvidia-no-gsync\"\n    MatchDriver \"nvidia-drm\"\n    Option \"MetaModes\" \"HDMI-0: 3840x2160_144 +0+0 {AllowGSYNCCompatible=Off}\"\nEndSection\n";

fn bench(r: &TempRoot) -> Bench {
    let run = MockRunner::new(|_, _| ok(""));
    Bench::new(&r.config(), Arc::new(Gpu::new(r.config(), run)))
}

fn one(driver: &str) -> String {
    format!(r#"[{{"output":"HDMI-0","width":3840,"height":2160,"rate":143.99,"x":0,"y":0,"primary":true,"driver":"{driver}"}}]"#)
}

#[test]
fn nvidia_single_monitor_matches_the_reference_snippet() {
    let r = temp_root("xorg-nv1");
    let v = bench(&r).json("ApplyDisplayXorg", &(one("nvidia"),));
    assert_eq!((&v["changed"], &v["driver"], &v["gsync_compatible_off"]), (&json!(true), &json!("nvidia"), &json!(false)));
    let t = r.read(XORG_FILE);
    assert!(t.starts_with(XORG_HEADER), "{t}");
    assert!(t.contains("Section \"OutputClass\"\n    Identifier \"thanksos-display-init\"\n    MatchDriver \"nvidia-drm\"\n"));
    assert!(t.contains("    Option \"MetaModes\" \"HDMI-0: 3840x2160_144 +0+0; nvidia-auto-select\"\n"), "{t}");
    assert!(!t.contains("nvidiaXineramaInfoOrder"));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(r.path(XORG_FILE)).unwrap().permissions().mode() & 0o777, 0o644);
    // The same list again changes nothing.
    assert_eq!(bench(&r).json("ApplyDisplayXorg", &(one("nvidia"),))["changed"], json!(false));
}

#[test]
fn nvidia_multi_monitor_negative_positions_and_primary_order() {
    let r = temp_root("xorg-nv2");
    let spec = r#"{"driver":"nvidia","monitors":[
        {"output":"DP-2","width":1920,"height":1080,"rate":60,"x":-1920,"y":540},
        {"output":"HDMI-0","width":3840,"height":2160,"rate":159.97,"x":0,"y":0,"primary":true,"rotation":"normal"},
        {"output":"DP-4","width":2560,"height":1440,"rate":59.95,"x":3840,"y":0,"rotation":"left"}]}"#;
    bench(&r).json("ApplyDisplayXorg", &(spec,));
    let t = r.read(XORG_FILE);
    assert!(t.contains(
        "Option \"MetaModes\" \"DP-2: 1920x1080_60 -1920+540, HDMI-0: 3840x2160_160 +0+0, DP-4: 2560x1440_60 +3840+0 {Rotation=left}; nvidia-auto-select\""
    ), "{t}");
    assert!(t.contains("Option \"nvidiaXineramaInfoOrder\" \"HDMI-0, DP-2, DP-4\""), "{t}");
}

#[test]
fn a_blocked_gsync_stays_blocked() {
    // Blocked by another snippet: kept off unless the list asks for it explicitly.
    let r = temp_root("xorg-gs1");
    r.write(NO_GSYNC, NO_GSYNC_TEXT);
    let v = bench(&r).json("ApplyDisplayXorg", &(one("nvidia"),));
    assert_eq!((&v["gsync_compatible_off"], &v["gsync_blocked_elsewhere"]), (&json!(true), &json!(true)));
    assert!(r.read(XORG_FILE).contains("\"HDMI-0: 3840x2160_144 +0+0 {AllowGSYNCCompatible=Off}; nvidia-auto-select\""));
    assert_eq!(r.read(NO_GSYNC), NO_GSYNC_TEXT, "the other snippet is never touched");
    let on = r#"{"allow_gsync_compatible":true,"monitors":[{"output":"HDMI-0","width":3840,"height":2160,"rate":144,"x":0,"y":0,"driver":"nvidia"}]}"#;
    bench(&r).json("ApplyDisplayXorg", &(on,));
    assert!(!r.read(XORG_FILE).contains("AllowGSYNCCompatible"));
    // Asked off without any other snippet; a commented-out line blocks nothing.
    let r = temp_root("xorg-gs2");
    r.write("/etc/X11/xorg.conf.d/30-old-no-gsync.conf", "# Option \"MetaModes\" \"HDMI-0: nvidia-auto-select {AllowGSYNCCompatible=Off}\"\n");
    let off = one("nvidia").replace("\"driver\"", "\"allow_gsync_compatible\":false,\"driver\"");
    let v = bench(&r).json("ApplyDisplayXorg", &(off,));
    assert_eq!((&v["gsync_compatible_off"], &v["gsync_blocked_elsewhere"]), (&json!(true), &json!(false)));
    assert!(blocks_gsync("Option \"MetaModes\" \"X: a { AllowGSYNCCompatible = off }\""));
}

#[test]
fn rates_far_above_a_thousand_hz_are_saved() {
    let r = temp_root("xorg-fast");
    for (rate, want) in [
        ("1000.5", "1920x1080_1001"),
        ("1024", "1920x1080_1024"),
        ("4000", "1920x1080_4000"),
        ("100000", "1920x1080_100000"),
    ] {
        let spec = format!(r#"[{{"output":"DP-0","width":1920,"height":1080,"rate":{rate},"x":0,"y":0,"driver":"nvidia"}}]"#);
        let v = bench(&r).json("ApplyDisplayXorg", &(spec,));
        assert_eq!(v["driver"], json!("nvidia"));
        let t = r.read(XORG_FILE);
        assert!(t.contains(&format!("\"DP-0: {want} +0+0; nvidia-auto-select\"")), "{t}");
    }
    let amd = r#"[{"output":"DisplayPort-0","width":1920,"height":1080,"rate":4000,"x":0,"y":0,"driver":"amd"}]"#;
    bench(&r).json("ApplyDisplayXorg", &(amd,));
    assert!(r.read(XORG_FILE).contains("# DisplayPort-0: 1920x1080 at 4000 Hz"));
}

#[test]
fn the_driver_is_detected_when_not_given() {
    let r = temp_root("xorg-detect");
    let spec = r#"[{"output":"HDMI-0","width":3840,"height":2160,"rate":144,"x":0,"y":0}]"#;
    assert_eq!(bench(&r).json("ApplyDisplayXorg", &(spec,))["driver"], json!("modesetting"));
    r.write("/sys/module/nvidia_drm/refcnt", "3\n");
    assert_eq!(bench(&r).json("ApplyDisplayXorg", &(spec,))["driver"], json!("nvidia"));
    assert!(r.read(XORG_FILE).contains("MatchDriver \"nvidia-drm\""));
}

#[test]
fn amd_intel_and_modesetting_get_monitor_sections() {
    for driver in ["amd", "intel", "modesetting"] {
        let r = temp_root("xorg-amd");
        r.write(NO_GSYNC, NO_GSYNC_TEXT);
        let spec = format!(
            r#"[{{"output":"HDMI-A-0","width":2560,"height":1440,"rate":164.96,"x":1920,"y":0,"primary":true,"driver":"{driver}"}},
               {{"output":"DisplayPort-1","width":1920,"height":1080,"rate":60,"x":0,"y":-100,"rotation":"inverted"}}]"#
        );
        let v = bench(&r).json("ApplyDisplayXorg", &(spec,));
        assert_eq!((&v["driver"], &v["gsync_compatible_off"]), (&json!(driver), &json!(false)));
        let t = r.read(XORG_FILE);
        assert!(t.starts_with(XORG_HEADER) && !t.contains("OutputClass") && !t.contains("AllowGSYNC"), "{t}");
        assert!(t.contains(
            "Section \"Monitor\"\n    Identifier \"HDMI-A-0\"\n    Option \"PreferredMode\" \"2560x1440\"\n    Option \"Position\" \"1920 0\"\n    Option \"Primary\" \"true\"\nEndSection\n"
        ), "{t}");
        assert!(t.contains(
            "Section \"Monitor\"\n    Identifier \"DisplayPort-1\"\n    Option \"PreferredMode\" \"1920x1080\"\n    Option \"Position\" \"0 -100\"\n    Option \"Rotate\" \"inverted\"\nEndSection\n"
        ), "{t}");
        assert_eq!(t.matches("Section \"Monitor\"").count(), 2);
    }
}

#[test]
fn bad_lists_never_reach_the_prompt_or_the_disk() {
    let m = |o: &str, w: u32, h: u32, rate: &str, x: i64| {
        format!(r#"[{{"output":{o},"width":{w},"height":{h},"rate":{rate},"x":{x},"y":0}}]"#)
    };
    let bad = [
        "".to_string(),
        "[]".into(),
        "{\"monitors\":[]}".into(),
        "not json".into(),
        m("\"HDMI-0\\\" +0+0\\nEndSection\"", 1920, 1080, "60", 0),
        m("\"HDMI 0\"", 1920, 1080, "60", 0),
        m("\"HDMI-0;rm\"", 1920, 1080, "60", 0),
        m("\"$(id)\"", 1920, 1080, "60", 0),
        m("\"\"", 1920, 1080, "60", 0),
        m(&format!("\"{}\"", "A".repeat(33)), 1920, 1080, "60", 0),
        m("\"HDMI-0\"", 639, 1080, "60", 0),
        m("\"HDMI-0\"", 15361, 1080, "60", 0),
        m("\"HDMI-0\"", 1920, 479, "60", 0),
        m("\"HDMI-0\"", 1920, 8641, "60", 0),
        m("\"HDMI-0\"", 1920, 1080, "23.9", 0),
        m("\"HDMI-0\"", 1920, 1080, "100000.5", 0),
        m("\"HDMI-0\"", 1920, 1080, "1e9", 0),
        m("\"HDMI-0\"", 1920, 1080, "\"60\"", 0),
        m("\"HDMI-0\"", 1920, 1080, "60", 32769),
        m("\"HDMI-0\"", 1920, 1080, "60", -32769),
        r#"[{"output":"A","width":1920,"height":1080,"rate":60,"x":0,"y":0,"extra":1}]"#.into(),
        r#"[{"output":"A","width":1920,"height":1080,"rate":60,"x":0,"y":0,"rotation":"sideways"}]"#.into(),
        r#"[{"output":"A","width":1920,"height":1080,"rate":60,"x":0,"y":0,"driver":"vesa"}]"#.into(),
        r#"[{"output":"A","width":1920,"height":1080,"rate":60,"x":0,"y":0},{"output":"A","width":1920,"height":1080,"rate":60,"x":1920,"y":0}]"#.into(),
        r#"[{"output":"A","width":1920,"height":1080,"rate":60,"x":0,"y":0,"primary":true},{"output":"B","width":1920,"height":1080,"rate":60,"x":1920,"y":0,"primary":true}]"#.into(),
        r#"[{"output":"A","width":1920,"height":1080,"rate":60,"x":0,"y":0,"driver":"amd"},{"output":"B","width":1920,"height":1080,"rate":60,"x":1920,"y":0,"driver":"nvidia"}]"#.into(),
        format!("[{}]", vec![r#"{"output":"A","width":1920,"height":1080,"rate":60,"x":0,"y":0}"#; 17].join(",")),
        "[".repeat(20000),
    ];
    let r = temp_root("xorg-bad");
    let b = bench(&r);
    for spec in &bad {
        assert_eq!(b.error("ApplyDisplayXorg", &(spec.as_str(),)), "Invalid", "{spec}");
    }
    assert!(b.auth.asked.lock().unwrap().is_empty());
    assert!(!r.path(XORG_FILE).exists() && !r.path(XORG_DIR).exists());
    assert!(valid_output("HDMI-A-0") && valid_output("DP-1.2") && valid_output("eDP_1"));
}

#[test]
fn a_foreign_file_is_left_alone_and_clear_removes_only_ours() {
    let r = temp_root("xorg-clear");
    let b = bench(&r);
    // Nothing there: no error.
    assert_eq!(b.json("ClearDisplayXorg", &())["removed"], json!(false));
    b.json("ApplyDisplayXorg", &(one("nvidia"),));
    assert_eq!(b.json("ClearDisplayXorg", &())["removed"], json!(true));
    assert!(!r.path(XORG_FILE).exists());
    assert_eq!(b.json("ClearDisplayXorg", &())["removed"], json!(false));
    // Somebody else's file of that name stays as it is.
    r.write(XORG_FILE, "Section \"Device\"\nEndSection\n");
    let asked = b.auth.asked.lock().unwrap().len();
    assert_eq!(b.error("ApplyDisplayXorg", &(one("nvidia"),)), "Failed");
    assert_eq!(b.auth.asked.lock().unwrap().len(), asked, "refused before the prompt");
    assert_eq!(b.error("ClearDisplayXorg", &()), "Failed");
    assert_eq!(r.read(XORG_FILE), "Section \"Device\"\nEndSection\n");
    // A link is never followed.
    std::fs::remove_file(r.path(XORG_FILE)).unwrap();
    r.write("/elsewhere.conf", &format!("{XORG_HEADER}\n"));
    std::os::unix::fs::symlink(r.path("/elsewhere.conf"), r.path(XORG_FILE)).unwrap();
    assert_eq!(b.error("ApplyDisplayXorg", &(one("amd"),)), "Failed");
    assert_eq!(b.error("ClearDisplayXorg", &()), "Failed");
    assert_eq!(r.read("/elsewhere.conf"), format!("{XORG_HEADER}\n"));
}

#[test]
fn refused_callers_write_nothing() {
    let with = |r: &TempRoot, i: usize| {
        let (answer, gate, kind) = refusals().into_iter().nth(i).unwrap();
        let run = MockRunner::new(|_, _| ok(""));
        (Bench::with(&r.config(), Arc::new(Gpu::new(r.config(), run)), answer, gate), kind)
    };
    for i in 0..refusals().len() {
        let r = temp_root("xorg-deny");
        let (b, kind) = with(&r, i);
        assert_eq!(b.error("ApplyDisplayXorg", &(one("nvidia"),)), kind);
        assert!(!r.path(XORG_FILE).exists());
        r.write(XORG_FILE, &format!("{XORG_HEADER}\n"));
        let (b, kind) = with(&r, i);
        assert_eq!(b.error("ClearDisplayXorg", &()), kind);
        assert!(r.path(XORG_FILE).exists());
    }
}

#[test]
fn drm_validation_rejects_disconnected_outputs_and_unsupported_modes() {
    let r = temp_root("xorg-drm-val");
    r.write("/sys/class/drm/card0-eDP-1/status", "connected\n");
    r.write("/sys/class/drm/card0-eDP-1/modes", "1920x1200\n1920x1080\n");
    r.write("/sys/class/drm/card0-HDMI-A-1/status", "disconnected\n");
    r.write("/sys/class/drm/card0-HDMI-A-1/modes", "");
    let b = bench(&r);

    // Supported connected output & mode passes and uses dedicated display-xorg polkit action.
    let ok_spec = r#"[{"output":"eDP-1","width":1920,"height":1200,"rate":60,"x":0,"y":0,"driver":"intel"}]"#;
    let v = b.json("ApplyDisplayXorg", &(ok_spec,));
    assert_eq!(v["driver"], json!("intel"));
    assert_eq!(
        b.auth.asked.lock().unwrap().last().map(|a| a.0.as_str()),
        Some(DISPLAY_XORG_ACTION)
    );

    // Unsupported mode on connected output is rejected before Polkit prompt.
    let asked_before = b.auth.asked.lock().unwrap().len();
    let bad_mode = r#"[{"output":"eDP-1","width":3840,"height":2160,"rate":60,"x":0,"y":0,"driver":"intel"}]"#;
    assert_eq!(b.error("ApplyDisplayXorg", &(bad_mode,)), "Invalid");
    // Disconnected output is rejected before Polkit prompt.
    let disconnected = r#"[{"output":"HDMI-1","width":1920,"height":1080,"rate":60,"x":0,"y":0,"driver":"intel"}]"#;
    assert_eq!(b.error("ApplyDisplayXorg", &(disconnected,)), "Invalid");
    assert_eq!(b.auth.asked.lock().unwrap().len(), asked_before);

    // NVIDIA 0-based output (HDMI-0) validates against connected DRM HDMI-A-1 modes.
    let r_nv = temp_root("xorg-drm-nv");
    r_nv.write("/sys/class/drm/card0-HDMI-A-1/status", "connected\n");
    r_nv.write("/sys/class/drm/card0-HDMI-A-1/modes", "3840x2160\n2560x1440\n");
    let b_nv = bench(&r_nv);
    assert_eq!(b_nv.json("ApplyDisplayXorg", &(one("nvidia"),))["written"], json!(true));
    let bad_nv_mode = r#"[{"output":"HDMI-0","width":7680,"height":4320,"rate":60,"x":0,"y":0,"driver":"nvidia"}]"#;
    assert_eq!(b_nv.error("ApplyDisplayXorg", &(bad_nv_mode,)), "Invalid");
    let missing_dp = r#"[{"output":"DP-0","width":3840,"height":2160,"rate":60,"x":0,"y":0,"driver":"nvidia"}]"#;
    assert_eq!(b_nv.error("ApplyDisplayXorg", &(missing_dp,)), "Invalid");
}
