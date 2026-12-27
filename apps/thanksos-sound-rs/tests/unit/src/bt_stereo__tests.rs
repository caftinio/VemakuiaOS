// Tests moved from src/bt_stereo.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn temp_cfg(tag: &str) -> PathBuf {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "thanksos-bt-stereo-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_bt_stereo_lock_roundtrip_write_read_remove() {
    let cfg = temp_cfg("roundtrip");
    assert!(!bt_stereo_lock_enabled(&cfg));

    set_bt_stereo_lock(&cfg, true).unwrap();
    assert!(bt_stereo_lock_enabled(&cfg));

    let path = conf_path(&cfg);
    assert!(path.is_file());
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(text, CONF_CONTENT);
    assert!(text.contains("wireplumber.settings = {"));
    assert!(text.contains("bluetooth.autoswitch-to-headset-profile = false"));

    // Reload in unit tests must be a safe no-op.
    assert!(!may_reload_wireplumber());
    assert!(set_bt_stereo_lock_and_reload(&cfg, true).is_ok());

    // Disabling removes the file cleanly and is idempotent.
    set_bt_stereo_lock(&cfg, false).unwrap();
    assert!(!path.exists());
    assert!(!bt_stereo_lock_enabled(&cfg));
    set_bt_stereo_lock(&cfg, false).unwrap();

    let _ = fs::remove_dir_all(&cfg);
}

#[test]
fn test_is_bluetooth_sink_detection() {
    assert!(is_bluetooth_sink_name("bluez_output.AA_BB_CC.a2dp-sink", "WH-1000XM5"));
    assert!(is_bluetooth_sink_name("bluez_sink.11_22.headset_head_unit", "Headset"));
    assert!(is_bluetooth_sink_name("alsa_output.0", "Bluetooth Audio"));
    assert!(!is_bluetooth_sink_name("alsa_output.pci-0000_0b_00.4.analog-stereo", "Speakers"));
}
