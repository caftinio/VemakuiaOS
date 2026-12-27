// Tests moved from src/mixed_hz.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[test]
fn unknown_or_corrupt_rates_never_count_as_active() {
    assert!(RandrOutput::new("DP-0", 1920, 1080, 4000.0, false).is_active());
    assert!(RandrOutput::new("DP-0", 1920, 1080, 100_000.0, false).is_active());
    for hz in [0.0, -1.0, f64::NAN, f64::INFINITY, 100_001.0] {
        assert!(!RandrOutput::new("DP-0", 1920, 1080, hz, false).is_active(), "{hz}");
    }
}

fn make_temp_config_dir(tag: &str) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!(
        "thanksos-mixed-hz-test-{tag}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp config dir");
    dir
}

#[test]
fn mixed_hz_selects_fastest_output_and_tiebreaks_on_primary() {
    // 4K 160 Hz primary + 4K 60 Hz secondary -> pins 160 Hz output
    let outs = vec![
        RandrOutput::new("DP-0", 3840, 2160, 60.0, false),
        RandrOutput::new("HDMI-0", 3840, 2160, 160.0, true),
    ];
    let plan = plan_mixed_hz(&outs);
    assert!(plan.is_mixed_hz);
    assert_eq!(plan.fastest_output.as_ref().unwrap().name, "HDMI-0");
    assert_eq!(
        plan.badge_text.as_deref(),
        Some("Mixed refresh rates detected: 160 Hz + 60 Hz — Sync pinned to HDMI-0 (160 Hz)")
    );

    // Even when primary is 60 Hz, fastest active output (144 Hz secondary) wins!
    let rev = vec![
        RandrOutput::new("HDMI-0", 1920, 1080, 60.0, true),
        RandrOutput::new("DP-0", 2560, 1440, 144.0, false),
    ];
    let rev_plan = plan_mixed_hz(&rev);
    assert!(rev_plan.is_mixed_hz);
    assert_eq!(rev_plan.fastest_output.as_ref().unwrap().name, "DP-0");

    // Equal rates tie-break cleanly on primary (even 59.94 vs 60.00 Hz)
    let tied = vec![
        RandrOutput::new("DP-0", 3840, 2160, 60.0, false),
        RandrOutput::new("HDMI-0", 3840, 2160, 59.94, true),
    ];
    let tied_plan = plan_mixed_hz(&tied);
    assert!(!tied_plan.is_mixed_hz, "2x ~60 Hz -> no mixed-Hz mismatch");
    assert_eq!(tied_plan.fastest_output.as_ref().unwrap().name, "HDMI-0");
    assert!(tied_plan.badge_text.is_none());

    // Single display -> no mismatch
    let single = vec![RandrOutput::new("HDMI-0", 3840, 2160, 160.0, true)];
    let single_plan = plan_mixed_hz(&single);
    assert!(!single_plan.is_mixed_hz);
    assert!(single_plan.badge_text.is_none());

    // Threshold boundary: 9.9 Hz is not mixed, 10.0 Hz is mixed
    let sub = vec![
        RandrOutput::new("HDMI-0", 1920, 1080, 69.9, true),
        RandrOutput::new("DP-0", 1920, 1080, 60.0, false),
    ];
    assert!(!plan_mixed_hz(&sub).is_mixed_hz);
    let at_thresh = vec![
        RandrOutput::new("HDMI-0", 1920, 1080, 70.0, true),
        RandrOutput::new("DP-0", 1920, 1080, 60.0, false),
    ];
    assert!(plan_mixed_hz(&at_thresh).is_mixed_hz);
}

#[test]
fn env_dropin_roundtrip_writes_and_clears_in_temp_dir() {
    let cfg = make_temp_config_dir("dropin");
    let mixed = vec![
        RandrOutput::new("HDMI-0", 3840, 2160, 160.0, true),
        RandrOutput::new("DP-0", 1920, 1080, 60.0, false),
    ];

    // Default preference is ON
    assert!(read_pin_fastest_enabled(&cfg));

    // Persist mixed-Hz drop-in
    let res = persist_sync_dropin_at(&cfg, &mixed, true).unwrap();
    let drop_path = dropin_path(&cfg);
    assert_eq!(
        res,
        SyncPersistOutcome::Written {
            path: drop_path.clone(),
            device: "HDMI-0".into(),
            changed: true,
        }
    );
    let raw = fs::read_to_string(&drop_path).unwrap();
    assert!(raw.contains("__GL_SYNC_DISPLAY_DEVICE=HDMI-0"));
    assert!(!raw.contains("__GL_SYNC_TO_VBLANK=1"), "must not force __GL_SYNC_TO_VBLANK=1 globally");

    // Cleanup commands must include `systemctl --user unset-environment`
    let clr = sync_env_commands(None);
    assert!(clr.iter().any(|(p, a)| *p == "systemctl" && a.windows(2).any(|w| w == ["--user", "unset-environment"])));
    let set = sync_env_commands(Some("HDMI-0"));
    assert!(!set.iter().any(|(_, a)| a.iter().any(|s| s.contains("__GL_SYNC_TO_VBLANK"))));

    // Second identical persist is a no-op (`changed == false`)
    let res2 = persist_sync_dropin_at(&cfg, &mixed, true).unwrap();
    assert_eq!(
        res2,
        SyncPersistOutcome::Written {
            path: drop_path.clone(),
            device: "HDMI-0".into(),
            changed: false,
        }
    );

    // Round-trip reader + sync target reporter
    let parsed = read_sync_dropin(&cfg).unwrap();
    assert_eq!(parsed.sync_display_device.as_deref(), Some("HDMI-0"));
    assert_eq!(parsed.sync_to_vblank, None);

    let status_dropin = report_sync_target(&mixed, &cfg, None, None);
    assert_eq!(status_dropin.active_device.as_deref(), Some("HDMI-0"));
    assert_eq!(status_dropin.source, "drop-in");
    assert_eq!(status_dropin.sync_to_vblank, None);
    assert!(status_dropin.matches_fastest);

    let status_env = report_sync_target(&mixed, &cfg, Some("DP-0"), Some("1"));
    assert_eq!(status_env.active_device.as_deref(), Some("DP-0"));
    assert_eq!(status_env.source, "env");
    assert!(!status_env.matches_fastest);

    // Toggling OFF removes the drop-in cleanly and persists preference
    write_pin_fastest_enabled(&cfg, false).unwrap();
    assert!(!read_pin_fastest_enabled(&cfg));
    let removed = persist_sync_dropin_at(&cfg, &mixed, false).unwrap();
    assert_eq!(removed, SyncPersistOutcome::Removed { path: drop_path.clone() });
    assert!(!drop_path.exists());

    // Matching Hz monitors also clear any stale drop-in even when toggle is ON
    let same_hz = vec![
        RandrOutput::new("HDMI-0", 3840, 2160, 60.0, true),
        RandrOutput::new("DP-0", 3840, 2160, 60.0, false),
    ];
    persist_sync_dropin_at(&cfg, &mixed, true).unwrap();
    assert!(drop_path.exists());
    assert_eq!(
        persist_sync_dropin_at(&cfg, &same_hz, true).unwrap(),
        SyncPersistOutcome::Removed { path: drop_path.clone() }
    );
    assert!(!drop_path.exists());

    let _ = fs::remove_dir_all(&cfg);
}

#[test]
fn mixed_dpi_secondary_scale_math_4k_plus_1080p_and_dual_4k() {
    // 4K 3840x2160 (200%) + 1080p 1920x1080 -> secondary `--scale 2x2`, non-overlapping `--pos 3840x0`
    let mixed = vec![
        RandrOutput::new("HDMI-0", 3840, 2160, 160.0, true).with_pos(0, 0),
        RandrOutput::new("DP-0", 1920, 1080, 60.0, false).with_pos(3840, 0),
    ];
    let plan = plan_mixed_dpi(&mixed, 2.0).expect("2 monitors");
    assert!(plan.mismatched_resolutions);
    assert!(plan.needs_secondary_scaling);
    assert_eq!(plan.global_scale, 2.0);
    assert_eq!(plan.secondaries.len(), 1);
    let sec = &plan.secondaries[0];
    assert_eq!(sec.output, "DP-0");
    assert_eq!(sec.desired_scale, 1.0);
    assert_eq!(sec.xrandr_scale, "2x2");
    assert_eq!((sec.fb_width, sec.fb_height), (3840, 2160));
    assert_eq!((sec.pos_x, sec.pos_y), (3840, 0));
    assert!(sec.needs_scale);
    let sec_cmd = plan.secondary_xrandr_args.join(" ");
    assert!(sec_cmd.contains("--output DP-0"), "{sec_cmd}");
    assert!(sec_cmd.contains("--scale 2x2"), "{sec_cmd}");
    assert!(sec_cmd.contains("--pos 3840x0"), "{sec_cmd}");

    // Even when inputs overlap at (0, 0), placement stays non-overlapping
    let unplaced = vec![
        RandrOutput::new("HDMI-0", 3840, 2160, 160.0, true),
        RandrOutput::new("DP-0", 1920, 1080, 60.0, false),
    ];
    let unplaced_plan = plan_mixed_dpi(&unplaced, 2.0).unwrap();
    assert!(!unplaced_plan.monitors[0].rect.overlaps(unplaced_plan.monitors[1].rect));
    assert_eq!(unplaced_plan.secondaries[0].pos_x, 3840);
    assert_eq!(unplaced_plan.secondaries[0].xrandr_scale, "2x2");

    // Dual 4K 3840x2160 -> NO --scale needed!
    let dual_4k = vec![
        RandrOutput::new("HDMI-0", 3840, 2160, 160.0, true).with_pos(0, 0),
        RandrOutput::new("DP-0", 3840, 2160, 60.0, false).with_pos(3840, 0),
    ];
    let dual_plan = plan_mixed_dpi(&dual_4k, 2.0).unwrap();
    assert!(!dual_plan.mismatched_resolutions);
    assert!(!dual_plan.needs_secondary_scaling);
    assert_eq!(dual_plan.secondaries[0].xrandr_scale, "1x1");
    assert!(!dual_plan.secondaries[0].needs_scale);
    assert!(!dual_plan.secondary_xrandr_args.join(" ").contains("--scale"));
    assert!(!dual_plan.monitors[0].rect.overlaps(dual_plan.monitors[1].rect));

    // Single monitor returns None
    assert!(plan_mixed_dpi(&mixed[..1], 2.0).is_none());

    // Never upscale a 1080p @ 100% primary when a 4K secondary is attached!
    let fhd_pri_4k_sec = vec![
        RandrOutput::new("eDP-1", 1920, 1080, 60.0, true).with_pos(0, 0),
        RandrOutput::new("HDMI-1", 3840, 2160, 60.0, false).with_pos(1920, 0),
    ];
    let no_up = plan_mixed_dpi(&fhd_pri_4k_sec, 1.0).unwrap();
    assert_eq!(no_up.global_scale, 1.0);
    assert!(!no_up.monitors[0].scaled(), "primary must never be upscaled");

    // Preserve portrait rotation (`--rotate left`) and correct rotated panning dims!
    let rot = vec![
        RandrOutput::new("HDMI-0", 3840, 2160, 160.0, true).with_pos(0, 0),
        RandrOutput::new("DP-0", 1920, 1080, 60.0, false).with_pos(3840, 0).with_rotation("left"),
    ];
    let rot_plan = plan_mixed_dpi(&rot, 2.0).unwrap();
    assert_eq!(rot_plan.monitors[1].rotation, "left");
    assert_eq!((rot_plan.secondaries[0].fb_width, rot_plan.secondaries[0].fb_height), (2160, 3840));
    let rot_cmd = rot_plan.secondary_xrandr_args.join(" ");
    assert!(rot_cmd.contains("--rotate left"), "{rot_cmd}");
    assert!(rot_cmd.contains("--scale 2x2"), "{rot_cmd}");
    assert!(rot_cmd.contains("--panning 2160x3840+3840+0"), "{rot_cmd}");
}

#[test]
fn refuses_real_home_and_default_display_in_tests() {
    let non_tmp = Path::new("/var/empty/nonexistent/.config");
    assert!(is_live_write_blocked(non_tmp));
    let mixed = vec![
        RandrOutput::new("HDMI-0", 3840, 2160, 160.0, true),
        RandrOutput::new("DP-0", 1920, 1080, 60.0, false),
    ];
    assert!(matches!(
        persist_sync_dropin_at(non_tmp, &mixed, true).unwrap(),
        SyncPersistOutcome::DryRun(_)
    ));
    assert!(query_x11_sync_target(None, non_tmp).is_err());
}
