// Tests moved from src/hdr_page.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::adv_display::DisplayModeEntry;

/// Base EDID block (+ one CTA block with or without the HDR Static Metadata block).
fn edid_bytes(serial: u32, hdr: bool) -> Vec<u8> {
    let mut b = vec![0u8; 256];
    b[..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
    b[8..10].copy_from_slice(&((1u16 << 10) | (15 << 5) | 3).to_be_bytes());
    b[12..16].copy_from_slice(&serial.to_le_bytes());
    b[54 + 3] = 0xFC;
    b[54 + 5..54 + 9].copy_from_slice(b"MON\n");
    b[126] = 1;
    let ext = &mut b[128..];
    ext[0] = 2;
    ext[1] = 3;
    let blk: &[u8] = if hdr { &[0xE6, 0x06, 0x05, 0x01, 0x63, 0x63, 0x1f] } else { &[0xE2, 0x05, 0x00] };
    ext[4..4 + blk.len()].copy_from_slice(blk);
    ext[2] = (4 + blk.len()) as u8;
    // Real checksums: a block whose bytes do not add up to 0 mod 256 is never believed.
    for blk in b.chunks_mut(128) {
        let sum = blk[..127].iter().fold(0u8, |a, &x| a.wrapping_add(x));
        blk[127] = 0u8.wrapping_sub(sum);
    }
    b
}

fn drm(name: &str, serial: u32, hdr: bool) -> DrmConnector {
    DrmConnector { sysfs_name: format!("card1-{name}"), connector: name.into(), connected: true, edid: edid_bytes(serial, hdr) }
}

fn xout(name: &str, serial: u32, hdr: bool, w: u32, h: u32, rate: f64) -> DisplayOutput {
    let mode = DisplayModeEntry { w, h, rate, pixel_clock_mhz: 0.0, preferred: true, current: true };
    DisplayOutput {
        output: name.into(),
        primary: true,
        connection: "connected".into(),
        rotation: "normal".into(),
        x: 0,
        y: 0,
        fb_w: w,
        fb_h: h,
        width_mm: 0,
        height_mm: 0,
        name: "MON".into(),
        vrr_range: None,
        edid_bytes: edid_bytes(serial, hdr),
        props: Default::default(),
        modes: vec![mode.clone()],
        current: Some(mode),
    }
}

#[test]
fn single_hdr10_display_gets_a_plain_line_and_its_desktop_mode() {
    let p = HdrProbe::from_parts(
        &[drm("HDMI-A-1", 7, true)],
        &[xout("HDMI-0", 7, true, 3840, 2160, 143.97)],
        true,
        true,
        HdrConfig { enabled: true, ..Default::default() },
    );
    assert!(p.supported());
    assert_eq!(p.capability_lines(), ["Supported (HDR10 / PQ · 427 nits)"]);
    assert_eq!(p.output.as_deref(), Some("HDMI-A-1"));
    assert_eq!(p.output_id.as_deref(), Some("card1-HDMI-A-1"));
    assert_eq!(p.mode, Some(SessionMode { w: 3840, h: 2160, hz: 144 }), "matched by EDID, not by name");
    assert_eq!(p.blocker(), None);
    let cmd = p.session_command(&default_inner()).unwrap().join(" ");
    assert_eq!(cmd, "gamescope --backend drm --hdr-enabled -f -O HDMI-A-1 -W 3840 -H 2160 -r 144 -- steam -gamepadui");
}

fn ready_probe(enabled: bool, gamescope: bool) -> HdrProbe {
    HdrProbe::from_parts(
        &[drm("HDMI-A-1", 7, true)],
        &[xout("HDMI-0", 7, true, 3840, 2160, 143.97)],
        gamescope,
        true,
        HdrConfig { enabled, ..Default::default() },
    )
}

#[test]
fn the_descriptor_is_never_runnable_while_off_or_incomplete() {
    let inner = ["game".to_string(), "-h".to_string(), "1440".to_string()];
    // Off: nothing is probed at all, nothing to run.
    let off = session_command_json(HdrConfig::default(), &inner, |_| panic!("probed while HDR is off"));
    assert_eq!(off["enabled"], json!(false));
    assert_eq!(off["ready"], json!(false));
    assert_eq!(off["argv"], json!([]));
    assert_eq!(off["env"], json!({}));
    assert_eq!(off["reason"], json!("HDR is off. Turn on Use HDR in Settings, Display."));
    // On, but gamescope is missing: still nothing runnable, and the honest reason.
    let on = HdrConfig { enabled: true, ..Default::default() };
    let no_gs = session_command_json(on.clone(), &inner, |_| ready_probe(true, false));
    assert_eq!((no_gs["enabled"].clone(), no_gs["ready"].clone(), no_gs["argv"].clone()), (json!(true), json!(false), json!([])));
    assert_eq!(no_gs["reason"], json!("Needs gamescope."));
    assert!(ready_probe(true, false).session_command(&inner).is_none());
    assert!(ready_probe(false, true).session_command(&inner).is_none(), "off: no command even with everything there");
    // Everything there: the command, the program's own flags after `--`, untouched.
    let ok = session_command_json(on, &inner, |_| ready_probe(true, true));
    assert_eq!(ok["ready"], json!(true));
    assert_eq!(ok["reason"], Value::Null);
    let argv: Vec<String> = serde_json::from_value(ok["argv"].clone()).unwrap();
    assert_eq!(argv[0], "gamescope");
    assert_eq!(&argv[argv.len() - 4..], ["--", "game", "-h", "1440"]);
    assert_eq!(ok["env"]["THANKSOS_HDR_SESSION"], json!("1"));
}

#[test]
fn identical_panels_never_lend_each_other_a_mode() {
    // Same make, model and serial on two outputs at different rates (NVIDIA names).
    let twins = [xout("HDMI-0", 7, true, 3840, 2160, 143.97), xout("DP-2", 7, true, 1920, 1080, 60.0)];
    let on = HdrConfig { enabled: true, ..Default::default() };
    let p = HdrProbe::from_parts(&[drm("HDMI-A-1", 7, true)], &twins, true, true, on.clone());
    assert_eq!(p.mode, None, "which of the two is HDMI-A-1 cannot be told: no guess");
    // An output of exactly the connector's name settles it (modesetting names).
    let named = [xout("DP-1", 7, true, 1920, 1080, 60.0), xout("HDMI-A-1", 7, true, 3840, 2160, 120.0)];
    let p = HdrProbe::from_parts(&[drm("HDMI-A-1", 7, true)], &named, true, true, on.clone());
    assert_eq!(p.mode, Some(SessionMode { w: 3840, h: 2160, hz: 120 }));
    // An output that shows no picture is never the match.
    let mut off = xout("HDMI-0", 7, true, 3840, 2160, 143.97);
    off.current = None;
    let p = HdrProbe::from_parts(&[drm("HDMI-A-1", 7, true)], &[off, xout("DP-2", 7, true, 1920, 1080, 60.0)], true, true, on);
    assert_eq!(p.mode, Some(SessionMode { w: 1920, h: 1080, hz: 60 }));
}

#[test]
fn a_corrupt_edid_never_turns_hdr_on() {
    let mut c = drm("HDMI-A-1", 7, true);
    c.edid[128 + 8] ^= 0x04; // inside the HDR block: the extension checksum no longer adds up
    let p = HdrProbe::from_parts(&[c], &[], true, true, HdrConfig { enabled: true, ..Default::default() });
    assert!(!p.supported());
    assert_eq!(p.output, None);
    assert_eq!(p.blocker(), Some("No connected display takes HDR10."));
}

#[test]
fn sdr_only_setups_say_so_and_name_each_display() {
    let p = HdrProbe::from_parts(
        &[drm("DP-1", 1, false), drm("DP-2", 2, false)],
        &[],
        false,
        false,
        HdrConfig::default(),
    );
    assert!(!p.supported());
    assert_eq!(p.capability_lines(), ["MON: Not supported by this display", "MON: Not supported by this display"]);
    assert_eq!(p.output, None);
    assert_eq!(p.blocker(), Some("HDR is off. Turn on Use HDR in Settings, Display."));
    let on = HdrProbe { config: HdrConfig { enabled: true, ..Default::default() }, ..p.clone() };
    assert_eq!(on.blocker(), Some("No connected display takes HDR10."));
    let none = HdrProbe::from_parts(&[], &[], true, false, HdrConfig::default());
    assert_eq!(none.capability_lines(), ["No display information (EDID) found"]);
    let no_layer = HdrProbe { config: on.config.clone(), output: Some("HDMI-A-1".into()), ..none };
    assert_eq!(no_layer.blocker(), Some("Needs the gamescope WSI layer (part of the gamescope package)."));
}

#[test]
fn the_switch_is_disabled_and_off_without_an_hdr10_display() {
    // A stale "on" (saved with another display) and an SDR-only display.
    let stale = HdrConfig { enabled: true, ..Default::default() };
    let p = HdrProbe::from_parts(&[drm("DP-1", 1, false)], &[], true, true, stale.clone());
    assert_eq!(p.capability_lines(), ["Not supported by this display"]);
    assert!(!p.can_toggle());
    assert!(!p.shown_on(), "a stored true shows as Off");
    assert_eq!(p.toggled(), None, "a click writes nothing");
    assert!(p.session_command(&default_inner()).is_none());
    // Same with no display information at all.
    let none = HdrProbe::from_parts(&[], &[], true, true, HdrConfig::default());
    assert_eq!((none.can_toggle(), none.toggled()), (false, None));
}

#[test]
fn with_an_hdr10_display_the_switch_flips_what_it_shows() {
    let p = ready_probe(false, true);
    assert!(p.can_toggle() && !p.shown_on());
    let on = p.toggled().unwrap();
    assert!(on.enabled);
    assert_eq!(on.output.as_deref(), Some("card1-HDMI-A-1"), "the display it was turned on for");
    let p = HdrProbe { config: on, ..p };
    assert!(p.shown_on());
    assert!(!p.toggled().unwrap().enabled);
}

#[test]
fn layer_and_path_probes_are_plain_reads() {
    let dir = std::env::temp_dir().join(format!("thanksos-hdr-layer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(!has_wsi_layer(&dir));
    std::fs::write(dir.join("VkLayer_FROG_gamescope_wsi.x86_64.json"), "{}").unwrap();
    assert!(has_wsi_layer(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}
