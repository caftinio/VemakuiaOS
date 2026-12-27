// Tests moved from src/gpu_clocks.rs (module `tests`). Compiled only in test builds.
use super::*;

pub(super) const EXTENDED: &str = r#"{
    "limits": {"current_w": 240, "default_w": 285, "min_w": 100, "max_w": 320},
    "unit": "gpu-power-limit.service", "unit_value": 240, "unit_state": "enabled",
    "card": "NVIDIA GeForce RTX 4070 Ti",
    "telemetry": {"pstate": "P3", "temp_c": 48, "fan_pct": 0, "power_draw_w": 19.6,
                  "cur_gr_mhz": 210, "cur_mem_mhz": 5001, "max_gr_mhz": 3105, "max_mem_mhz": 10501},
    "clocks": {"recommended_vram_floor_mhz": 5001, "min_mem_mhz": 405, "max_mem_mhz": 10501,
               "min_gr_mhz": 210, "max_gr_mhz": 3105, "supported_mem_clocks": [10501, 5001, 810, 405],
               "mode": "snappy", "vram_floor_mhz": 5001, "core_cap_mhz": 2500,
               "follow_power_plan": true, "boot_persisted": true, "on_battery": false}
}"#;

const LEGACY: &str = r#"{"limits": {"current_w": 240, "default_w": 285, "min_w": 100, "max_w": 320},
    "unit": "gpu-power-limit.service", "unit_value": 240, "unit_state": "enabled", "card": "GPU 0"}"#;

fn smi_line() -> &'static str {
    "NVIDIA GeForce RTX 4070 Ti, P8, 35, 0, 12.34, 210, 405, 3105, 10501"
}

#[test]
fn get_info_extended_format() {
    let h = parse_get_info(EXTENDED).unwrap();
    assert!(h.has_limits);
    let t = h.telemetry.unwrap();
    assert_eq!(t.name, "NVIDIA GeForce RTX 4070 Ti", "card name fills the telemetry name");
    assert_eq!((t.pstate.as_str(), t.temp_c, t.fan_pct, t.power_draw_w), ("P3", Some(48.0), Some(0.0), Some(19.6)));
    assert_eq!((t.cur_gr_mhz, t.cur_mem_mhz, t.max_gr_mhz, t.max_mem_mhz), (Some(210), Some(5001), Some(3105), Some(10501)));
    let c = h.clocks.unwrap();
    assert_eq!(c.mode, ClockMode::Snappy);
    assert_eq!((c.recommended_vram_floor_mhz, c.min_mem_mhz, c.max_mem_mhz), (5001, 405, 10501));
    assert_eq!((c.min_gr_mhz, c.max_gr_mhz), (210, 3105));
    assert_eq!(c.supported_mem_clocks, vec![10501, 5001, 810, 405]);
    assert_eq!((c.vram_floor_mhz, c.core_cap_mhz), (Some(5001), Some(2500)));
    assert!(c.follow_power_plan && c.boot_persisted && !c.on_battery);
}

#[test]
fn get_info_legacy_format_has_no_clocks() {
    let h = parse_get_info(LEGACY).unwrap();
    assert!(h.has_limits);
    assert_eq!(h.card, "GPU 0");
    assert!(h.telemetry.is_none() && h.clocks.is_none());
    assert!(parse_get_info("not json").is_none());
    assert!(parse_get_info("[1,2]").is_none());
}

#[test]
fn get_info_nulls_mean_stock_and_bad_clocks_are_dropped() {
    let h = parse_get_info(
        r#"{"clocks": {"min_mem_mhz": 405, "max_mem_mhz": 10501, "min_gr_mhz": 210, "max_gr_mhz": 3105,
            "supported_mem_clocks": [405, 10501, 5001, 5001], "mode": "weird", "vram_floor_mhz": null, "core_cap_mhz": 0}}"#,
    )
    .unwrap();
    let c = h.clocks.unwrap();
    assert_eq!(c.mode, ClockMode::Stock);
    assert_eq!((c.vram_floor_mhz, c.core_cap_mhz), (None, None));
    assert_eq!(c.supported_mem_clocks, vec![10501, 5001, 405], "sorted, deduplicated");
    assert_eq!(c.recommended_vram_floor_mhz, 5001, "derived when the helper leaves it out");
    let h = parse_get_info(r#"{"clocks": {"mode": "max"}}"#).unwrap();
    assert!(h.clocks.is_none(), "no range: unusable");
}

#[test]
fn gvariant_string_unwraps() {
    assert_eq!(unwrap_gvariant_string("('{\"a\": 1}',)\n").as_deref(), Some("{\"a\": 1}"));
    assert_eq!(unwrap_gvariant_string("(\"{\\\"it's\\\": 1}\",)").as_deref(), Some("{\"it's\": 1}"));
    assert_eq!(unwrap_gvariant_string("('{\"m\": \"it\\'s\"}',)").as_deref(), Some("{\"m\": \"it's\"}"));
    assert_eq!(unwrap_gvariant_string("(uint32 5,)"), None);
    let wrapped = format!("('{}',)", EXTENDED.replace('\n', " "));
    assert!(parse_get_info(&unwrap_gvariant_string(&wrapped).unwrap()).unwrap().clocks.is_some());
}

#[test]
fn smi_csv_parses_desktop_and_laptop_lines() {
    let t = parse_smi_telemetry_csv(smi_line()).unwrap();
    assert_eq!(t.name, "NVIDIA GeForce RTX 4070 Ti");
    assert_eq!(t.pstate, "P8");
    assert_eq!((t.temp_c, t.fan_pct, t.power_draw_w), (Some(35.0), Some(0.0), Some(12.34)));
    assert_eq!((t.cur_gr_mhz, t.cur_mem_mhz, t.max_gr_mhz, t.max_mem_mhz), (Some(210), Some(405), Some(3105), Some(10501)));

    let lap = parse_smi_telemetry_csv("NVIDIA GeForce RTX 4060 Laptop GPU, P8, 41, [N/A], [N/A], 210, 405, 3105, 8001").unwrap();
    assert_eq!((lap.fan_pct, lap.power_draw_w), (None, None), "laptop: no fan / power reading");
    assert_eq!(lap.max_mem_mhz, Some(8001));

    let comma = parse_smi_telemetry_csv("Vendor, Model X, P0, 60, 30, 100.5, 1500, 7000, 2000, 7000").unwrap();
    assert_eq!(comma.name, "Vendor, Model X");
    assert_eq!(comma.pstate, "P0");

    assert!(parse_smi_telemetry_csv("").is_none());
    assert!(parse_smi_telemetry_csv("a, b, c").is_none());
    assert!(parse_smi_telemetry_csv(", P8, 1, 2, 3, 4, 5, 6, 7").is_none(), "no name");
    assert!(parse_smi_telemetry_csv("Name, garbage, 1, 2, 3, 4, 5, 6, 7").is_none(), "no P-state column");
}

#[test]
fn supported_clocks_and_floor_recommendation() {
    let mems = parse_supported_clocks("10501\n10501\n5001\n810\n405\n\n[N/A]\n");
    assert_eq!(mems, vec![10501, 5001, 810, 405]);
    assert_eq!(recommend_floor(&mems, 10501), 5001);
    // A real RTX 4070 Ti list: P2's 10251 MHz must not win over P3's 5001 MHz.
    let real = parse_supported_clocks("10501\n10251\n5001\n810\n405\n");
    assert_eq!(recommend_floor(&real, 10501), 5001);
    assert_eq!(recommend_floor(&[7000, 810, 405], 7000), 7000, "nothing between: the maximum");
    assert_eq!(recommend_floor(&[], 9000), 9000);
}

#[test]
fn fallback_builds_a_read_only_policy() {
    let t = parse_smi_telemetry_csv(smi_line()).unwrap();
    let st = combine(
        parse_get_info(LEGACY),
        || Some(t.clone()),
        || (vec![10501, 5001, 810, 405], vec![3105, 1500, 210]),
        PowerMizerConfig::default(),
        None,
    )
    .unwrap();
    assert_eq!((st.telemetry_source, st.clocks_source, st.helper_clocks), (Source::NvidiaSmi, Source::NvidiaSmi, false));
    let c = st.clocks.as_ref().unwrap();
    assert_eq!((c.min_mem_mhz, c.max_mem_mhz, c.min_gr_mhz, c.max_gr_mhz, c.recommended_vram_floor_mhz), (405, 10501, 210, 3105, 5001));
    assert_eq!(c.mode, ClockMode::Stock);
    let rows = telemetry_rows(&st);
    assert_eq!(rows[0], ("GPU & P-State", "NVIDIA GeForce RTX 4070 Ti · P8".to_string()));
    assert!(rows.iter().any(|(k, v)| *k == "Source" && v.contains("read-only")));

    // Helper with everything: no smi call at all.
    let st = combine(parse_get_info(EXTENDED), || panic!("smi not needed"), || panic!("not needed"), PowerMizerConfig::default(), Some(1)).unwrap();
    assert_eq!((st.telemetry_source, st.clocks_source, st.helper_clocks), (Source::Helper, Source::Helper, true));
    assert_eq!(st.powermizer_active(), 1, "the live driver value wins");
    let rows = telemetry_rows(&st);
    let get = |k: &str| rows.iter().find(|(kk, _)| *kk == k).map(|(_, v)| v.clone()).unwrap();
    assert_eq!(get("GPU & P-State"), "NVIDIA GeForce RTX 4070 Ti · P3");
    assert_eq!(get("Thermals & Power"), "48 °C · Fan 0% · 19.6 W");
    assert_eq!(get("Core Clock"), "210 MHz live (max 3105 MHz · cap 2500 MHz)");
    assert_eq!(get("VRAM Clock"), "5001 MHz live (floor 5001 MHz · max 10501 MHz)");
    assert_eq!(get("Mode & Boot"), "Snappy P3 · Follows Power Plan · Boot enabled (AC only)");
    assert!(!rows.iter().any(|(k, _)| *k == "Source"));

    // Nothing at all: no section data.
    assert!(combine(None, || None, || (vec![], vec![]), PowerMizerConfig::default(), None).is_none());
}

#[test]
fn draft_presets_resolve_to_the_contract() {
    let c = parse_get_info(EXTENDED).unwrap().clocks.unwrap();
    let cur = ClockDraft::from_info(&c);
    assert_eq!(cur.request(&c), (ClockMode::Snappy, 5001, 2500, true));
    assert!(!cur.differs(&c));
    let mut d = cur;
    d.mode = ClockMode::Stock;
    assert_eq!(d.request(&c).1, 0);
    assert!(d.differs(&c));
    d.mode = ClockMode::Max;
    assert_eq!(d.request(&c).1, 10501);
    d.cap_on = false;
    assert_eq!(d.request(&c).2, 0, "unlimited = 0");
    d.nudge_floor(&c, true);
    assert_eq!(d.mode, ClockMode::Custom, "nudging the floor picks Custom");
    assert_eq!(d.vram_floor, 5251);
    d.vram_floor = 10400;
    d.nudge_floor(&c, true);
    assert_eq!(d.vram_floor, 10501, "clamped to the card maximum");
    d.vram_floor = 500;
    d.nudge_floor(&c, false);
    assert_eq!(d.vram_floor, 405);
    d.nudge_cap(&c, false);
    assert!(d.cap_on);
    assert_eq!(d.core_cap, 2450);
    d.core_cap = 99_999;
    assert_eq!(d.request(&c).2, 3105);

    // Stock card: the default draft is the stock call, boot on.
    let stock = ClockInfo { mode: ClockMode::Stock, vram_floor_mhz: None, core_cap_mhz: None, boot_persisted: false, ..c.clone() };
    let d = ClockDraft::from_info(&stock);
    assert_eq!(d.request(&stock), (ClockMode::Stock, 0, 0, true));
    assert_eq!(d.core_cap, 2500);
    let tiny = ClockInfo { max_gr_mhz: 1800, ..stock };
    assert_eq!(ClockDraft::from_info(&tiny).core_cap, 1800, "default cap clamped to the card");
}

#[test]
fn powermizer_config_round_trip() {
    let dir = std::env::temp_dir().join(format!("thanksos-gpu-pm-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = dir.join("settings").join("gpu.json");
    assert_eq!(load_powermizer_from(&p), PowerMizerConfig { mode: 2, follow_plan: true }, "defaults");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, r#"{"other": "kept"}"#).unwrap();
    save_powermizer_to(&p, PowerMizerConfig { mode: 1, follow_plan: false }).unwrap();
    assert_eq!(load_powermizer_from(&p), PowerMizerConfig { mode: 1, follow_plan: false });
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(v["powermizer_mode"], json!(1));
    assert_eq!(v["powermizer_follow_plan"], json!(false));
    assert_eq!(v["other"], json!("kept"));
    save_powermizer_to(&p, PowerMizerConfig { mode: 0, follow_plan: true }).unwrap();
    assert_eq!(load_powermizer_from(&p), PowerMizerConfig { mode: 0, follow_plan: true });
    std::fs::write(&p, r#"{"powermizer_mode": 7, "powermizer_follow_plan": "x"}"#).unwrap();
    assert_eq!(load_powermizer_from(&p), PowerMizerConfig::default(), "bad values fall back");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(parse_powermizer_query("2\n"), Some(2));
    assert_eq!(parse_powermizer_query("  0"), Some(0));
    assert_eq!(parse_powermizer_query("5"), None);
    assert_eq!(parse_powermizer_query(""), None);
}

#[test]
fn writers_dry_run_in_sandbox_and_answers_parse() {
    if backends::is_sandboxed() {
        assert!(set_clock_policy((ClockMode::Snappy, 5001, 0, true)).unwrap().starts_with("Dry-run:"));
        assert!(set_powermizer(1, true).unwrap().starts_with("Dry-run:"));
        assert!(set_powermizer_follow(PowerMizerConfig::default()).unwrap().starts_with("Dry-run:"));
    }
    assert_eq!(parse_set_answer(r#"{"ok": true, "message": "Snappy on"}"#), Some(Ok("Snappy on".into())));
    assert_eq!(parse_set_answer(r#"{"ok": false, "message": "bad floor"}"#), Some(Err("bad floor".into())));
    assert_eq!(parse_set_answer(r#"{"error": "denied"}"#), Some(Err("denied".into())));
    assert!(parse_set_answer("x").is_none());
    assert_eq!(describe_request((ClockMode::Stock, 0, 0, false)), "Power Saver (Stock): stock VRAM, core unlimited");
}
