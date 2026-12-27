// Tests moved from src/lib.rs (module `export_dialog_tests`). Compiled only in test builds.
use super::*;
use std::path::Path;

#[test]
fn normalize_export_path_preserves_txt_and_csv_and_defaults_extension() {
    let home = Path::new("/tmp/home-test");
    assert_eq!(normalize_export_path("", home), None);
    assert_eq!(normalize_export_path("   ", home), None);
    assert_eq!(
        normalize_export_path("~/all services.csv\n", home),
        Some(PathBuf::from("/tmp/home-test/all services.csv"))
    );
    assert_eq!(
        normalize_export_path("/tmp/out/list.txt", home),
        Some(PathBuf::from("/tmp/out/list.txt"))
    );
    assert_eq!(
        normalize_export_path("/tmp/out/services", home),
        Some(PathBuf::from("/tmp/out/services.txt"))
    );
}

#[test]
fn export_services_supports_txt_and_csv_formats() {
    let tmp = std::env::temp_dir().join(format!(
        "thanksos-services-export-test-{}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&tmp);
    let mut svc = Service::new(Scope::User, "demo.service".into());
    svc.display = "Demo \"Service\"".into();
    svc.description = "Sample, desc\twith tab".into();
    svc.long_desc = "Sample, desc\twith tab".into();
    svc.load = "loaded".into();
    svc.active = "active".into();
    svc.sub = "running".into();
    svc.file_state = "enabled".into();
    svc.user = "tester".into();
    let rows = vec![&svc];

    let txt_path = tmp.join("services.txt");
    export_services_to_file(&rows, &txt_path).expect("export txt");
    let txt = std::fs::read_to_string(&txt_path).unwrap();
    assert!(txt.starts_with("Name\tDescription\tStatus\tStartup Type\tLog On As\n"));
    assert!(txt.contains("Demo \"Service\"\tSample, desc with tab\tRunning\t"));

    let csv_path = tmp.join("services.csv");
    export_services_to_file(&rows, &csv_path).expect("export csv");
    let csv = std::fs::read_to_string(&csv_path).unwrap();
    assert!(csv.starts_with("\"Name\",\"Description\",\"Status\",\"Startup Type\",\"Log On As\"\n"));
    assert!(csv.contains("\"Demo \"\"Service\"\"\",\"Sample, desc\twith tab\",\"Running\","));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn scale_change_renders_crisp_and_preserves_selection() {
    use thanksos_common_rs::monitor_scale::{WindowScale, WindowScaleValue};
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut svc = Service::new(Scope::User, "demo.service".into());
    svc.display = "Demo Service".into();
    svc.description = "Sample service".into();
    svc.active = "active".into();
    svc.sub = "running".into();
    let services = vec![svc];
    let mut ui = UiState::new(ViewMode::Extended, true, false);
    ui.selected_id = Some(services[0].id());
    let pal = Palette::for_mode(true, "#000000");
    let mut icons = IconCache::new();
    let mut ws = WindowScale::detached(1, 2.0);
    for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
        let ch = ws
            .apply(WindowScaleValue { pct, gen: 1, monitor: 1 })
            .expect("scale change");
        assert!((ch.new - want).abs() < 1e-4);
        icons.clear();
        let w = (1200.0 * ch.new).round() as u32;
        let h = (680.0 * ch.new).round() as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        let lay = render_main_window(&mut surf, &mut text, &mut icons, &pal, ch.new, &mut ui, &services, None);
        assert!(surf.pixels().iter().any(|&b| b != 0));
        assert!(lay.search_rect.w > 0 && lay.search_rect.h > 0);
        assert_eq!(ui.selected_id.as_deref(), Some(services[0].id().as_str()));
    }
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"));
    let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(code.contains("WindowScale::attach(&conn, root, win, scale)"));
    assert!(code.contains("win_scale.on_event(&conn, &ev)"));
}
