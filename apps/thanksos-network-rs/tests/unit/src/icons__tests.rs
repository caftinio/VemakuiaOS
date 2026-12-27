// Tests moved from src/icons.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_all_slots_rasterize() {
    let mut cache = NetIconCache::new();
    for slot in [
        "network.nav-status",
        "network.nav-ethernet",
        "network.nav-wifi",
        "network.nav-airplane",
        "network.nav-hotspot",
        "network.nav-vpn",
        "network.nav-proxy",
        "network.status-pc",
        "network.status-link",
        "network.status-internet",
        "network.status-no-internet",
        "network.adapter-ethernet",
        "network.adapter-ethernet-warn",
        "network.adapter-ethernet-off",
        "network.adapter-wifi",
        "network.adapter-wifi-warn",
        "network.adapter-wifi-off",
        "network.adapter-vpn",
        "network.adapter-usb-tether",
        "network.adapter-usb-tether-warn",
        "network.adapter-usb-tether-off",
        "network.adapter-other",
        "network.wifi-4",
        "network.wifi-2-lock",
        "network.wifi-3-warn",
        "network.wifi-hidden",
        "network.show-key",
        "network.warning",
        "network.ok",
        "network.fail",
        "network.tool-disable",
        "network.tool-diagnose",
        "network.tool-rename",
        "network.tool-status",
        "network.tool-properties",
    ] {
        let pix = cache
            .get(slot, 32, (255, 255, 255))
            .unwrap_or_else(|| panic!("slot {slot} failed"));
        assert_eq!(pix.w, 32);
        assert_eq!(pix.h, 32);
        assert!(pix.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    }
}
