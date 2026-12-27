// Tests moved from src/ui_dialogs.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn appguard_options_fit_on_one_line_in_both_languages_at_every_scale() {
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let opts = appguard_option_rows(&crate::live::AppGuardStatus::default());
    for uk in [false, true] {
        for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
            let mut m = |t: &str, pt: f32, role: FontRole| text.measure_width(t, pt, scale, role);
            let (lw, lh) = appguard_dialog_size(&opts, uk, scale, &mut m);
            assert!(lw >= 600, "{uk} {scale}");
            // The row geometry of the drawing code, in physical px.
            let (w, h) = (px(lw, scale), px(lh, scale));
            let pad = px(16, scale);
            let row_w = w - pad * 2;
            let tx = pad + px(14, scale);
            let sw_x = pad + row_w - px(14, scale) - px(44, scale);
            let tw = option_text_width(sw_x, tx, scale);
            for o in &opts {
                let (title, detail) = if uk { (o.2, o.4) } else { (o.1, o.3) };
                let t = m(title, 12.5, FontRole::UiBold);
                let d = m(detail, 11.0, FontRole::UiRegular);
                assert!(t <= tw && d <= tw, "{uk} {scale}: {title} {t} / {detail} {d} > {tw}");
                // The text ends before the switch.
                assert!(tx + t.max(d) < sw_x, "{uk} {scale}: {title}");
            }
            // Every row and the button strip fit in the height.
            let rows_end = pad + opts.len() as i32 * (px(58, scale) + px(6, scale));
            assert!(rows_end <= h - px(54, scale), "{uk} {scale}: {rows_end} > {}", h - px(54, scale));
        }
    }
}

#[test]
fn option_text_minimum_scales_with_the_ui() {
    // Plenty of room: the room itself.
    assert_eq!(option_text_width(500, 100, 2.0), 500 - 100 - 20);
    // No room: 40 logical px at every scale, rounded (never truncated).
    for (scale, want) in [(1.0f32, 40), (1.25, 50), (1.5, 60), (1.75, 70), (2.0, 80)] {
        assert_eq!(option_text_width(0, 100, scale), want, "{scale}");
    }
}

#[test]
fn test_rule_editor_preserves_remote_ports_local_addresses_interface_and_desc() {
    let existing = FwRule {
        id: "r1".into(),
        name: "Custom Rule".into(),
        group: "Services".into(),
        description: "Keep this description".into(),
        direction: "in".into(),
        action: "allow".into(),
        protocol: "tcp".into(),
        local_ports: "8080".into(),
        remote_ports: "50000:50100".into(),
        local_addresses: vec!["10.1.2.50".into()],
        remote_addresses: vec!["10.1.2.0/24".into()],
        profiles: vec!["private".into()],
        app: String::new(),
        program: String::new(),
        interface: "enp1s0".into(),
        origin: "thanksos-firewall".into(),
        enabled: true,
        status: "active".into(),
        route: false,
    };
    let payload = build_rule_editor_payload(&RuleEditorPayloadInput {
        existing: Some(&existing),
        default_dir: "in",
        allow_prefill: None,
        ports_locked: false,
        name: "Custom Rule",
        ports: "8443",
        remote_addrs: "10.1.2.0/24",
        group: "Services",
        action: "allow",
        proto: "tcp",
        prof_priv: true,
        prof_pub: false,
        enabled: true,
    });
    assert_eq!(payload["local_ports"], "8443");
    assert_eq!(payload["remote_ports"], "50000:50100");
    assert_eq!(payload["local_addresses"], json!(["10.1.2.50"]));
    assert_eq!(payload["interface"], "enp1s0");
    assert_eq!(payload["description"], "Keep this description");
}

#[test]
fn test_outbound_presets_set_remote_ports_and_sensitive_presets_default_private() {
    for (tag, port) in [
        ("pre_ssh", "22"),
        ("pre_http", "80"),
        ("pre_https", "443"),
        ("pre_samba", "445"),
    ] {
        let mut name = String::new();
        let mut ports = String::new();
        let mut proto = "tcp".to_string();
        let mut prof_priv = true;
        let mut prof_pub = true;
        apply_rule_preset(
            tag,
            true,
            false,
            &mut name,
            &mut ports,
            &mut proto,
            &mut prof_priv,
            &mut prof_pub,
        );
        if matches!(tag, "pre_ssh" | "pre_samba") {
            assert!(prof_priv && !prof_pub, "{tag} should default to private only");
        }
        let payload = build_rule_editor_payload(&RuleEditorPayloadInput {
            existing: None,
            default_dir: "out",
            allow_prefill: None,
            ports_locked: false,
            name: &name,
            ports: &ports,
            remote_addrs: "",
            group: "",
            action: "allow",
            proto: &proto,
            prof_priv,
            prof_pub,
            enabled: true,
        });
        assert_eq!(payload["direction"], "out");
        assert_eq!(payload["remote_ports"], port);
        assert_eq!(payload["local_ports"], "");
    }
}
