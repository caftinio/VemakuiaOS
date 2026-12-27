// Tests moved from src/sni.rs (module `tests`). Compiled only in test builds.
    use super::*;

    fn node(
        id: i32,
        props: &[(&str, RawMenuProp)],
        children: Vec<RawDbusMenuNode>,
    ) -> RawDbusMenuNode {
        RawDbusMenuNode {
            id,
            props: props
                .iter()
                .map(|(k, v)| ((*k).to_string(), v.clone()))
                .collect(),
            children,
        }
    }

    #[test]
    fn test_strip_mnemonic() {
        assert_eq!(strip_mnemonic("_Exit Steam"), "Exit Steam");
        assert_eq!(strip_mnemonic("Save__As"), "Save_As");
        assert_eq!(strip_mnemonic("__File"), "_File");
        assert_eq!(strip_mnemonic("_File"), "File");
        assert_eq!(strip_mnemonic("No_Mnemonic__Here"), "NoMnemonic_Here");
        assert_eq!(strip_mnemonic("__"), "_");
        assert_eq!(strip_mnemonic("____"), "__");
        assert_eq!(strip_mnemonic("Plain Label"), "Plain Label");
        assert_eq!(strip_mnemonic("Trailing_"), "Trailing");
        assert_eq!(strip_mnemonic("Overwatch®"), "Overwatch®");
        assert_eq!(strip_mnemonic(""), "");
    }

    #[test]
    fn test_normalize_menu_path() {
        assert_eq!(normalize_menu_path(None), None);
        assert_eq!(normalize_menu_path(Some("".into())), None);
        assert_eq!(normalize_menu_path(Some("   ".into())), None);
        assert_eq!(normalize_menu_path(Some("/".into())), None);
        assert_eq!(normalize_menu_path(Some("/NO_DBUSMENU".into())), None);
        assert_eq!(normalize_menu_path(Some("/no_dbusmenu".into())), None);
        assert_eq!(normalize_menu_path(Some("relative/path".into())), None);
        assert_eq!(
            normalize_menu_path(Some("/org/ayatana/NotificationItem/steam/Menu".into())),
            Some("/org/ayatana/NotificationItem/steam/Menu".into())
        );
        assert_eq!(
            normalize_menu_path(Some("/com/canonical/dbusmenu".into())),
            Some("/com/canonical/dbusmenu".into())
        );
    }

    #[test]
    fn test_parse_dbusmenu_layout_full() {
        let sep = |id: i32| node(id, &[("type", RawMenuProp::Str("separator".into()))], vec![]);
        let root = node(
            0,
            &[("children-display", RawMenuProp::Str("submenu".into()))],
            vec![
                // Leading separator -> must be trimmed
                sep(1),
                // Hidden item -> must be filtered
                node(
                    2,
                    &[
                        ("label", RawMenuProp::Str("Hidden Item".into())),
                        ("visible", RawMenuProp::Bool(false)),
                    ],
                    vec![],
                ),
                // Another separator right after hidden item -> still leading, must be trimmed
                sep(3),
                // Normal item with mnemonic
                node(
                    10,
                    &[("label", RawMenuProp::Str("_Dota 2".into()))],
                    vec![],
                ),
                // Disabled status item (like a subscription "Ultra plan" label)
                node(
                    11,
                    &[
                        ("label", RawMenuProp::Str("Ultra__plan".into())),
                        ("enabled", RawMenuProp::Bool(false)),
                    ],
                    vec![],
                ),
                // Consecutive separators (with a hidden item in between) -> collapse to ONE
                sep(12),
                node(
                    13,
                    &[
                        ("label", RawMenuProp::Str("Also Hidden".into())),
                        ("visible", RawMenuProp::Bool(false)),
                    ],
                    vec![],
                ),
                sep(14),
                // Checkmark toggle checked=true
                node(
                    20,
                    &[
                        ("label", RawMenuProp::Str("Start _minimized".into())),
                        ("toggle-type", RawMenuProp::Str("checkmark".into())),
                        ("toggle-state", RawMenuProp::Int(1)),
                    ],
                    vec![],
                ),
                // Radio toggle checked=false
                node(
                    21,
                    &[
                        ("label", RawMenuProp::Str("Compact Mode".into())),
                        ("toggle-type", RawMenuProp::Str("radio".into())),
                        ("toggle-state", RawMenuProp::Int(0)),
                    ],
                    vec![],
                ),
                // Submenu with its own leading/trailing/consecutive separators & hidden child
                node(
                    30,
                    &[
                        ("label", RawMenuProp::Str("_Status".into())),
                        ("children-display", RawMenuProp::Str("submenu".into())),
                    ],
                    vec![
                        sep(31),
                        node(
                            32,
                            &[
                                ("label", RawMenuProp::Str("_Online".into())),
                                ("toggle-type", RawMenuProp::Str("radio".into())),
                                ("toggle-state", RawMenuProp::Int(1)),
                            ],
                            vec![],
                        ),
                        sep(33),
                        sep(34),
                        node(
                            35,
                            &[
                                ("label", RawMenuProp::Str("Invisible".into())),
                                ("visible", RawMenuProp::Bool(false)),
                            ],
                            vec![],
                        ),
                        node(36, &[("label", RawMenuProp::Str("_Away".into()))], vec![]),
                        sep(37),
                    ],
                ),
                // Empty placeholder -> skipped
                node(40, &[("label", RawMenuProp::Str("   ".into()))], vec![]),
                // Final real item
                node(
                    50,
                    &[("label", RawMenuProp::Str("_Exit Steam".into()))],
                    vec![],
                ),
                // Trailing separators -> must be trimmed
                sep(98),
                sep(99),
            ],
        );

        let parsed = parse_dbusmenu_layout(&root);
        assert_eq!(parsed.len(), 7);

        assert_eq!(parsed[0].id, 10);
        assert_eq!(parsed[0].label, "Dota 2");
        assert!(parsed[0].enabled);
        assert!(!parsed[0].is_separator);
        assert_eq!(parsed[0].checked, None);

        assert_eq!(parsed[1].id, 11);
        assert_eq!(parsed[1].label, "Ultra_plan");
        assert!(!parsed[1].enabled);

        assert!(parsed[2].is_separator);

        assert_eq!(parsed[3].id, 20);
        assert_eq!(parsed[3].label, "Start minimized");
        assert_eq!(parsed[3].checked, Some(true));

        assert_eq!(parsed[4].id, 21);
        assert_eq!(parsed[4].label, "Compact Mode");
        assert_eq!(parsed[4].checked, Some(false));

        assert_eq!(parsed[5].id, 30);
        assert_eq!(parsed[5].label, "Status");
        assert_eq!(parsed[5].children.len(), 3);
        assert_eq!(parsed[5].children[0].label, "Online");
        assert_eq!(parsed[5].children[0].checked, Some(true));
        assert!(parsed[5].children[1].is_separator);
        assert_eq!(parsed[5].children[2].label, "Away");

        assert_eq!(parsed[6].id, 50);
        assert_eq!(parsed[6].label, "Exit Steam");
        assert!(parsed[6].enabled);
    }

    #[test]
    fn test_parse_dbusmenu_all_separators_or_hidden_yields_empty() {
        let root = node(
            0,
            &[],
            vec![
                node(1, &[("type", RawMenuProp::Str("separator".into()))], vec![]),
                node(
                    2,
                    &[
                        ("label", RawMenuProp::Str("Secret".into())),
                        ("visible", RawMenuProp::Bool(false)),
                    ],
                    vec![],
                ),
                node(3, &[("type", RawMenuProp::Str("separator".into()))], vec![]),
            ],
        );
        assert!(parse_dbusmenu_layout(&root).is_empty());
    }

    #[test]
    fn test_pixmap_choice_and_native_low_res_storage() {
        let pick = |sizes: &[u32], target: u32| {
            sizes.iter().copied().min_by_key(|&z| pixmap_rank(z, z, target)).unwrap()
        };
        assert_eq!(pick(&[16, 32], 20), 32, "never upscale when a larger size is offered");
        assert_eq!(pick(&[22, 64], 32), 64);
        assert_eq!(pick(&[16, 32], 32), 32);
        assert_eq!(pick(&[16, 22], 32), 22, "largest when all are too small");

        let small = stored_pixmap(vec![9; 22 * 22 * 4], 22, 22, 32);
        assert_eq!((small.w, small.h, small.rgba.len()), (22, 22, 22 * 22 * 4));
        let large = stored_pixmap(vec![9; 64 * 64 * 4], 64, 64, 32);
        assert_eq!((large.w, large.h), (32, 32));
    }

    #[test]
    fn test_resolve_sni_title_prefers_tooltip_and_falls_back() {
        assert_eq!(
            resolve_sni_title(
                Some(""),
                Some(("App — weekly limit 18% used · resets in 5d 20h", "")),
                "app_status_icon_1",
            ),
            "App — weekly limit 18% used · resets in 5d 20h"
        );
        assert_eq!(
            resolve_sni_title(Some("App"), Some(("App", "Connected")), "app_id"),
            "App — Connected"
        );
        assert_eq!(
            resolve_sni_title(Some("App"), Some(("App", "App")), "app_id"),
            "App"
        );
        assert_eq!(
            resolve_sni_title(Some("Plain Title"), Some(("", "")), "app_id"),
            "Plain Title"
        );
        assert_eq!(
            resolve_sni_title(Some(""), None, "app_status_icon_1"),
            "app_status_icon_1"
        );
    }

    // ---- SNI property probe / retry / signal refresh ----

    const LAUNCHER_BUS: &str = "org.kde.StatusNotifierItem-4242-1";

    /// A 32x32 ARGB32 (network byte order) pixmap: opaque, red = pixel index, green 0x40, blue 0x80.
    fn argb_32() -> RawPixmap {
        let mut argb = Vec::with_capacity(32 * 32 * 4);
        for i in 0..32 * 32 {
            argb.extend_from_slice(&[0xFF, (i % 256) as u8, 0x40, 0x80]);
        }
        RawPixmap { w: 32, h: 32, argb }
    }

    /// The exact payload of the live report (generic launcher).
    fn launcher_props() -> SniProps {
        SniProps {
            id: Some("main-tray".into()),
            title: Some(String::new()),
            tooltip: Some(RawToolTip {
                icon_name: String::new(),
                pixmaps: vec![argb_32()],
                title: String::new(),
                description: "Game Launcher".into(),
            }),
            status: Some("Active".into()),
            icon_name: Some(String::new()),
            icon_pixmap: Some(vec![argb_32()]),
            icon_theme_path: Some(String::new()),
            menu: Some("/MenuBar".into()),
            item_is_menu: None,
        }
    }

    fn launcher_key() -> String {
        format!("{LAUNCHER_BUS}/StatusNotifierItem")
    }

    fn assert_launcher_complete(item: &SniItem) {
        assert_eq!(item.id, "main-tray");
        assert_eq!(item.title, "Game Launcher");
        assert_eq!(item.status, "Active");
        assert_eq!(item.menu_path.as_deref(), Some("/MenuBar"));
        assert_eq!(item.icon_name, "");
        let pm = item.pixmap.as_ref().expect("32x32 pixmap decoded");
        assert_eq!((pm.w, pm.h, pm.rgba.len()), (32, 32, 4096));
        // ARGB network order -> straight RGBA.
        assert_eq!(&pm.rgba[..4], &[0, 0x40, 0x80, 0xFF]);
        assert_eq!(&pm.rgba[4 * 7..4 * 8], &[7, 0x40, 0x80, 0xFF]);
        assert!(!sni_item_needs_retry(item));
    }

    #[test]
    fn test_launcher_payload_resolves_description_title_and_pixmap() {
        let mut item = fallback_sni_item(&launcher_key());
        assert_eq!(item.bus, LAUNCHER_BUS);
        assert_eq!(item.path, "/StatusNotifierItem");
        assert_eq!(item.title, LAUNCHER_BUS);
        assert!(sni_item_needs_retry(&item), "fallback look must be retried");

        apply_sni_props(&mut item, &launcher_props(), 32);
        assert_launcher_complete(&item);
        assert_ne!(item.title, "main-tray");
        assert!(!is_raw_sni_service_name(&item.title));

        assert_eq!(
            resolve_sni_title(Some(""), Some(("", "Game Launcher")), "main-tray"),
            "Game Launcher"
        );
        assert_eq!(
            resolve_sni_title(Some(""), Some(("", "<b>Game</b> Launcher<br/>")), LAUNCHER_BUS),
            "Game Launcher"
        );
    }

    #[test]
    fn test_tooltip_pixmap_and_icon_are_fallbacks_for_missing_icon() {
        let mut props = launcher_props();
        props.icon_pixmap = Some(Vec::new());
        let mut item = fallback_sni_item(&launcher_key());
        apply_sni_props(&mut item, &props, 32);
        assert_launcher_complete(&item);

        // No pixmap anywhere: the tooltip's icon name is used.
        let mut props = launcher_props();
        props.icon_pixmap = Some(Vec::new());
        props.tooltip.as_mut().unwrap().pixmaps.clear();
        props.tooltip.as_mut().unwrap().icon_name = "sample-launcher".into();
        let mut item = fallback_sni_item(&launcher_key());
        apply_sni_props(&mut item, &props, 32);
        assert_eq!(item.icon_name, "sample-launcher");
        assert!(item.pixmap.is_none());

        // A real IconName wins over the tooltip icon.
        let mut props = launcher_props();
        props.icon_name = Some("sample-status".into());
        props.icon_pixmap = Some(Vec::new());
        let mut item = fallback_sni_item(&launcher_key());
        apply_sni_props(&mut item, &props, 32);
        assert_eq!(item.icon_name, "sample-status");
        assert!(item.pixmap.is_none());
    }

    #[test]
    fn test_decode_sni_pixmaps_rejects_bad_entries_and_picks_best_size() {
        let short = RawPixmap { w: 32, h: 32, argb: vec![0; 100] };
        let zero = RawPixmap { w: 0, h: 32, argb: vec![] };
        let huge = RawPixmap { w: 4096, h: 4096, argb: vec![] };
        assert!(decode_sni_pixmaps(&[short.clone(), zero, huge], 32).is_none());
        let small = RawPixmap { w: 16, h: 16, argb: vec![0xFF; 16 * 16 * 4] };
        let ic = decode_sni_pixmaps(&[small.clone(), short, argb_32()], 32).unwrap();
        assert_eq!((ic.w, ic.h), (32, 32));
        let ic = decode_sni_pixmaps(&[small], 32).unwrap();
        assert_eq!((ic.w, ic.h), (16, 16), "low-res kept native");
    }

    #[test]
    fn test_strip_basic_html() {
        assert_eq!(strip_basic_html("Game Launcher"), "Game Launcher");
        assert_eq!(strip_basic_html("<b>Game Launcher</b>"), "Game Launcher");
        assert_eq!(strip_basic_html("Line one<br/>Line two"), "Line one Line two");
        assert_eq!(strip_basic_html("<a href=\"x\">Sync</a> &amp; Share"), "Sync & Share");
        assert_eq!(strip_basic_html("5 &lt; 6 &gt; 4"), "5 < 6 > 4");
        assert_eq!(strip_basic_html("&#x41;&#66;&nbsp;C"), "AB C");
        assert_eq!(strip_basic_html("a < b"), "a < b");
        assert_eq!(strip_basic_html("R&D lab"), "R&D lab");
        assert_eq!(strip_basic_html("<i>unclosed"), "unclosed");
        assert_eq!(strip_basic_html("x <y"), "x <y");
    }

    #[test]
    fn test_partial_probe_never_regresses_a_good_item() {
        let mut item = fallback_sni_item(&launcher_key());
        apply_sni_props(&mut item, &launcher_props(), 32);
        // A probe that timed out delivers nothing: the item keeps everything.
        apply_sni_props(&mut item, &SniProps::default(), 32);
        assert_launcher_complete(&item);

        // Only an Id arrives: the bus-name title becomes the Id, never stays the bus name.
        let mut item = fallback_sni_item(&launcher_key());
        let props = SniProps { id: Some("main-tray".into()), ..SniProps::default() };
        apply_sni_props(&mut item, &props, 32);
        assert_eq!((item.id.as_str(), item.title.as_str()), ("main-tray", "main-tray"));
        assert!(sni_item_needs_retry(&item), "still no icon");
    }

    #[test]
    fn test_needs_retry_detects_every_fallback() {
        let mut item = fallback_sni_item(&launcher_key());
        apply_sni_props(&mut item, &launcher_props(), 32);
        assert!(!sni_item_needs_retry(&item));
        let mut x = item.clone();
        x.id = x.bus.clone();
        assert!(sni_item_needs_retry(&x));
        let mut x = item.clone();
        x.id.clear();
        assert!(sni_item_needs_retry(&x));
        let mut x = item.clone();
        x.title = "org.kde.StatusNotifierItem-77-1".into();
        assert!(sni_item_needs_retry(&x));
        let mut x = item.clone();
        x.pixmap = None;
        assert!(sni_item_needs_retry(&x));
        x.icon_name = "sample-icon".into();
        assert!(!sni_item_needs_retry(&x));
    }

    #[test]
    fn test_retry_queue_backoff_schedule_and_success_stop() {
        let t0 = Instant::now();
        let ms = |n: u64| Duration::from_millis(n);
        let key = launcher_key();
        let mut q = SniRetryQueue::default();

        // Complete on the first probe: nothing queued.
        q.on_first_probe(&key, false, t0);
        assert_eq!(q.len(), 0);

        q.on_first_probe(&key, true, t0);
        assert!(q.due(t0 + ms(249)).is_empty());
        assert_eq!(q.due(t0 + ms(250)), vec![key.clone()]);
        // Still incomplete -> next wait is 600 ms.
        let t1 = t0 + ms(250);
        assert!(q.on_retry_probe(&key, true, t1));
        assert!(q.due(t1 + ms(599)).is_empty());
        assert_eq!(q.due(t1 + ms(600)).len(), 1);
        // Success on the second retry: dequeued, never due again.
        assert!(!q.on_retry_probe(&key, false, t1 + ms(600)));
        assert_eq!(q.len(), 0);
        assert!(q.due(t1 + Duration::from_secs(3600)).is_empty());
        // A stray retry report for a key that is no longer queued is ignored.
        assert!(!q.on_retry_probe(&key, true, t1));

        // forget() (item gone / completed by a signal) drops it too.
        q.on_first_probe(&key, true, t0);
        q.forget(&key);
        assert_eq!(q.len(), 0);
    }

    /// Drive the retry queue with a virtual clock against an item whose object only answers from
    /// `ready_after_ms` on (`None`: never). Returns (probe times in ms, final item).
    fn simulate_probing(ready_after_ms: Option<u64>) -> (Vec<u64>, SniItem) {
        let t0 = Instant::now();
        let key = launcher_key();
        let probe = |at: u64| -> SniProps {
            match ready_after_ms {
                Some(r) if at >= r => launcher_props(),
                _ => SniProps::default(),
            }
        };
        let mut probes = vec![0u64];
        let mut item = fallback_sni_item(&key);
        apply_sni_props(&mut item, &probe(0), 32);
        let mut q = SniRetryQueue::default();
        q.on_first_probe(&key, sni_item_needs_retry(&item), t0);
        // 20 virtual seconds in 10 ms steps, like the worker's poll loop.
        for step in 1..=2000u64 {
            let at = step * 10;
            let now = t0 + Duration::from_millis(at);
            for k in q.due(now) {
                probes.push(at);
                let props = probe(at);
                if !props.is_empty() {
                    apply_sni_props(&mut item, &props, 32);
                }
                q.on_retry_probe(&k, sni_item_needs_retry(&item), now);
            }
        }
        assert_eq!(q.len(), 0, "retry queue must always drain");
        (probes, item)
    }

    #[test]
    fn test_delayed_item_succeeds_on_retry_and_stops() {
        let (probes, item) = simulate_probing(Some(700));
        assert_eq!(probes, vec![0, 250, 850], "probe, 250 ms, +600 ms then stop");
        assert_launcher_complete(&item);

        let (probes, item) = simulate_probing(Some(0));
        assert_eq!(probes, vec![0], "complete first probe: no retry at all");
        assert_launcher_complete(&item);
    }

    #[test]
    fn test_permanently_broken_item_stops_after_max_attempts() {
        let (probes, item) = simulate_probing(None);
        assert_eq!(probes.len(), 1 + SNI_RETRY_BACKOFF_MS.len());
        assert_eq!(probes, vec![0, 250, 850, 2350, 5350]);
        // Keeps its fallback look; nothing polls it any more.
        assert_eq!(item.id, LAUNCHER_BUS);
        assert_eq!(item.title, LAUNCHER_BUS);
    }

    #[test]
    fn test_signal_refresh_updates_fallback_id_menu_and_theme_path() {
        // The first probe raced the item's export: only an icon came through.
        let mut item = fallback_sni_item(&launcher_key());
        item.pixmap = decode_sni_pixmaps(&[argb_32()], 32);
        assert_eq!(item.id, item.bus);
        let mut props = launcher_props();
        props.icon_theme_path = Some("/opt/sample/icons".into());

        for member in ["NewIcon", "NewToolTip", "NewTitle"] {
            let mut it = item.clone();
            assert!(sni_signal_needs_probe(member, &it, None));
            apply_sni_signal(&mut it, Some(&props), None, 32);
            assert_eq!(it.id, "main-tray", "{member} must replace a bus-name Id");
            assert_eq!(it.title, "Game Launcher");
            assert_eq!(it.menu_path.as_deref(), Some("/MenuBar"));
            assert_eq!(it.icon_theme_path, "/opt/sample/icons");
            assert!(!sni_item_needs_retry(&it));
        }

        // NewStatus on a fallback item probes too, and the signal's own status wins.
        let mut it = item.clone();
        assert!(sni_signal_needs_probe("NewStatus", &it, Some("NeedsAttention")));
        apply_sni_signal(&mut it, Some(&props), Some("NeedsAttention"), 32);
        assert_eq!((it.id.as_str(), it.status.as_str()), ("main-tray", "NeedsAttention"));

        // NewStatus on a complete item needs no probe; the signal argument is enough.
        assert!(!sni_signal_needs_probe("NewStatus", &it, Some("Passive")));
        assert!(sni_signal_needs_probe("NewStatus", &it, None));
        apply_sni_signal(&mut it, None, Some("Passive"), 32);
        assert_eq!(it.status, "Passive");
        assert_eq!(it.id, "main-tray");
    }

    // ---- Real D-Bus: private bus daemon + a fake item that exports its object late ----

    struct PrivateBus {
        child: std::process::Child,
        dir: std::path::PathBuf,
        address: String,
    }

    impl PrivateBus {
        fn start(tag: &str) -> Option<Self> {
            let exe = ["/usr/bin/dbus-daemon", "/bin/dbus-daemon"]
                .into_iter()
                .find(|p| std::path::Path::new(p).exists())?;
            let dir = std::env::temp_dir().join(format!(
                "thanksos-sni-test-{}-{tag}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("rt")).ok()?;
            let sock = dir.join("bus");
            let conf = dir.join("bus.conf");
            std::fs::write(
                &conf,
                format!(
                    r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path={}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#,
                    sock.display()
                ),
            )
            .ok()?;
            let child = std::process::Command::new(exe)
                .arg(format!("--config-file={}", conf.display()))
                .arg("--nofork")
                .arg("--nopidfile")
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("XDG_RUNTIME_DIR", dir.join("rt"))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .ok()?;
            let bus = PrivateBus {
                child,
                address: format!("unix:path={}", sock.display()),
                dir,
            };
            let deadline = Instant::now() + Duration::from_secs(5);
            while !sock.exists() {
                if Instant::now() > deadline {
                    return None;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Some(bus)
        }
    }

    impl Drop for PrivateBus {
        fn drop(&mut self) {
            // Our own child, by pid.
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    struct FakeLauncherItem {
        id_reads: Arc<std::sync::atomic::AtomicUsize>,
    }

    type PixmapArg = Vec<(i32, i32, Vec<u8>)>;

    fn pixmap_arg() -> PixmapArg {
        let pm = argb_32();
        vec![(pm.w, pm.h, pm.argb)]
    }

    #[zbus::interface(name = "org.kde.StatusNotifierItem")]
    impl FakeLauncherItem {
        #[zbus(property)]
        fn id(&self) -> String {
            self.id_reads.fetch_add(1, Ordering::SeqCst);
            "main-tray".into()
        }
        #[zbus(property)]
        fn title(&self) -> String {
            String::new()
        }
        #[zbus(property)]
        fn tool_tip(&self) -> (String, PixmapArg, String, String) {
            (String::new(), pixmap_arg(), String::new(), "Game Launcher".into())
        }
        #[zbus(property)]
        fn icon_name(&self) -> String {
            String::new()
        }
        #[zbus(property)]
        fn icon_pixmap(&self) -> PixmapArg {
            pixmap_arg()
        }
        #[zbus(property)]
        fn icon_theme_path(&self) -> String {
            String::new()
        }
        #[zbus(property)]
        fn status(&self) -> String {
            "Active".into()
        }
        #[zbus(property)]
        fn menu(&self) -> zbus::zvariant::OwnedObjectPath {
            zbus::zvariant::OwnedObjectPath::try_from("/MenuBar").unwrap()
        }
    }

    fn wait_for<T>(secs: u64, mut f: impl FnMut() -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(v) = f() {
                return Some(v);
            }
            if Instant::now() > deadline {
                return None;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn find_item(w: &SniWatcher, bus: &str) -> Option<SniItem> {
        w.snapshot().0.into_iter().find(|i| i.bus == bus)
    }

    /// Start a private bus + watcher and register `name` (object not exported yet).
    fn register_unexported(tag: &str, n: u32) -> Option<(PrivateBus, SniWatcher, zbus::blocking::Connection, String)> {
        let Some(bus) = PrivateBus::start(tag) else {
            eprintln!("skipping: no dbus-daemon for a private test bus");
            return None;
        };
        let watcher = SniWatcher::start_on_address(&bus.address, 32);
        wait_for(5, || watcher.snapshot().2.then_some(())).expect("watcher owns the name");
        let name = format!("org.kde.StatusNotifierItem-{}-{n}", std::process::id());
        let conn = zbus::blocking::connection::Builder::address(bus.address.as_str())
            .unwrap()
            .name(name.as_str())
            .unwrap()
            .build()
            .unwrap();
        conn.call_method(
            Some("org.kde.StatusNotifierWatcher"),
            "/StatusNotifierWatcher",
            Some("org.kde.StatusNotifierWatcher"),
            "RegisterStatusNotifierItem",
            &(name.as_str(),),
        )
        .expect("register answered");
        Some((bus, watcher, conn, name))
    }

    #[test]
    fn test_real_bus_item_exported_late_is_completed_by_bounded_retry() {
        let Some((_bus, watcher, conn, name)) = register_unexported("late", 1) else {
            return;
        };
        let registered = Instant::now();
        // The first probe ran before the object existed: fallback look, retry queued.
        let first = wait_for(3, || find_item(&watcher, &name)).expect("item listed");
        assert_eq!(first.id, name);
        assert_eq!(first.title, name);
        assert!(first.pixmap.is_none());

        // The object appears ~700 ms after registering (between the 1st and 2nd retry).
        thread::sleep(Duration::from_millis(700).saturating_sub(registered.elapsed()));
        let id_reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        conn.object_server()
            .at("/StatusNotifierItem", FakeLauncherItem { id_reads: Arc::clone(&id_reads) })
            .unwrap();

        let item = wait_for(8, || find_item(&watcher, &name).filter(|i| i.id == "main-tray"))
            .expect("retry picked up the real properties");
        assert_launcher_complete(&item);
        assert!(item.pid > 0);
        wait_for(3, || (watcher.probe_stats().1 == 0).then_some(())).expect("retry queue empty");

        // Retrying stopped: no further probes reach the item.
        let (probes, _) = watcher.probe_stats();
        let reads = id_reads.load(Ordering::SeqCst);
        thread::sleep(Duration::from_millis(1500));
        assert_eq!(watcher.probe_stats(), (probes, 0));
        assert_eq!(id_reads.load(Ordering::SeqCst), reads);
    }

    #[test]
    fn test_real_bus_item_never_exported_stops_after_max_retries() {
        let Some((_bus, watcher, _conn, name)) = register_unexported("never", 2) else {
            return;
        };
        let max = 1 + SNI_RETRY_BACKOFF_MS.len() as u64;
        wait_for(12, || (watcher.probe_stats() == (max, 0)).then_some(()))
            .unwrap_or_else(|| panic!("expected {max} probes then stop, got {:?}", watcher.probe_stats()));
        thread::sleep(Duration::from_millis(1000));
        assert_eq!(watcher.probe_stats(), (max, 0), "no polling after the last retry");
        let item = find_item(&watcher, &name).expect("item still listed");
        assert_eq!((item.id.as_str(), item.title.as_str()), (name.as_str(), name.as_str()));
    }

    #[test]
    fn test_sni_retry_next_due_ms_and_drop_wakes_immediately() {
        let mut q = SniRetryQueue::default();
        let t0 = Instant::now();
        assert_eq!(q.next_due_ms(t0), None);
        q.on_first_probe("a", true, t0);
        assert_eq!(q.next_due_ms(t0), Some(250));
        assert_eq!(q.next_due_ms(t0 + Duration::from_millis(250)), Some(0));

        // Real bus idle watcher must wake and join quickly via cmd_wake pipe on Drop.
        let Some(bus) = PrivateBus::start("drop-wake") else {
            return;
        };
        let watcher = SniWatcher::start_on_address(&bus.address, 24);
        wait_for(5, || watcher.snapshot().2.then_some(())).expect("watcher owns name");
        let start = Instant::now();
        drop(watcher);
        assert!(start.elapsed() < Duration::from_millis(400), "Drop must wake poll() without sleeping");
    }
