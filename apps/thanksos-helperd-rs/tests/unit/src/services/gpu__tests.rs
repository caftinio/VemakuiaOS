// Tests moved from src/services/gpu.rs (module `tests`). Compiled only in test builds.
    use super::*;
    use crate::testing::{fail, ok, refusals, temp_root, Bench, MockRunner, TempRoot};

    /// Two cards; the second one drives the screen.
    fn two_cards(tag: &str) -> (TempRoot, Arc<MockRunner>) {
        let r = temp_root(tag);
        r.write("/sys/bus/pci/devices/0000:2b:00.0/boot_vga", "1\n");
        (r, tool("0, 00000000:0A:00.0, Card A\n1, 00000000:2B:00.0, Card B\n"))
    }

    fn tool(list: &'static str) -> Arc<MockRunner> {
        MockRunner::new(move |t, a| match (t, a) {
            (Tool::GpuSmi, [q, ..]) if q.starts_with("--query-gpu=index") => ok(list),
            (Tool::GpuSmi, ["-i", _, q, _]) if q.starts_with("--query-gpu=power") => ok("240.00, 285.00, 100.00, 320.00\n"),
            (Tool::GpuSmi, ["-i", _, "-pl", _]) | (Tool::Systemctl, _) => ok(""),
            other => fail(&format!("{other:?}")),
        })
    }

    fn bench(r: &TempRoot, run: &Arc<MockRunner>) -> Bench {
        Bench::new(&r.config(), Arc::new(Gpu::new(r.config(), run.clone())))
    }

    #[test]
    fn the_limit_is_set_for_the_screen_card_and_kept() {
        let (r, run) = two_cards("gpu-new");
        let b = bench(&r, &run);
        assert_eq!(b.json("GetInfo", &())["card"], json!({"bus": "00000000:2B:00.0", "index": 1, "name": "Card B", "cards": 2}));
        let v = b.json("SetPowerLimit", &(200u32,));
        assert_eq!((&v["applied"], &v["previous"], &v["persisted"]), (&json!(200), &json!(240.0), &json!(true)));
        assert!(run.lines().contains(&"GpuSmi -i 00000000:2B:00.0 -pl 200".to_string()));
        assert!(run.lines().contains(&format!("Systemctl enable {UNIT_NAME}")));
        assert!(r.read(UNIT).contains("\nExecStart=/usr/bin/nvidia-smi -i 00000000:2B:00.0 -pl 200\n"));
        let i = b.json("GetInfo", &());
        assert_eq!((&i["unit_state"], &i["unit_value"]), (&json!("ours"), &json!(200.0)));
        // The next change edits only the number.
        b.json("SetPowerLimit", &(210u32,));
        assert_eq!(r.read(UNIT), new_unit("00000000:2B:00.0", 210));
        assert!(r.read("/var/lib/thanksos-settings/gpu-power-limit.service.original").contains("-pl 200"));
    }

    #[test]
    fn a_unit_for_other_cards_is_left_alone() {
        for text in [
            "[Service]\nExecStart=/usr/bin/nvidia-smi -pl 200\n",
            "[Service]\nExecStart=/usr/bin/nvidia-smi -i 0 -pl 200\n",
            "[Service]\nExecStart=/bin/sh -c 'nvidia-smi -pl 200'\n",
            "[Service]\nExecStart=/usr/bin/nvidia-smi -i 1 -pl 200\nExecStart=/usr/bin/nvidia-smi -i 1 -pl 210\n",
        ] {
            let (r, run) = two_cards("gpu-foreign");
            r.write(UNIT, text);
            let v = bench(&r, &run).json("SetPowerLimit", &(150u32,));
            assert_eq!(v["persisted"], false, "{text}");
            assert_eq!(r.read(UNIT), text);
        }
        // With one card, a line without a card number is that card's.
        let r = temp_root("gpu-one");
        r.write(UNIT, "[Unit]\nDescription=x\n\n[Service]\nExecStart=/usr/bin/nvidia-smi  -pl 200.5\n");
        let v = bench(&r, &tool("0, 0000:01:00.0, Card\n")).json("SetPowerLimit", &(150u32,));
        assert_eq!(v["persisted"], true);
        assert_eq!(r.read(UNIT), format!(
            "[Unit]\nDescription=x\n{}\n\n[Service]\nExecStart=/usr/bin/nvidia-smi  -pl 150\n", CONDITIONS.join("\n")
        ));
    }

    #[test]
    fn values_outside_the_range_and_missing_cards_never_change_the_card() {
        let (r, run) = two_cards("gpu-range");
        let b = bench(&r, &run);
        // Zero is rejected syntactically before Polkit without spawning nvidia-smi.
        assert_eq!(b.error("SetPowerLimit", &(0u32,)), "Invalid");
        assert!(b.auth.asked.lock().unwrap().is_empty() && run.lines().is_empty());
        // Card-dependent range checks happen after authorization without applying -pl.
        for w in [99u32, 321, u32::MAX] {
            assert_eq!(b.error("SetPowerLimit", &(w,)), "Invalid", "{w}");
        }
        for list in ["", "0, --help, x\n"] {
            let b = bench(&r, &tool(list));
            assert_eq!(b.error("SetPowerLimit", &(200u32,)), "Failed");
        }
        assert!(!run.lines().iter().any(|l| l.contains("-pl")));
        assert!(!r.path(UNIT).exists());
    }

    #[test]
    fn refused_callers_change_nothing() {
        for (answer, gate, kind) in refusals() {
            let (r, run) = two_cards("gpu-deny");
            let b = Bench::with(&r.config(), Arc::new(Gpu::new(r.config(), run.clone())), answer, gate);
            assert_eq!(b.error("SetPowerLimit", &(200u32,)), kind);
            assert!(!run.lines().iter().any(|l| l.contains("-pl")) && !r.path(UNIT).exists());
        }
    }

    // ---- Clock policy ----

    const BUS: &str = "00000000:01:00.0";
    const CARD_4070TI: &str = "10501\n10251\n5001\n810\n405\n";
    const TELEMETRY_4070TI: &str = "P3, 48, 0, 19.60, 210, 5001, 3105, 10501\n";

    /// One card with the given memory clock list (`None` = the tool cannot list them) and telemetry.
    fn clock_tool(supported: Option<&'static str>, telemetry: &'static str) -> Arc<MockRunner> {
        MockRunner::new(move |t, a| match (t, a) {
            (Tool::GpuSmi, [q, ..]) if q.starts_with("--query-gpu=index") => ok("0, 00000000:01:00.0, Card\n"),
            (Tool::GpuSmi, ["-i", _, q, _]) if q.starts_with("--query-gpu=power") => ok("240.00, 285.00, 100.00, 320.00\n"),
            (Tool::GpuSmi, ["-i", _, q, _]) if *q == TELEMETRY => ok(telemetry),
            (Tool::GpuSmi, ["-i", _, "--query-supported-clocks=mem", _]) => match supported {
                Some(s) => ok(s),
                None => fail("Not Supported"),
            },
            (Tool::GpuSmi, ["-i", _, "-lmc" | "-lgc", _]) | (Tool::GpuSmi, ["-i", _, "-rmc" | "-rgc"]) => ok(""),
            (Tool::Systemctl, _) => ok(""),
            other => fail(&format!("{other:?}")),
        })
    }

    fn rtx(tag: &str) -> (TempRoot, Arc<MockRunner>) {
        (temp_root(tag), clock_tool(Some(CARD_4070TI), TELEMETRY_4070TI))
    }

    /// The clock calls only, without the card bus.
    fn clock_calls(run: &MockRunner) -> Vec<String> {
        run.lines()
            .into_iter()
            .filter_map(|l| l.strip_prefix(&format!("GpuSmi -i {BUS} ")).map(str::to_string))
            .filter(|l| !l.starts_with("--"))
            .collect()
    }

    fn laptop(r: &TempRoot, plugged: bool) {
        r.write("/sys/class/power_supply/BAT0/type", "Battery\n");
        r.write("/sys/class/power_supply/AC/type", "Mains\n");
        r.write("/sys/class/power_supply/AC/online", if plugged { "1\n" } else { "0\n" });
        // A wireless mouse battery is not the computer's.
        r.write("/sys/class/power_supply/hid-mouse/type", "Battery\n");
        r.write("/sys/class/power_supply/hid-mouse/scope", "Device\n");
    }

    #[test]
    fn the_vram_floor_follows_each_cards_own_clock_table() {
        // A 4070 Ti class card, a 3060 class card, a smaller card.
        assert_eq!(recommended_vram_floor_mhz(&[405, 810, 5001, 10251, 10501], 10501), 5001);
        assert_eq!(recommended_vram_floor_mhz(&[405, 810, 5001, 7501], 7501), 5001);
        assert_eq!(recommended_vram_floor_mhz(&[405, 810, 3500, 7000], 7000), 3500);
        // No list: half the highest, at least 1500, never above the highest.
        assert_eq!(recommended_vram_floor_mhz(&[], 10501), 5250);
        assert_eq!(recommended_vram_floor_mhz(&[], 2000), 1500);
        assert_eq!(recommended_vram_floor_mhz(&[], 1200), 1200);
        // Clocks above the highest are never chosen.
        assert_eq!(recommended_vram_floor_mhz(&[405, 4000, 9000], 8000), 4000);
        assert_eq!(parse_clock_list("10501\n5001\n405\n5001\n[N/A]\n\n"), vec![405, 5001, 10501]);
    }

    #[test]
    fn get_info_keeps_the_old_keys_and_adds_telemetry_and_clocks() {
        let (r, run) = rtx("gpu-info");
        let i = bench(&r, &run).json("GetInfo", &());
        assert_eq!(i["limits"]["current"], json!(240.0));
        assert_eq!((&i["unit_state"], &i["card"]["bus"]), (&json!("missing"), &json!(BUS)));
        assert_eq!(i["telemetry"], json!({
            "pstate": "P3", "temp_c": 48, "fan_pct": 0, "power_draw_w": 19.6, "cur_gr_mhz": 210,
            "cur_mem_mhz": 5001, "max_gr_mhz": 3105, "max_mem_mhz": 10501,
        }));
        let c = &i["clocks"];
        assert_eq!(c["recommended_vram_floor_mhz"], 5001);
        assert_eq!((&c["min_mem_mhz"], &c["max_mem_mhz"], &c["min_gr_mhz"], &c["max_gr_mhz"]),
            (&json!(405), &json!(10501), &json!(210), &json!(3105)));
        assert_eq!(c["supported_mem_clocks"], json!([405, 810, 5001, 10251, 10501]));
        assert_eq!((&c["mode"], &c["vram_floor_mhz"], &c["core_cap_mhz"]), (&json!("stock"), &Value::Null, &Value::Null));
        assert_eq!((&c["follow_power_plan"], &c["boot_persisted"], &c["on_battery"]), (&json!(true), &json!(false), &json!(false)));
        assert_eq!(c["form_factor"], "desktop");
        // Partial telemetry and no clock list: what is known, nothing invented.
        let run = clock_tool(None, "P8, 35, [N/A], [N/A], 210, 405, 2100, 7001\n");
        let i = bench(&r, &run).json("GetInfo", &());
        assert_eq!((&i["telemetry"]["fan_pct"], &i["telemetry"]["power_draw_w"]), (&Value::Null, &Value::Null));
        assert_eq!(i["clocks"]["recommended_vram_floor_mhz"], 3500);
        assert_eq!(i["clocks"]["supported_mem_clocks"], json!([]));
        // An older card tool that answers neither: the old reply, with empty extras.
        let i = bench(&r, &tool("0, 00000000:01:00.0, Card\n")).json("GetInfo", &());
        assert_eq!((&i["telemetry"], &i["clocks"]["recommended_vram_floor_mhz"]), (&Value::Null, &Value::Null));
        assert_eq!(i["limits"]["max"], json!(320.0));
    }

    #[test]
    fn set_clock_policy_modes_reach_the_card_and_are_kept() {
        let cases: [(&str, u32, u32, &[&str]); 7] = [
            ("snappy", 0, 0, &["-lmc 5001,10501", "-rgc"]),
            ("snappy", 9999, 2400, &["-lmc 5001,10501", "-lgc 210,2400"]),
            ("max", 0, 0, &["-lmc 10501,10501", "-rgc"]),
            ("max", 0, 2800, &["-lmc 10501,10501", "-lgc 210,2800"]),
            ("custom", 810, 0, &["-lmc 810,10501", "-rgc"]),
            ("custom", 0, 1500, &["-rmc", "-lgc 210,1500"]),
            ("stock", 0, 2000, &["-rmc", "-lgc 210,2000"]),
        ];
        for (mode, floor, cap, want) in cases {
            let (r, run) = rtx("gpu-modes");
            let b = bench(&r, &run);
            let v = b.json("SetClockPolicy", &(mode, floor, cap, false));
            assert_eq!(clock_calls(&run), want.to_vec(), "{mode} {floor} {cap}");
            assert_eq!(v["persisted"], false);
            assert_eq!(b.auth.asked.lock().unwrap()[0], (ACTION.to_string(), true));
            // persist == false stays strictly in daemon runtime memory and never writes CLOCK_FILE.
            assert!(!r.path(CLOCK_FILE).exists(), "persist=false must not write {CLOCK_FILE}");
            let c = &b.json("GetInfo", &())["clocks"];
            assert_eq!((&c["mode"], &c["core_cap_mhz"]), (&json!(mode), &json!((cap > 0).then_some(cap))));
            assert_eq!(c["follow_power_plan"], mode != "custom", "{mode}");
            assert!(!r.path(CLOCK_UNIT).exists());
        }
    }

    #[test]
    fn a_kept_policy_gets_its_boot_unit_and_stock_removes_it() {
        let (r, run) = rtx("gpu-persist");
        let b = bench(&r, &run);
        let v = b.json("SetClockPolicy", &("snappy", 0u32, 0u32, true));
        assert_eq!(v["persisted"], true);
        assert_eq!(b.auth.asked.lock().unwrap().last().map(|a| a.0.as_str()), Some(CLOCK_POLICY_ACTION));
        let unit = r.read(CLOCK_UNIT);
        // One unit for NVIDIA, AMD, Intel and hybrid laptops: no NVIDIA-only conditions.
        assert!(!unit.contains("nvidiactl") && !unit.contains("ConditionPathExists=/usr/bin/nvidia-smi"));
        for line in ["ConditionPathExists=/sys/class/drm", "ConditionACPower=true", "ExecStart=/usr/libexec/thanksos/thanksos-helperd --gpu-boot-apply"] {
            assert!(unit.contains(&format!("\n{line}\n")), "{line}");
        }
        assert!(run.lines().contains(&format!("Systemctl enable {CLOCK_UNIT_NAME}")));
        assert_eq!(b.json("GetInfo", &())["clocks"]["boot_persisted"], true);
        // Stock without a cap needs nothing at boot, even when asked to keep it.
        b.json("SetClockPolicy", &("stock", 0u32, 0u32, true));
        assert!(!r.path(CLOCK_UNIT).exists());
        assert!(run.lines().contains(&format!("Systemctl disable {CLOCK_UNIT_NAME}")));
        // Stock with a cap is kept; persist = false removes it again.
        b.json("SetClockPolicy", &("stock", 0u32, 2000u32, true));
        assert!(r.path(CLOCK_UNIT).exists());
        b.json("SetClockPolicy", &("max", 0u32, 0u32, false));
        assert!(!r.path(CLOCK_UNIT).exists());
        // A unit of that name that is not this helper's is left alone.
        r.write(CLOCK_UNIT, "[Service]\nExecStart=/usr/bin/true\n");
        assert_eq!(b.json("SetClockPolicy", &("snappy", 0u32, 0u32, true))["persisted"], false);
        assert_eq!(r.read(CLOCK_UNIT), "[Service]\nExecStart=/usr/bin/true\n");
    }

    #[test]
    fn clock_values_outside_the_card_and_unknown_modes_never_change_the_card() {
        let (r, run) = rtx("gpu-clock-range");
        let b = bench(&r, &run);
        // Unknown modes are rejected syntactically before Polkit without spawning nvidia-smi.
        for mode in ["turbo", ""] {
            assert_eq!(b.error("SetClockPolicy", &(mode, 0u32, 0u32, true)), "Invalid", "{mode}");
        }
        assert!(b.auth.asked.lock().unwrap().is_empty() && run.lines().is_empty());
        // Card-dependent bounds are rejected post-auth without applying clocks or writing files.
        for (mode, floor, cap) in [
            ("custom", 404u32, 0u32), ("custom", 10502, 0), ("custom", u32::MAX, 0),
            ("snappy", 0, 209), ("snappy", 0, 3106), ("max", 0, u32::MAX), ("stock", 0, 1),
        ] {
            assert_eq!(b.error("SetClockPolicy", &(mode, floor, cap, true)), "Invalid", "{mode} {floor} {cap}");
        }
        assert!(clock_calls(&run).is_empty());
        assert!(!r.path(CLOCK_FILE).exists() && !r.path(CLOCK_UNIT).exists());
        for (answer, gate, kind) in refusals() {
            let b = Bench::with(&r.config(), Arc::new(Gpu::new(r.config(), run.clone())), answer, gate);
            run.calls.lock().unwrap().clear();
            assert_eq!(b.error("SetClockPolicy", &("max", 0u32, 0u32, true)), kind);
            // Denied callers never even spawn nvidia-smi.
            assert!(run.lines().is_empty(), "refused caller must not spawn nvidia-smi");
        }
        assert!(clock_calls(&run).is_empty() && !r.path(CLOCK_FILE).exists());
    }

    #[test]
    fn power_plans_pick_fixed_policies_on_ac_power() {
        for (plan, mode, want) in [
            // On AC power the anti-jelly floor stays even on power-saver (no explicit stock choice).
            ("power-saver", "snappy", ["-lmc 5001,10501", "-rgc"]),
            ("balanced", "snappy", ["-lmc 5001,10501", "-rgc"]),
            ("performance", "snappy", ["-lmc 5001,10501", "-rgc"]),
            ("max-performance", "max", ["-lmc 10501,10501", "-rgc"]),
        ] {
            let (r, run) = rtx("gpu-plan");
            laptop(&r, true);
            let b = bench(&r, &run);
            let v = b.json("ApplyPowerPlan", &(plan,));
            assert_eq!((&v["applied_mode"], &v["on_battery"], &v["saved"]), (&json!(mode), &json!(false), &json!(false)), "{plan}");
            assert!(!r.path(CLOCK_FILE).exists(), "ApplyPowerPlan must not write persistent {CLOCK_FILE}");
            assert_eq!(clock_calls(&run), want.to_vec(), "{plan}");
            assert_eq!(b.auth.asked.lock().unwrap().last().map(|a| a.0.as_str()), Some(PLAN_ACTION));
            let c = &b.json("GetInfo", &())["clocks"];
            assert_eq!((&c["mode"], &c["plan"], &c["follow_power_plan"]), (&json!(mode), &json!(plan), &json!(true)));
        }
        // Refused callers never change clocks on ApplyPowerPlan.
        for (answer, gate, kind) in refusals() {
            let (r, run) = rtx("gpu-plan-deny");
            let b = Bench::with(&r.config(), Arc::new(Gpu::new(r.config(), run.clone())), answer, gate);
            assert_eq!(b.error("ApplyPowerPlan", &("balanced",)), kind);
            assert!(clock_calls(&run).is_empty());
        }
        // The user's core cap stays; a cap the card no longer has is dropped.
        for (cap, want) in [(2400, "-lgc 210,2400"), (9000, "-rgc")] {
            let (r, run) = rtx("gpu-plan-cap");
            r.write(CLOCK_FILE, &format!("{{\"mode\": \"snappy\", \"core_cap_mhz\": {cap}, \"follow_power_plan\": true}}"));
            bench(&r, &run).json("ApplyPowerPlan", &("max-performance",));
            assert_eq!(clock_calls(&run), ["-lmc 10501,10501", want]);
        }
        let (r, run) = rtx("gpu-plan-bad");
        for plan in ["turbo", "", "5001", "max-performance "] {
            assert_eq!(bench(&r, &run).error("ApplyPowerPlan", &(plan,)), "Invalid", "{plan:?}");
        }
        assert!(run.lines().is_empty());
    }

    #[test]
    fn power_plans_respect_the_battery_and_the_users_own_clocks() {
        let (r, run) = rtx("gpu-plan-battery");
        laptop(&r, false);
        let b = bench(&r, &run);
        assert_eq!(b.json("GetInfo", &())["clocks"]["on_battery"], true);
        assert_eq!(b.json("GetInfo", &())["clocks"]["form_factor"], "laptop");
        let v = b.json("ApplyPowerPlan", &("max-performance",));
        assert_eq!((&v["applied_mode"], &v["on_battery"]), (&json!("stock"), &json!(true)));
        assert_eq!(clock_calls(&run), ["-rmc"]);
        // A custom override is never touched by a plan.
        let (r, run) = rtx("gpu-plan-custom");
        let b = bench(&r, &run);
        b.json("SetClockPolicy", &("custom", 810u32, 1800u32, false));
        let kept = r.read(CLOCK_FILE);
        run.calls.lock().unwrap().clear();
        for plan in PLANS {
            let v = b.json("ApplyPowerPlan", &(*plan,));
            assert_eq!((&v["skipped"], &v["reason"]), (&json!(true), &json!("custom_override_active")));
        }
        assert!(clock_calls(&run).is_empty() && r.read(CLOCK_FILE) == kept);
        // Back to a plan mode: the plans follow again (power-saver on AC keeps the snappy floor).
        b.json("SetClockPolicy", &("snappy", 0u32, 0u32, false));
        assert_eq!(b.json("ApplyPowerPlan", &("power-saver",))["applied_mode"], "snappy");
        // The user's own runtime stock choice frees the floor.
        b.json("SetClockPolicy", &("stock", 0u32, 0u32, false));
        run.calls.lock().unwrap().clear();
        assert_eq!(b.json("ApplyPowerPlan", &("power-saver",))["applied_mode"], "stock");
        assert_eq!(clock_calls(&run), ["-rmc", "-rgc"]);
    }

    #[test]
    fn an_ac_desktop_never_loses_the_anti_jelly_floor_to_a_plan() {
        // Desktop (no battery), kept snappy policy with the 5001 MHz floor: power-saver keeps it.
        let (r, run) = rtx("gpu-jelly-desktop");
        r.write(CLOCK_FILE, r#"{"mode": "snappy", "vram_floor_mhz": 5001, "follow_power_plan": true}"#);
        let b = bench(&r, &run);
        let v = b.json("ApplyPowerPlan", &("power-saver",));
        assert_eq!((&v["applied_mode"], &v["vram_floor_mhz"]), (&json!("snappy"), &json!(5001)));
        assert_eq!(clock_calls(&run), ["-lmc 5001,10501", "-rgc"]);
        assert!(!run.lines().iter().any(|l| l.ends_with("-rmc")), "-rmc must never run on an AC desktop");
        // No kept policy at all (fresh install): the snappy default holds too.
        let (r, run) = rtx("gpu-jelly-fresh");
        bench(&r, &run).json("ApplyPowerPlan", &("power-saver",));
        assert_eq!(clock_calls(&run), ["-lmc 5001,10501", "-rgc"]);
        // A stock policy a plan once wrote is not the user's own choice.
        let (r, run) = rtx("gpu-jelly-planstock");
        r.write(CLOCK_FILE, r#"{"mode": "stock", "plan": "power-saver", "follow_power_plan": true}"#);
        bench(&r, &run).json("ApplyPowerPlan", &("power-saver",));
        assert_eq!(clock_calls(&run), ["-lmc 5001,10501", "-rgc"]);
        // The user's explicit stock / adaptive choice is honored on AC, by plans and at boot.
        for file in [r#"{"mode": "stock"}"#, r#"{"mode": "adaptive"}"#, r#"{"mode": "Adaptive", "plan": null}"#] {
            let (r, run) = rtx("gpu-jelly-explicit");
            r.write(CLOCK_FILE, file);
            assert_eq!(bench(&r, &run).json("ApplyPowerPlan", &("power-saver",))["applied_mode"], "stock", "{file}");
            assert_eq!(clock_calls(&run), ["-rmc", "-rgc"], "{file}");
            let (r, run) = rtx("gpu-jelly-explicit-boot");
            r.write(CLOCK_FILE, file);
            assert_eq!(boot_apply(r.config(), run.clone(), &|_| {}), 0);
            assert_eq!(clock_calls(&run), ["-rmc", "-rgc"], "boot {file}");
        }
        // On battery the floor is freed whatever the policy says.
        let (r, run) = rtx("gpu-jelly-battery");
        laptop(&r, false);
        r.write(CLOCK_FILE, r#"{"mode": "snappy", "vram_floor_mhz": 5001}"#);
        assert_eq!(bench(&r, &run).json("ApplyPowerPlan", &("balanced",))["applied_mode"], "stock");
        assert_eq!(clock_calls(&run), ["-rmc"]);
    }

    #[test]
    fn plan_mode_and_explicit_stock_rules() {
        assert_eq!(ac_plan_mode("power-saver", false), "snappy");
        assert_eq!(ac_plan_mode("power-saver", true), "stock");
        assert_eq!(ac_plan_mode("balanced", true), "snappy");
        assert_eq!(ac_plan_mode("max-performance", false), "max");
        assert!(explicit_stock_text(r#"{"mode":"stock"}"#));
        assert!(explicit_stock_text(r#"{"mode":"adaptive","vram_floor_mhz":null}"#));
        assert!(!explicit_stock_text(r#"{"mode":"stock","plan":"power-saver"}"#));
        assert!(!explicit_stock_text(r#"{"mode":"snappy","vram_floor_mhz":5001}"#));
        assert!(!explicit_stock_text("not json"));
        let b = Bounds::new(parse_telemetry(TELEMETRY_4070TI).as_ref(), parse_clock_list(CARD_4070TI)).unwrap();
        let kept = Policy { vram_floor: Some(5001), ..Policy::boot_default() };
        assert_eq!(snappy_floor(&b, Some(&kept)), 5001);
        let odd = Policy { vram_floor: Some(99_999), ..Policy::boot_default() };
        assert_eq!(snappy_floor(&b, Some(&odd)), b.floor);
        assert_eq!(snappy_floor(&b, None), b.floor);
    }

    #[test]
    fn without_an_nvidia_card_plans_set_the_amd_level() {
        let level = "/sys/class/drm/card1/device/power_dpm_force_performance_level";
        let none = || MockRunner::new(|_, _| Err("/usr/bin/nvidia-smi could not be started".into()));
        // Never write `profile_standard` (which locks SCLK/MCLK to fixed mid-range profiling clocks).
        assert_ne!(amd_level("performance"), "profile_standard");
        for (plan, want) in
            [("power-saver", "low"), ("balanced", "auto"), ("performance", "auto"), ("max-performance", "high")]
        {
            let r = temp_root("gpu-amd");
            r.write(level, "auto\n");
            r.write("/sys/class/drm/card1/device/vendor", "0x1002\n");
            // A connector folder and a card of another maker are not touched.
            r.write("/sys/class/drm/card1-DP-1/device/power_dpm_force_performance_level", "auto\n");
            r.write("/sys/class/drm/card0/device/vendor", "0x8086\n");
            r.write("/sys/class/drm/card0/device/power_dpm_force_performance_level", "auto\n");
            let v = bench(&r, &none()).json("ApplyPowerPlan", &(plan,));
            assert_eq!((&v["vendor"], &v["level"], &v["cards"]), (&json!("amd"), &json!(want), &json!(["card1"])));
            assert_eq!(r.read(level), want);
            assert_eq!(r.read("/sys/class/drm/card1-DP-1/device/power_dpm_force_performance_level"), "auto\n");
            assert_eq!(r.read("/sys/class/drm/card0/device/power_dpm_force_performance_level"), "auto\n");
            // On battery the driver chooses.
            laptop(&r, false);
            assert_eq!(bench(&r, &none()).json("ApplyPowerPlan", &(plan,))["level"], "auto");
        }
        // No card at all (a virtual machine): nothing to do, no error.
        let r = temp_root("gpu-none");
        let v = bench(&r, &none()).json("ApplyPowerPlan", &("balanced",));
        assert_eq!((&v["skipped"], &v["reason"]), (&json!(true), &json!("no_supported_gpu")));
    }

    #[test]
    fn amd_performance_plan_uses_3d_full_screen_profile_when_supported() {
        const TABLE: &str = "\
NUM        MODE_NAME     SCLK_UP_HYST   SCLK_DOWN_HYST SCLK_ACTIVE_LEVEL\n\
  0   BOOTUP_DEFAULT*:        -                -                -\n\
  1 3D_FULL_SCREEN :          0              100               30\n\
  2     POWER_SAVING :       10                0               30\n\
  4               VR :        0               11               50\n";
        assert_eq!(parse_amd_power_profile_id(TABLE, "3D_FULL_SCREEN"), Some(1));
        assert_eq!(parse_amd_power_profile_id(TABLE, "BOOTUP_DEFAULT"), Some(0));
        assert_eq!(parse_amd_power_profile_id(TABLE, "NONEXISTENT"), None);
        // Active marker on 3D_FULL_SCREEN itself still parses cleanly.
        assert_eq!(parse_amd_power_profile_id("  1 3D_FULL_SCREEN*: 0 100 30\n", "3D_FULL_SCREEN"), Some(1));

        let level = "/sys/class/drm/card1/device/power_dpm_force_performance_level";
        let profile = "/sys/class/drm/card1/device/pp_power_profile_mode";
        let none = || MockRunner::new(|_, _| Err("/usr/bin/nvidia-smi could not be started".into()));

        let r = temp_root("gpu-amd-3d-profile");
        r.write("/sys/class/drm/card1/device/vendor", "0x1002\n");
        r.write(level, "auto\n");
        r.write(profile, TABLE);

        // AC performance plan switches to manual + 3D_FULL_SCREEN (never profile_standard).
        let v = bench(&r, &none()).json("ApplyPowerPlan", &("performance",));
        assert_eq!(v["vendor"], "amd");
        assert_eq!(v["level"], "manual");
        assert_eq!(v["power_profile"], "3D_FULL_SCREEN");
        assert_eq!(r.read(level), "manual");
        assert_eq!(r.read(profile), "1");

        // Switching to balanced or max-performance exits manual cleanly.
        let v_bal = bench(&r, &none()).json("ApplyPowerPlan", &("balanced",));
        assert_eq!(v_bal["level"], "auto");
        assert!(v_bal.get("power_profile").is_none());
        assert_eq!(r.read(level), "auto");

        let v_max = bench(&r, &none()).json("ApplyPowerPlan", &("max-performance",));
        assert_eq!(v_max["level"], "high");
        assert_eq!(r.read(level), "high");

        // On battery, performance stays on auto and does not write pp_power_profile_mode.
        r.write(profile, TABLE);
        laptop(&r, false);
        let v_bat = bench(&r, &none()).json("ApplyPowerPlan", &("performance",));
        assert_eq!(v_bat["level"], "auto");
        assert!(v_bat.get("power_profile").is_none());
        assert_eq!(r.read(level), "auto");
        assert_eq!(r.read(profile), TABLE);
    }

    #[test]
    fn the_boot_job_sets_the_kept_policy_or_the_snappy_default() {
        let said = Mutex::new(Vec::<String>::new());
        let say = |t: &str| said.lock().unwrap().push(t.to_string());
        // Nothing chosen yet, AC power: the snappy floor.
        let (r, run) = rtx("gpu-boot");
        laptop(&r, true);
        assert_eq!(boot_apply(r.config(), run.clone(), &say), 0);
        assert_eq!(clock_calls(&run), ["-lmc 5001,10501", "-rgc"]);
        // On battery: nothing at all.
        let (r, run) = rtx("gpu-boot-battery");
        laptop(&r, false);
        assert_eq!(boot_apply(r.config(), run.clone(), &say), 0);
        assert!(run.lines().is_empty());
        // The kept policy wins, also a custom one; values the card lacks are left out.
        for (file, want) in [
            (r#"{"mode": "max", "core_cap_mhz": 2500}"#, ["-lmc 10501,10501", "-lgc 210,2500"]),
            (r#"{"mode": "custom", "vram_floor_mhz": 810, "follow_power_plan": false}"#, ["-lmc 810,10501", "-rgc"]),
            (r#"{"mode": "custom", "vram_floor_mhz": 99999, "core_cap_mhz": 99999}"#, ["-rmc", "-rgc"]),
            (r#"{"mode": "stock"}"#, ["-rmc", "-rgc"]),
        ] {
            let (r, run) = rtx("gpu-boot-kept");
            r.write(CLOCK_FILE, file);
            assert_eq!(boot_apply(r.config(), run.clone(), &say), 0);
            assert_eq!(clock_calls(&run), want.to_vec(), "{file}");
        }
        // No NVIDIA card (a virtual machine, another maker): one line, exit 0.
        let r = temp_root("gpu-boot-none");
        let none = MockRunner::new(|_, _| Err("/usr/bin/nvidia-smi could not be started".into()));
        assert_eq!(boot_apply(r.config(), none, &say), 0);
        assert!(said.lock().unwrap().last().unwrap().contains("no NVIDIA card"));
        // A card that refuses the clocks is the only failure.
        let card = clock_tool(Some(CARD_4070TI), TELEMETRY_4070TI);
        let refuse = MockRunner::new(move |t, a| match a {
            ["-i", _, "-lmc", _] => fail("Insufficient Permissions"),
            _ => card.run(t, a),
        });
        let r = temp_root("gpu-boot-refused");
        assert_eq!(boot_apply(r.config(), refuse, &say), 1);
        // Stored policy with persist == false is skipped on boot (falls back to boot_default: snappy).
        let (r, run) = rtx("gpu-boot-nopersist");
        r.write(CLOCK_FILE, r#"{"mode": "custom", "vram_floor_mhz": 810, "core_cap_mhz": 1800, "persist": false}"#);
        assert_eq!(boot_apply(r.config(), run.clone(), &say), 0);
        assert_eq!(clock_calls(&run), ["-lmc 5001,10501", "-rgc"]);
    }

    #[test]
    fn gpu_core_clock_failure_rolls_back_memory_clock() {
        let r = temp_root("gpu-rollback");
        let run = MockRunner::new(|t, a| match t {
            Tool::GpuSmi if a.iter().any(|x| x.starts_with("--query-gpu=index")) => ok("0, 00000000:01:00.0, RTX 4070 Ti\n"),
            Tool::GpuSmi if a.iter().any(|x| x.starts_with("--query-gpu=pstate")) => ok("P8, 35, 0, 12.0, 210, 405, 3105, 10501\n"),
            Tool::GpuSmi if a.iter().any(|x| x.starts_with("--query-supported-clocks")) => ok("10501\n5001\n810\n405\n"),
            Tool::GpuSmi if a.contains(&"-lgc") => fail("driver rejected core clock"),
            _ => ok(""),
        });
        let b = bench(&r, &run);
        assert_eq!(b.error("SetClockPolicy", &("snappy", 0u32, 2400u32, false)), "Failed");
        assert_eq!(clock_calls(&run), ["-lmc 5001,10501", "-lgc 210,2400", "-rmc"]);
    }

    #[test]
    fn driver_tracks_probe_and_boot_switch() {
        let r = temp_root("gpu-driver-tracks");
        r.write("/usr/local/sbin/thanksos-gpu-boot", "#!/bin/sh\n");
        r.write("/proc/cmdline", "BOOT_IMAGE=/vmlinuz thanksos_rust_gpu=620 quiet\n");
        r.write("/sys/module/nvidia_rs/srcversion", "04345853\n");
        r.write(
            "/lib/modules/7.3.8-thanksos3/updates/nvrs/manifest",
            "kernel 7.3.8-thanksos3\nsigner Test Signer\nmodule nvidia_rs.ko abcd 04345853\n",
        );
        r.write("/opt/thanksos/nvidia-595/VERSION", "595.112.07\n");

        let status_out = "\
live track:        620 Rust (nvidia_rs)   [kernel 7.3.8-thanksos3]
live driver:       nvidia_rs srcversion 04345853 (+ bridge: loaded)
userspace:         no (system userspace in use)
staged Rust set:   nvidia_rs 04345853, signer 'Test Signer', verifies OK
595 track:         ready (595.112.07, Canonical-signed, 7.0.0-48-generic)
Secure Boot:       SecureBoot disabled
next boot:         ThanksOS — NVIDIA 620  [default]
default entry:     ThanksOS — NVIDIA 620
";
        let run = MockRunner::new(move |t, a| match (t, a) {
            (Tool::GpuBoot, ["status"]) => ok(status_out),
            (Tool::GpuBoot, ["rust"]) => ok("Next boot ONLY: ThanksOS — NVIDIA 620 Rust (test)"),
            (Tool::GpuBoot, ["595"]) => ok("Next boot ONLY: ThanksOS — NVIDIA 595 (Secure Boot)"),
            (Tool::GpuBoot, ["stock"]) => ok("One-shot cleared: next boot is ThanksOS — NVIDIA 620."),
            other => fail(&format!("{other:?}")),
        });
        let b = bench(&r, &run);
        let info = b.json("GetDriverTracks", &());
        assert_eq!(info["available"], json!(true));
        assert_eq!(info["active_track"], json!("rust"));
        assert_eq!(info["next_boot_track"], json!("stock"));
        assert_eq!(info["rust_staged"], json!(true));
        assert_eq!(info["rust_verified"], json!(true));
        assert_eq!(info["track_595_ready"], json!(true));
        assert_eq!(info["track_595_version"], json!("595.112.07"));
        assert_eq!(info["secure_boot_enabled"], json!(false));

        // Invalid tracks fail BEFORE polkit.
        for bad in ["", "620", "invalid", "--grubenv", "rust\n"] {
            assert_eq!(b.error("SetDriverBootTrack", &(bad,)), "Invalid", "{bad:?}");
        }
        assert!(b.auth.asked.lock().unwrap().is_empty());

        for track in ["rust", "595", "stock"] {
            let res = b.json("SetDriverBootTrack", &(track,));
            assert_eq!(res["ok"], json!(true));
            assert_eq!(res["track"], json!(track));
        }
        assert!(run.lines().contains(&"GpuBoot rust".to_string()));
        assert!(run.lines().contains(&"GpuBoot 595".to_string()));
        assert!(run.lines().contains(&"GpuBoot stock".to_string()));
    }

    #[test]
    fn driver_tracks_refused_and_missing_binary() {
        for (answer, gate, kind) in refusals() {
            let r = temp_root("gpu-driver-refuse");
            r.write("/usr/local/sbin/thanksos-gpu-boot", "#!/bin/sh\n");
            let run = MockRunner::new(|_, _| ok(""));
            let b = Bench::with(&r.config(), Arc::new(Gpu::new(r.config(), run.clone())), answer, gate);
            assert_eq!(b.error("SetDriverBootTrack", &("rust",)), kind);
            assert!(run.lines().is_empty());
        }

        let r = temp_root("gpu-driver-absent");
        let run = MockRunner::new(|_, _| fail("not installed"));
        let b = bench(&r, &run);
        let info = b.json("GetDriverTracks", &());
        assert_eq!(info["available"], json!(false));
        assert_eq!(b.error("SetDriverBootTrack", &("rust",)), "Failed");
    }
